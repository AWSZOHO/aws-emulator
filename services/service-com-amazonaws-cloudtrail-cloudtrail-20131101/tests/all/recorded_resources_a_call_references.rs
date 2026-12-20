// SPDX-License-Identifier: CC0-1.0

//! What an event's `Resources` names: EVERY resource the call referenced, under the
//! identifiers the CALL itself carried.
//!
//! `Resource$ResourceType` is "the type of a resource referenced by the event returned",
//! and the examples the model gives are resources of other services ("Instance for EC2 …
//! DBInstance for Amazon RDS"), so a record lists the resources a call referenced in other
//! services beside the CloudTrail resource it addressed — the destinations a trail is
//! pointed at are exactly those. The identifier each resource is named by is the one the
//! call carried and is not folded into the other form: the name a request wrote, the ARN a
//! create's response established for the resource it created, and the identifier the
//! parameters wrote for each referenced resource. A client still finds the call by either
//! form of an identifier, because the LOOKUP folds both sides — which the second test here
//! drives.
//!
//! A member carrying the ARN of ANY CloudTrail resource (the tagging pair's `ResourceId`)
//! says only WHICH resource and not what kind, so a record of such a call names the resource
//! untyped.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::emulator::{Emulator, HOME_REGION};

/// The ARN of the CloudTrail resource of type `resource_type` named `id`, in the Region
/// this suite calls in: the one form every CloudTrail resource ARN takes,
/// `arn:aws:cloudtrail:<region>:<account>:<type>/<id>`.
fn cloudtrail_arn(resource_type: &str, id: &str) -> String {
    format!(
        "arn:aws:cloudtrail:{HOME_REGION}:{}:{resource_type}/{id}",
        engine::emulator_account_id()
    )
}

/// The `(ResourceType, ResourceName)` pairs a record lists, as a SET: the rule is about
/// which resources a record names, so a case that adds an entry and one that drops it both
/// fail.
fn resource_pairs(event: &Value) -> BTreeSet<(Option<String>, String)> {
    event
        .get("Resources")
        .and_then(Value::as_array)
        .map(|resources| {
            resources
                .iter()
                .map(|resource| {
                    (
                        resource
                            .get("ResourceType")
                            .and_then(Value::as_str)
                            .map(str::to_string),
                        resource
                            .get("ResourceName")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The record of the most recent call of `operation`, read back through `LookupEvents`.
///
/// Filtered to that one operation: a lookup is itself a served call and so is itself
/// recorded.
async fn record_of(emulator: &Emulator, case: &str, operation: &str) -> Value {
    let reply = emulator
        .call(
            "LookupEvents",
            &json!({
                "LookupAttributes": [
                    {"AttributeKey": "EventName", "AttributeValue": operation},
                ],
            }),
        )
        .await;
    let events = reply
        .expect_ok(&format!("case {case:?}: the lookup for {operation}"))
        .get("Events")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    events
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: no record of {operation}"))
}

/// One row: the calls that set the case up, the call whose record is read, and the
/// resources that record must name.
struct Row {
    case: &'static str,
    /// The calls made first, each of which must succeed.
    setup: Vec<(&'static str, Value)>,
    operation: &'static str,
    request: Value,
    /// `(ResourceType, ResourceName)`, with `None` for a resource stated untyped.
    expected: Vec<(Option<&'static str>, String)>,
}

/// RULE: an event's `Resources` names every resource the call referenced, by the identifier
/// the call itself carried: the CloudTrail resource its request identified, as the request
/// wrote it; the ARN a create's response established for the resource it created; and every
/// resource of another service its parameters named, typed by that service.
///
/// The rows span what the rule generalises over: how many resources a call references
/// (one, two, seven), which FORM the request identified the addressed resource in (a bare
/// name, an ARN), the resource KINDS a call addresses (trail, dashboard, event data store)
/// and so whether the request determines the ARN a create assigned, and whether the member
/// the resource was addressed through names its kind.
#[tokio::test]
async fn a_record_names_every_resource_its_call_referenced() {
    let trail = "referenced-trail";
    let trail_arn = cloudtrail_arn("trail", trail);
    let create_trail = json!({"Name": trail, "S3BucketName": "referenced-log-bucket"});
    // The CloudWatch Logs destination and the role a delivery to it is made as, in the ARN
    // forms those members take (`arn:aws:logs:…:log-group:<name>:*`, an IAM role ARN).
    let log_group = format!(
        "arn:aws:logs:{HOME_REGION}:{}:log-group:referenced-group:*",
        engine::emulator_account_id()
    );
    let delivery_role = format!(
        "arn:aws:iam::{}:role/referenced-delivery",
        engine::emulator_account_id()
    );
    let dashboard = "referenced-dashboard";
    let store = "referenced-store";

    let rows = vec![
        Row {
            case: "a trail created with every destination a trail can reference",
            setup: vec![],
            operation: "CreateTrail",
            request: json!({
                "Name": "fully-referenced",
                "S3BucketName": "fully-referenced-bucket",
                "SnsTopicName": "fully-referenced-topic",
                "KmsKeyId": "alias/fully-referenced",
                "CloudWatchLogsLogGroupArn": log_group.clone(),
                "CloudWatchLogsRoleArn": delivery_role.clone(),
            }),
            expected: vec![
                (
                    Some("AWS::CloudTrail::Trail"),
                    "fully-referenced".to_string(),
                ),
                (
                    Some("AWS::CloudTrail::Trail"),
                    cloudtrail_arn("trail", "fully-referenced"),
                ),
                (Some("AWS::S3::Bucket"), "fully-referenced-bucket".to_string()),
                (Some("AWS::SNS::Topic"), "fully-referenced-topic".to_string()),
                (Some("AWS::KMS::Key"), "alias/fully-referenced".to_string()),
                (Some("AWS::Logs::LogGroup"), log_group.clone()),
                (Some("AWS::IAM::Role"), delivery_role.clone()),
            ],
        },
        Row {
            case: "a trail addressed by its bare name",
            setup: vec![("CreateTrail", create_trail.clone())],
            operation: "StartLogging",
            request: json!({"Name": trail}),
            expected: vec![(Some("AWS::CloudTrail::Trail"), trail.to_string())],
        },
        Row {
            case: "a trail addressed by its ARN",
            setup: vec![("CreateTrail", create_trail.clone())],
            operation: "GetEventSelectors",
            request: json!({"TrailName": trail_arn.clone()}),
            expected: vec![(Some("AWS::CloudTrail::Trail"), trail_arn.clone())],
        },
        Row {
            case: "a trail re-pointed at another destination bucket",
            setup: vec![("CreateTrail", create_trail.clone())],
            operation: "UpdateTrail",
            request: json!({"Name": trail, "S3BucketName": "repointed-bucket"}),
            expected: vec![
                (Some("AWS::CloudTrail::Trail"), trail.to_string()),
                (Some("AWS::S3::Bucket"), "repointed-bucket".to_string()),
            ],
        },
        Row {
            case: "a resource addressed through the member carrying any resource ARN",
            setup: vec![("CreateTrail", create_trail.clone())],
            operation: "AddTags",
            request: json!({
                "ResourceId": trail_arn.clone(),
                "TagsList": [{"Key": "owner", "Value": "audit"}],
            }),
            expected: vec![(None, trail_arn.clone())],
        },
        Row {
            case: "a dashboard, whose ARN carries the name the create supplied",
            setup: vec![],
            operation: "CreateDashboard",
            request: json!({"Name": dashboard}),
            expected: vec![
                (Some("AWS::CloudTrail::Dashboard"), dashboard.to_string()),
                (
                    Some("AWS::CloudTrail::Dashboard"),
                    cloudtrail_arn("dashboard", dashboard),
                ),
            ],
        },
        Row {
            case: "an event data store, whose ARN carries an id the service mints",
            setup: vec![],
            operation: "CreateEventDataStore",
            request: json!({"Name": store}),
            expected: vec![(
                Some("AWS::CloudTrail::EventDataStore"),
                store.to_string(),
            )],
        },
    ];

    for row in rows {
        // A fresh emulator per row, so each row's history holds only its own calls.
        let emulator = Emulator::new();
        for (operation, request) in &row.setup {
            emulator
                .call(operation, request)
                .await
                .expect_ok(&format!("case {:?}: the setup call {operation}", row.case));
        }
        emulator
            .call(row.operation, &row.request)
            .await
            .expect_ok(&format!("case {:?}: {}", row.case, row.operation));

        let record = record_of(&emulator, row.case, row.operation).await;
        let actual = resource_pairs(&record);
        let expected: BTreeSet<(Option<String>, String)> = row
            .expected
            .iter()
            .map(|(resource_type, name)| (resource_type.map(str::to_string), name.clone()))
            .collect();
        assert_eq!(
            actual, expected,
            "case {:?}: expected the record of {} to name {expected:?}, got {actual:?}",
            row.case, row.operation
        );
    }
}

/// RULE: a resource the call referenced is found by a lookup on EITHER form of its
/// identifier — the two forms name one resource — and by a lookup on the type the OWNING
/// service's resources are reported under, which is what makes "which bucket was this trail
/// pointed at" and "when was this trail ARN created" answerable from event history.
///
/// The rows look one create up by each identifier the record holds and by the form the
/// record does NOT hold (the ARN of the trail the tagging call named by ARN, the name of the
/// trail the create named by name), plus the type of each referenced resource — the bucket
/// row being the resource the addressed service does not own.
#[tokio::test]
async fn a_lookup_finds_the_call_by_every_resource_it_referenced() {
    let emulator = Emulator::new();
    let trail = "audited-reference";
    let bucket = "audited-reference-bucket";
    let created = emulator
        .call(
            "CreateTrail",
            &json!({"Name": trail, "S3BucketName": bucket}),
        )
        .await;
    let trail_arn = created.expect_ok("CreateTrail")["TrailARN"]
        .as_str()
        .expect("a created trail carries its ARN")
        .to_string();
    // A call that addresses the SAME trail by its ARN, so each lookup below has one record
    // naming the trail by name and one naming it by ARN to select.
    emulator
        .call(
            "AddTags",
            &json!({
                "ResourceId": trail_arn.clone(),
                "TagsList": [{"Key": "owner", "Value": "audit"}],
            }),
        )
        .await
        .expect_ok("AddTags");

    // (case, the attribute, the value a client looks the calls up by, the records it selects)
    let rows: Vec<(&str, &str, String, Vec<&str>)> = vec![
        (
            "the trail by its name",
            "ResourceName",
            trail.to_string(),
            vec!["CreateTrail", "AddTags"],
        ),
        (
            "the trail by its ARN",
            "ResourceName",
            trail_arn.clone(),
            vec!["CreateTrail", "AddTags"],
        ),
        (
            "the destination bucket",
            "ResourceName",
            bucket.to_string(),
            vec!["CreateTrail"],
        ),
        (
            "every trail-typed record",
            "ResourceType",
            "AWS::CloudTrail::Trail".to_string(),
            vec!["CreateTrail"],
        ),
        (
            "every bucket-typed record",
            "ResourceType",
            "AWS::S3::Bucket".to_string(),
            vec!["CreateTrail"],
        ),
    ];

    for (case, key, value, expected) in rows {
        let reply = emulator
            .call(
                "LookupEvents",
                &json!({"LookupAttributes": [{"AttributeKey": key, "AttributeValue": value}]}),
            )
            .await;
        let names: Vec<String> = reply
            .expect_ok(&format!("case {case:?}: the lookup for {key}={value}"))
            .get("Events")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|event| event.get("EventName").and_then(Value::as_str))
            .map(str::to_string)
            .collect();
        for operation in &expected {
            assert!(
                names.contains(&(*operation).to_string()),
                "case {case:?}: a lookup for {key}={value} must report {operation}, got \
                 {names:?}"
            );
        }
    }
}
