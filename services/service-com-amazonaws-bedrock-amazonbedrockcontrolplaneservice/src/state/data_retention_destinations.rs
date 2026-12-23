// SPDX-License-Identifier: CC0-1.0

//! Whether the destination resources a `customer_managed` retention storage configuration
//! names are ones Amazon Bedrock could deliver retained data into — the Amazon S3 bucket it
//! would write the data to, and the AWS KMS key it would encrypt that data under.
//!
//! A stored configuration REPORTS that state: the model gives the record an `s3BucketStatus`
//! and a `kmsKeyStatus`, each a `DataRetentionStorageResourceStatus` — "Validation state of a
//! configured destination resource" — present "only when storageDestination is
//! customer_managed"
//! (`smithy_query(query="operation",operation="PutProjectDataRetentionStorage")`). So the two
//! members are answers about resources of OTHER services, and they are resolved by asking
//! those services rather than assumed: Amazon S3 for the bucket, over the in-process callback
//! every cross-service call of an emulated service uses, and AWS KMS for the key, over the ONE
//! reading of a caller-supplied key identifier the workspace holds
//! ([`::service_common::kms_key::described_key`]) — no socket, no outbound request, no host
//! resolution.
//!
//! Only a service's OWN answer about its own resource decides a status. An answer about the
//! service rather than about the resource, one that could not be read, and an emulator with
//! no such service mounted to ask all leave the status PENDING — "Validation of the
//! destination resource is pending" — because a status has to be grounded, the same rule the
//! rest of this service's cross-service decisions follow ([`super::model_source`],
//! [`super::job_s3_locations`], [`super::job_encryption_key`]).
//!
//! LOCKING: call it with NO store of this service held; it awaits.

use super::model_invocation_run::{names_nothing, s3_client};
use super::*;

/// `DataRetentionStorageResourceStatus` — "Validation of the destination resource is
/// pending" (`smithy_query(query="shape",shape="DataRetentionStorageResourceStatus")`), which
/// is also the state a resource nothing could be established about stays in.
pub const STORAGE_RESOURCE_STATUS_PENDING: &str = "pending";

/// `DataRetentionStorageResourceStatus` — "The destination resource has passed validation".
pub const STORAGE_RESOURCE_STATUS_ACTIVE: &str = "active";

/// `DataRetentionStorageResourceStatus` — "Access to the destination resource was denied".
pub const STORAGE_RESOURCE_STATUS_ACCESS_DENIED: &str = "access_denied";

/// The validation state the bucket and the key of `configuration` resolve to — the
/// `(s3BucketStatus, kmsKeyStatus)` pair a stored record carries — and `(None, None)` for a
/// destination that names neither, which is every `amazon_managed` record.
///
/// Call it with NO store of this service held: it awaits.
pub async fn resolved_destination_statuses(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    configuration: Option<&DataRetentionStorageConfiguration>,
) -> (Option<String>, Option<String>) {
    let Some(configuration) = configuration else {
        return (None, None);
    };
    let bucket = resolved_bucket_status(ctx, region, &configuration.s3_bucket_arn).await;
    let key = resolved_key_status(ctx, region, &configuration.kms_key_arn).await;
    (Some(bucket.to_string()), Some(key.to_string()))
}

/// The validation state the Amazon S3 bucket `bucket_arn` names resolves to: ACTIVE where the
/// object store holds it, ACCESS_DENIED where that store itself answers that it holds no such
/// bucket — Amazon Bedrock validates "the caller's and service's access to the bucket" before
/// saving, and a bucket that is not there grants neither — and PENDING wherever nothing was
/// established.
///
/// `DataRetentionStorageBucketArn` spells the member `^arn:aws(-[^:]+)?:s3:::<bucket>$`, so
/// the bucket is the resource half of that ARN, read by the workspace's one ARN parse.
async fn resolved_bucket_status(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket_arn: &str,
) -> &'static str {
    let Some(bucket) = ::service_common::arn::resource(bucket_arn).filter(|name| !name.is_empty())
    else {
        return STORAGE_RESOURCE_STATUS_PENDING;
    };
    let Err(error) = s3_client(ctx.callback(), region)
        .head_bucket()
        .bucket(bucket)
        .send()
        .await
    else {
        return STORAGE_RESOURCE_STATUS_ACTIVE;
    };
    if names_nothing(&error) {
        return STORAGE_RESOURCE_STATUS_ACCESS_DENIED;
    }
    // Not the object store reporting an absent bucket, so it establishes nothing about this
    // destination — and it is worth a warning, because an emulator with no object store
    // mounted to ask is one where this state cannot be decided. The caller's own value is
    // rendered in its escaped `Debug` form, so a bucket name carrying a newline cannot forge
    // a log line.
    ::tracing::warn!(
        bucket = ?bucket,
        detail = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
        "the retention storage bucket could not be resolved in this emulator's Amazon S3"
    );
    STORAGE_RESOURCE_STATUS_PENDING
}

/// The validation state the AWS KMS key `key_arn` names resolves to: ACTIVE for a key that
/// service reports in a state admitting cryptographic use and as the SYMMETRIC ENCRYPTION key
/// the member asks for ("Specify an enabled symmetric encryption key in the AWS Region where
/// you register the configuration",
/// `smithy_query(query="doc",shape="DataRetentionStorageConfiguration",member="kmsKeyArn")`),
/// ACCESS_DENIED for a key it holds none of or reports in a state that performs no operation
/// — envelope encryption asks the key for a data key and decrypts with it, so such a key
/// grants this service neither — and PENDING wherever nothing was established.
async fn resolved_key_status(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    key_arn: &str,
) -> &'static str {
    match ::service_common::kms_key::described_key(ctx, region, key_arn).await {
        ::service_common::kms_key::KeyAnswer::Absent => STORAGE_RESOURCE_STATUS_ACCESS_DENIED,
        ::service_common::kms_key::KeyAnswer::Described(key) => {
            if key.state_that_admits_no_use().is_some() || !key.is_symmetric_encryption() {
                STORAGE_RESOURCE_STATUS_ACCESS_DENIED
            } else {
                STORAGE_RESOURCE_STATUS_ACTIVE
            }
        }
        ::service_common::kms_key::KeyAnswer::Unknown => STORAGE_RESOURCE_STATUS_PENDING,
    }
}
