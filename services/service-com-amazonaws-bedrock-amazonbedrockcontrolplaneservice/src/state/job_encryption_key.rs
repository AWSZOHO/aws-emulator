// SPDX-License-Identifier: CC0-1.0

//! Whether the customer managed key a job-creating request names is one this service could
//! encrypt that job's output under.
//!
//! A job that names a key of the caller's own encrypts what it writes under that key, which
//! means asking the key for a data key and decrypting with it — so a key AWS KMS would
//! perform neither operation with describes work that can never be carried out. Amazon
//! Bedrock refuses such a submission as input, the modelled `ValidationException`
//! (`@httpError(400)`), with nothing minted, and it answers the refusal BEFORE it resolves the
//! Amazon S3 locations the same request names ([`super::job_s3_locations`]): the key is the
//! first pre-condition of the submission, so a request wrong in both is told about the key.
//!
//! The question is put to the service that OWNS keys, over the ONE reading of a
//! caller-supplied key identifier the workspace holds
//! ([`::service_common::kms_key::described_key`]) and over the in-process callback every
//! cross-service call of an emulated service uses — no socket, no outbound request, no host
//! resolution. Only AWS KMS's OWN answer refuses anything: an answer about KMS rather than
//! about the key, one that could not be read, and an emulator with no KMS mounted to ask all
//! leave the submission admitted, because a refusal has to be grounded — the same rule the
//! rest of this service's cross-service decisions follow ([`super::model_source`],
//! [`super::logging_destination`], [`super::job_s3_locations`]).
//!
//! LOCKING: call it with NO store of this service held; it awaits.

/// What Amazon Bedrock answers for a customer managed key it could not encrypt a job's output
/// under: that the caller does not have the access the two cryptographic operations envelope
/// encryption makes need.
///
/// RECORDED behaviour, and a wholly FIXED sentence: it carries neither the key the request
/// named, nor the account, nor the answer KMS gave — the refusal states the permissions a
/// caller fixes and nothing of the one call that failed. Held apart from the sentence a
/// `kmsKeyId` naming no key at all is refused with ([`super::INVALID_KMS_KEY_ID`]), because
/// Amazon Bedrock words this error class per operation and these are two different sentences
/// of the service.
pub const INACCESSIBLE_ENCRYPTION_KEY: &str =
    "You don't have sufficient access to the provided KMS key. Check that kms:GenerateDataKey \
     and kms:Decrypt permissions are correctly configured and retry your request.";

/// Why the customer managed key `encryption_key_arn` is not one this service could encrypt a
/// job's output under, or `None` when it is — which is the ordinary case, the case of a
/// request naming no key of its own, and the answer whenever nothing could be established.
///
/// Two answers of AWS KMS refuse the submission, and both say the key would perform no
/// cryptographic operation for this caller: KMS holding no key the identifier resolves to, and
/// KMS reporting the key in a lifecycle state that admits no use
/// ([`::service_common::kms_key::DescribedKey::state_that_admits_no_use`]). Everything else
/// establishes nothing; see the module docs.
pub async fn inaccessible_encryption_key(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    encryption_key_arn: Option<&str>,
) -> Option<String> {
    let requested = encryption_key_arn?;
    let refused = match ::service_common::kms_key::described_key(ctx, region, requested).await {
        ::service_common::kms_key::KeyAnswer::Absent => true,
        ::service_common::kms_key::KeyAnswer::Described(key) => {
            key.state_that_admits_no_use().is_some()
        }
        ::service_common::kms_key::KeyAnswer::Unknown => false,
    };
    refused.then(|| INACCESSIBLE_ENCRYPTION_KEY.to_string())
}
