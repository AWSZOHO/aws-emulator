// SPDX-License-Identifier: CC0-1.0

//! The Amazon S3 OUTPUT of a Run Command invocation, driven end to end with Systems Manager,
//! Amazon EC2, IAM and Amazon S3 on one engine.
//!
//! RULE under test: A SEND THAT NAMES AN OUTPUT BUCKET STORES EACH INVOCATION'S TWO STREAMS AS
//! OBJECTS OF THAT BUCKET, AND EVERY READ OF THE INVOCATION REPORTS EACH OBJECT'S URL — "the
//! name of the S3 bucket where command execution responses should be stored"
//! (`smithy_query(query="operation",operation="SendCommand")`) with "the directory structure
//! within the S3 bucket where the responses should be stored" (`OutputS3KeyPrefix`), reported by
//! "the URL for the complete text written by the plugin to `stdout` in Amazon Simple Storage
//! Service (Amazon S3). If an S3 bucket wasn't specified, then this string is empty"
//! (`smithy_query(query="doc",shape="GetCommandInvocationResult",member="StandardOutputUrl")`,
//! and `StandardErrorUrl` beside it). The object holds the COMPLETE text of its stream, the two
//! streams stay apart as the two members reporting them do, and a send that names no bucket
//! stores nothing and reports both members empty — the one emptiness those members document.
//!
//! The URL leads back to THIS emulator, because that is where the object store serving the
//! bucket is: the base an in-process router reports for itself
//! ([`smithy_server_runtime::UNSERVED_URL_BASE`]) and the path-style address of the object
//! beneath it. Every case FETCHES the object at the address it was handed, through Amazon S3's
//! own front door, so a URL nothing serves fails this suite.
//!
//! The rows span what the rule generalises over: how the destination is NAMED (a bucket and a
//! plain prefix, a nested prefix, a bucket alone), which stream the script writes on (standard
//! output only, both, several lines, neither), and how many lines it writes — plus the two
//! readers that report the URLs (`GetCommandInvocation` and `ListCommandInvocations` with its
//! per-plugin details) and a send that names no bucket at all.
//!
//! Nothing here sleeps for a span: the one case that crosses the span a delivery is owed over
//! holds the node's guest down with a STORED instant ([`GUEST_COMES_UP_IN`]) and then LOOKS
//! AGAIN until the object is there, instead of waiting a fixed time, and nothing asserts on
//! elapsed time.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::run_command_in_the_guest::{finish_due, finished};

/// The published command document a Linux node runs a shell script with.
const RUN_SHELL_SCRIPT: &str = "AWS-RunShellScript";

/// The bucket every case below stores its command output in.
const BUCKET: &str = "run-command-output-bucket";

/// The XML namespace a client puts on an Amazon S3 request payload.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The step directory the output of [`RUN_SHELL_SCRIPT`] stands in, beneath the node: the plugin
/// its content declares (`aws:runShellScript`) and that plugin's own property id
/// (`0.aws:runShellScript`), each without the colon Run Command leaves out of an object key.
/// Written out here so a changed layout in `src/` fails this suite.
const STEP_IN_A_KEY: &str = "awsrunShellScript/0.awsrunShellScript";

/// The base this emulator announces an address of its own at: these suites mount the router in
/// process, so it is served on no port at all.
const EMULATOR_BASE: &str = smithy_server_runtime::UNSERVED_URL_BASE;

/// How long a case looks for a condition to hold. Generous on purpose: nothing asserts on
/// elapsed time, and all this bound is for is that an object that never arrives fails instead of
/// hanging.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often it looks again. Not a bound on anything.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The span the one case about a node whose guest is still coming up holds that guest down for: a
/// STORED instant of the service that owns the guest, not a wait, and well inside the span the
/// invocation's own move off `Pending` is owed after — so the delivery the clock owes is made
/// after that guest has come up however fast or slow the host runs.
const GUEST_COMES_UP_IN: Duration = Duration::from_secs(2);

/// Launch an instance that becomes a managed node and answer its id.
async fn node(emulator: &Emulator, case: &str, role: &str) -> String {
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, role, &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    let reported = emulator.nodes(case, REGION).await;
    assert!(
        reported.contains_key(&instance),
        "case {case:?}: the launched instance must become a managed node first, got {:?}",
        reported.keys().collect::<Vec<_>>()
    );
    instance
}

/// Create the bucket the commands store their output in.
async fn bucket(emulator: &Emulator, case: &str) {
    let location = format!(
        "<CreateBucketConfiguration xmlns=\"{S3_XMLNS}\">\
         <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
    );
    let (status, body) = emulator
        .s3("PUT", &format!("/{BUCKET}"), &location, "application/xml")
        .await;
    assert!(
        (200..300).contains(&status),
        "case {case:?}: CreateBucket must be served, got {status}: {body}"
    );
}

/// Send one script to `instance`, with the output destination the row names, answering the HTTP
/// status and the body.
async fn send(
    emulator: &Emulator,
    instance: &str,
    commands: &[&str],
    bucket: Option<&str>,
    prefix: Option<&str>,
) -> (u16, Value) {
    let mut body = json!({
        "DocumentName": RUN_SHELL_SCRIPT,
        "InstanceIds": [instance],
        "Parameters": {"commands": commands},
    });
    if let Some(bucket) = bucket {
        body["OutputS3BucketName"] = Value::String(bucket.to_string());
    }
    if let Some(prefix) = prefix {
        body["OutputS3KeyPrefix"] = Value::String(prefix.to_string());
    }
    emulator.ssm(REGION, "SendCommand", &body).await
}

/// The command id of a send that must have been served, with its invocation finished.
async fn ran(
    emulator: &Emulator,
    case: &str,
    instance: &str,
    commands: &[&str],
    bucket: Option<&str>,
    prefix: Option<&str>,
) -> String {
    let (status, answered) = send(emulator, instance, commands, bucket, prefix).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the send must be served, got {status}: {answered}"
    );
    let command_id = answered["Command"]["CommandId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the send must mint a command id: {answered}"))
        .to_string();
    finish_due(emulator, &command_id);
    finished(emulator, case, &command_id, instance).await;
    command_id
}

/// The URL one invocation's `stream` object has to be reported at: this emulator's base, the
/// bucket, and the key Run Command stores that stream at — the stated prefix, the command, the
/// node and the step.
///
/// Written out here rather than taken from the crate's own helpers, so this asserts the layout a
/// client sees instead of echoing whatever the handler computed.
fn expected_url(
    prefix: Option<&str>,
    command_id: &str,
    instance: &str,
    stream: &str,
) -> String {
    let key = match prefix {
        Some(prefix) => {
            format!("{prefix}/{command_id}/{instance}/{STEP_IN_A_KEY}/{stream}")
        }
        None => format!("{command_id}/{instance}/{STEP_IN_A_KEY}/{stream}"),
    };
    format!("{EMULATOR_BASE}/{BUCKET}/{key}")
}

/// Fetch the object `url` addresses, the way a client handed that address does: through Amazon
/// S3's own front door, signed as the account — the URL is an ADDRESS and not a presigned
/// credential, exactly as Run Command's own is. Answers the status and the bytes as text.
async fn fetch_object(emulator: &Emulator, case: &str, url: &str) -> (u16, String) {
    let path = url.strip_prefix(EMULATOR_BASE).unwrap_or_else(|| {
        panic!("case {case:?}: a reported URL must lead back to {EMULATOR_BASE}, got {url:?}")
    });
    emulator.s3("GET", path, "", "application/octet-stream").await
}

/// What one invocation reports, read through `GetCommandInvocation`.
async fn read(emulator: &Emulator, case: &str, command_id: &str, instance: &str) -> Value {
    let (status, answered) = emulator
        .ssm(
            REGION,
            "GetCommandInvocation",
            &json!({"CommandId": command_id, "InstanceId": instance}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the read must be served, got {status}: {answered}"
    );
    answered
}

/// What the invocation listing reports for one command, with the per-step details asked for.
async fn listed(emulator: &Emulator, case: &str, command_id: &str) -> Value {
    let (status, answered) = emulator
        .ssm(
            REGION,
            "ListCommandInvocations",
            &json!({"CommandId": command_id, "Details": true}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the listing must be served, got {status}: {answered}"
    );
    answered["CommandInvocations"][0].clone()
}

/// A member of a body as text, so an absent member and an empty one read alike.
fn member(body: &Value, name: &str) -> String {
    body[name].as_str().unwrap_or_default().to_string()
}

/// One row of the stored-output table.
struct StoredCase {
    case: &'static str,
    /// The `OutputS3KeyPrefix` the send carries, or `None` for a send that names a bucket alone.
    prefix: Option<&'static str>,
    /// The lines the script runs.
    commands: Vec<&'static str>,
    /// The complete text the standard output object has to hold.
    output: &'static str,
    /// The complete text the standard error object has to hold.
    errors: &'static str,
}

/// RULE: a send that names an output bucket stores each invocation's two streams as objects of
/// that bucket, and both readers of the invocation report each object's URL.
#[tokio::test]
async fn an_invocations_streams_are_stored_as_objects_of_the_bucket_the_send_named() {
    let emulator = Emulator::new();
    let case = "the stored-output table";
    bucket(&emulator, case).await;
    let instance = node(&emulator, case, "s3-output-role").await;

    let rows = vec![
        StoredCase {
            case: "a bucket and a plain prefix",
            prefix: Some("run-output"),
            commands: vec!["echo stored"],
            output: "stored\n",
            errors: "",
        },
        StoredCase {
            case: "a nested prefix, with a script writing on both streams",
            prefix: Some("logs/run/output"),
            commands: vec!["echo written", "definitely-not-a-program"],
            output: "written\n",
            errors: "sh: definitely-not-a-program: command not found\n",
        },
        StoredCase {
            case: "a bucket alone, with a script writing several lines",
            prefix: None,
            commands: vec!["echo first", "echo second", "echo third"],
            output: "first\nsecond\nthird\n",
            errors: "",
        },
        StoredCase {
            case: "a script writing on neither stream",
            prefix: Some("quiet"),
            commands: vec!["true"],
            output: "",
            errors: "",
        },
    ];

    for row in rows {
        let command_id = ran(
            &emulator,
            row.case,
            &instance,
            &row.commands,
            Some(BUCKET),
            row.prefix,
        )
        .await;
        let answered = read(&emulator, row.case, &command_id, &instance).await;
        for (stream, expected_text) in [("stdout", row.output), ("stderr", row.errors)] {
            let reported_member = match stream {
                "stdout" => "StandardOutputUrl",
                _ => "StandardErrorUrl",
            };
            let reported = member(&answered, reported_member);
            let expected = expected_url(row.prefix, &command_id, &instance, stream);
            assert_eq!(
                reported, expected,
                "case {:?}: expected {reported_member} {expected:?}, got {reported:?}",
                row.case
            );
            let (status, held) = fetch_object(&emulator, row.case, &reported).await;
            assert_eq!(
                status, 200,
                "case {:?}: the object {reported:?} must be served, got {status}: {held}",
                row.case
            );
            assert_eq!(
                held, expected_text,
                "case {:?}: expected the {stream} object to hold {expected_text:?}, got {held:?}",
                row.case
            );
        }
        // The object holds what the invocation reports it holds: the content member carries the
        // first characters of the same stream.
        assert_eq!(
            member(&answered, "StandardOutputContent"),
            row.output,
            "case {:?}: the reported content and the stored object must agree",
            row.case
        );
        // ... and the listing reports the same two URLs, on the invocation and on the step.
        let invocation = listed(&emulator, row.case, &command_id).await;
        for name in ["StandardOutputUrl", "StandardErrorUrl"] {
            assert_eq!(
                member(&invocation, name),
                member(&answered, name),
                "case {:?}: the listing must report the same {name}, got {invocation}",
                row.case
            );
            assert_eq!(
                member(&invocation["CommandPlugins"][0], name),
                member(&answered, name),
                "case {:?}: the step must report the same {name}, got {invocation}",
                row.case
            );
        }
    }
}

/// RULE: a send that names NO bucket stores nothing anywhere and reports both URL members empty
/// — the one emptiness those members document.
#[tokio::test]
async fn a_send_that_named_no_bucket_reports_no_urls_and_stores_nothing() {
    let emulator = Emulator::new();
    let case = "a send naming no bucket";
    bucket(&emulator, case).await;
    let instance = node(&emulator, case, "s3-unnamed-role").await;

    let command_id = ran(
        &emulator,
        case,
        &instance,
        &["echo unstored"],
        None,
        // A prefix without a bucket names no destination at all: there is nothing to store under
        // it, which is what this row holds the rule to.
        Some("run-output"),
    )
    .await;
    let answered = read(&emulator, case, &command_id, &instance).await;
    for name in ["StandardOutputUrl", "StandardErrorUrl"] {
        assert_eq!(
            member(&answered, name),
            "",
            "case {case:?}: expected {name} empty, got {answered}"
        );
    }
    let (status, listing) = emulator
        .s3("GET", &format!("/{BUCKET}?list-type=2"), "", "application/xml")
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the bucket listing must be served, got {status}: {listing}"
    );
    assert!(
        !listing.contains(&command_id),
        "case {case:?}: expected no object of {command_id} in the bucket, it holds {listing}"
    );
}

/// RULE: the output of a command reaches its bucket for a node whose guest had NOT come up when
/// the send reached it — the delivery is owed to the clock, so a client that watches the bucket
/// and calls nothing else of Systems Manager still finds the objects.
///
/// Nothing is seeded: the instance is launched, its guest held down for a stored span, and the
/// command sent while that guest is still coming up. From the send on, the only calls this case
/// makes are reads of Amazon S3, so nothing but the clock can store the output.
#[tokio::test]
async fn output_reaches_the_bucket_for_a_node_whose_guest_was_still_coming_up() {
    let case = "a node whose guest was still coming up";
    let emulator = Emulator::new();
    bucket(&emulator, case).await;
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, "s3-booting-role", &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.guest_not_up_for(&instance, GUEST_COMES_UP_IN);
    let reported = emulator.nodes(case, REGION).await;
    assert!(
        reported.contains_key(&instance),
        "case {case:?}: the launched instance must be reported as a managed node at once, got \
         {:?}",
        reported.keys().collect::<Vec<_>>()
    );

    let prefix = Some("booted");
    let (status, answered) = send(
        &emulator,
        &instance,
        &["echo booted"],
        Some(BUCKET),
        prefix,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the send must be served, got {status}: {answered}"
    );
    let command_id = answered["Command"]["CommandId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the send must mint a command id: {answered}"))
        .to_string();

    // The address the object will stand at is fixed by the send; the OBJECT arrives when the
    // delivery the clock owes is made, so this looks again until the bucket serves it.
    let url = expected_url(prefix, &command_id, &instance, "stdout");
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, held) = fetch_object(&emulator, case, &url).await;
        if status == 200 && held == "booted\n" {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {url:?} to hold {:?}, it answered {status}: {held:?}",
            "booted\n"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
