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
//! The record itself hangs off [`super::InstanceRecord::prompts`], beside the instance's
//! other resources, so deleting the instance drops its prompts with it.

use std::collections::BTreeMap;
use std::time::SystemTime;

use ::service_common::s3_uri::ObjectLocation;

use super::{tags_out, to_date_time};
use crate::ops::types::{Prompt, PromptSummary};

/// How many prompts one instance holds before `CreatePrompt` refuses with the modelled
/// `LimitExceededException`. The emulator's own bound on the store, for the reason
/// [`super::INSTANCE_QUOTA`] gives; released by deleting the instance.
pub const PROMPTS_PER_INSTANCE_QUOTA: usize = 1_000;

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

/// The address the audio file at `s3_uri` is fetched from: a `GET` of that object in the
/// account's own object store, pre-signed for [`PROMPT_FILE_URL_VALIDITY`] — an address "that
/// can be given to an unauthorized user so they can access the prompt in S3"
/// (`GetPromptFile$PromptPresignedUrl`).
///
/// `None` when the stored location names no object at all, which a stored prompt's cannot:
/// a create resolves the location before it stores it.
///
/// Signed through the framework's URL signer, which is what makes the address both a
/// pre-signed one and one this emulator ANSWERS: it signs for the emulator's current base
/// URL, so the announced host is the host the caller reached this service on rather than a
/// host only AWS serves, and the object's path is the path-style address its own store
/// routes on.
#[must_use]
pub fn prompt_file_url(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    s3_uri: &str,
) -> Option<String> {
    let (bucket, key) = ::service_common::s3_uri::url_object_address(s3_uri)?;
    let path = format!("/{bucket}/{key}");
    let request = ::smithy_server_runtime::SignedUrlRequest::new(
        ::smithy_server_runtime::http::Method::GET,
        OBJECT_STORE_SIGNING_NAME,
        &path,
    );
    match ctx.url_signer().sign(request, PROMPT_FILE_URL_VALIDITY) {
        Ok(signed) => Some(signed.as_str().to_string()),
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
            Some(format!(
                "{}{path}",
                ctx.endpoint().as_str().trim_end_matches('/')
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
