// SPDX-License-Identifier: CC0-1.0

//! The RESOLUTION every instant AWS Config reports is carried at, end to end over the
//! wire — and, beside it, the spelling of the delivery-status token a channel's status
//! reports.
//!
//! The rules pinned here:
//!
//! 1. a modelled timestamp of this service goes on the wire as an epoch-seconds NUMBER —
//!    the `awsJson1_1` form, and no member of this model overrides it
//!    (`smithy_query(query="service_info")` reports the protocol; every member below
//!    targets `Date`, a plain `timestamp`) — whose value is the MILLISECOND the instant
//!    fell in, never a finer reading of the clock that stamped it. One serializer answers
//!    every such member, so the rows span the operations and the members it serves, and a
//!    second table spans the sub-second parts a stored instant can carry;
//! 2. a `DeliveryStatus` (`smithy_query(query="shape", shape="DeliveryStatus")` spells
//!    its members `Success`, `Failure`, `Not_Applicable`) comes back in upper snake case,
//!    whichever of the published values it is — RECORDED behaviour, which the sibling
//!    `config_deliver_config_snapshot` suite pins for a failed delivery.
//!
//! Every case drives the emulator the way a client does, through the `MultiServiceRouter`
//! the `Emulator` harness of `config_setup_and_rule_loop` builds. The helpers
//! [`within_reported`] and [`reported_resolution`] are shared with the suites that bracket
//! a reported instant by the wall clock around the call.

use std::time::{Duration, Instant, SystemTime};

use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use service_com_amazonaws_configservice_starlingdoveservice::state::{
    EvaluationResultEntry, EVALUATION_MODE_DETECTIVE, REPORTED_INSTANT_NANOS,
};
use service_com_amazonaws_configservice_starlingdoveservice::ComAmazonawsConfigserviceStarlingdoveserviceState as ConfigState;

use crate::config_delivery_channel_status::epoch_seconds;
use crate::config_setup_and_rule_loop::{managed_rule, with_recorder_and_channel, Emulator};

/// The name Config assigns a configuration recorder and a delivery channel put without
/// one.
const DEFAULT_NAME: &str = "default";

/// The Config rule the verdict rows are recorded against.
const RULE: &str = "reported-instant-rule";

/// The conformance pack the deployment-status row deploys.
const PACK: &str = "reported-instant-pack";

/// The aggregator the aggregation rows create.
const AGGREGATOR: &str = "reported-instant-aggregator";

/// A twelve-digit account id, the form `AccountId`'s `^\d{12}$` pattern allows.
const ACCOUNT: &str = "111122223333";

/// A Region a grant authorizes aggregation from, inside `AwsRegion`'s 1..64 length.
const AUTHORIZED_REGION: &str = "us-east-2";

/// A resource type a verdict names, an entry of
/// `smithy_query(query="shape", shape="ResourceType")`.
const EC2_VOLUME: &str = "AWS::EC2::Volume";

/// The `ComplianceType` a seeded verdict places a resource at, a published value of
/// `smithy_query(query="shape", shape="ComplianceType")`.
const COMPLIANT: &str = "COMPLIANT";

/// How many fractional digits an epoch-seconds number at the reported resolution carries:
/// a millisecond is the third digit after the point.
const REPORTED_DIGITS: usize = 3;

/// How long a poll waits for work the clock owes before giving up: far more than any span
/// this service owes, so no assertion depends on how fast the host runs.
const CONVERGENCE_BUDGET: Duration = Duration::from_secs(30);

/// How long a poll waits between two reads.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// Every member the rows below read an instant from, from `smithy_query(query="shape")`
/// on the shapes those reads report: `AggregationAuthorization$CreationTime`,
/// `ConfigurationAggregator$CreationTime`/`$LastUpdatedTime`,
/// `ConfigurationRecorderStatus$lastStartTime`/`$lastStatusChangeTime`,
/// `ConfigExportDeliveryInfo$nextDeliveryTime`/`$lastAttemptTime`/`$lastSuccessfulTime`,
/// `ConfigStreamDeliveryInfo$lastStatusChangeTime`,
/// `ConfigRuleEvaluationStatus$FirstActivatedTime`,
/// `ComplianceSummary$ComplianceSummaryTimestamp`,
/// `EvaluationResult$ResultRecordedTime`/`$ConfigRuleInvokedTime`,
/// `EvaluationResultIdentifier$OrderingTimestamp` and
/// `ConformancePackStatusDetail$LastUpdateRequestedTime`/`$LastUpdateCompletedTime`.
/// Each targets `Date`, a plain `timestamp`.
const TIMESTAMP_MEMBERS: [&str; 15] = [
    "CreationTime",
    "LastUpdatedTime",
    "lastStartTime",
    "lastStopTime",
    "lastStatusChangeTime",
    "nextDeliveryTime",
    "lastAttemptTime",
    "lastSuccessfulTime",
    "FirstActivatedTime",
    "ComplianceSummaryTimestamp",
    "ResultRecordedTime",
    "ConfigRuleInvokedTime",
    "OrderingTimestamp",
    "LastUpdateRequestedTime",
    "LastUpdateCompletedTime",
];

/// The resolution an instant this service reports is carried at, in seconds, read from
/// the service itself (`state::REPORTED_INSTANT_NANOS`) so no suite can drift from it.
pub(crate) fn reported_resolution() -> f64 {
    REPORTED_INSTANT_NANOS as f64 / 1_000_000_000.0
}

/// Whether `reported` — an instant this service answered — names an instant inside the
/// bracket a case read off the wall clock around the call that stamped it.
///
/// A reported instant is the start of the millisecond the stored instant fell in, so it
/// can sit up to one resolution step BELOW the reading taken BEFORE the call and still
/// name an instant inside the bracket; dropping the sub-millisecond remainder can only
/// move an instant earlier, so the upper end needs no slack.
pub(crate) fn within_reported(reported: f64, before: f64, after: f64) -> bool {
    reported >= before - reported_resolution() && reported <= after
}

/// Assert `value` is an epoch-seconds number this service may report, and answer it: a
/// plain decimal number whose fractional part runs no further than the resolution a
/// reported instant carries.
fn assert_reported_resolution(case: &str, path: &str, value: &Value) -> f64 {
    let number = value.as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: {path} must be an epoch-seconds number, got {value}")
    });
    let text = value.to_string();
    let digits = text.split_once('.').map_or(0, |(_, fraction)| fraction.len());
    assert!(
        !text.contains(['e', 'E']) && digits <= REPORTED_DIGITS,
        "case {case:?}: expected {path} as a decimal number with at most \
         {REPORTED_DIGITS} fractional digits, got {text} ({digits} digits)"
    );
    number
}

/// Every instant in `body`: one entry per member of [`TIMESTAMP_MEMBERS`] the response
/// carries, with the JSON path it was found at — so a case asserts over the WHOLE
/// response rather than over the members it remembered to name.
fn instants(path: &str, body: &Value, found: &mut Vec<(String, String, Value)>) {
    match body {
        Value::Object(members) => {
            for (member, child) in members {
                let child_path = format!("{path}.{member}");
                if TIMESTAMP_MEMBERS.contains(&member.as_str()) {
                    found.push((child_path.clone(), member.clone(), child.clone()));
                }
                instants(&child_path, child, found);
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                instants(&format!("{path}[{index}]"), child, found);
            }
        }
        _ => {}
    }
}

/// The `PutConfigurationAggregator` body for an aggregator over one account.
fn aggregator_request(name: &str) -> Value {
    json!({
        "ConfigurationAggregatorName": name,
        "AccountAggregationSources": [{
            "AccountIds": [ACCOUNT],
            "AwsRegions": [AUTHORIZED_REGION],
        }],
    })
}

/// A YAML conformance pack template declaring one Config rule, which is what a pack
/// deploys (`PutConformancePack`: "You can use a YAML template with two resource types:
/// Config rule (AWS::Config::ConfigRule) and remediation action").
fn pack_template() -> String {
    "Resources:\n  OnlyRule:\n    Type: AWS::Config::ConfigRule\n    Properties:\n      \
     ConfigRuleName: pack-rule\n      Source:\n        Owner: AWS\n        \
     SourceIdentifier: S3_BUCKET_VERSIONING_ENABLED\n"
        .to_string()
}

/// Record one evaluation result of [`RULE`] about `resource_id`, stamped at `at`: the
/// write an evaluation pass of a managed rule makes, which Config performs itself from
/// the configuration state it recorded and this emulator does not compute.
fn record_verdict(emulator: &Emulator, resource_id: &str, at: SystemTime) {
    let state = emulator.engine.state::<ConfigState>();
    let mut store = state.lock();
    let rule = store
        .config_rules
        .get_mut(RULE)
        .unwrap_or_else(|| panic!("the rule {RULE:?} must have been created first"));
    rule.record_evaluation_result(EvaluationResultEntry::new(
        EC2_VOLUME,
        resource_id,
        EVALUATION_MODE_DETECTIVE,
        COMPLIANT,
        at,
    ));
}

/// Read `operation` until `ready` holds of the response, or [`CONVERGENCE_BUDGET`] has
/// passed — which waits for the CONDITION the clock owes rather than for a span.
async fn read_until(
    case: &str,
    emulator: &Emulator,
    operation: &str,
    request: &Value,
    ready: impl Fn(&Value) -> bool,
) -> Value {
    let deadline = Instant::now() + CONVERGENCE_BUDGET;
    loop {
        let body = emulator.ok(operation, request).await;
        if ready(&body) {
            return body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {operation} never reported what the clock owes, last answer {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// An emulator holding every resource the read rows report an instant of: a recording
/// configuration recorder with a delivery channel, an aggregation authorization, a
/// configuration aggregator, a Config rule carrying one verdict, and a deployed
/// conformance pack.
async fn emulator_with_instants() -> Emulator {
    let emulator = Emulator::new();
    with_recorder_and_channel(&emulator).await;
    emulator
        .ok(
            "StartConfigurationRecorder",
            &json!({ "ConfigurationRecorderName": DEFAULT_NAME }),
        )
        .await;
    emulator
        .ok(
            "PutAggregationAuthorization",
            &json!({
                "AuthorizedAccountId": ACCOUNT,
                "AuthorizedAwsRegion": AUTHORIZED_REGION,
            }),
        )
        .await;
    emulator
        .ok("PutConfigurationAggregator", &aggregator_request(AGGREGATOR))
        .await;
    emulator.ok("PutConfigRule", &managed_rule(RULE)).await;
    record_verdict(&emulator, "vol-0001", SystemTime::now());
    emulator
        .ok(
            "PutConformancePack",
            &json!({ "ConformancePackName": PACK, "TemplateBody": pack_template() }),
        )
        .await;
    emulator
}

#[tokio::test]
async fn every_read_reports_its_instants_at_the_resolution_the_wire_carries() {
    let emulator = emulator_with_instants().await;

    // The pack's deployment is work the clock owes, and the instant it completed at is
    // reported only once it has: the row below covers that member, so it waits for it.
    let pack_status = read_until(
        "DescribeConformancePackStatus",
        &emulator,
        "DescribeConformancePackStatus",
        &json!({ "ConformancePackNames": [PACK] }),
        |body| !body["ConformancePackStatusDetails"][0]["LastUpdateCompletedTime"].is_null(),
    )
    .await;

    // One row per read that reports an instant, each naming the members it must carry —
    // so a response that stopped reporting one fails here rather than passing vacuously.
    let rows: Vec<(&str, Value, &[&str])> = vec![
        (
            "PutAggregationAuthorization",
            emulator
                .ok(
                    "PutAggregationAuthorization",
                    &json!({
                        "AuthorizedAccountId": ACCOUNT,
                        "AuthorizedAwsRegion": AUTHORIZED_REGION,
                    }),
                )
                .await,
            &["CreationTime"],
        ),
        (
            "DescribeAggregationAuthorizations",
            emulator
                .ok("DescribeAggregationAuthorizations", &json!({}))
                .await,
            &["CreationTime"],
        ),
        (
            "PutConfigurationAggregator",
            emulator
                .ok("PutConfigurationAggregator", &aggregator_request(AGGREGATOR))
                .await,
            &["CreationTime", "LastUpdatedTime"],
        ),
        (
            "DescribeConfigurationAggregators",
            emulator
                .ok("DescribeConfigurationAggregators", &json!({}))
                .await,
            &["CreationTime", "LastUpdatedTime"],
        ),
        (
            "DescribeConfigurationRecorderStatus",
            emulator
                .ok("DescribeConfigurationRecorderStatus", &json!({}))
                .await,
            &["lastStartTime"],
        ),
        (
            "DescribeDeliveryChannelStatus",
            emulator
                .ok("DescribeDeliveryChannelStatus", &json!({}))
                .await,
            &["nextDeliveryTime", "lastStatusChangeTime"],
        ),
        (
            "DescribeConfigRuleEvaluationStatus",
            emulator
                .ok("DescribeConfigRuleEvaluationStatus", &json!({}))
                .await,
            &["FirstActivatedTime"],
        ),
        (
            "GetComplianceSummaryByConfigRule",
            emulator
                .ok("GetComplianceSummaryByConfigRule", &json!({}))
                .await,
            &["ComplianceSummaryTimestamp"],
        ),
        (
            "GetComplianceSummaryByResourceType",
            emulator
                .ok(
                    "GetComplianceSummaryByResourceType",
                    &json!({ "ResourceTypes": [EC2_VOLUME] }),
                )
                .await,
            &["ComplianceSummaryTimestamp"],
        ),
        (
            "GetComplianceDetailsByConfigRule",
            emulator
                .ok(
                    "GetComplianceDetailsByConfigRule",
                    &json!({ "ConfigRuleName": RULE }),
                )
                .await,
            &[
                "OrderingTimestamp",
                "ConfigRuleInvokedTime",
                "ResultRecordedTime",
            ],
        ),
        (
            "DescribeConformancePackStatus",
            pack_status,
            &["LastUpdateRequestedTime", "LastUpdateCompletedTime"],
        ),
    ];

    for (case, body, required) in rows {
        let mut found: Vec<(String, String, Value)> = Vec::new();
        instants("$", &body, &mut found);
        for (path, _, value) in &found {
            assert_reported_resolution(case, path, value);
        }
        for member in required {
            assert!(
                found.iter().any(|(_, name, _)| name == member),
                "case {case:?}: expected the response to carry {member}, got {body}"
            );
        }
    }
}

#[tokio::test]
async fn a_stored_instant_is_reported_as_the_millisecond_it_fell_in() {
    // Rows differ along the sub-second part of the instant a verdict was recorded at,
    // which is what the rule generalises over: a whole second, the first and last
    // nanosecond of one, either side of a millisecond boundary, and readings at
    // microsecond and nanosecond precision like the ones a host clock answers.
    let cases: [(&str, u32); 8] = [
        ("on a second boundary", 0),
        ("the first nanosecond of the second", 1),
        ("one nanosecond short of a millisecond", 999_999),
        ("exactly a millisecond", 1_000_000),
        ("a millisecond and a nanosecond", 1_000_001),
        ("microsecond precision", 157_335_000),
        ("nanosecond precision", 706_880_612),
        ("the last nanosecond of the second", 999_999_999),
    ];

    // A second well inside the range an epoch-seconds number states exactly, so every row
    // differs only in its sub-second part.
    const RECORDED_SECONDS: u64 = 1_700_000_000;

    let emulator = Emulator::new();
    with_recorder_and_channel(&emulator).await;
    emulator.ok("PutConfigRule", &managed_rule(RULE)).await;

    for (index, (_, nanos)) in cases.iter().enumerate() {
        record_verdict(
            &emulator,
            &format!("vol-{index:04}"),
            SystemTime::UNIX_EPOCH + Duration::new(RECORDED_SECONDS, *nanos),
        );
    }

    let body = emulator
        .ok(
            "GetComplianceDetailsByConfigRule",
            &json!({ "ConfigRuleName": RULE, "Limit": 100 }),
        )
        .await;
    let results = body["EvaluationResults"]
        .as_array()
        .unwrap_or_else(|| panic!("expected an EvaluationResults list, got {body}"))
        .clone();

    for (index, (case, nanos)) in cases.iter().enumerate() {
        let resource_id = format!("vol-{index:04}");
        let result = results
            .iter()
            .find(|result| {
                result["EvaluationResultIdentifier"]["EvaluationResultQualifier"]["ResourceId"]
                    == json!(resource_id)
            })
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected a result for {resource_id}, got {body}")
            });

        // What the instant is reported as: the same instant with its sub-millisecond
        // remainder dropped, as an epoch-seconds number.
        let expected = DateTime::from_secs_and_nanos(
            i64::try_from(RECORDED_SECONDS).expect("the recorded second is in range"),
            nanos / 1_000_000 * 1_000_000,
        )
        .as_secs_f64();

        for member in ["ResultRecordedTime", "ConfigRuleInvokedTime"] {
            let reported = assert_reported_resolution(case, member, &result[member]);
            assert!(
                reported.total_cmp(&expected).is_eq(),
                "case {case:?}: expected {member} to report the millisecond \
                 {RECORDED_SECONDS}.{nanos:09} fell in, {expected}, got {reported}"
            );
        }
        let ordering = &result["EvaluationResultIdentifier"]["OrderingTimestamp"];
        let reported = assert_reported_resolution(case, "OrderingTimestamp", ordering);
        assert!(
            reported.total_cmp(&expected).is_eq(),
            "case {case:?}: expected OrderingTimestamp to report the millisecond \
             {RECORDED_SECONDS}.{nanos:09} fell in, {expected}, got {reported}"
        );
    }
}

#[tokio::test]
async fn an_instant_this_service_stamped_names_the_millisecond_of_the_call_that_stamped_it() {
    // Rows differ along the operation that stamps the instant, each bracketed by the wall
    // clock either side of the call: the reported instant names the millisecond inside the
    // bracket, so it is no earlier than one resolution step below it and no later than it.
    let emulator = Emulator::new();
    with_recorder_and_channel(&emulator).await;

    let before = epoch_seconds();
    let authorization = emulator
        .ok(
            "PutAggregationAuthorization",
            &json!({
                "AuthorizedAccountId": ACCOUNT,
                "AuthorizedAwsRegion": AUTHORIZED_REGION,
            }),
        )
        .await;
    let aggregator = emulator
        .ok("PutConfigurationAggregator", &aggregator_request(AGGREGATOR))
        .await;
    let after = epoch_seconds();

    let cases: [(&str, &Value, &str); 3] = [
        (
            "PutAggregationAuthorization",
            &authorization["AggregationAuthorization"]["CreationTime"],
            "CreationTime",
        ),
        (
            "PutConfigurationAggregator",
            &aggregator["ConfigurationAggregator"]["CreationTime"],
            "CreationTime",
        ),
        (
            "PutConfigurationAggregator",
            &aggregator["ConfigurationAggregator"]["LastUpdatedTime"],
            "LastUpdatedTime",
        ),
    ];

    for (case, value, member) in cases {
        let reported = assert_reported_resolution(case, member, value);
        assert!(
            within_reported(reported, before, after),
            "case {case:?}: expected {member} to name the millisecond of an instant in \
             [{before}, {after}], got {reported}"
        );
    }
}

#[tokio::test]
async fn a_reported_delivery_status_is_the_published_value_upper_cased() {
    let emulator = Emulator::new();
    with_recorder_and_channel(&emulator).await;
    emulator
        .ok(
            "StartConfigurationRecorder",
            &json!({ "ConfigurationRecorderName": DEFAULT_NAME }),
        )
        .await;

    // The stream delivery of a channel carrying no `snsTopicARN` is turned off, which is
    // the `Not_Applicable` case of the published enum.
    let status = emulator
        .ok("DescribeDeliveryChannelStatus", &json!({}))
        .await;
    let stream = &status["DeliveryChannelsStatus"][0]["configStreamDeliveryInfo"]["lastStatus"];
    assert_eq!(
        stream,
        &json!("NOT_APPLICABLE"),
        "case \"no snsTopicARN\": the stream delivery status is the published \
         Not_Applicable upper-cased, got {status}"
    );

    // A snapshot delivery whose write cannot be made is the `Failure` case: the write is
    // work the clock owes, so the status is read until the delivery has been performed.
    emulator
        .ok(
            "DeliverConfigSnapshot",
            &json!({ "deliveryChannelName": DEFAULT_NAME }),
        )
        .await;
    let delivered = read_until(
        "a performed snapshot delivery",
        &emulator,
        "DescribeDeliveryChannelStatus",
        &json!({}),
        |body| {
            !body["DeliveryChannelsStatus"][0]["configSnapshotDeliveryInfo"]["lastStatus"]
                .is_null()
        },
    )
    .await;
    let snapshot =
        &delivered["DeliveryChannelsStatus"][0]["configSnapshotDeliveryInfo"]["lastStatus"];
    assert_eq!(
        snapshot,
        &json!("FAILURE"),
        "case \"a delivery nothing could write\": the snapshot delivery status is the \
         published Failure upper-cased, got {delivered}"
    );

    // Whichever value it is, a reported delivery status carries no lower-case letter: a
    // client branching on the token compares against the upper snake case AWS sends.
    for (case, value) in [("stream", stream), ("snapshot", snapshot)] {
        let token = value.as_str().unwrap_or_default();
        assert_eq!(
            token,
            token.to_uppercase(),
            "case {case:?}: a reported delivery status is upper-cased, got {token:?}"
        );
    }
}
