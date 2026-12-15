// SPDX-License-Identifier: CC0-1.0

//! The PROMPTS of an instance: the record `CreatePrompt` writes, the modelled shapes a
//! reader of one projects it to, and the one reading of the Amazon S3 location a prompt
//! is created from.
//!
//! One concern, so one file. A prompt is an audio file an instance plays, and the file
//! itself lives in the caller's own Amazon S3 ("The URI for the S3 bucket where the
//! prompt is stored", `CreatePrompt$S3Uri`) — so creating one takes a question of the
//! object store, which is asked here once rather than in each operation that stores or
//! replaces a location:
//!
//! * what the URI NAMES is read by the tree's one reading of an object location
//!   (`service_common::s3_uri`), which accepts every spelling the member admits — the
//!   `s3://` URI and an Amazon S3 endpoint URL, the form `GetPromptFile` hands back;
//! * whether the store HOLDS it is answered by Amazon S3 itself over the emulator's
//!   in-process hop, through that same module's one HEAD-and-classify reading
//!   (`service_common::s3_uri::object_location`), so a location reported as missing is one
//!   the STORE said is missing and an emulator with no object store to ask establishes
//!   nothing. What is this service's own is only the WORDS such a refusal carries
//!   ([`audio_file_refusal_message`]).
//!
//! What the service then HOLDS, though, is not that object: the audio is INGESTED
//! ([`ingested_prompt_audio`]) — read out of the caller's bucket once, converted to Amazon
//! Connect's own prompt audio format ([`super::prompt_audio`]) and written into this
//! service's own object storage ([`store_prompt_file`], [`prompt_file_bucket`],
//! [`prompt_file_key`]) — so the address a later read announces ([`prompt_file_url`]) serves
//! the prompt file this service stored rather than the caller's untouched source object. The
//! source location is kept beside the record all the same, as what a later replacement of
//! the file compares against.
//!
//! The record itself hangs off [`super::InstanceRecord::prompts`], beside the instance's
//! other resources, so deleting the instance drops its prompts with it.

use std::collections::BTreeMap;
use std::time::SystemTime;

use ::service_common::s3_object_read::ObjectRead;
use ::service_common::s3_uri::ObjectLocation;

use super::{prompt_not_found, resource_not_found, tags_out, to_date_time, InstanceRecord};
use crate::ops::types::{Prompt, PromptSummary, ResourceNotFoundException};

/// How many prompts one instance holds before `CreatePrompt` refuses with the modelled
/// `LimitExceededException`. The emulator's own bound on the store, for the reason
/// [`super::INSTANCE_QUOTA`] gives; released by deleting the instance.
pub const PROMPTS_PER_INSTANCE_QUOTA: usize = 1_000;

/// How many retired prompt identifiers one instance remembers, as
/// [`InstanceRecord::retired_prompts`] holds them: as many as the instance can hold prompts
/// at once ([`PROMPTS_PER_INSTANCE_QUOTA`]), so the record cannot outgrow the live store it
/// accompanies. An identifier retired longer ago than that is one the instance no longer
/// knows anything about.
pub const RETIRED_PROMPT_RECORD: usize = PROMPTS_PER_INSTANCE_QUOTA;

impl InstanceRecord {
    /// Record that `prompt_id` named a prompt of this instance until a delete retired it,
    /// dropping the oldest retirement once the record is full ([`RETIRED_PROMPT_RECORD`]).
    ///
    /// Idempotent in the identifier: one already recorded keeps its place, so a repeated
    /// delete of the same identifier cannot push older retirements out.
    pub fn retire_prompt(&mut self, prompt_id: &str) {
        if self.is_retired_prompt(prompt_id) {
            return;
        }
        self.retired_prompts.push_back(prompt_id.to_string());
        while self.retired_prompts.len() > RETIRED_PROMPT_RECORD {
            self.retired_prompts.pop_front();
        }
    }

    /// Whether `prompt_id` named a prompt of this instance that a delete retired, as far
    /// back as the instance remembers ([`RETIRED_PROMPT_RECORD`]).
    pub fn is_retired_prompt(&self, prompt_id: &str) -> bool {
        self.retired_prompts
            .iter()
            .any(|retired| retired == prompt_id)
    }

    /// The modelled 404 an operation that ADDRESSES A PROMPT raises for a `PromptId` that
    /// resolved to no prompt of this instance, worded by what the instance knows about that
    /// identifier.
    ///
    /// One function, so every such operation — the read, the delete and the download-address
    /// read — applies ONE rule: an identifier this instance held until a `DeletePrompt`
    /// retired it names the prompt that is gone ([`prompt_not_found`]), and an identifier the
    /// instance was never given — anything it never minted, and anything retired longer ago
    /// than it remembers — is the resource it never had, in the service's fixed not-found
    /// sentence ([`resource_not_found`]), which quotes nothing the request carried.
    pub fn missing_prompt_refusal(&self, prompt_id: &str) -> ResourceNotFoundException {
        if self.is_retired_prompt(prompt_id) {
            prompt_not_found(prompt_id)
        } else {
            resource_not_found()
        }
    }
}

/// The page size `ListPrompts` uses when the caller sends no `MaxResults`: the value its
/// own page-size member documents — "The maximum number of results to return per page. The
/// default MaxResult size is 100."
pub const LIST_PROMPTS_DEFAULT_PAGE_SIZE: usize = 100;

/// Amazon S3's own sentence for a key the bucket holds nothing under, from its published
/// list of error responses (`NoSuchKey`, HTTP 404).
///
/// The words a refusal of such a location carries: the location is Amazon S3's to
/// resolve, so what a caller is told about it is what the object store states about it.
pub const NO_SUCH_KEY_MESSAGE: &str = "The specified key does not exist.";

/// Amazon S3's own sentence for a bucket the account does not hold, from the same list
/// (`NoSuchBucket`, HTTP 404), on the terms [`NO_SUCH_KEY_MESSAGE`] gives.
pub const NO_SUCH_BUCKET_MESSAGE: &str = "The specified bucket does not exist.";

/// The sentence this service refuses the audio location `located` with, or `None` when what
/// the object store answered refuses nothing — it holds the object
/// ([`ObjectLocation::Held`]), or it placed the address nowhere at all
/// ([`ObjectLocation::Unestablished`]: no object store mounted beside this service to ask, a
/// read it would not permit, any other answer), which is evidence of nothing.
///
/// The one mapping from what the store ANSWERED (read once for the whole tree by
/// `service_common::s3_uri::object_location`) to the words THIS service states about it, so
/// every operation of this plane that stores or replaces a location refuses it alike.
#[must_use]
pub fn audio_file_refusal_message(located: ObjectLocation) -> Option<&'static str> {
    match located {
        ObjectLocation::NoSuchKey => Some(NO_SUCH_KEY_MESSAGE),
        ObjectLocation::NoSuchBucket => Some(NO_SUCH_BUCKET_MESSAGE),
        ObjectLocation::Held | ObjectLocation::Unestablished => None,
    }
}

/// One stored prompt, inside its instance.
#[derive(Debug, Clone)]
pub struct PromptRecord {
    pub id: String,
    pub arn: String,
    pub name: String,
    pub description: Option<String>,
    /// The location the prompt's audio file was created from, kept as given: the
    /// modelled `Prompt` carries no member for it, and it is what a later replacement
    /// of the file compares against.
    pub s3_uri: String,
    pub tags: BTreeMap<String, String>,
    pub last_modified_time: SystemTime,
    pub last_modified_region: String,
}

impl PromptRecord {
    /// The modelled `Prompt` shape `DescribePrompt` returns.
    pub fn to_prompt(&self) -> Prompt {
        Prompt {
            prompt_arn: Some(self.arn.clone()),
            prompt_id: Some(self.id.clone()),
            name: Some(self.name.clone()),
            description: self.description.clone(),
            tags: tags_out(&self.tags),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
            last_modified_region: Some(self.last_modified_region.clone()),
        }
    }

    /// The modelled `PromptSummary` shape `ListPrompts` returns.
    pub fn to_summary(&self) -> PromptSummary {
        PromptSummary {
            id: Some(self.id.clone()),
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
            last_modified_region: Some(self.last_modified_region.clone()),
        }
    }
}

/// `<instance ARN>/prompt/<id>`: the prompt ARN form Connect reports, which hangs off
/// the instance's own ARN the way every other resource of an instance does.
#[must_use]
pub fn prompt_arn(instance_arn: &str, prompt_id: &str) -> String {
    format!("{instance_arn}/prompt/{prompt_id}")
}

/// The signing name of the service that HOLDS a prompt's audio file, which is the service
/// the announced download address is signed for and answered by.
const OBJECT_STORE_SIGNING_NAME: &str = "s3";

/// How long the address `GetPromptFile` announces stays valid.
///
/// That operation documents no span of its own, so the span is the one this service
/// documents as the default for the other address it hands out for a file
/// (`GetAttachedFile$UrlExpiryInSeconds`, "the expiry of the pre-signed S3 URL in seconds.
/// The default value is 300") — one service, one default, rather than a second number.
pub const PROMPT_FILE_URL_VALIDITY: ::std::time::Duration = ::std::time::Duration::from_secs(300);

/// The address the PROMPT FILE stored at `bucket`/`key` is fetched from: a `GET` of that
/// object in this service's own object storage, pre-signed for [`PROMPT_FILE_URL_VALIDITY`]
/// — an address "that can be given to an unauthorized user so they can access the prompt in
/// S3" (`GetPromptFile$PromptPresignedUrl`).
///
/// The object it names is the INGESTED file ([`store_prompt_file`] wrote it at the very
/// bucket and key [`prompt_file_bucket`] and [`prompt_file_key`] name), never the source
/// object the prompt was created from: the audio a caller fetches is the one Amazon Connect
/// holds for the instance to play.
///
/// Signed through the framework's URL signer, which is what makes the address both a
/// pre-signed one and one this emulator ANSWERS: it signs for the emulator's current base
/// URL, so the announced host is the host the caller reached this service on rather than a
/// host only AWS serves, and the object's path is the path-style address its own store
/// routes on.
#[must_use]
pub fn prompt_file_url(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    bucket: &str,
    key: &str,
) -> String {
    let path = format!("/{bucket}/{key}");
    let request = ::smithy_server_runtime::SignedUrlRequest::new(
        ::smithy_server_runtime::http::Method::GET,
        OBJECT_STORE_SIGNING_NAME,
        &path,
    );
    match ctx.url_signer().sign(request, PROMPT_FILE_URL_VALIDITY) {
        Ok(signed) => signed.as_str().to_string(),
        // Nothing about a stored bucket name, a stored key or this emulator's own endpoint
        // makes a `GET` unsignable, so this is unreachable in practice. The file IS at that
        // address either way, so the address is what is announced rather than none at all.
        // The endpoint is `scheme://host[:port]` with no path of its own, and a trailing
        // separator is dropped so the object's path is the only one the URL carries.
        Err(error) => {
            ::tracing::warn!(
                %error,
                "a prompt's download address could not be signed"
            );
            format!("{}{path}", ctx.endpoint().as_str().trim_end_matches('/'))
        }
    }
}

/// The bucket this service holds a Region's prompt files in — its OWN storage, not the
/// caller's: a prompt is ingested rather than linked, so the file an instance plays lives
/// where this service put it. ONE home for the name, so the write and the announced address
/// cannot drift apart.
#[must_use]
pub fn prompt_file_bucket(region: &str) -> String {
    format!("amazon-connect-prompts-{region}")
}

/// The key one prompt's file is stored under in [`prompt_file_bucket`]: the account, the
/// instance the prompt belongs to and the prompt's own identifier, so no two prompts of an
/// account address the same object.
#[must_use]
pub fn prompt_file_key(instance_id: &str, prompt_id: &str) -> String {
    format!(
        "{account}/{instance_id}/prompts/{prompt_id}.wav",
        account = ::engine::emulator_account_id(),
    )
}

/// The most of a source object this service reads to ingest a prompt from it: the emulator's
/// own bound on what it buffers, released by nothing — an object larger than this is not read
/// into memory, so nothing is ingested from it.
pub const MAX_PROMPT_SOURCE_BYTES: usize = 50 * 1024 * 1024;

/// What reading the audio object a prompt is created from established.
#[derive(Debug)]
pub enum SourceAudio {
    /// The object store served the object and it holds audio: these are the bytes of the
    /// prompt file it is ingested as, ready to be stored ([`store_prompt_file`]).
    Ingested(Vec<u8>),
    /// The object store answered that it holds nothing at that address: this is the sentence
    /// such a location is refused with ([`audio_file_refusal_message`]).
    Absent(&'static str),
    /// Nothing was ingested and nothing is refused for it: the store established nothing
    /// about the location (no object store mounted beside this service to ask, a read it
    /// would not permit, an object larger than is read), or it served bytes that hold no
    /// audio this emulator can read. The prompt is still minted — the control plane is this
    /// service's own — and nothing is served at its address.
    Uningested,
}

/// Read the audio object at `bucket`/`key` of `region` and convert it to the prompt file
/// Amazon Connect stores for it.
///
/// The ONE ingestion of a prompt's audio, so every operation of this plane that stores or
/// replaces a prompt's file reads the source alike and refuses the same locations. The read
/// itself is the tree's one reading of an object of the account's store
/// (`service_common::s3_object_read::read_object`), and which PART of an address the store
/// holds nothing of is settled by its one reading of that question
/// (`service_common::s3_uri::object_location`) — asked only once the store has said it holds
/// nothing there.
///
/// Call it with NO state guard held — it awaits.
pub async fn ingested_prompt_audio(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
    key: &str,
) -> SourceAudio {
    let read = ::service_common::s3_object_read::read_object(
        ctx.callback(),
        region,
        bucket,
        key,
        None,
        MAX_PROMPT_SOURCE_BYTES,
    )
    .await;
    match read {
        ObjectRead::Served(bytes) => match super::prompt_audio::prompt_file(&bytes) {
            Some(file) => SourceAudio::Ingested(file),
            None => {
                ::tracing::warn!(
                    bucket = %bucket,
                    key = %key,
                    bytes = bytes.len(),
                    "a prompt's source object holds no audio this emulator reads, so nothing \
                     was ingested from it"
                );
                SourceAudio::Uningested
            }
        },
        ObjectRead::Absent => {
            let located =
                ::service_common::s3_uri::object_location(ctx.callback(), region, bucket, key)
                    .await;
            match audio_file_refusal_message(located) {
                Some(message) => SourceAudio::Absent(message),
                None => SourceAudio::Uningested,
            }
        }
        ObjectRead::Denied | ObjectRead::Unreadable | ObjectRead::Unanswered => {
            SourceAudio::Uningested
        }
    }
}

/// Store `file` as the prompt file of the prompt `prompt_id` of the instance `instance_id`,
/// at the bucket and key the announced address names ([`prompt_file_bucket`],
/// [`prompt_file_key`]) — so a fetch of that address is served exactly these bytes.
///
/// Called from the mutating operations only: a read announces the address, it never writes
/// what is served there. The bucket is this service's own rather than anything a caller
/// created, so the write stands it up first.
///
/// Object storage answering nothing says nothing about this service's record — the control
/// plane is real whether or not the emulator was assembled with Amazon S3 — so a failed write
/// is logged and the operation still answers; it never turns a successful create into a
/// refusal. Nothing is then served at the prompt's address, which is the object store's own
/// answer about an object it does not hold rather than a success this service claimed.
///
/// Call it with NO state guard held — it awaits.
pub async fn store_prompt_file(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    instance_id: &str,
    prompt_id: &str,
    file: Vec<u8>,
) {
    let bucket = prompt_file_bucket(region);
    let key = prompt_file_key(instance_id, prompt_id);
    // The one shared construction of the hop into the object store, so an object this
    // service stores carries the properties it SET and no others.
    let client = ::service_common::s3_client::s3_client(ctx.callback(), region);
    create_prompt_file_bucket(&client, &bucket, region).await;
    let bytes = file.len();
    match client
        .put_object()
        .bucket(&bucket)
        .key(&key)
        .body(::aws_sdk_s3::primitives::ByteStream::from(file))
        .content_type(super::prompt_audio::PROMPT_FILE_MEDIA_TYPE)
        .send()
        .await
    {
        Ok(_) => ::tracing::info!(
            bucket = %bucket,
            key = %key,
            bytes,
            "the audio file this prompt's address serves was stored"
        ),
        Err(error) => ::tracing::warn!(
            bucket = %bucket,
            key = %key,
            detail = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the audio file this prompt's address serves was not stored"
        ),
    }
}

/// Withdraw the prompt file of the prompt `prompt_id` of the instance `instance_id`: the
/// object [`store_prompt_file`] wrote is removed, so nothing is served at the address that
/// prompt's reads announced once the prompt itself is gone.
///
/// The mirror of the write, and called from the mutating operations only. An answer saying
/// the bucket or the object is not there already means exactly that — nothing was ingested
/// for this prompt — which is why it is not a warning.
///
/// Call it with NO state guard held — it awaits.
pub async fn withdraw_prompt_file(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    instance_id: &str,
    prompt_id: &str,
) {
    let bucket = prompt_file_bucket(region);
    let key = prompt_file_key(instance_id, prompt_id);
    if let Err(error) = ::service_common::s3_client::s3_client(ctx.callback(), region)
        .delete_object()
        .bucket(&bucket)
        .key(&key)
        .send()
        .await
    {
        ::tracing::debug!(
            bucket = %bucket,
            key = %key,
            detail = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "no audio file was withdrawn for this prompt"
        );
    }
}

/// The status Amazon S3 answers a create of a bucket the one bucket namespace already holds
/// with, which is this service's own bucket already being there.
const BUCKET_EXISTS_STATUS: u16 = 409;

/// The Region whose buckets carry no location constraint at all, as Amazon S3's
/// `CreateBucketConfiguration` documents it.
const UNCONSTRAINED_BUCKET_REGION: &str = "us-east-1";

/// Stand up the Region's prompt-file bucket, so a write into it has a bucket to live in.
///
/// Idempotent in effect: a name the one bucket namespace already holds answers
/// [`BUCKET_EXISTS_STATUS`], which is this bucket already being there, so every write calls
/// it and none depends on another having gone first.
async fn create_prompt_file_bucket(client: &::aws_sdk_s3::Client, bucket: &str, region: &str) {
    let configuration = (region != UNCONSTRAINED_BUCKET_REGION).then(|| {
        ::aws_sdk_s3::types::CreateBucketConfiguration::builder()
            .location_constraint(::aws_sdk_s3::types::BucketLocationConstraint::from(region))
            .build()
    });
    if let Err(error) = client
        .create_bucket()
        .bucket(bucket)
        .set_create_bucket_configuration(configuration)
        .send()
        .await
    {
        use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

        let status = error
            .raw_response()
            .map(|response| response.status().as_u16());
        if status != Some(BUCKET_EXISTS_STATUS) {
            ::tracing::warn!(
                bucket = %bucket,
                code = error.code().unwrap_or_default(),
                detail = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the bucket this service holds its prompt files in was not created"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::RESOURCE_NOT_FOUND_MESSAGE;

    /// RULE: the sentence a location is refused with is the object store's own for the
    /// part of the address it holds nothing of, and an answer that places nothing
    /// refuses nothing.
    #[test]
    fn each_answer_carries_the_object_stores_own_sentence() {
        let rows: [(&str, ObjectLocation, Option<&str>); 4] = [
            (
                "the bucket holds no object under the key",
                ObjectLocation::NoSuchKey,
                Some("The specified key does not exist."),
            ),
            (
                "the account holds no such bucket",
                ObjectLocation::NoSuchBucket,
                Some("The specified bucket does not exist."),
            ),
            ("the store holds the object", ObjectLocation::Held, None),
            (
                "nothing the store answered places the location",
                ObjectLocation::Unestablished,
                None,
            ),
        ];
        for (case, answer, expected) in rows {
            let actual = audio_file_refusal_message(answer);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// One prompt identifier of the minted form, numbered.
    fn prompt_identifier(index: usize) -> String {
        format!("{index:08x}-0000-4000-8000-000000000000")
    }

    /// An instance record to retire prompts on; nothing about the refusal depends on the
    /// instance's own members.
    fn instance() -> InstanceRecord {
        InstanceRecord::new(
            "us-east-1",
            "4cd1aa0d-5ae8-497f-901e-e5a6892bcee8",
            "CONNECT_MANAGED",
            None,
            SystemTime::UNIX_EPOCH,
            SystemTime::UNIX_EPOCH,
        )
    }

    /// RULE: how a missing prompt is worded follows what the instance knows of the
    /// identifier — one a delete retired, as far back as the record reaches, is NAMED, and
    /// one the instance never held takes the service's fixed sentence — and the record the
    /// instance keeps is bounded whatever a caller does.
    ///
    /// The rows span the bound the record is kept to: fewer retirements than it holds, exactly
    /// as many, and more.
    #[test]
    fn a_retired_prompt_is_named_and_the_record_stays_bounded() {
        for retired in [
            0usize,
            1,
            RETIRED_PROMPT_RECORD - 1,
            RETIRED_PROMPT_RECORD,
            RETIRED_PROMPT_RECORD + 1,
        ] {
            let mut record = instance();
            for index in 0..retired {
                // Retiring the same identifier twice may not cost a place in the record.
                record.retire_prompt(&prompt_identifier(index));
                record.retire_prompt(&prompt_identifier(index));
            }
            let held = record.retired_prompts.len();
            assert_eq!(
                held,
                retired.min(RETIRED_PROMPT_RECORD),
                "case {retired} retired: the record holds at most {RETIRED_PROMPT_RECORD}, got {held}"
            );
            for index in 0..retired {
                let identifier = prompt_identifier(index);
                let remembered = index + RETIRED_PROMPT_RECORD >= retired;
                let expected = if remembered {
                    format!("Prompt not found: {identifier}")
                } else {
                    RESOURCE_NOT_FOUND_MESSAGE.to_string()
                };
                let actual = record.missing_prompt_refusal(&identifier).message;
                assert_eq!(
                    actual.as_deref(),
                    Some(expected.as_str()),
                    "case {retired} retired, identifier {index}: expected {expected:?}, got \
                     {actual:?}"
                );
            }
            // An identifier no delete ever retired is the resource the instance never had.
            let never = prompt_identifier(retired);
            let actual = record.missing_prompt_refusal(&never).message;
            assert_eq!(
                actual.as_deref(),
                Some(RESOURCE_NOT_FOUND_MESSAGE),
                "case {retired} retired: an identifier never retired takes the fixed sentence, \
                 got {actual:?}"
            );
        }
    }
}
