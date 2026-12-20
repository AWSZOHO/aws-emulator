// SPDX-License-Identifier: CC0-1.0

//! WHICH selector kind a data-event resource type can be named in: the two catalogues a
//! `resources.type` value and a `DataResources.Type` value are each held to.
//!
//! RULE: an ADVANCED event selector's `resources.type` admits every resource type CloudTrail
//! logs data events for — the whole documented catalogue
//! ([`ADVANCED_DATA_RESOURCE_TYPES`]) — while a BASIC event selector's `DataResources.Type`
//! admits only the three types the model's own doc for `DataResource$Type` names
//! ([`BASIC_DATA_RESOURCE_TYPES`]), every other type being "reached through advanced event
//! selectors"; a value outside the catalogue its selector kind admits is refused with
//! `InvalidEventSelectorsException` (HTTP 400), in the sentence that selector kind words that
//! class in.
//!
//! So a type is one of three things, and this suite pins all three over a table: admitted in
//! BOTH kinds (the three basic types), admitted in the advanced kind ALONE (every other
//! documented type — a basic selector naming one is refused while the advanced selector
//! naming the very same type is applied and reads back), or admitted in NEITHER (a value
//! outside the documented catalogue).
//!
//! The rows differ along the service that owns the type, the form of the ARNs the condition
//! narrows to, and which of the two catalogues the type belongs to. The sibling
//! `data_event_resource_type_catalogue` suite pins the advanced catalogue on a trail and on
//! an event data store; this one is about the DIFFERENCE between the two selector kinds,
//! which is what makes a type a basic one.

use serde_json::{json, Value};

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::advanced_event_selectors::{
    ADVANCED_DATA_RESOURCE_TYPES, DATA_EVENT_CATEGORY,
};
use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::{
    value_not_valid_message, BASIC_DATA_RESOURCE_TYPES,
};

use crate::emulator::{Emulator, HOME_REGION};

/// The status CloudTrail answers its client errors with.
const CLIENT_ERROR_STATUS: u16 = 400;

/// The error the model declares for a selector set the service will not install
/// (`smithy_query(query="operation", operation="PutEventSelectors")`).
const INVALID_EVENT_SELECTORS: &str = "InvalidEventSelectorsException";

/// How CloudTrail words a `resources.type` value outside the resource types data events are
/// logged for: entirely fixed text, naming the field whose value set was broken.
const RESOURCES_TYPE_NOT_VALID: &str = "The resources.type field value is not valid.";

/// How a refusal of a BASIC selector names the member that carried the type — the parameter's
/// API path inside the event selector it sits in.
const DATA_RESOURCE_TYPE_MEMBER: &str = "DataResources.Type";

/// The field every advanced event selector states its category on.
const CATEGORY_FIELD: &str = "eventCategory";

/// One resource type, the ARNs a condition on it narrows to, and which selector kinds admit
/// it.
struct Row {
    /// The `resources.type` / `DataResources.Type` value.
    resource_type: &'static str,
    /// The resources the condition selects, in the ARN form that type is published in.
    arns: Vec<String>,
    /// Whether a BASIC event selector may name this type.
    basic: bool,
    /// Whether an ADVANCED event selector may name it.
    advanced: bool,
}

/// A field selector on `field` under `Equals` of `values`.
fn equals(field: &str, values: &[&str]) -> Value {
    json!({"Field": field, "Equals": values})
}

/// An ADVANCED data-event selector selecting `resource_type`, narrowed to `arns`.
fn advanced_selector(resource_type: &str, arns: &[&str]) -> Value {
    json!([{
        "Name": "one-resource-type",
        "FieldSelectors": [
            equals(CATEGORY_FIELD, &[DATA_EVENT_CATEGORY]),
            equals("resources.type", &[resource_type]),
            equals("resources.ARN", arns),
        ],
    }])
}

/// A BASIC event selector naming `resource_type`, narrowed to `arns`.
fn basic_selector(resource_type: &str, arns: &[&str]) -> Value {
    json!([{
        "ReadWriteType": "All",
        "IncludeManagementEvents": true,
        "DataResources": [{"Type": resource_type, "Values": arns}],
    }])
}

/// A trail named `trail`, created through the API so what a later read reports is what the
/// service stored.
async fn trail(emulator: &Emulator, trail: &str) {
    emulator
        .call(
            "CreateTrail",
            &json!({"Name": trail, "S3BucketName": format!("{trail}-bucket")}),
        )
        .await
        .expect_ok("CreateTrail");
}

/// The `AdvancedEventSelectors` `GetEventSelectors` reports for `trail`.
async fn read_advanced(emulator: &Emulator, trail: &str, case: &str) -> Value {
    let reply = emulator
        .call("GetEventSelectors", &json!({"TrailName": trail}))
        .await;
    reply
        .expect_ok(&format!("GetEventSelectors after {case}"))
        .get("AdvancedEventSelectors")
        .cloned()
        .unwrap_or(Value::Null)
}

/// The rows: the three types a basic selector admits, three documented types it does not (one
/// per service, in the ARN form each is published in), and a value outside the catalogue
/// altogether.
fn rows() -> Vec<Row> {
    vec![
        Row {
            resource_type: "AWS::S3::Object",
            arns: vec!["arn:aws:s3:::audited-bucket/".to_string()],
            basic: true,
            advanced: true,
        },
        Row {
            resource_type: "AWS::Lambda::Function",
            arns: vec![engine::emulator_arn(
                "lambda",
                HOME_REGION,
                "function:audited-function",
            )],
            basic: true,
            advanced: true,
        },
        Row {
            resource_type: "AWS::DynamoDB::Table",
            arns: vec![engine::emulator_arn(
                "dynamodb",
                HOME_REGION,
                "table/audited-table",
            )],
            basic: true,
            advanced: true,
        },
        Row {
            // The email service's configuration set: a type only an advanced selector reaches.
            resource_type: "AWS::SES::ConfigurationSet",
            arns: vec![engine::emulator_arn(
                "ses",
                HOME_REGION,
                "configuration-set/audited-set",
            )],
            basic: false,
            advanced: true,
        },
        Row {
            resource_type: "AWS::SNS::Topic",
            arns: vec![
                engine::emulator_arn("sns", HOME_REGION, "audited-topic"),
                engine::emulator_arn("sns", HOME_REGION, "second-audited-topic"),
            ],
            basic: false,
            advanced: true,
        },
        Row {
            resource_type: "AWS::Bedrock::Guardrail",
            arns: vec![engine::emulator_arn(
                "bedrock",
                HOME_REGION,
                "guardrail/audited",
            )],
            basic: false,
            advanced: true,
        },
        Row {
            // Outside both catalogues: a type of no service at all.
            resource_type: "AWS::Sim2Real::Nonexistent",
            arns: vec![engine::emulator_arn("sim2real", HOME_REGION, "thing/one")],
            basic: false,
            advanced: false,
        },
    ]
}

/// RULE: a basic event selector admits the three documented basic types and refuses every
/// other value, naming the member and the value it refused.
#[tokio::test]
async fn a_basic_selector_admits_the_three_documented_types_and_no_other() {
    let emulator = Emulator::new();
    let name = "basic-selector-types";
    trail(&emulator, name).await;

    for row in rows() {
        let case = format!("a basic selector naming {}", row.resource_type);
        assert_eq!(
            BASIC_DATA_RESOURCE_TYPES.contains(&row.resource_type),
            row.basic,
            "case {case:?}: the basic catalogue must agree with this row, got {:?}",
            BASIC_DATA_RESOURCE_TYPES
        );
        let borrowed: Vec<&str> = row.arns.iter().map(String::as_str).collect();
        let reply = emulator
            .call(
                "PutEventSelectors",
                &json!({
                    "TrailName": name,
                    "EventSelectors": basic_selector(row.resource_type, &borrowed),
                }),
            )
            .await;
        if row.basic {
            let applied = reply.expect_ok(&case).clone();
            let reported = applied
                .pointer("/EventSelectors/0/DataResources/0/Type")
                .and_then(Value::as_str);
            assert_eq!(
                reported,
                Some(row.resource_type),
                "case {case:?}: expected the applied basic selector to name the type, got \
                 {applied:?}"
            );
        } else {
            reply.expect_error(&case, CLIENT_ERROR_STATUS, INVALID_EVENT_SELECTORS);
            let expected = value_not_valid_message(DATA_RESOURCE_TYPE_MEMBER, row.resource_type);
            assert_eq!(
                reply.message(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                reply.body
            );
        }
    }
}

/// RULE's other half: an advanced event selector admits every documented data-event resource
/// type — the three basic ones and the ones a basic selector refuses alike — and the applied
/// set reads back as sent; a value outside the documented catalogue is still refused.
#[tokio::test]
async fn an_advanced_selector_admits_every_documented_type_whatever_a_basic_one_admits() {
    let emulator = Emulator::new();
    let name = "advanced-selector-types";
    trail(&emulator, name).await;

    for row in rows() {
        let case = format!("an advanced selector naming {}", row.resource_type);
        assert_eq!(
            ADVANCED_DATA_RESOURCE_TYPES.contains(&row.resource_type),
            row.advanced,
            "case {case:?}: the advanced catalogue must agree with this row"
        );
        let borrowed: Vec<&str> = row.arns.iter().map(String::as_str).collect();
        let selectors = advanced_selector(row.resource_type, &borrowed);
        let reply = emulator
            .call(
                "PutEventSelectors",
                &json!({"TrailName": name, "AdvancedEventSelectors": selectors}),
            )
            .await;
        if row.advanced {
            let applied = reply.expect_ok(&case).clone();
            assert_eq!(
                applied.get("AdvancedEventSelectors"),
                Some(&selectors),
                "case {case:?}: expected the submitted set echoed back, got {applied:?}"
            );
            assert_eq!(
                read_advanced(&emulator, name, &case).await,
                selectors,
                "case {case:?}: expected the applied set read back verbatim"
            );
        } else {
            reply.expect_error(&case, CLIENT_ERROR_STATUS, INVALID_EVENT_SELECTORS);
            assert_eq!(
                reply.message(),
                RESOURCES_TYPE_NOT_VALID,
                "case {case:?}: expected the fixed sentence {RESOURCES_TYPE_NOT_VALID:?}, got \
                 {:?}",
                reply.body
            );
        }
    }
}
