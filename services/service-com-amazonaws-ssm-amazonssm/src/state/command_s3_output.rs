// SPDX-License-Identifier: CC0-1.0

//! Where the output of a Run Command invocation is STORED: the Amazon S3 bucket the send named,
//! the object each of an invocation's two streams is written to, and the URL every read of that
//! invocation reports those objects by.
//!
//! # The rule this module implements
//!
//! "The name of the S3 bucket where command execution responses should be stored"
//! (`SendCommandRequest$OutputS3BucketName`) with "the directory structure within the S3 bucket
//! where the responses should be stored" (`$OutputS3KeyPrefix`): a send that names a bucket is a
//! send whose invocations' output is STORED there, so what the plugin in a node's guest wrote on
//! each of its two streams becomes an OBJECT of that bucket — and the URL of that object is what
//! the reads of the invocation report, "the URL for the complete text written by the plugin to
//! `stdout` in Amazon Simple Storage Service (Amazon S3). If an S3 bucket wasn't specified, then
//! this string is empty" (`GetCommandInvocationResult$StandardOutputUrl`,
//! `CommandInvocation$StandardOutputUrl`, `CommandPlugin$StandardOutputUrl`, and
//! `$StandardErrorUrl` beside each of them). A send that names none stores nothing anywhere and
//! reports both members empty, which is the one emptiness those members document.
//!
//! The two streams stay APART, as the two members reporting them do
//! (`GetCommandInvocationResult$StandardOutputContent` and `$StandardErrorContent`): each is its
//! own object, closing on [`STANDARD_OUTPUT_OBJECT`] and [`STANDARD_ERROR_OBJECT`], so a
//! consumer fetches what the plugin wrote and what it reported it could not do separately rather
//! than as one interleaved text. What each object holds is the COMPLETE text of its stream —
//! that is what the member's "complete text" is for, and why it is addressed at all beside the
//! first characters `StandardOutputContent` carries.
//!
//! Beneath the bucket, one invocation's objects stand where Run Command puts them: the prefix the
//! send stated, then the command, the node and the step that ran ([`OutputDestination::key`]),
//! which is what keeps the invocations of one command and the steps of one document apart inside
//! one bucket.
//!
//! # How a run becomes objects
//!
//! Nothing here decides WHAT the plugin wrote: the run in the node's guest does
//! ([`super::guest_execution`]), and the lines it recorded on the invocation
//! ([`super::commands::InvocationOutcome`]) are what is stored — so an invocation nothing was
//! delivered to stores nothing. The write is made once per invocation, by whichever call
//! PERFORMED that invocation's run: the send itself for a node whose guest was up
//! ([`crate::ops::send_command`]), and the settle of a delivery the clock owed for a node whose
//! guest came up later ([`super::command_deliveries`]) — the same two places that stream an
//! invocation's output to CloudWatch Logs ([`super::command_cloudwatch_output`]).
//!
//! The object is recorded in Amazon S3's OWN store
//! ([`::service_com_amazonaws_s3_amazons3::state`]), under that bucket's own default encryption
//! configuration, the way this crate already writes a Session Manager session's log
//! ([`super::session_logging`]) — so a stored object and `GetObject`/`ListObjectsV2` cannot
//! disagree about it. Call it with NO guard of this service's store held: the write takes the
//! object store's guard, and the two are never held together. It is best effort: a bucket the
//! account does not hold loses the output and is reported in tracing rather than failing a send
//! its caller has already been answered.

use super::commands::{CommandRecord, InvocationOutcome};

/// The object an invocation's STANDARD OUTPUT is written to, which closes its key.
pub const STANDARD_OUTPUT_OBJECT: &str = "stdout";

/// The object its STANDARD ERROR is written to; see [`STANDARD_OUTPUT_OBJECT`].
pub const STANDARD_ERROR_OBJECT: &str = "stderr";

/// Where one command's invocations store their output, as the send stated it.
#[derive(Debug, Clone)]
pub struct OutputDestination {
    /// The bucket the send named (`SendCommandRequest$OutputS3BucketName`).
    pub bucket: String,
    /// The directory structure beneath it the send named (`$OutputS3KeyPrefix`), as the send
    /// stated it, and the empty string for a send that named none.
    pub prefix: String,
}

impl OutputDestination {
    /// The KEY one invocation's `stream` object stands at: the prefix the send stated, the
    /// command, the node whose agent ran the step, the step's own output directory and the
    /// stream.
    ///
    /// The prefix is used AS STATED. An Amazon S3 key is an opaque string, so the prefix a send
    /// carried is part of the key that client asked for rather than a path to be tidied up — the
    /// one reading of a stated prefix this crate already has
    /// ([`super::session_logging::SessionLogDestination::key`]) — and a send that stated none
    /// puts the command's own directory at the root of the bucket.
    ///
    /// `step_output_path` is the step's directory beneath the node
    /// ([`step_output_path`]); an invocation that reports no step of its own leaves it out rather
    /// than standing an empty segment in the key.
    #[must_use]
    pub fn key(
        &self,
        command_id: &str,
        instance_id: &str,
        step_output_path: &str,
        stream: &str,
    ) -> String {
        let mut key = String::new();
        for segment in [
            self.prefix.as_str(),
            command_id,
            instance_id,
            step_output_path,
            stream,
        ] {
            if segment.is_empty() {
                continue;
            }
            if !key.is_empty() {
                key.push('/');
            }
            key.push_str(segment);
        }
        key
    }
}

/// Where the output of a command whose send named `bucket` is stored, or `None` for a send that
/// named none — which stores nothing anywhere and reports both URL members empty.
#[must_use]
pub fn destination(bucket: Option<&str>, prefix: Option<&str>) -> Option<OutputDestination> {
    let bucket = super::non_empty(bucket)?.to_string();
    let prefix = super::non_empty(prefix).unwrap_or_default().to_string();
    Some(OutputDestination { bucket, prefix })
}

/// The directory ONE step of a document stores its output in, beneath the node's own: the
/// plugin the step's `action` names, then the step itself.
///
/// RECORDED behaviour: a stored invocation's streams stand at
/// `<command id>/<node id>/awsrunShellScript/0.awsrunShellScript/stdout` for the published
/// document that runs a shell script — the plugin's name and the step's own id, each with the
/// COLON a plugin name carries (`aws:runShellScript`) left out, which is how Run Command spells
/// a plugin in an object key. A document whose step declares no id of its own is stored under
/// the plugin alone, and a step naming neither stores its streams directly beneath the node.
#[must_use]
pub fn step_output_path(action: &str, step_name: &str) -> String {
    let mut path = String::new();
    for segment in [key_segment(action), key_segment(step_name)] {
        if segment.is_empty() {
            continue;
        }
        if !path.is_empty() {
            path.push('/');
        }
        path.push_str(&segment);
    }
    path
}

/// `name` as a segment of an object key: the plugin and step names Run Command spells a stored
/// invocation's directory with carry no colon, whatever the document declares them as.
fn key_segment(name: &str) -> String {
    name.chars().filter(|character| *character != ':').collect()
}

/// The two URLs every read of one invocation reports it by — its standard output object and its
/// standard error object, in that order — and two empty strings where there are none.
///
/// `ran` is what the node's agent RAN for this invocation
/// ([`super::commands::CommandInvocationRecord::ran`]), so an invocation nothing has finished
/// reports neither URL: there is no stored object for a step that has not written its streams
/// yet, exactly as there is no content and no exit code for it. A command whose send named no
/// bucket reports neither either.
///
/// `base` is the address of THIS emulator the reporting request reached
/// ([`::service_common::data_plane_addressing::announced_emulator_base`]), beneath which the
/// object is addressed path-style — so the URL a client is handed leads back to the object store
/// this process serves rather than to a published Amazon S3 host that resolves away from it.
#[must_use]
pub fn reported_urls(
    command: &CommandRecord,
    instance_id: &str,
    ran: Option<&InvocationOutcome>,
    base: &str,
) -> (String, String) {
    let stored = destination(
        command.output_s3_bucket_name.as_deref(),
        command.output_s3_key_prefix.as_deref(),
    )
    .zip(ran);
    let Some((destination, ran)) = stored else {
        return (String::new(), String::new());
    };
    let url = |stream: &str| {
        object_url(
            base,
            &destination.bucket,
            &destination.key(&command.command_id, instance_id, &ran.output_path, stream),
        )
    };
    (url(STANDARD_OUTPUT_OBJECT), url(STANDARD_ERROR_OBJECT))
}

/// The absolute URL the object `key` of `bucket` is fetched at: `base`, the bucket and the key,
/// the PATH-STYLE address of an object — "both the virtual-hosted-style requests and the
/// path-style requests are supported" (Amazon S3's own `GetObject`), and a bucket's name is a
/// label of a published AWS hostname rather than of the one endpoint this emulator answers on.
///
/// The key travels percent-encoded per segment, so a key carrying a space or any other reserved
/// character addresses the object it was stored at rather than a different one; its `/`
/// separators stay path separators, because they are what the bucket's directory structure is
/// made of.
#[must_use]
pub fn object_url(base: &str, bucket: &str, key: &str) -> String {
    format!(
        "{}/{bucket}/{}",
        base.trim_end_matches('/'),
        ::percent_encoding::utf8_percent_encode(key, KEY_PATH)
    )
}

/// The characters an object key carries UNENCODED in the URL above: the unreserved set of a URI
/// path, plus the separator the key's own directory structure is made of.
const KEY_PATH: &::percent_encoding::AsciiSet = &::percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~')
    .remove(b'/');

/// Store what one invocation's plugin wrote in `destination`: its standard output and its
/// standard error, each as its own object.
///
/// `outcome` is the run that was recorded on the invocation, so the objects hold the text the
/// guest wrote and nothing this service added. An invocation no guest took is one nothing ran
/// for, and a run that has not ended has written nothing yet, so neither stores anything. A
/// stream the script wrote nothing on IS stored — as the empty object its complete text is —
/// because the URL reporting it is reported for every invocation of a command with a bucket, and
/// a client that fetches it reads "nothing was written" rather than a missing object.
///
/// Call it with NO guard of this service's store held: the write takes the object store's own
/// guard, and the two are never held together.
pub fn stored<Eng: Send + Sync + 'static>(
    engine: &Eng,
    destination: &OutputDestination,
    command_id: &str,
    instance_id: &str,
    outcome: &InvocationOutcome,
) {
    if !outcome.delivered || outcome.running_until.is_some() {
        return;
    }
    let Some(objects) = ::service_com_amazonaws_s3_amazons3::state::service_state(engine) else {
        ::tracing::warn!(
            %command_id,
            %instance_id,
            "no object store is reachable from this engine, so a command stored no output"
        );
        return;
    };
    for (stream, written) in [
        (STANDARD_OUTPUT_OBJECT, outcome.complete_output()),
        (STANDARD_ERROR_OBJECT, outcome.complete_error()),
    ] {
        let key = destination.key(command_id, instance_id, &outcome.output_path, stream);
        let written = {
            let mut store = objects.lock();
            // How an object a SERVICE writes into a bucket is encrypted at rest is the object
            // store's own rule, shared with every other service that writes one: this write
            // names no key, so the object takes the destination bucket's own default encryption
            // configuration.
            let encryption = ::service_com_amazonaws_s3_amazons3::state::written_object_encryption(
                &store,
                &destination.bucket,
                None,
            );
            let mut object = ::service_com_amazonaws_s3_amazons3::state::Object::stored(
                written.into_bytes(),
                None,
            );
            object.encryption = encryption;
            store.put_object(&destination.bucket, &key, object)
        };
        match written {
            Some(
                ::service_com_amazonaws_s3_amazons3::state::ObjectWrite::Created
                | ::service_com_amazonaws_s3_amazons3::state::ObjectWrite::Replaced,
            ) => {}
            // The bucket the send named is not one the account holds, or the object store
            // refused the write for a condition of its own. The caller has already been
            // answered, so there is nobody to refuse: what is reported is that the destination
            // took none of it.
            outcome => {
                ::tracing::warn!(
                    %command_id,
                    %instance_id,
                    bucket = %destination.bucket,
                    %key,
                    ?outcome,
                    "the output of a command invocation could not be stored in the bucket its \
                     send named"
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: one invocation's stream stands beneath the prefix the send stated, the command, the
    /// node and the step that ran. The rows span the prefix spellings a client sends (a plain
    /// one, a nested one, one already carrying the separator, none at all) and a step that
    /// reports no directory of its own.
    #[test]
    fn a_stored_stream_stands_beneath_the_prefix_the_command_the_node_and_the_step() {
        let command = "4b5a4ba0-0f74-4a3e-9c1f-6b3e61b7f0f1";
        let node = "i-0123456789abcdef0";
        let step = step_output_path("aws:runShellScript", "0.aws:runShellScript");
        let rows = [
            (
                "a plain prefix",
                Some("run-output"),
                format!("run-output/{command}/{node}/awsrunShellScript/0.awsrunShellScript/stdout"),
            ),
            (
                "a nested prefix",
                Some("logs/run/output"),
                format!(
                    "logs/run/output/{command}/{node}/awsrunShellScript/0.awsrunShellScript/stdout"
                ),
            ),
            (
                "a prefix stated with the separator",
                Some("run-output/"),
                format!(
                    "run-output//{command}/{node}/awsrunShellScript/0.awsrunShellScript/stdout"
                ),
            ),
            (
                "no prefix at all",
                None,
                format!("{command}/{node}/awsrunShellScript/0.awsrunShellScript/stdout"),
            ),
        ];
        for (case, prefix, expected) in rows {
            let destination = destination(Some("a-bucket"), prefix)
                .unwrap_or_else(|| panic!("case {case:?}: a named bucket is a destination"));
            let key = destination.key(command, node, &step, STANDARD_OUTPUT_OBJECT);
            assert_eq!(
                key, expected,
                "case {case:?}: expected {expected:?}, got {key:?}"
            );
        }
        // A step with no directory of its own stores its streams directly beneath the node.
        let destination = destination(Some("a-bucket"), Some("run-output"))
            .expect("a named bucket is a destination");
        let key = destination.key(command, node, "", STANDARD_ERROR_OBJECT);
        assert_eq!(
            key,
            format!("run-output/{command}/{node}/stderr"),
            "case \"a step with no directory\": got {key:?}"
        );
    }

    /// RULE: a send that named no bucket has no destination at all, whatever prefix it stated.
    #[test]
    fn a_send_that_named_no_bucket_stores_nothing() {
        for (case, bucket) in [
            ("no bucket member at all", None),
            ("an empty bucket name", Some("")),
        ] {
            let read = destination(bucket, Some("run-output"));
            assert!(
                read.is_none(),
                "case {case:?}: expected no destination, got {read:?}"
            );
        }
    }

    /// RULE: the object's URL is the path-style address of that object beneath the endpoint the
    /// reading request reached, with the key percent-encoded per segment. The rows span a plain
    /// key, one whose prefix carries a space and one carrying a character outside ASCII.
    #[test]
    fn an_object_url_addresses_the_object_beneath_the_reached_endpoint() {
        let base = "https://127.0.0.1:9297";
        let rows = [
            (
                "a plain key",
                "run-output/a-command/i-0/awsrunShellScript/stdout",
                "https://127.0.0.1:9297/a-bucket/run-output/a-command/i-0/awsrunShellScript/stdout",
            ),
            (
                "a key carrying a space",
                "run output/a-command/stdout",
                "https://127.0.0.1:9297/a-bucket/run%20output/a-command/stdout",
            ),
            (
                "a key carrying a character outside ASCII",
                "ausführen/stdout",
                "https://127.0.0.1:9297/a-bucket/ausf%C3%BChren/stdout",
            ),
        ];
        for (case, key, expected) in rows {
            let url = object_url(base, "a-bucket", key);
            assert_eq!(
                url, expected,
                "case {case:?}: expected {expected:?}, got {url:?}"
            );
        }
    }
}
