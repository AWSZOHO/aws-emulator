// SPDX-License-Identifier: CC0-1.0

//! The SERVER ACCESS LOGGING an `AWS::S3::Bucket` declares, as the Amazon S3 request that puts
//! it on the bucket.
//!
//! `LoggingConfiguration` is no member of `CreateBucket`'s payload, so it is applied to the
//! created bucket by the ONE call Amazon S3 publishes for it: `PutBucketLogging` ("set the
//! logging parameters for a bucket"), whose `BucketLoggingStatus` payload is the complete
//! status — "to enable logging, you use `LoggingEnabled` and its children request elements; to
//! disable logging, you use an empty `BucketLoggingStatus` request element". Without that call
//! the deployed bucket delivers no access logs at all and `GetBucketLogging` reports none, so a
//! stack that asks for logging would complete reporting a configuration Amazon S3 was never
//! asked for.
//!
//! The template's spelling is not the API's, and the translation is what this module is for.
//! `DestinationBucketName` is the API's `LoggingEnabled$TargetBucket` — "by default, logs are
//! stored in the bucket where the `LoggingConfiguration` property is defined", so a declaration
//! naming no destination asks for the LOGGED bucket itself — and `LogFilePrefix` is its
//! `TargetPrefix`, which the API REQUIRES, so a declaration stating none asks for the empty
//! prefix. `TargetObjectKeyFormat` is named the same on both sides, and so are the two formats
//! it chooses between (`SimplePrefix`, `PartitionedPrefix` with its `PartitionDateSource`);
//! a container naming BOTH is left to Amazon S3's own handler, which publishes the rule that
//! only one format is allowed.
//!
//! The type publishes no target-grant member at all, so none is sent: the logs a stack-declared
//! configuration delivers carry the grants the destination bucket's own access control gives
//! them.

use super::*;

/// The property an `AWS::S3::Bucket` declares its server access logging under.
pub(in crate::state) const LOGGING_CONFIGURATION: &str = "LoggingConfiguration";

/// The template's name for the bucket the logs are delivered to, which the API carries as
/// `LoggingEnabled$TargetBucket`.
pub(in crate::state) const DESTINATION_BUCKET_NAME: &str = "DestinationBucketName";

/// The template's name for the prefix every log object key carries, which the API carries as
/// `LoggingEnabled$TargetPrefix`.
pub(in crate::state) const LOG_FILE_PREFIX: &str = "LogFilePrefix";

/// The key format for the log objects, named the same in the template and in the API.
pub(in crate::state) const TARGET_OBJECT_KEY_FORMAT: &str = "TargetObjectKeyFormat";

/// The two formats that container chooses between, named the same on both sides.
const SIMPLE_PREFIX: &str = "SimplePrefix";
/// See [`SIMPLE_PREFIX`].
const PARTITIONED_PREFIX: &str = "PartitionedPrefix";

/// The one member a partitioned prefix carries, named the same on both sides.
const PARTITION_DATE_SOURCE: &str = "PartitionDateSource";

/// The prefix a declaration that states none asks for: the API REQUIRES
/// `LoggingEnabled$TargetPrefix`, and a configuration naming no prefix delivers its log objects
/// under none.
const NO_PREFIX: &str = "";

/// The `BucketLoggingStatus` a bucket's declaration states, as the `PutBucketLogging` payload
/// Amazon S3 takes — `None` for a declaration that states no logging, which leaves the bucket
/// in the state every bucket is created in: delivering no access logs.
///
/// `bucket` is the bucket being LOGGED, which is where the logs go for a declaration that names
/// no destination of its own.
pub(in crate::state) fn declared_logging_status(
    bucket: &str,
    declared: &Value,
) -> Result<Option<::aws_sdk_s3::types::BucketLoggingStatus>, Refusal> {
    use ::aws_sdk_s3::types::{BucketLoggingStatus, LoggingEnabled};

    let Some(stated) = declared.get(LOGGING_CONFIGURATION) else {
        return Ok(None);
    };
    let enabled = LoggingEnabled::builder()
        .target_bucket(
            declared_text(stated, DESTINATION_BUCKET_NAME).unwrap_or_else(|| bucket.to_string()),
        )
        .target_prefix(declared_text(stated, LOG_FILE_PREFIX).unwrap_or(NO_PREFIX.to_string()))
        .set_target_object_key_format(declared_target_object_key_format(stated))
        .build()
        .map_err(|error| Refusal {
            code: UNIDENTIFIED_FAILURE.to_string(),
            message: format!(
                "the {LOGGING_CONFIGURATION} of {S3_BUCKET} cannot be sent to Amazon S3: {error}"
            ),
        })?;
    Ok(Some(
        BucketLoggingStatus::builder().logging_enabled(enabled).build(),
    ))
}

/// The `TargetObjectKeyFormat` a logging configuration states, or `None` where it states none —
/// which leaves the key format Amazon S3 itself defaults log objects to.
///
/// Both forms travel as the declaration states them, including a declaration stating BOTH:
/// "only one format, `PartitionedPrefix` or `SimplePrefix`, is allowed" is a rule of the
/// OWNING service's own handler, which refuses such a payload rather than this reading guessing
/// which of the two was meant.
fn declared_target_object_key_format(
    stated: &Value,
) -> Option<::aws_sdk_s3::types::TargetObjectKeyFormat> {
    use ::aws_sdk_s3::types::{PartitionedPrefix, SimplePrefix, TargetObjectKeyFormat};

    let format = stated.get(TARGET_OBJECT_KEY_FORMAT)?;
    let simple = format
        .get(SIMPLE_PREFIX)
        .map(|_| SimplePrefix::builder().build());
    let partitioned = format.get(PARTITIONED_PREFIX).map(|declared| {
        PartitionedPrefix::builder()
            .set_partition_date_source(
                declared_text(declared, PARTITION_DATE_SOURCE)
                    .map(|source| ::aws_sdk_s3::types::PartitionDateSource::from(source.as_str())),
            )
            .build()
    });
    if simple.is_none() && partitioned.is_none() {
        return None;
    }
    Some(
        TargetObjectKeyFormat::builder()
            .set_simple_prefix(simple)
            .set_partitioned_prefix(partitioned)
            .build(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row: the case, the bucket being logged, the declaration judged, and the destination
    /// and prefix the status must carry — `None` where the declaration asks for no call.
    type Row = (
        &'static str,
        &'static str,
        ::serde_json::Value,
        Option<(&'static str, &'static str)>,
    );

    /// RULE: the declared logging configuration becomes the `BucketLoggingStatus` Amazon S3
    /// takes — the destination bucket (the logged bucket itself where the declaration names
    /// none) and the prefix (the empty one where it states none) — and a declaration stating no
    /// configuration asks for no call at all.
    ///
    /// The rows differ along what the rule generalises over: whether the destination and the
    /// prefix are declared, and which key format the configuration chooses.
    #[test]
    fn the_declared_configuration_is_the_status_amazon_s3_is_given() {
        let rows: &[Row] = &[
            (
                "logs delivered to another bucket under a prefix",
                "assets",
                ::serde_json::json!({
                    "LoggingConfiguration": {
                        "DestinationBucketName": "audit-logs",
                        "LogFilePrefix": "assets/",
                    }
                }),
                Some(("audit-logs", "assets/")),
            ),
            (
                "a configuration naming no destination, which logs the bucket to itself",
                "assets",
                ::serde_json::json!({"LoggingConfiguration": {"LogFilePrefix": "self/"}}),
                Some(("assets", "self/")),
            ),
            (
                "a configuration naming no prefix, which delivers under none",
                "assets",
                ::serde_json::json!({
                    "LoggingConfiguration": {"DestinationBucketName": "audit-logs"}
                }),
                Some(("audit-logs", NO_PREFIX)),
            ),
            (
                "a configuration naming neither",
                "assets",
                ::serde_json::json!({"LoggingConfiguration": {}}),
                Some(("assets", NO_PREFIX)),
            ),
            (
                "a bucket declaring no logging at all",
                "assets",
                ::serde_json::json!({"BucketName": "assets"}),
                None,
            ),
        ];
        for (case, bucket, declared, expected) in rows {
            let read = declared_logging_status(bucket, declared)
                .unwrap_or_else(|refusal| panic!("case {case:?}: refused with {refusal:?}"));
            let reported = read.as_ref().and_then(|status| {
                status
                    .logging_enabled()
                    .map(|enabled| (enabled.target_bucket(), enabled.target_prefix()))
            });
            assert_eq!(
                reported, *expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    /// One row of the key-format table: the case, the declaration judged, whether the simple
    /// prefix must be asked for, and the partition date source the status must carry.
    type FormatRow = (
        &'static str,
        ::serde_json::Value,
        bool,
        Option<&'static str>,
    );

    /// RULE: the declared key format travels as the declaration states it, whichever of the two
    /// forms it names — and a configuration naming none asks for none.
    #[test]
    fn the_declared_key_format_travels_as_declared() {
        let rows: &[FormatRow] = &[
            (
                "the simple prefix",
                ::serde_json::json!({
                    "LoggingConfiguration": {"TargetObjectKeyFormat": {"SimplePrefix": {}}}
                }),
                true,
                None,
            ),
            (
                "a partitioned prefix keyed by the event's own time",
                ::serde_json::json!({
                    "LoggingConfiguration": {
                        "TargetObjectKeyFormat": {
                            "PartitionedPrefix": {"PartitionDateSource": "EventTime"}
                        }
                    }
                }),
                false,
                Some("EventTime"),
            ),
            (
                "a partitioned prefix keyed by the delivery time",
                ::serde_json::json!({
                    "LoggingConfiguration": {
                        "TargetObjectKeyFormat": {
                            "PartitionedPrefix": {"PartitionDateSource": "DeliveryTime"}
                        }
                    }
                }),
                false,
                Some("DeliveryTime"),
            ),
            (
                "a configuration stating no key format",
                ::serde_json::json!({"LoggingConfiguration": {"LogFilePrefix": "logs/"}}),
                false,
                None,
            ),
        ];
        for (case, declared, simple, partition_source) in rows {
            let read = declared_logging_status("assets", declared)
                .unwrap_or_else(|refusal| panic!("case {case:?}: refused with {refusal:?}"))
                .expect("a declaration stating a configuration");
            let format = read
                .logging_enabled()
                .and_then(|enabled| enabled.target_object_key_format().cloned());
            let reported_simple = format
                .as_ref()
                .is_some_and(|format| format.simple_prefix().is_some());
            let reported_source = format.as_ref().and_then(|format| {
                format
                    .partitioned_prefix()
                    .and_then(|prefix| prefix.partition_date_source())
                    .map(|source| source.as_str().to_string())
            });
            assert_eq!(
                reported_simple, *simple,
                "case {case:?}: expected the simple prefix to be {simple}, got \
                 {reported_simple}"
            );
            assert_eq!(
                reported_source.as_deref(),
                *partition_source,
                "case {case:?}: expected the partition date source {partition_source:?}, got \
                 {reported_source:?}"
            );
        }
    }
}
