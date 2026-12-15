// SPDX-License-Identifier: CC0-1.0

//! The rows `date_time_member_wire_form` does not carry, for the same rule.
//!
//! RULE (the sibling suite's, restated because these rows are read against it). On
//! restJson1 a member whose target carries `@timestampFormat("date-time")` is serialized as
//! an RFC 3339 / ISO-8601 UTC STRING, and a member targeting a plain `smithy.api#Timestamp`
//! keeps the protocol's own default, an epoch-seconds NUMBER. The codec decides that per
//! MEMBER, off the member schema it is handed, so the form belongs to the shape rather than
//! to the operation reporting it.
//!
//! WHY A SECOND FILE. `tests/all/date_time_member_wire_form.rs` renders a listing's element
//! and one mutation envelope, at a whole second and at a millisecond remainder, with
//! `MemorySummary` as the member the model names no format for. These rows extend that table
//! along the dimensions it stops short of, and nothing else:
//!
//! * a READ envelope and a STATUS-CHANGE envelope, the two other kinds of answer that report
//!   one of these structures, rendered on the bytes rather than only pinned at the schema;
//! * the optional date-time member of the OTHER shape that has one (`PaymentManagerSummary`,
//!   where the optional member is `createdAt` and the required one `lastUpdatedAt` — the
//!   sibling splits presence on `CodeInterpreterSummary`, where it is the other way round),
//!   so the presence rule is not a property of one shape;
//! * a far-future instant, which the sibling's two instants do not reach;
//! * a SECOND shape whose members the model names no format for
//!   (`ConfigurationBundleSummary`), so the epoch-seconds half is not a property of one
//!   listing either.
//!
//! The codec, the member lookup and the date-time assertion are the sibling's, imported
//! rather than restated, so both files cannot disagree about what the wire form is.

use aws_smithy_types::DateTime;
use serde_json::Value;

use service_com_amazonaws_bedrockagentcorecontrol_amazonbedrockagentcorecontrol::ops::types::{
    ConfigurationBundleSummary, Descriptors, GetRegistryRecordOutput, PaymentManagerSummary,
    UpdateRegistryRecordStatusOutput,
};

use crate::date_time_member_wire_form::{assert_date_time, at, rendered};

/// A registry ARN inside `RegistryArn`'s pattern, which these rows' envelopes carry.
const REGISTRY_ARN: &str =
    "arn:aws:bedrock-agentcore:us-east-1:000000000000:registry/abcdefghijkl";
/// A record ARN inside `RegistryRecordArn`'s pattern.
const RECORD_ARN: &str =
    "arn:aws:bedrock-agentcore:us-east-1:000000000000:registry/abcdefghijkl/record/abcdefghijkl";

/// The instants these rows render at: the far-future one the sibling table stops short of,
/// beside a whole second, so a rendering that holds only for one of them fails.
fn instants() -> [(&'static str, i64); 2] {
    [
        ("a whole second", 1_700_000_000_000),
        ("a far future instant", 4_102_444_800_500),
    ]
}

/// Assert `value` is the epoch-seconds number restJson1 defaults to for a member the model
/// names no format for, and that it names the instant `millis` it was written from.
fn assert_epoch_seconds(case: &str, member: &str, value: &Value, millis: i64) {
    let seconds = value.as_f64().unwrap_or_else(|| {
        panic!(
            "case {case:?}: {member} targets a plain Timestamp, which restJson1 renders as an \
             epoch-seconds number, got {value}"
        )
    });
    // Compared at the millisecond this API reports an instant to, rather than at whatever
    // the decimal rendering rounded to.
    assert_eq!(
        (seconds * 1_000.0).round() as i64,
        millis,
        "case {case:?}: {member} names the instant it was written from, expected {} seconds, \
         got {seconds}",
        millis as f64 / 1_000.0
    );
}

/// A READ's envelope and a STATUS CHANGE's envelope report a date-time member in the same
/// form a listing's element does.
#[test]
fn a_read_and_a_status_change_envelope_report_the_date_time_form_too() {
    for (instant_case, millis) in instants() {
        let instant = DateTime::from_millis(millis);

        let case = &format!("GetRegistryRecord envelope, {instant_case}");
        let body = rendered(
            case,
            &GetRegistryRecordOutput::SCHEMA,
            &GetRegistryRecordOutput {
                registry_arn: REGISTRY_ARN.to_string(),
                record_arn: RECORD_ARN.to_string(),
                record_id: "abcdefghijkl".to_string(),
                name: "record".to_string(),
                description: None,
                descriptor_type: "MCP".to_string(),
                descriptors: Descriptors::default(),
                record_version: Some("1.0.0".to_string()),
                status: "APPROVED".to_string(),
                created_at: instant,
                updated_at: instant,
                status_reason: None,
                synchronization_type: None,
                synchronization_configuration: None,
            },
        );
        for member in ["createdAt", "updatedAt"] {
            assert_date_time(case, member, &at(&body, member), instant);
        }

        let case = &format!("UpdateRegistryRecordStatus envelope, {instant_case}");
        let body = rendered(
            case,
            &UpdateRegistryRecordStatusOutput::SCHEMA,
            &UpdateRegistryRecordStatusOutput {
                registry_arn: REGISTRY_ARN.to_string(),
                record_arn: RECORD_ARN.to_string(),
                record_id: "abcdefghijkl".to_string(),
                status: "PENDING_APPROVAL".to_string(),
                status_reason: "submitted for review".to_string(),
                updated_at: instant,
            },
        );
        assert_date_time(case, "updatedAt", &at(&body, "updatedAt"), instant);
    }
}

/// The presence split on the other shape the model gives an optional date-time member: the
/// optional one is written only when the projection holds it, and the required one beside it
/// carries the date-time form either way.
#[test]
fn the_optional_date_time_member_of_a_payment_manager_entry_follows_presence() {
    for (instant_case, millis) in instants() {
        let instant = DateTime::from_millis(millis);
        for (presence, created_at) in [("present", Some(instant)), ("absent", None)] {
            let case =
                &format!("ListPaymentManagers element, createdAt {presence}, {instant_case}");
            let body = rendered(
                case,
                &PaymentManagerSummary::SCHEMA,
                &PaymentManagerSummary {
                    payment_manager_arn: "arn:aws:bedrock-agentcore:us-east-1:000000000000:\
                                          payment-manager/manager-0123456789"
                        .to_string(),
                    payment_manager_id: "manager-0123456789".to_string(),
                    name: "manager".to_string(),
                    description: None,
                    authorizer_type: "AWS_IAM".to_string(),
                    role_arn: "arn:aws:iam::000000000000:role/PaymentRole".to_string(),
                    status: "READY".to_string(),
                    created_at,
                    last_updated_at: instant,
                    kms_key_arn: None,
                },
            );
            assert_date_time(case, "lastUpdatedAt", &at(&body, "lastUpdatedAt"), instant);
            match created_at {
                Some(_) => assert_date_time(case, "createdAt", &at(&body, "createdAt"), instant),
                None => assert!(
                    body.get("createdAt").is_none(),
                    "case {case:?}: an optional member nothing filled is not written, got {body}"
                ),
            }
        }
    }
}

/// The other half of the rule on a second shape: `ConfigurationBundleSummary$createdAt`
/// targets the prelude `smithy.api#Timestamp` with no format
/// (`smithy_query(query="shape",shape="ConfigurationBundleSummary")`), so it keeps
/// restJson1's epoch-seconds number — a change that put the date-time form on every
/// timestamp member alike fails here.
#[test]
fn a_second_plain_timestamp_member_keeps_the_epoch_seconds_number() {
    for (instant_case, millis) in instants() {
        let instant = DateTime::from_millis(millis);
        let case = &format!("ListConfigurationBundles element, {instant_case}");
        let body = rendered(
            case,
            &ConfigurationBundleSummary::SCHEMA,
            &ConfigurationBundleSummary {
                bundle_arn: "arn:aws:bedrock-agentcore:us-east-1:000000000000:\
                             configuration-bundle/bundle-0123456789"
                    .to_string(),
                bundle_id: "bundle-0123456789".to_string(),
                bundle_name: "bundle".to_string(),
                description: None,
                created_at: Some(instant),
            },
        );
        assert_epoch_seconds(case, "createdAt", &at(&body, "createdAt"), millis);
    }
}
