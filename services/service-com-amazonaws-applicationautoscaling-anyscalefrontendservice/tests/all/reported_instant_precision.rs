// SPDX-License-Identifier: CC0-1.0

//! Every instant this service reports is published at MILLISECOND resolution.
//!
//! Each timestamp member of this service's model targets `TimestampType` — a plain timestamp
//! carrying no `@timestampFormat` — so under this service's `awsJson1_1` protocol every one of
//! them goes on the wire as an epoch-seconds NUMBER whose fractional part is as wide as the
//! value the serializer was handed. The instants Application Auto Scaling publishes carry at
//! most a millisecond, so a reported number carries at most three fractional digits, whatever
//! resolution the host clock that minted it reads at.
//!
//! The suites below assert that over the whole class rather than one member: every number-valued
//! `…Time` member of every reporting operation's response, over a table of scalable targets that
//! differ in the namespace and in the KIND of resource they scale, each carrying a scaling
//! policy, a scheduled action and a capacity movement — so a target's, a policy's and a
//! scheduled action's `CreationTime` and a scaling activity's `StartTime` are all covered.

use serde_json::{json, Value};

use super::emulator::Emulator;

/// How many fractional-second digits an instant this service reports may carry: an
/// epoch-seconds number at millisecond resolution.
const MAX_FRACTIONAL_DIGITS: usize = 3;

/// One scalable target the table reports instants for.
struct Row {
    case: &'static str,
    namespace: &'static str,
    /// The resource the target scales, in the form that dimension's resource type documents.
    resource_id: &'static str,
    /// An entry of the model's own `ScalableDimension` value set.
    dimension: &'static str,
    /// The schedule the row's scheduled action is put with, one of the three forms `Schedule`
    /// documents (at / rate / cron).
    schedule: &'static str,
    /// Whether the row's capacity movement is one this emulator's own stores carry out, so the
    /// movement is reported as a scaling activity.
    reports_an_activity: bool,
}

/// The resource kinds a scalable target hangs off differ (a table, a service, a function alias,
/// a cluster, a fleet), and so do the namespaces — the rule is about the reported NUMBER, so it
/// holds for every one of them.
const CATALOG: &[Row] = &[
    Row {
        case: "a DynamoDB table's read capacity",
        namespace: "dynamodb",
        resource_id: "table/instants",
        dimension: "dynamodb:table:ReadCapacityUnits",
        schedule: "at(2030-01-01T00:00:00)",
        reports_an_activity: true,
    },
    Row {
        case: "an ECS service's desired count",
        namespace: "ecs",
        resource_id: "service/instant-cluster/instant-service",
        dimension: "ecs:service:DesiredCount",
        schedule: "rate(30 minutes)",
        reports_an_activity: true,
    },
    Row {
        case: "a Lambda function's provisioned concurrency",
        namespace: "lambda",
        resource_id: "function:instant-function:live",
        dimension: "lambda:function:ProvisionedConcurrency",
        schedule: "cron(0 9 * * ? *)",
        reports_an_activity: false,
    },
    Row {
        case: "an Aurora cluster's read replicas",
        namespace: "rds",
        resource_id: "cluster:instant-cluster",
        dimension: "rds:cluster:ReadReplicaCount",
        schedule: "rate(1 day)",
        reports_an_activity: false,
    },
    Row {
        case: "an AppStream fleet's desired capacity",
        namespace: "appstream",
        resource_id: "fleet/instant-fleet",
        dimension: "appstream:fleet:DesiredCapacity",
        schedule: "at(2031-12-31T23:59:59)",
        reports_an_activity: false,
    },
];

/// How many digits the fractional part of a reported instant was rendered with.
///
/// A JSON number is rendered either plainly (`1796814415.851`) or in exponential form
/// (`1.796814415851e9`), and the two say the same thing about the value's resolution — so the
/// exponent is folded into the digit count rather than the form being assumed.
fn fractional_digits(number: &Value) -> usize {
    let rendered = number.to_string();
    let (mantissa, exponent) = match rendered.split_once(['e', 'E']) {
        Some((mantissa, exponent)) => (mantissa, exponent.parse::<i32>().unwrap_or(0)),
        None => (rendered.as_str(), 0),
    };
    let digits = i32::try_from(
        mantissa
            .split_once('.')
            .map_or(0, |(_, fraction)| fraction.len()),
    )
    .unwrap_or(i32::MAX);
    usize::try_from(digits.saturating_sub(exponent).max(0)).unwrap_or_default()
}

/// Every number-valued instant in `value`, as `(member path, the number)`.
///
/// A timestamp member of this service's model is named for the instant it reports (`CreationTime`,
/// `StartTime`, `EndTime`), so the walk collects every number under such a name wherever the
/// response nests it, rather than naming one response's members.
fn reported_instants(value: &Value, path: &str, found: &mut Vec<(String, Value)>) {
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                let child = if path.is_empty() {
                    name.clone()
                } else {
                    format!("{path}.{name}")
                };
                if name.ends_with("Time") && member.is_number() {
                    found.push((child.clone(), member.clone()));
                }
                reported_instants(member, &child, found);
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                reported_instants(item, &format!("{path}[{index}]"), found);
            }
        }
        _ => {}
    }
}

/// Call `operation` with `request`, assert it reported, and answer every instant in the list the
/// response carries under `member`.
async fn described_instants(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    request: Value,
    member: &str,
) -> Vec<(String, Value)> {
    let (status, body) = emulator.call(operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} {body:?}"
    );
    let reported = body[member]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} list, got {body:?}"))
        .clone();
    let mut instants = Vec::new();
    reported_instants(&Value::Array(reported), member, &mut instants);
    instants
}

/// Register `row`'s target with the capacity window `min`..`max`, creating the resource it names
/// where this emulator owns the service that resource lives in.
async fn register(emulator: &Emulator, row: &Row, min: i64, max: i64) {
    let case = row.case;
    emulator
        .given_resource(row.namespace, row.resource_id, min)
        .await;
    let (status, body) = emulator
        .call(
            "RegisterScalableTarget",
            json!({
                "ServiceNamespace": row.namespace,
                "ResourceId": row.resource_id,
                "ScalableDimension": row.dimension,
                "MinCapacity": min,
                "MaxCapacity": max,
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
    );
}

#[tokio::test]
async fn every_reported_instant_carries_at_most_millisecond_precision() {
    let emulator = Emulator::empty();
    // The member paths the table actually inspected, so a response that reported no instant at
    // all cannot pass the rule by carrying nothing to judge.
    let mut inspected: Vec<String> = Vec::new();

    for row in CATALOG {
        let case = row.case;
        register(&emulator, row, 1, 10).await;

        let (status, body) = emulator
            .call(
                "PutScalingPolicy",
                json!({
                    "ServiceNamespace": row.namespace,
                    "ResourceId": row.resource_id,
                    "ScalableDimension": row.dimension,
                    "PolicyName": "instant-policy",
                    "PolicyType": "StepScaling",
                    "StepScalingPolicyConfiguration": {
                        "AdjustmentType": "ChangeInCapacity",
                        "StepAdjustments": [{"MetricIntervalLowerBound": 0.0, "ScalingAdjustment": 1}],
                    },
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected PutScalingPolicy to answer 200, got {status} {body:?}"
        );

        let (status, body) = emulator
            .call(
                "PutScheduledAction",
                json!({
                    "ServiceNamespace": row.namespace,
                    "ResourceId": row.resource_id,
                    "ScalableDimension": row.dimension,
                    "ScheduledActionName": "instant-action",
                    "Schedule": row.schedule,
                    "ScalableTargetAction": {"MinCapacity": 2, "MaxCapacity": 8},
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected PutScheduledAction to answer 200, got {status} {body:?}"
        );

        // A registration whose floor is above the resource's capacity MOVES that capacity, and
        // the movement is reported as a scaling activity — which is where this service's other
        // reported instants (an activity's `StartTime`, and its `EndTime` once fulfilled) live.
        register(&emulator, row, 4, 10).await;

        // `DescribeScalableTargets` filters by a LIST of resource ids (`ResourceIds`); the other
        // three reporting operations take the single `ResourceId`.
        let by_resource = json!({
            "ServiceNamespace": row.namespace,
            "ResourceId": row.resource_id,
            "ScalableDimension": row.dimension,
        });
        let mut instants = Vec::new();
        instants.extend(
            described_instants(
                &emulator,
                case,
                "DescribeScalableTargets",
                json!({
                    "ServiceNamespace": row.namespace,
                    "ResourceIds": [row.resource_id],
                    "ScalableDimension": row.dimension,
                }),
                "ScalableTargets",
            )
            .await,
        );
        instants.extend(
            described_instants(
                &emulator,
                case,
                "DescribeScalingPolicies",
                by_resource.clone(),
                "ScalingPolicies",
            )
            .await,
        );
        instants.extend(
            described_instants(
                &emulator,
                case,
                "DescribeScheduledActions",
                by_resource.clone(),
                "ScheduledActions",
            )
            .await,
        );
        instants.extend(
            described_instants(
                &emulator,
                case,
                "DescribeScalingActivities",
                by_resource,
                "ScalingActivities",
            )
            .await,
        );

        for (member, number) in &instants {
            let digits = fractional_digits(number);
            assert!(
                digits <= MAX_FRACTIONAL_DIGITS,
                "case {case:?}: expected {member} to report epoch seconds at millisecond \
                 resolution ({MAX_FRACTIONAL_DIGITS} fractional digits at most), got {digits} \
                 digits in {number}"
            );
            inspected.push(member.clone());
        }

        for required in [
            "ScalableTargets[0].CreationTime",
            "ScalingPolicies[0].CreationTime",
            "ScheduledActions[0].CreationTime",
        ] {
            assert!(
                instants.iter().any(|(member, _)| member == required),
                "case {case:?}: expected {required} to be reported, got {instants:?}"
            );
        }
        if row.reports_an_activity {
            assert!(
                instants
                    .iter()
                    .any(|(member, _)| member == "ScalingActivities[0].StartTime"),
                "case {case:?}: expected the capacity movement to be reported as an activity \
                 carrying a StartTime, got {instants:?}"
            );
        }
    }

    assert!(
        inspected.len() >= CATALOG.len() * 3,
        "expected at least one instant per reporting operation per row, inspected {inspected:?}"
    );
}
