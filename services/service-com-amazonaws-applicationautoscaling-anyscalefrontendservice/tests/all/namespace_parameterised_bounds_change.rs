// SPDX-License-Identifier: CC0-1.0

//! A bounds change made with `RegisterScalableTarget` is PARAMETERISED by the service
//! namespace, never special-cased by it — including when two namespaces are driven from one
//! endpoint.
//!
//! RULE: `RegisterScalableTarget` applies one capacity-window rule in every service namespace.
//! Re-registering the window a target already carries answers 200 and changes nothing — no
//! capacity moves and no activity is recorded; raising the floor above the capacity the
//! resource holds moves that resource to the floor, records exactly ONE scaling activity whose
//! `Cause` names the bound that was set (the same sentence whatever the namespace), reaches its
//! terminal status with an `EndTime` after its `StartTime`, and leaves the owning service
//! reporting the new capacity. What the namespace selects is the resource-id grammar, the
//! service the resource is resolved and moved in, the capacity noun the activity's text names
//! and the service-linked role the target is scaled through — parameters of the one path, not a
//! path of its own. So both legs of a two-namespace scenario ANSWER, each on its own terms,
//! whichever order they are driven in.
//!
//! The rows differ along what the rule generalises over: which namespaces are paired, the order
//! their legs are driven in, the resource type inside one namespace (a table and a global
//! secondary index), which half of a two-part capacity specification the dimension names, the
//! capacity the resource starts at and the floor it is raised to. Each row also carries a
//! target-tracking policy per leg, the estate the scenario this pins drives the change in, so
//! "exactly one activity" is asserted on a target that has a policy watching it.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::emulator::{resource_id_for, service_linked_role_suffix, Emulator, ACCOUNT};

/// How long a row keeps re-reading for the movement it made to have settled in both legs.
///
/// Generous by design: every leg of the chain is owed by a clock — the activity's own fulfilment
/// span, the capacity's delivery to the owning service, and the tasks that service places for a
/// new count — and the poll stops the instant its condition holds, so the deadline only turns a
/// failure into a failure rather than a hang.
const SETTLE_BUDGET: Duration = Duration::from_secs(60);

/// How long a poll waits before re-reading.
const POLL_EVERY: Duration = Duration::from_millis(200);

/// The status a capacity movement whose change was realised settles in.
const SUCCESSFUL: &str = "Successful";

/// One leg of a row: the dimension its target scales and the words an activity names that
/// dimension's capacity by.
///
/// The nouns are the dimension's own scaling property read as words, the form the model's
/// `DescribeScalingActivities` example carries ("Setting desired count to 1.").
struct Leg {
    dimension: &'static str,
    noun: &'static str,
    /// The predefined metric of that namespace a target-tracking policy on the leg tracks, a
    /// value of the model's `MetricType` enum.
    metric_type: &'static str,
}

/// One row: the legs it drives, in the order it drives them, the capacity each leg's resource
/// starts at, the ceiling the window is registered with and the floor it is then raised to.
struct Row {
    case: &'static str,
    legs: &'static [Leg],
    starting: i64,
    ceiling: i64,
    floor: i64,
}

const ROWS: &[Row] = &[
    Row {
        // The pairing the scenario this pins drives: a DynamoDB table's read capacity and an
        // ECS service's task count, both raised from one to five.
        case: "a dynamodb table's reads then an ecs service's task count",
        legs: &[
            Leg {
                dimension: "dynamodb:table:ReadCapacityUnits",
                noun: "read capacity units",
                metric_type: "DynamoDBReadCapacityUtilization",
            },
            Leg {
                dimension: "ecs:service:DesiredCount",
                noun: "desired count",
                metric_type: "ECSServiceAverageCPUUtilization",
            },
        ],
        starting: 1,
        ceiling: 20,
        floor: 5,
    },
    Row {
        // The same two namespaces in the OTHER order, on the write half of the throughput and
        // from a different starting capacity: neither leg depends on the other having run.
        case: "an ecs service's task count then a dynamodb table's writes",
        legs: &[
            Leg {
                dimension: "ecs:service:DesiredCount",
                noun: "desired count",
                metric_type: "ECSServiceAverageCPUUtilization",
            },
            Leg {
                dimension: "dynamodb:table:WriteCapacityUnits",
                noun: "write capacity units",
                metric_type: "DynamoDBWriteCapacityUtilization",
            },
        ],
        starting: 2,
        ceiling: 9,
        floor: 7,
    },
    Row {
        // Another resource type inside one of the namespaces: the capacity of a global
        // secondary index rather than of the table itself.
        case: "a dynamodb index's reads then an ecs service's task count",
        legs: &[
            Leg {
                dimension: "dynamodb:index:ReadCapacityUnits",
                noun: "read capacity units",
                metric_type: "DynamoDBReadCapacityUtilization",
            },
            Leg {
                dimension: "ecs:service:DesiredCount",
                noun: "desired count",
                metric_type: "ECSServiceAverageCPUUtilization",
            },
        ],
        starting: 1,
        ceiling: 10,
        floor: 3,
    },
];

/// The namespace a dimension belongs to: a scalable dimension "consists of the service
/// namespace, resource type, and scaling property", so it is the first segment.
fn namespace_of(dimension: &str) -> &str {
    dimension
        .split(':')
        .next()
        .unwrap_or_else(|| panic!("case {dimension:?}: expected it to name a namespace"))
}

/// The three identity members every request about a leg's target carries.
fn identity(leg: &Leg) -> Value {
    json!({
        "ServiceNamespace": namespace_of(leg.dimension),
        "ResourceId": resource_id_for(leg.dimension),
        "ScalableDimension": leg.dimension,
    })
}

/// `RegisterScalableTarget` for a leg with the window `(min, max)`, asserting it answered.
async fn register(emulator: &Emulator, leg: &Leg, min: i64, max: i64, case: &str) {
    let mut request = identity(leg);
    request["MinCapacity"] = json!(min);
    request["MaxCapacity"] = json!(max);
    let (status, body) = emulator.call("RegisterScalableTarget", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the {} leg's registration of ({min}, {max}) to answer 200, got \
         {status} {body:?}",
        leg.dimension
    );
    assert!(
        body["ScalableTargetARN"]
            .as_str()
            .is_some_and(|arn| !arn.is_empty()),
        "case {case:?}: expected the {} leg to answer a ScalableTargetARN, got {body:?}",
        leg.dimension
    );
}

/// The one scalable target of a leg, as `DescribeScalableTargets` reports it.
async fn described_target(emulator: &Emulator, leg: &Leg, case: &str) -> Value {
    let mut request = identity(leg);
    let resource_id = request["ResourceId"].clone();
    request["ResourceIds"] = json!([resource_id]);
    request.as_object_mut().expect("an object").remove("ResourceId");
    let (status, body) = emulator.call("DescribeScalableTargets", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalableTargets for the {} leg to answer 200, got \
         {status} {body:?}",
        leg.dimension
    );
    let listed = body["ScalableTargets"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        listed.len(),
        1,
        "case {case:?}: expected exactly one registered target for the {} leg, got {body:?}",
        leg.dimension
    );
    listed[0].clone()
}

/// The scaling activities of a leg's target, as `DescribeScalingActivities` reports them —
/// including the records of decisions that moved no capacity, which is how a client counts
/// everything the ledger holds for the target.
async fn activities(emulator: &Emulator, leg: &Leg, case: &str) -> Vec<Value> {
    let mut request = identity(leg);
    request["IncludeNotScaledActivities"] = json!(true);
    let (status, body) = emulator.call("DescribeScalingActivities", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalingActivities for the {} leg to answer 200, got \
         {status} {body:?}",
        leg.dimension
    );
    body["ScalingActivities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The capacity the service that OWNS a leg's resource reports for it right now, read where a
/// client reads it: `DescribeTable` for a DynamoDB table or index, `DescribeServices` for an
/// ECS service.
async fn realised_capacity(emulator: &Emulator, leg: &Leg, case: &str) -> i64 {
    let resource_id = resource_id_for(leg.dimension);
    match namespace_of(leg.dimension) {
        "dynamodb" => {
            emulator
                .provisioned_capacity(&resource_id, leg.dimension.ends_with("ReadCapacityUnits"))
                .await
        }
        "ecs" => {
            let (cluster, service) = resource_id
                .strip_prefix("service/")
                .and_then(|rest| rest.split_once('/'))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected {resource_id:?} to name a cluster and service")
                });
            emulator.ecs_desired_count(cluster, service).await
        }
        other => panic!("case {case:?}: this suite reads no capacity for the {other:?} namespace"),
    }
}

/// Whether a leg has settled: its resource is at `capacity` in the owning service and its
/// ledger holds exactly one activity, in its terminal status.
async fn settled(emulator: &Emulator, leg: &Leg, capacity: i64, case: &str) -> bool {
    if realised_capacity(emulator, leg, case).await != capacity {
        return false;
    }
    let listed = activities(emulator, leg, case).await;
    listed.len() == 1 && listed[0]["StatusCode"] == json!(SUCCESSFUL)
}

/// Re-read both legs until each has settled at `capacity`, or until the budget is up — so a
/// failing row reports what it last saw rather than parking here.
async fn poll_until_settled(emulator: &Emulator, row: &Row, capacity: i64) {
    let deadline = SystemTime::now() + SETTLE_BUDGET;
    loop {
        let mut all = true;
        for leg in row.legs {
            all &= settled(emulator, leg, capacity, row.case).await;
        }
        if all || SystemTime::now() >= deadline {
            return;
        }
        tokio::time::sleep(POLL_EVERY).await;
    }
}

/// The service-linked role ARN a target of `namespace` is scaled through, spelled from the
/// published name rather than read out of the emulator's own table.
fn service_linked_role_arn(namespace: &str) -> String {
    format!(
        "arn:aws:iam::{ACCOUNT}:role/aws-service-role/{namespace}.application-autoscaling\
         .amazonaws.com/AWSServiceRoleForApplicationAutoScaling_{}",
        service_linked_role_suffix(namespace)
    )
}

/// Put a target-tracking policy on a leg, tracking its namespace's own predefined metric: the
/// estate the bounds change below is made in.
async fn given_policy(emulator: &Emulator, leg: &Leg, case: &str) {
    let mut request = identity(leg);
    request["PolicyName"] = json!(format!("{}-tracker", namespace_of(leg.dimension)));
    request["PolicyType"] = json!("TargetTrackingScaling");
    request["TargetTrackingScalingPolicyConfiguration"] = json!({
        "TargetValue": 50.0,
        "PredefinedMetricSpecification": {"PredefinedMetricType": leg.metric_type},
    });
    let (status, body) = emulator.call("PutScalingPolicy", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutScalingPolicy on the {} leg to answer 200, got {status} \
         {body:?}",
        leg.dimension
    );
}

#[tokio::test]
async fn a_bounds_change_is_parameterised_by_namespace_in_both_legs_of_one_emulator() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::empty();

        // Each leg's resource, where this emulator holds the service that owns it, and the
        // target registered on it inside a window its starting capacity already sits in — so
        // nothing has moved yet.
        for leg in row.legs {
            emulator
                .given_resource(
                    namespace_of(leg.dimension),
                    &resource_id_for(leg.dimension),
                    row.starting,
                )
                .await;
            register(&emulator, leg, row.starting, row.ceiling, case).await;
            given_policy(&emulator, leg, case).await;
        }

        // Each leg reports the window it registered and the service-linked role of its OWN
        // namespace, and the two legs report different roles: the role is a parameter of the
        // namespace.
        let mut roles: Vec<String> = Vec::with_capacity(row.legs.len());
        for leg in row.legs {
            let namespace = namespace_of(leg.dimension);
            let target = described_target(&emulator, leg, case).await;
            assert_eq!(
                (
                    target["MinCapacity"].as_i64(),
                    target["MaxCapacity"].as_i64()
                ),
                (Some(row.starting), Some(row.ceiling)),
                "case {case:?}: expected the {} leg to report the window it registered, got \
                 {target:?}",
                leg.dimension
            );
            let expected_role = service_linked_role_arn(namespace);
            assert_eq!(
                target["RoleARN"],
                json!(expected_role),
                "case {case:?}: expected the {} leg to report {expected_role:?}, got {target:?}",
                leg.dimension
            );
            roles.push(expected_role);
        }
        assert!(
            roles.windows(2).all(|pair| pair[0] != pair[1]),
            "case {case:?}: expected each namespace's own service-linked role, got {roles:?}"
        );

        // The identical window again, on both legs: an idempotent apply that answers and moves
        // nothing at all.
        for leg in row.legs {
            register(&emulator, leg, row.starting, row.ceiling, case).await;
        }
        for leg in row.legs {
            let listed = activities(&emulator, leg, case).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: expected the {} leg's same-bounds apply to record no activity, \
                 got {listed:?}",
                leg.dimension
            );
            let capacity = realised_capacity(&emulator, leg, case).await;
            assert_eq!(
                capacity, row.starting,
                "case {case:?}: expected the {} leg's resource to stay at {}, got {capacity}",
                leg.dimension, row.starting
            );
        }

        // The bounds change itself: the floor raised above the capacity each resource holds,
        // identically on both legs.
        for leg in row.legs {
            register(&emulator, leg, row.floor, row.ceiling, case).await;
        }
        poll_until_settled(&emulator, row, row.floor).await;

        for leg in row.legs {
            let namespace = namespace_of(leg.dimension);
            let listed = activities(&emulator, leg, case).await;
            assert_eq!(
                listed.len(),
                1,
                "case {case:?}: expected exactly one activity for the {} leg's movement, got \
                 {listed:?}",
                leg.dimension
            );
            let activity = &listed[0];
            // The engine-level field is namespace-INDEPENDENT: the bound that was set.
            for (member, want) in [
                ("Cause", json!(format!("minimum capacity was set to {}", row.floor))),
                ("StatusCode", json!(SUCCESSFUL)),
                ("ServiceNamespace", json!(namespace)),
                ("ResourceId", json!(resource_id_for(leg.dimension))),
                ("ScalableDimension", json!(leg.dimension)),
                // The per-namespace fields: the capacity noun of the dimension, and the
                // service that fulfilled the change.
                (
                    "Description",
                    json!(format!("Setting {} to {}.", leg.noun, row.floor)),
                ),
                (
                    "StatusMessage",
                    json!(format!(
                        "Successfully set {} to {}. Change successfully fulfilled by {namespace}.",
                        leg.noun, row.floor
                    )),
                ),
            ] {
                assert_eq!(
                    activity[member], want,
                    "case {case:?}: expected the {} leg's activity to report {member} {want:?}, \
                     got {activity:?}",
                    leg.dimension
                );
            }
            let (start, end) = (activity["StartTime"].as_f64(), activity["EndTime"].as_f64());
            assert!(
                start.is_some() && end > start,
                "case {case:?}: expected the {} leg's settled activity to end after it started, \
                 got {activity:?}",
                leg.dimension
            );

            // And the change landed where a client reads it: in the service that owns the
            // resource, and in the window the target reports.
            let capacity = realised_capacity(&emulator, leg, case).await;
            assert_eq!(
                capacity, row.floor,
                "case {case:?}: expected the {} leg's owning service to report {}, got {capacity}",
                leg.dimension, row.floor
            );
            let target = described_target(&emulator, leg, case).await;
            assert_eq!(
                (
                    target["MinCapacity"].as_i64(),
                    target["MaxCapacity"].as_i64()
                ),
                (Some(row.floor), Some(row.ceiling)),
                "case {case:?}: expected the {} leg to report the raised window, got {target:?}",
                leg.dimension
            );
        }

        // The two legs' activities agree on the engine-level cause and differ exactly where the
        // namespace parameterises them.
        let texts: Vec<(String, String)> = {
            let mut texts = Vec::with_capacity(row.legs.len());
            for leg in row.legs {
                let listed = activities(&emulator, leg, case).await;
                texts.push((
                    listed[0]["Cause"].as_str().unwrap_or_default().to_string(),
                    listed[0]["Description"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                ));
            }
            texts
        };
        assert!(
            texts.windows(2).all(|pair| pair[0].0 == pair[1].0),
            "case {case:?}: expected one namespace-independent Cause across the legs, got {texts:?}"
        );
        assert!(
            texts.windows(2).all(|pair| pair[0].1 != pair[1].1),
            "case {case:?}: expected each leg's Description to name its own capacity noun, got \
             {texts:?}"
        );
    }
}
