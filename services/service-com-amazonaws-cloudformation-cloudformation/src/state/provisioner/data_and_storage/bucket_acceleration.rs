// SPDX-License-Identifier: CC0-1.0

//! The TRANSFER ACCELERATION state an `AWS::S3::Bucket` declares, as the Amazon S3 request
//! that puts it on the bucket.
//!
//! `AccelerateConfiguration` is no member of `CreateBucket`'s payload, so it is applied to the
//! created bucket by the ONE call Amazon S3 publishes for it:
//! `PutBucketAccelerateConfiguration` ("sets the accelerate configuration of an existing
//! bucket"), whose required `AccelerateConfiguration` payload carries the one `Status` member
//! `GetBucketAccelerateConfiguration` reads back. Without that call the deployed bucket is not
//! accelerated at all and a read of it reports no state, so a stack that turns Transfer
//! Acceleration on would complete reporting a configuration Amazon S3 was never asked for.
//!
//! The template nests the state one name deeper than the API: `AccelerationStatus` is the API's
//! `AccelerateConfiguration$Status`, and that is the whole translation. The value travels as
//! the template wrote it, so Amazon S3's own deserializer and handler are what judge it against
//! the two states a bucket can be put in — the rule the sibling `VersioningConfiguration`
//! reading follows for exactly the same reason.
//!
//! A declaration stating the container without the status is REFUSED rather than sent
//! incomplete: the status is the whole of the payload that call takes, so the stack must not
//! complete with a bucket whose acceleration the deployment never set.

use super::*;

/// The property an `AWS::S3::Bucket` declares its Transfer Acceleration state under.
pub(in crate::state) const ACCELERATE_CONFIGURATION: &str = "AccelerateConfiguration";

/// The one member that container carries, which the API takes as
/// `AccelerateConfiguration$Status`.
const ACCELERATION_STATUS: &str = "AccelerationStatus";

/// The `AccelerateConfiguration` a bucket's declaration states, as the
/// `PutBucketAccelerateConfiguration` payload Amazon S3 takes — `None` for a declaration that
/// states none, which leaves the bucket in the state every bucket is created in: not
/// accelerated, and reporting no status at all.
pub(in crate::state) fn declared_accelerate_configuration(
    declared: &Value,
) -> Result<Option<::aws_sdk_s3::types::AccelerateConfiguration>, Refusal> {
    use ::aws_sdk_s3::types::{AccelerateConfiguration, BucketAccelerateStatus};

    let Some(stated) = declared.get(ACCELERATE_CONFIGURATION) else {
        return Ok(None);
    };
    let status = declared_text(stated, ACCELERATION_STATUS).ok_or_else(|| Refusal {
        code: MISSING_PROPERTY_CODE.to_string(),
        message: format!(
            "the {ACCELERATE_CONFIGURATION} of {S3_BUCKET} declares no {ACCELERATION_STATUS}"
        ),
    })?;
    Ok(Some(
        AccelerateConfiguration::builder()
            .status(BucketAccelerateStatus::from(status.as_str()))
            .build(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row: the case, the declaration judged, and the payload the reading must answer —
    /// the `Status` it carries, or `Err` for a declaration this reading refuses.
    type Row = (&'static str, ::serde_json::Value, Result<Option<&'static str>, ()>);

    /// RULE: the declared `AccelerationStatus` becomes the `Status` of the payload Amazon S3
    /// takes, whatever it spells; a declaration stating no container asks for no call at all,
    /// and one stating the container without the status is refused.
    ///
    /// The rows differ along what the rule generalises over: which state is declared (each of
    /// the two a bucket can be put in, and a spelling outside them, which Amazon S3's own
    /// handler is what judges), and whether the container or the member is there at all.
    #[test]
    fn the_declared_status_is_the_payload_amazon_s3_is_given() {
        let rows: &[Row] = &[
            (
                "acceleration turned on",
                ::serde_json::json!({"AccelerateConfiguration": {"AccelerationStatus": "Enabled"}}),
                Ok(Some("Enabled")),
            ),
            (
                "acceleration suspended again",
                ::serde_json::json!({
                    "AccelerateConfiguration": {"AccelerationStatus": "Suspended"}
                }),
                Ok(Some("Suspended")),
            ),
            (
                "a state outside the two the API publishes, left to Amazon S3 to judge",
                ::serde_json::json!({"AccelerateConfiguration": {"AccelerationStatus": "On"}}),
                Ok(Some("On")),
            ),
            (
                "a bucket declaring no acceleration at all",
                ::serde_json::json!({"BucketName": "assets"}),
                Ok(None),
            ),
            (
                "the container without the status it carries",
                ::serde_json::json!({"AccelerateConfiguration": {}}),
                Err(()),
            ),
        ];
        for (case, declared, expected) in rows {
            let read = declared_accelerate_configuration(declared);
            match (&read, expected) {
                (Ok(answered), Ok(status)) => {
                    let reported = answered
                        .as_ref()
                        .and_then(|configuration| configuration.status())
                        .map(|state| state.as_str().to_string());
                    assert_eq!(
                        reported.as_deref(),
                        *status,
                        "case {case:?}: expected the payload to carry {status:?}, got \
                         {reported:?}"
                    );
                }
                (Err(refusal), Err(())) => {
                    assert!(
                        refusal.message.contains(ACCELERATION_STATUS),
                        "case {case:?}: the refusal must name the member that is not there, got \
                         {:?}",
                        refusal.message
                    );
                }
                (answered, _) => panic!(
                    "case {case:?}: expected {expected:?}, got {:?}",
                    answered.as_ref().map(Option::is_some)
                ),
            }
        }
    }
}
