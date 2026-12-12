// SPDX-License-Identifier: CC0-1.0

//! The SERVER-SIDE ENCRYPTION this service's own Amazon S3 writes are made under: the key the
//! output configuration of the work declared, or — where it declared none — the account's
//! default Amazon S3 key, applied to every object that work leaves behind.
//!
//! A SageMaker output configuration carries a `KmsKeyId` — `ProcessingOutputConfig$KmsKeyId`
//! ("the Amazon Web Services Key Management Service (Amazon Web Services KMS) key that Amazon
//! SageMaker uses to encrypt the processing job output … The `KmsKeyId` is applied to all
//! outputs"), `OutputDataConfig$KmsKeyId` and `TransformOutput$KmsKeyId` ("the … KMS key that
//! SageMaker uses to encrypt the model artifacts at rest using Amazon S3 server-side
//! encryption"), `AutoMLOutputDataConfig$KmsKeyId` and `DataCaptureConfig$KmsKeyId` ("the …
//! key that SageMaker AI uses to encrypt the captured data at rest using Amazon S3 server-side
//! encryption"). So the WRITE that materialises such an output is an SSE-KMS write, and a
//! reader of the object — `HeadObject`, `GetObject` — is answered `aws:kms` and the key it
//! names.
//!
//! WHICH key it is encrypted under is what the configuration decides, and a configuration that
//! declares none still names one: "if you don't provide a KMS key ID, SageMaker uses the
//! default KMS key for Amazon S3 for your role's account" (`OutputDataConfig$KmsKeyId`) — the
//! account's Amazon Web Services managed key for Amazon S3, which is the key an SSE-KMS write
//! naming no key of its own is served by, so the write asks for SSE-KMS and leaves the key to
//! the object store. Either way the object is KMS-encrypted and every reader of it reports the
//! ARN of the key that protects it, which is what a compliance sweep asserting CMK encryption
//! and a key-rotation review both read.
//!
//! One destination is the exception the same member states: "if the output data is stored in
//! Amazon S3 Express One Zone, it is encrypted with server-side encryption with Amazon S3
//! managed keys (SSE-S3). KMS key is not supported for Amazon S3 Express One Zone"
//! (`OutputDataConfig$KmsKeyId`) — so a write into a DIRECTORY bucket names no encryption of
//! its own and the object store's own managed-key encryption applies.
//!
//! This is the ONE place that reading is made, so no two kinds of output can disagree about
//! what protects the objects a job leaves behind: every one of this service's writes goes
//! through [`super::write_object`], which applies it here.

/// The suffix a DIRECTORY bucket's name carries, which is what tells the Amazon S3 Express One
/// Zone destination of a write from every other: "directory bucket names must … end with the
/// suffix `--x-s3`", after a base name and the zone the bucket is placed in (Amazon S3 User
/// Guide, *Directory bucket naming rules*).
const DIRECTORY_BUCKET_SUFFIX: &str = "--x-s3";

/// How one object this service writes is encrypted at rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputEncryption<'a> {
    /// SSE-KMS under the key the output configuration declared, whichever spelling the
    /// reference took.
    DeclaredKey(&'a str),
    /// SSE-KMS under the account's default Amazon S3 key: what a configuration declaring no key
    /// asks for, and the key an SSE-KMS write naming none is served by.
    AccountDefaultKey,
    /// No encryption named by the write at all, so the object store's own applies — the Amazon
    /// S3 Express One Zone destination, where a KMS key is not supported.
    ObjectStoreManaged,
}

/// How an object written into `destination_bucket` for an output declaring
/// `declared_kms_key_id` is encrypted — the whole reading this module carries, as one value, so
/// the decision is testable apart from the request it is applied to.
#[must_use]
pub fn output_encryption<'a>(
    declared_kms_key_id: Option<&'a str>,
    destination_bucket: &str,
) -> OutputEncryption<'a> {
    if destination_bucket.ends_with(DIRECTORY_BUCKET_SUFFIX) {
        return OutputEncryption::ObjectStoreManaged;
    }
    match declared_output_key(declared_kms_key_id) {
        Some(key) => OutputEncryption::DeclaredKey(key),
        None => OutputEncryption::AccountDefaultKey,
    }
}

/// Apply the server-side encryption an output into `destination_bucket` declaring
/// `declared_kms_key_id` is made under ([`output_encryption`]) to one `PutObject`.
///
/// A key the configuration declared travels as the request wrote it — `KmsKeyId` "can be an ID
/// of a KMS key, ARN of a KMS key, or alias of a KMS key"
/// (`ProcessingOutputConfig$KmsKeyId`), each of which Amazon S3 resolves itself — and a
/// configuration that declared none names the algorithm alone, which is what the object store
/// serves with the account's default key for it.
#[must_use]
pub fn with_output_encryption(
    write: ::aws_sdk_s3::operation::put_object::builders::PutObjectFluentBuilder,
    declared_kms_key_id: Option<&str>,
    destination_bucket: &str,
) -> ::aws_sdk_s3::operation::put_object::builders::PutObjectFluentBuilder {
    match output_encryption(declared_kms_key_id, destination_bucket) {
        OutputEncryption::DeclaredKey(key) => write
            .server_side_encryption(::aws_sdk_s3::types::ServerSideEncryption::AwsKms)
            .ssekms_key_id(key),
        OutputEncryption::AccountDefaultKey => {
            write.server_side_encryption(::aws_sdk_s3::types::ServerSideEncryption::AwsKms)
        }
        OutputEncryption::ObjectStoreManaged => write,
    }
}

/// The key an output configuration DECLARED, and nothing for one that declared none.
///
/// A `KmsKeyId` of no characters names no key: the member's modelled length starts at zero and
/// this service reports an output configuration that named no key with an empty one, so the
/// absent and the empty reference are the same declaration — neither selects a customer managed
/// key.
#[must_use]
pub fn declared_output_key(declared_kms_key_id: Option<&str>) -> Option<&str> {
    declared_kms_key_id
        .map(str::trim)
        .filter(|reference| !reference.is_empty())
}

#[cfg(test)]
mod tests {
    use super::{declared_output_key, output_encryption, OutputEncryption};

    /// RULE: an output configuration declares a customer managed key exactly when its
    /// `KmsKeyId` carries a reference, and the reference travels as the request wrote it.
    ///
    /// The rows differ along the form the member took: absent, empty, blank, a key id, a key
    /// ARN, an alias name and an alias ARN — the four spellings `ProcessingOutputConfig$KmsKeyId`
    /// and `OutputDataConfig$KmsKeyId` document.
    #[test]
    fn a_declared_output_key_is_the_reference_the_configuration_carries() {
        // (case, the member as the request carried it, the key the write is made under)
        let rows: [(&str, Option<&str>, Option<&str>); 7] = [
            ("no member at all", None, None),
            ("an empty member", Some(""), None),
            ("a blank member", Some("   "), None),
            (
                "a key id",
                Some("1234abcd-12ab-34cd-56ef-1234567890ab"),
                Some("1234abcd-12ab-34cd-56ef-1234567890ab"),
            ),
            (
                "a key ARN",
                Some("arn:aws:kms:us-west-2:111122223333:key/1234abcd-12ab-34cd-56ef-1234567890ab"),
                Some("arn:aws:kms:us-west-2:111122223333:key/1234abcd-12ab-34cd-56ef-1234567890ab"),
            ),
            (
                "an alias name",
                Some("alias/ExampleAlias"),
                Some("alias/ExampleAlias"),
            ),
            (
                "an alias ARN",
                Some("arn:aws:kms:us-west-2:111122223333:alias/ExampleAlias"),
                Some("arn:aws:kms:us-west-2:111122223333:alias/ExampleAlias"),
            ),
        ];

        for (case, declared, expected) in rows {
            let resolved = declared_output_key(declared);
            assert_eq!(
                resolved, expected,
                "case {case:?}: expected the write made under {expected:?}, got {resolved:?}"
            );
        }
    }

    /// RULE: every object this service writes is KMS-encrypted — under the key the output
    /// configuration declared, or under the account's default Amazon S3 key where it declared
    /// none — except into Amazon S3 Express One Zone, where no KMS key is supported.
    ///
    /// The rows differ along what the rule generalises over: whether a key is declared, the
    /// form the reference takes, and the KIND of destination bucket the object goes to (a
    /// general purpose bucket, and a directory bucket named as such).
    #[test]
    fn an_output_is_kms_encrypted_unless_its_destination_takes_no_key() {
        // (case, the declared `KmsKeyId`, the destination bucket, the encryption of the write)
        let rows: [(&str, Option<&str>, &str, OutputEncryption); 7] = [
            (
                "no key declared",
                None,
                "job-output",
                OutputEncryption::AccountDefaultKey,
            ),
            (
                "an empty key declared",
                Some(""),
                "job-output",
                OutputEncryption::AccountDefaultKey,
            ),
            (
                "a key id declared",
                Some("1234abcd-12ab-34cd-56ef-1234567890ab"),
                "job-output",
                OutputEncryption::DeclaredKey("1234abcd-12ab-34cd-56ef-1234567890ab"),
            ),
            (
                "an alias declared",
                Some("alias/ExampleAlias"),
                "job-output",
                OutputEncryption::DeclaredKey("alias/ExampleAlias"),
            ),
            (
                "a name that only mentions the directory-bucket suffix",
                None,
                "job-output-x-s3",
                OutputEncryption::AccountDefaultKey,
            ),
            (
                "a directory bucket with no key declared",
                None,
                "job-output--usw2-az1--x-s3",
                OutputEncryption::ObjectStoreManaged,
            ),
            (
                "a directory bucket with a key declared",
                Some("alias/ExampleAlias"),
                "job-output--use1-az4--x-s3",
                OutputEncryption::ObjectStoreManaged,
            ),
        ];

        for (case, declared, bucket, expected) in rows {
            let settled = output_encryption(declared, bucket);
            assert_eq!(
                settled, expected,
                "case {case:?}: expected the write encrypted as {expected:?}, got {settled:?}"
            );
        }
    }
}
