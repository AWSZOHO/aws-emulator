// SPDX-License-Identifier: CC0-1.0

//! The S3 BUCKET a concatenation sink names, resolved where Amazon S3 holds it.
//!
//! A media concatenation pipeline writes the artifacts it concatenates into a bucket the
//! caller names (`S3BucketSinkConfiguration$Destination`), and the real service will not mint
//! a pipeline for a destination it cannot write to: the bucket has to carry a policy that
//! opens it to the pipeline, so the create resolves that policy BEFORE it stores anything.
//! This module is that one resolution, kept out of the handler so the store and the hop stay
//! separable.
//!
//! The question is put to this emulator's own Amazon S3, the way every emulated service
//! reaches another: the AWS SDK over the emulator's in-process transport, through the
//! operation callback — the ONE construction of that hop ([`::service_common::s3_client`]) —
//! which opens no socket, resolves no name and reaches nothing outside this process. So the
//! bucket a client staged with `CreateBucket` and `PutBucketPolicy` is the bucket this read
//! resolves, and a `DeleteBucketPolicy` is observable here at the next create.
//!
//! Only what the object store ANSWERED establishes anything, which is the rule every
//! cross-service pre-condition in this tree follows
//! (`services/common/src/s3_client.rs` states which resolution is which): the destination is
//! unusable only where the store SAID there is no policy to read at the address the sink
//! named — it holds no policy for that bucket, or holds no such bucket. A destination that
//! names no bucket of the object store at all, an emulator assembled with no Amazon S3 to ask,
//! and an answer that could not be read leave the question OPEN
//! ([`SinkBucketPolicy::Unestablished`]) rather than refused, because a refusal has to be
//! grounded in what the owning service said.
//!
//! The SENTENCE the refusal carries is this service's own and the same for every one of those
//! answers ([`UNUSABLE_DESTINATION_MESSAGE`]): the recorded refusal words the destination as
//! not being a valid bucket for the sink rather than relaying the object store's account of
//! that address, so what the store answered is traced and never served.
//!
//! Nothing here holds a store guard: the question is awaited.

use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

/// What the object store answered about the policy on a concatenation sink's bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SinkBucketPolicy {
    /// The store served a policy document for the bucket, so a policy is in force on it.
    InForce,
    /// The store ANSWERED that there is no policy to read at the address the sink named, so
    /// the destination is not one the pipeline could write to.
    Unusable,
    /// Nothing was established about the policy: the destination names no bucket of the
    /// object store, there is no object store mounted to ask, or the answer could not be
    /// read.
    Unestablished,
}

/// The Amazon S3 error codes in which the store answers that there is NO POLICY to read at
/// the address a request named: the code `GetBucketPolicy` answers for a bucket carrying
/// none, and the code every operation of that store answers for a bucket it does not hold.
///
/// A bucket the store does not hold carries no policy either, so both answers refuse the
/// create — with the one sentence this service words that refusal in
/// ([`UNUSABLE_DESTINATION_MESSAGE`]).
const NO_POLICY_CODES: &[&str] = &["NoSuchBucketPolicy", "NoSuchBucket"];

/// The sentence a create refused for its sink destination carries: fixed text naming no
/// bucket, no address and nothing of what the object store answered.
///
/// The refusal is about the DESTINATION not being a usable sink for the pipeline, which is one
/// condition however the object store accounts for that address — it holds no such bucket, or
/// holds one with no policy opening it — so one sentence states all of them. `pub` because the
/// suites that drive the create over the wire state the same sentence rather than a second
/// copy of it.
pub const UNUSABLE_DESTINATION_MESSAGE: &str = "The specified bucket is not valid";

/// What this emulator's Amazon S3 says about the policy on the bucket the sink destination
/// `destination` names, read in `region`.
///
/// `destination` is the member as the caller submitted it — the model constrains it to the
/// ARN form (`^arn[\/\:\-\_\.a-zA-Z0-9]+$`), so the bucket is the first segment of that
/// ARN's resource field and a prefix written after it names the same bucket.
///
/// Call it with NO state guard held — it awaits.
pub async fn sink_bucket_policy(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    destination: &str,
) -> SinkBucketPolicy {
    let Some(bucket) = bucket_named_by(destination) else {
        // A value that names no bucket of the object store is a value this emulator has
        // nothing to ask about.
        return SinkBucketPolicy::Unestablished;
    };
    match ::service_common::s3_client::s3_client(ctx.callback(), region)
        .get_bucket_policy()
        .bucket(bucket)
        .send()
        .await
    {
        Ok(answered) => match answered.policy() {
            Some(document) if !document.trim().is_empty() => SinkBucketPolicy::InForce,
            // The store served the read and handed over no document: there is nothing in
            // force on the bucket, which is the state a caller who never attached one left
            // it in.
            _ => SinkBucketPolicy::Unusable,
        },
        Err(error) => answered_refusal(&error),
    }
}

/// What the object store's refusal `error` establishes about the bucket's policy.
///
/// An answer naming one of [`NO_POLICY_CODES`] is the store itself saying there is no policy
/// to read there, which is what establishes that the destination is unusable; the words the
/// store wrote it with are its own account of that address and are not served on. Any OTHER
/// answer the store gave about that bucket — a read it refused among them — establishes nothing
/// about whether a policy is in force, and neither does a failure carrying no error code at
/// all: there was no object store to ask, or the call could not be dispatched. Both are traced,
/// because an emulator in which no sink bucket can be resolved is worth noticing.
fn answered_refusal<E: ProvideErrorMetadata + ::std::fmt::Debug>(error: &E) -> SinkBucketPolicy {
    match error.code() {
        Some(code) if NO_POLICY_CODES.contains(&code) => SinkBucketPolicy::Unusable,
        answered => {
            ::tracing::warn!(
                code = ?answered,
                error = ?error,
                "the policy on a sink bucket was not answered for by this emulator's Amazon S3, \
                 so nothing is established about it"
            );
            SinkBucketPolicy::Unestablished
        }
    }
}

/// The BUCKET the destination ARN `destination` names: the first segment of its resource
/// field (`arn:aws:s3:::bucket/prefix` and `arn:aws:s3:::bucket` both name `bucket`).
///
/// `None` for a value that is not a well-formed ARN of the object store's own namespace,
/// which names no bucket this emulator can resolve.
fn bucket_named_by(destination: &str) -> Option<&str> {
    let arn = ::service_common::arn::parse(destination)?;
    if arn.vendor != S3_VENDOR {
        return None;
    }
    arn.resource
        .split('/')
        .next()
        .filter(|bucket| !bucket.is_empty())
}

/// The ARN vendor (service namespace) field of a bucket the object store holds.
const S3_VENDOR: &str = "s3";

#[cfg(test)]
mod tests {
    use super::*;

    /// A failure carrying the error metadata the object store's answer would carry, so the
    /// reading below is driven by a CODE rather than by a real round trip.
    #[derive(Debug)]
    struct Answered(::aws_smithy_types::error::ErrorMetadata);

    impl Answered {
        /// An answer naming `code` and worded with `message`.
        fn new(code: &str, message: &str) -> Self {
            Self(
                ::aws_smithy_types::error::ErrorMetadata::builder()
                    .code(code)
                    .message(message)
                    .build(),
            )
        }

        /// A failure naming no code at all — nothing answered.
        fn unanswered() -> Self {
            Self(::aws_smithy_types::error::ErrorMetadata::builder().build())
        }
    }

    impl ProvideErrorMetadata for Answered {
        fn meta(&self) -> &::aws_smithy_types::error::ErrorMetadata {
            &self.0
        }
    }

    /// RULE: a refusal of the policy read says the destination is unusable only where the
    /// store SAID there is no policy to read there, whatever words it used; every other
    /// answer, and a failure naming no code at all, establishes nothing.
    #[test]
    fn only_the_stores_own_no_policy_answer_says_there_is_none() {
        let rows: &[(&str, Answered, SinkBucketPolicy)] = &[
            (
                "the bucket carries no policy",
                Answered::new("NoSuchBucketPolicy", "The bucket policy does not exist"),
                SinkBucketPolicy::Unusable,
            ),
            (
                "the store holds no such bucket",
                Answered::new("NoSuchBucket", "The specified bucket does not exist"),
                SinkBucketPolicy::Unusable,
            ),
            (
                "the store answered no-policy without wording it",
                Answered::new("NoSuchBucketPolicy", "   "),
                SinkBucketPolicy::Unusable,
            ),
            (
                "the store refused the read",
                Answered::new("AccessDenied", "Access Denied"),
                SinkBucketPolicy::Unestablished,
            ),
            (
                "the store answered something nothing here anticipated",
                Answered::new("PermanentRedirect", "The bucket is in another region"),
                SinkBucketPolicy::Unestablished,
            ),
            (
                "a failure naming no code at all",
                Answered::unanswered(),
                SinkBucketPolicy::Unestablished,
            ),
        ];
        for (case, error, expected) in rows {
            let actual = answered_refusal(error);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the bucket is the first segment of the destination ARN's resource field, and a
    /// value that is not a well-formed ARN of the object store's namespace names none.
    #[test]
    fn the_destination_arn_names_its_bucket() {
        let rows: &[(&str, &str, Option<&str>)] = &[
            (
                "a bucket",
                "arn:aws:s3:::concat-artifacts",
                Some("concat-artifacts"),
            ),
            (
                "a prefix under a bucket",
                "arn:aws:s3:::concat-artifacts/meetings/2026",
                Some("concat-artifacts"),
            ),
            (
                "another partition's bucket",
                "arn:aws-us-gov:s3:::concat-artifacts",
                Some("concat-artifacts"),
            ),
            (
                "another vendor's resource",
                "arn:aws:kinesis:::stream/one",
                None,
            ),
            ("an ARN with no resource at all", "arn:aws:s3:::", None),
            ("a value that is no ARN", "s3://concat-artifacts", None),
        ];
        for (case, destination, expected) in rows {
            let actual = bucket_named_by(destination);
            assert_eq!(
                actual, *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
