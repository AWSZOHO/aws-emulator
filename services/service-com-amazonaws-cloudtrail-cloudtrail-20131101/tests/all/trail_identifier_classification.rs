// SPDX-License-Identifier: CC0-1.0

//! How a caller-supplied trail identifier is turned into a refusal or a lookup key,
//! held over the whole set of operations that read one rather than for a single call.
//!
//! Every case goes over the wire through the shared [`super::emulator`] harness — an
//! `awsJson1_1` `POST /` dispatched by the same `MultiServiceRouter` the production
//! router serves — so what is asserted is what a client sees: the HTTP status, the error
//! code it branches on, and the `Message` it reads.
//!
//! The rules under test:
//!
//! * a value written as a well-formed CloudTrail resource ARN that names a resource
//!   which is NOT a trail is not an ARN-syntax error — nothing about the ARN is
//!   malformed, it simply names no trail — and CloudTrail states that refusal per
//!   resource TYPE: an event data store ARN by the trail-name character-set rule, a
//!   dashboard ARN as a trail ARN whose form is not valid, a channel ARN as an invalid
//!   ARN. The answer belongs to the VALUE, so it is the same answer on every operation
//!   that reads a trail identifier;
//! * an identifier holding no name at all is refused as blank, ahead of the length
//!   bound a name is otherwise held to;
//! * a trail-not-found refusal names ONE subject per operation, independent of the form
//!   the caller wrote: the operations that take the identifier as a name to look up name
//!   the trail's NAME, which for a trail ARN is its resource part;
//! * a `@required` member the request left out is stated with no value token at all,
//!   where the framework's own clause writes a literal `null` in the value slot.
//!
//! The rows differ along what each rule generalises over: the resource type written in
//! the ARN and the id after it, the Region and account segments the ARN carries, the
//! operation the value is sent to, the identifier's FORM (bare name, trail ARN), and
//! which member the request leaves out.

use serde_json::{json, Value};

use service_com_amazonaws_cloudtrail_cloudtrail_20131101::ops::types::{
    EVENT_CATEGORY_AGGREGATION_VALUES, INSIGHT_TYPE_VALUES, READ_WRITE_TYPE_VALUES, TEMPLATE_VALUES,
};
use service_com_amazonaws_cloudtrail_cloudtrail_20131101::state::trail_arn;

use super::emulator::{Emulator, HOME_REGION};

/// The status CloudTrail answers a not-found trail with on this awsJson1_1 API, where
/// the model annotates `@httpError(404)` (`state::TRAIL_NOT_FOUND_STATUS`).
const NOT_FOUND_STATUS: u16 = 400;

/// The destination bucket the trails in this suite deliver into.
const BUCKET: &str = "classification-bucket";

/// One well-formed `AggregationConfigurations` member, so a `PutEventConfiguration`
/// case is refused for its identifier and nothing else. Both values come from the
/// model's own enums (`Template`, `EventCategoryAggregation`).
fn aggregations() -> Value {
    json!([{
        "Templates": [TEMPLATE_VALUES[0]],
        "EventCategory": EVENT_CATEGORY_AGGREGATION_VALUES[0],
    }])
}

/// Every operation whose model declares BOTH identifier errors
/// (`CloudTrailARNInvalidException` and `InvalidTrailNameException`), as a request
/// carrying `identifier` and otherwise well formed: the identifier is the only thing
/// any of these calls can be refused for.
fn identifier_requests(identifier: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("GetTrail", json!({ "Name": identifier })),
        ("GetTrailStatus", json!({ "Name": identifier })),
        ("DeleteTrail", json!({ "Name": identifier })),
        ("StartLogging", json!({ "Name": identifier })),
        ("StopLogging", json!({ "Name": identifier })),
        (
            "UpdateTrail",
            json!({ "Name": identifier, "S3BucketName": BUCKET }),
        ),
        ("GetEventSelectors", json!({ "TrailName": identifier })),
        (
            "PutEventSelectors",
            json!({
                "TrailName": identifier,
                "EventSelectors": [{
                    "IncludeManagementEvents": true,
                    "ReadWriteType": READ_WRITE_TYPE_VALUES[0],
                }],
            }),
        ),
        ("GetInsightSelectors", json!({ "TrailName": identifier })),
        (
            "PutInsightSelectors",
            json!({
                "TrailName": identifier,
                "InsightSelectors": [{ "InsightType": INSIGHT_TYPE_VALUES[0] }],
            }),
        ),
        ("GetEventConfiguration", json!({ "TrailName": identifier })),
        (
            "PutEventConfiguration",
            json!({
                "TrailName": identifier,
                "AggregationConfigurations": aggregations(),
            }),
        ),
        (
            "DescribeTrails",
            json!({ "trailNameList": [identifier] }),
        ),
    ]
}

/// A well-formed CloudTrail resource ARN that names a resource other than a trail is
/// refused per resource TYPE, and the same way on every operation that reads a trail
/// identifier. The rows differ in the resource type, in the id written after it, and in
/// the Region and account segments the ARN carries — none of which changes the class.
#[tokio::test]
async fn a_cloudtrail_arn_of_another_resource_type_is_refused_per_resource_type() {
    let emulator = Emulator::new();
    let account = engine::emulator_account_id();

    // The charset rule, as the service states it: an ARN is spelled with characters a
    // trail name cannot carry, so a value judged as a NAME breaks exactly this rule.
    let charset = "Trail name or ARN can only contain uppercase letters, lowercase letters, \
                   numbers, periods (.), hyphens (-), and underscores (_).";

    // (the resource segment, the Region segment, the account segment)
    let values = [
        // An event data store, by the id form this service mints and by another.
        ("eventdatastore/0b7f1c2e-3d4a-4b5c-8d9e-0f1a2b3c4d5e", HOME_REGION, account),
        ("eventdatastore/EXAMPLE-f852-4e8f-8bd1-bcf6cEXAMPLE", "eu-west-1", account),
        ("eventdatastore/plain-id", HOME_REGION, "111122223333"),
        // A dashboard, by name.
        ("dashboard/exampleDash", HOME_REGION, account),
        ("dashboard/a.dash_9-name", "ap-south-1", "111122223333"),
        // A channel, by the id form the model's example gives and by a service one.
        ("channel/01234567890", HOME_REGION, account),
        ("channel/aws-service-channel/config", "eu-west-1", account),
    ];

    for (resource, region, owner) in values {
        let identifier = format!("arn:aws:cloudtrail:{region}:{owner}:{resource}");
        // The expectation follows the resource TYPE written in the ARN.
        let (code, expected) = match resource.split('/').next() {
            Some("eventdatastore") => ("InvalidTrailNameException", charset.to_string()),
            Some("dashboard") => (
                "InvalidTrailNameException",
                format!("Trail ARN {identifier} format is not valid."),
            ),
            _ => (
                "CloudTrailARNInvalidException",
                format!("The ARN {identifier} is invalid."),
            ),
        };

        for (operation, request) in identifier_requests(&identifier) {
            let case = format!("{operation} with {identifier}");
            let reply = emulator.call(operation, &request).await;
            reply.expect_error(&case, 400, code);
            assert_eq!(
                reply.message(),
                expected,
                "case {case}: expected {expected:?}, got {:?}",
                reply.message()
            );
        }
    }

    // The classification is about the resource type and not about "an ARN this
    // registry has nothing under": a value that is no CloudTrail resource ARN at all
    // stays the ARN refusal, and a well-formed TRAIL ARN is read as an identifier
    // (here, one that names no trail).
    for identifier in [
        "arn:aws:s3:::a-bucket".to_string(),
        format!("arn:aws:cloudtrail:{HOME_REGION}:{account}:nottypedatall"),
    ] {
        let case = format!("GetTrail with {identifier}");
        let reply = emulator.call("GetTrail", &json!({ "Name": identifier })).await;
        reply.expect_error(&case, 400, "CloudTrailARNInvalidException");
        let expected = format!("The ARN {identifier} is invalid.");
        assert_eq!(
            reply.message(),
            expected,
            "case {case}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }
    let absent = trail_arn(HOME_REGION, "classification-absent");
    emulator
        .call("GetTrail", &json!({ "Name": absent }))
        .await
        .expect_error(
            "GetTrail with a well-formed trail ARN naming no trail",
            NOT_FOUND_STATUS,
            "TrailNotFoundException",
        );
}

/// An identifier holding no name at all is refused as BLANK — its own rule, ahead of
/// the length bound — on every operation that reads one, `CreateTrail` included. The
/// rows differ in how the value is blank.
#[tokio::test]
async fn a_blank_trail_identifier_is_refused_as_blank() {
    let emulator = Emulator::new();
    let expected = "Trail name cannot be blank!";

    for blank in ["", " ", "   ", "\t"] {
        let case = format!("CreateTrail with {blank:?}");
        let reply = emulator
            .call(
                "CreateTrail",
                &json!({ "Name": blank, "S3BucketName": BUCKET }),
            )
            .await;
        reply.expect_error(&case, 400, "InvalidTrailNameException");
        assert_eq!(
            reply.message(),
            expected,
            "case {case}: expected {expected:?}, got {:?}",
            reply.message()
        );

        for (operation, request) in identifier_requests(blank) {
            // `DescribeTrails` holds an entry to the documented minimum length only,
            // and words that refusal its own way: it is covered by its own rule in
            // `tests/all/refusal_fidelity.rs`.
            if operation == "DescribeTrails" {
                continue;
            }
            let case = format!("{operation} with {blank:?}");
            let reply = emulator.call(operation, &request).await;
            reply.expect_error(&case, 400, "InvalidTrailNameException");
            assert_eq!(
                reply.message(),
                expected,
                "case {case}: expected {expected:?}, got {:?}",
                reply.message()
            );
        }
    }
}

/// The operations that take the identifier as a name to LOOK UP name the trail by its
/// NAME in a not-found refusal, whichever form the request wrote: a bare name and the
/// ARN form of the same trail are refused with one subject, and the Region and account
/// segments an ARN carries are no part of it.
#[tokio::test]
async fn a_looked_up_trail_is_named_by_its_name_whatever_form_was_sent() {
    let emulator = Emulator::new();
    let account = engine::emulator_account_id();
    let expected = format!("Unknown trail: classification-absent for the user: {account}");

    // Every form that addresses the absent trail in the caller's own Region, which is
    // where a write can run too.
    let identifiers = [
        "classification-absent".to_string(),
        trail_arn(HOME_REGION, "classification-absent"),
        format!("arn:aws:cloudtrail:{HOME_REGION}:111122223333:trail/classification-absent"),
    ];

    for identifier in identifiers {
        for (operation, request) in [
            ("GetTrail", json!({ "Name": identifier })),
            ("GetInsightSelectors", json!({ "TrailName": identifier })),
            ("GetEventConfiguration", json!({ "TrailName": identifier })),
            (
                "PutEventConfiguration",
                json!({
                    "TrailName": identifier,
                    "AggregationConfigurations": aggregations(),
                }),
            ),
            (
                "PutInsightSelectors",
                json!({
                    "TrailName": identifier,
                    "InsightSelectors": [{ "InsightType": INSIGHT_TYPE_VALUES[0] }],
                }),
            ),
        ] {
            let case = format!("{operation} with {identifier}");
            let reply = emulator.call(operation, &request).await;
            reply.expect_error(&case, NOT_FOUND_STATUS, "TrailNotFoundException");
            assert_eq!(
                reply.message(),
                expected,
                "case {case}: expected {expected:?}, got {:?}",
                reply.message()
            );
        }
    }

    // Nothing was minted for the refused identifier: the account still holds no trail.
    let listed = emulator.call("ListTrails", &json!({})).await;
    assert_eq!(
        listed.expect_ok("ListTrails after the refusals")["Trails"],
        json!([]),
        "case ListTrails after the refusals: expected no trails, got {listed:?}"
    );
}

/// A `@required` member the request left out is stated with NO value token: the clause
/// names the member and the requirement and nothing else, under the one-error envelope.
/// The rows differ in the operation and in which member is absent.
#[tokio::test]
async fn an_absent_required_member_is_stated_without_a_value_token() {
    let emulator = Emulator::new();

    // (operation, the request, the member path the validating walk spells) — each
    // member is `@required` in this service's model
    // (`smithy_query(query="operation", operation="UpdateTrail,GetTrailStatus,\
    // GetEventSelectors,PutInsightSelectors")`).
    let rows: Vec<(&str, Value, &str)> = vec![
        ("UpdateTrail", json!({}), "name"),
        ("GetTrailStatus", json!({}), "name"),
        ("DeleteTrail", json!({}), "name"),
        ("GetEventSelectors", json!({}), "trailName"),
        (
            "PutInsightSelectors",
            json!({ "TrailName": "classification-absent" }),
            "insightSelectors",
        ),
    ];

    for (operation, request, member) in rows {
        let case = format!("{operation} without {member}");
        let expected = format!(
            "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
             Member must not be null"
        );
        let reply = emulator.call(operation, &request).await;
        reply.expect_error(&case, 400, "ValidationException");
        assert_eq!(
            reply.message(),
            expected,
            "case {case}: expected {expected:?}, got {:?}",
            reply.message()
        );
    }
}
