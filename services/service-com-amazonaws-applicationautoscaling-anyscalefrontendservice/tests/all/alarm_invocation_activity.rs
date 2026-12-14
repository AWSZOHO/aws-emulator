// SPDX-License-Identifier: CC0-1.0

//! What the activity log holds for the INVOCATION an alarm raises on a scaling policy, end to end
//! over the wire.
//!
//! The rule under test: an invocation of a scaling policy that ISSUES a capacity change is
//! recorded as an activity of its own — described by the fixed text that names the trigger rather
//! than a capacity, caused by the alarm that moved into `ALARM` and the policy its action list
//! named, and TERMINAL from the instant the change is issued (`StatusCode` `Successful` with an
//! `EndTime`) — beside the record of the movement itself, which names the capacity it set and
//! reaches its own terminal status only once the service that OWNS the scaled resource has that
//! capacity in effect. Issuing a capacity change and that capacity being realised are two
//! different things, and the log reports both: the first is this service's own work and is
//! finished when it is done, so a client polling `DescribeScalingActivities` for a terminal status
//! after a policy has moved capacity finds one — even on an estate whose owning service can never
//! realise the capacity, where the movement's own record stays in flight.
//!
//! The rows span what the rule generalises over rather than one recorded call: the POLICY TYPE
//! whose invocation issues the change (a step scaling policy driven by a customer alarm, and a
//! target-tracking policy driven by its own alarms over a published series), the DIRECTION the
//! capacity moves in and the magnitude it moves by, the NAMESPACE the scaled resource lives in
//! (and so the property phrasing the movement is described by), and whether the estate that
//! resource lives on can run what the new capacity asks for at all.
//!
//! The docs the assertions are read off:
//!
//! * `ScalingActivity$Description` ("A simple description of what action the scaling activity
//!   intends to accomplish"), `$Cause` ("A simple description of what caused the scaling activity
//!   to happen"), `$StatusCode` ("Indicates the status of the scaling activity", whose values are
//!   the `ScalingActivityStatusCode` enum `Pending`, `InProgress`, `Successful`, `Overridden`,
//!   `Unfulfilled`, `Failed`) and `$EndTime` ("The Unix timestamp for when the scaling activity
//!   ended")
//!   (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ScalingActivity")`).
//! * `DescribeScalingActivitiesRequest$IncludeNotScaledActivities`, whose `NotScaledReasons` are
//!   "only available when IncludeNotScaledActivities is set to true" — the member an invocation
//!   that issued a change carries none of, so its record is reported in the default view.
//! * `PutMetricAlarmInput$AlarmActions`: "The actions to execute when this alarm transitions to
//!   the ALARM state from any other state", which is what wires each row's alarm to its policy.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::emulator::{
    alarm_triggered_cause, is_invocation_record, resource_id_for, Emulator, PolicyAlarm,
    NOT_SCALED_DESCRIPTION,
};

/// The terminal status the invocation's own record carries.
const SUCCESSFUL: &str = "Successful";
/// The status a movement carries until the owning service has its capacity in effect.
const IN_PROGRESS: &str = "InProgress";

/// How long a row polls for what the clock performs: well past the quarter-second the in-process
/// clock waits between passes and the span a movement is given, with generous room for a loaded
/// machine. Nothing in the emulator sleeps for it.
const POLL_FOR: Duration = Duration::from_secs(40);

/// How long a poll sleeps between reads.
const POLL_EVERY: Duration = Duration::from_millis(100);

/// The metric the rows' alarms watch. A customer namespace, so a datapoint for it is published
/// the way a client publishes one.
const METRIC_NAMESPACE: &str = "Emulator/AlarmInvocation";
/// The metric a step row's alarm watches inside it.
const STEP_METRIC_NAME: &str = "Load";
/// The metric a target-tracking row's policy tracks inside it.
const TRACKED_METRIC_NAME: &str = "Utilisation";
/// The statistic that policy folds the series with.
const TRACKED_STATISTIC: &str = "Average";
/// The value a target-tracking row holds its metric at, so the capacity its control loop asks for
/// is `capacity * measured / TRACKED_TARGET_VALUE`.
const TRACKED_TARGET_VALUE: f64 = 50.0;
/// How many closed one-minute windows a target-tracking row publishes its series into, so every
/// window the policy's alarms grade carries the reading.
const TRACKED_WINDOWS: i64 = 15;
/// The threshold a step row's adjustment interval is measured from.
const THRESHOLD: f64 = 50.0;
/// The value a step row publishes nothing for: its alarm is driven into `ALARM` directly, which is
/// how a client breaches one without a datapoint.
const STEP_POLICY: &str = "invoked";
/// See [`STEP_POLICY`].
const TRACKING_POLICY: &str = "tracker";

/// The ECS cluster an `ecs` row's service runs in, and the service it scales.
const CLUSTER: &str = "invocations";
/// See [`CLUSTER`].
const SERVICE: &str = "web";

/// What drives a row's invocation.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Invoked {
    /// A step scaling policy, invoked by a customer alarm driven into `ALARM`. The adjustment is
    /// read as `ChangeInCapacity`, and `above` says whether the step covers the interval above
    /// the threshold, which is the side its alarm breaches on.
    Step { adjustment: i64, above: bool },
    /// A target-tracking policy, invoked by one of the alarms it minted itself once the series it
    /// tracks is published at `measured`.
    Tracking { measured: f64 },
}

/// One invocation to pin.
struct Row {
    case: &'static str,
    /// The dimension the target is registered on, which decides the namespace the resource lives
    /// in and the property phrasing its movements are described by.
    dimension: &'static str,
    /// Whether the estate the resource lives on can RUN what the capacity asks for — for `ecs`,
    /// whether its cluster has a container instance to place the tasks on. A row whose cluster has
    /// none is short of the tasks its count asks for for ever, so its MOVEMENT never ends, which
    /// is the estate the invocation's own record has to be terminal on all the same.
    runs_work: bool,
    /// What drives the invocation.
    invoked: Invoked,
    /// The capacity the resource holds going in, inside the registered window.
    starting: i64,
    /// The window the target is registered with.
    window: (i64, i64),
    /// The capacity the invocation lands on.
    landed: i64,
    /// The scaling property the movement's `Description` names.
    property: &'static str,
}

/// The rows differ along the policy type, the direction and magnitude of the change, the
/// namespace of the scaled resource and whether its estate can run the work the capacity asks
/// for.
const CATALOG: &[Row] = &[
    // A step scale out on a cluster that can place the tasks: both records settle.
    Row {
        case: "a step scale out on an ECS cluster with capacity",
        dimension: "ecs:service:DesiredCount",
        runs_work: true,
        invoked: Invoked::Step {
            adjustment: 4,
            above: true,
        },
        starting: 2,
        window: (1, 20),
        landed: 6,
        property: "desired count",
    },
    // The estate of the recorded scenario: a cluster with no container instance, where the EC2
    // launch type has nowhere to run a task, so the movement never ends — and the invocation's
    // own record is `Successful` regardless.
    Row {
        case: "a step scale out on an ECS cluster with no container instance",
        dimension: "ecs:service:DesiredCount",
        runs_work: false,
        invoked: Invoked::Step {
            adjustment: 6,
            above: true,
        },
        starting: 2,
        window: (1, 20),
        landed: 8,
        property: "desired count",
    },
    // The same estate in the other direction, by another magnitude.
    Row {
        case: "a step scale in on an ECS cluster with no container instance",
        dimension: "ecs:service:DesiredCount",
        runs_work: false,
        invoked: Invoked::Step {
            adjustment: -3,
            above: false,
        },
        starting: 6,
        window: (1, 20),
        landed: 3,
        property: "desired count",
    },
    // Another namespace, whose activities name another property: the rule is about the
    // invocation and not about what was scaled.
    Row {
        case: "a step scale out of a DynamoDB table's read capacity",
        dimension: "dynamodb:table:ReadCapacityUnits",
        runs_work: true,
        invoked: Invoked::Step {
            adjustment: 4,
            above: true,
        },
        starting: 2,
        window: (1, 20),
        landed: 6,
        property: "read capacity units",
    },
    // The other policy TYPE, whose own control loop decides the capacity: 2 * 150 / 50 = 6, on
    // the estate that can never realise it.
    Row {
        case: "a target-tracking scale out on an ECS cluster with no container instance",
        dimension: "ecs:service:DesiredCount",
        runs_work: false,
        invoked: Invoked::Tracking { measured: 150.0 },
        starting: 2,
        window: (1, 20),
        landed: 6,
        property: "desired count",
    },
    // And the same policy type on a cluster that can place the tasks: 3 * 90 / 50 = 5.4, taken
    // up to 6.
    Row {
        case: "a target-tracking scale out on an ECS cluster with capacity",
        dimension: "ecs:service:DesiredCount",
        runs_work: true,
        invoked: Invoked::Tracking { measured: 90.0 },
        starting: 3,
        window: (1, 20),
        landed: 6,
        property: "desired count",
    },
];

#[tokio::test]
async fn an_invocation_that_issued_a_capacity_change_records_a_successful_activity() {
    for row in CATALOG {
        drive(row).await;
    }
}

/// Drive ONE row end to end and assert the rule on it.
async fn drive(row: &Row) {
    let case = row.case;
    let emulator = Emulator::empty();
    let resource_id = given_resource(&emulator, row).await;
    let target = json!({
        "ServiceNamespace": namespace_of(row.dimension),
        "ResourceId": resource_id,
        "ScalableDimension": row.dimension,
    });
    register(&emulator, &target, row).await;
    let alarm = given_invoked_policy(&emulator, &target, row).await;

    // The capacity really moved, read in the service that OWNS the scaled resource.
    let moved = awaited_capacity(&emulator, row, &resource_id).await;
    assert_eq!(
        moved, row.landed,
        "case {case:?}: expected the invocation to move the capacity to {}, got {moved} \
         (activities {:?})",
        row.landed,
        activities(&emulator, &target, case).await
    );

    // The log a client reads by default — without asking for not-scaled activities — holds the
    // pair the invocation left: the movement's own record, newest, and the record of the
    // invocation that performed it.
    let listed = awaited_activities(&emulator, &target, 2, case).await;
    let movements: Vec<&Value> = listed
        .iter()
        .filter(|activity| !is_invocation_record(activity))
        .collect();
    let invocations: Vec<&Value> = listed
        .iter()
        .filter(|activity| is_invocation_record(activity))
        .collect();
    assert_eq!(
        (movements.len(), invocations.len()),
        (1, 1),
        "case {case:?}: expected the one movement and the one invocation that performed it, got \
         {listed:?}"
    );
    assert_eq!(
        listed[0]["ActivityId"], movements[0]["ActivityId"],
        "case {case:?}: expected the movement to be the newest record of the pair, got {listed:?}"
    );

    // The movement names the capacity it set.
    let expected_description = format!("Setting {} to {}.", row.property, row.landed);
    assert_eq!(
        movements[0]["Description"],
        json!(expected_description),
        "case {case:?}: expected the movement's Description {expected_description:?}, got {:?}",
        movements[0]
    );

    // The invocation's own record names the trigger instead, and is TERMINAL: `Successful`, with
    // an `EndTime` at or after the instant it started, and no `NotScaledReasons` — so it is a
    // record of the default view rather than one a caller has to ask for.
    let invocation = invocations[0];
    assert_eq!(
        invocation["Description"],
        json!(NOT_SCALED_DESCRIPTION),
        "case {case:?}: expected the invocation to be described by the trigger, got {invocation:?}"
    );
    assert_eq!(
        invocation["StatusCode"],
        json!(SUCCESSFUL),
        "case {case:?}: expected the invocation that issued the change to report {SUCCESSFUL}, \
         got {invocation:?}"
    );
    let started = invocation["StartTime"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected the invocation to carry a StartTime, got {invocation:?}")
    });
    let ended = invocation["EndTime"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected the invocation to carry an EndTime, got {invocation:?}")
    });
    assert!(
        ended >= started,
        "case {case:?}: expected EndTime {ended} at or after StartTime {started}, got \
         {invocation:?}"
    );
    assert_eq!(
        invocation["NotScaledReasons"],
        Value::Null,
        "case {case:?}: expected an invocation that issued a change to carry no NotScaledReasons, \
         got {invocation:?}"
    );

    // Both records name the alarm that fired and the policy it invoked, which is what attributes
    // the pair to one trigger.
    let cause = invocation["Cause"].as_str().unwrap_or_default().to_string();
    match &alarm {
        Some(alarm_name) => assert_eq!(
            cause,
            alarm_triggered_cause(alarm_name, STEP_POLICY),
            "case {case:?}: expected the invocation's Cause to name the alarm and the policy, \
             got {cause:?}"
        ),
        None => assert!(
            cause.contains("TargetTracking") && cause.contains(TRACKING_POLICY),
            "case {case:?}: expected the invocation's Cause to name the policy's own alarm and \
             the policy, got {cause:?}"
        ),
    }
    assert_eq!(
        movements[0]["Cause"], invocation["Cause"],
        "case {case:?}: expected both records of one invocation to carry its cause, got {listed:?}"
    );

    if !row.runs_work {
        // The estate has nowhere to run what the new capacity asks for, so the owning service
        // never realises it and the MOVEMENT is still in flight with no `EndTime` — while the
        // invocation that issued the change is terminal all the same, which is the answer a
        // client polling for a terminal status gets.
        assert_eq!(
            movements[0]["StatusCode"],
            json!(IN_PROGRESS),
            "case {case:?}: expected a movement the owning service cannot realise to stay \
             {IN_PROGRESS}, got {:?}",
            movements[0]
        );
        assert_eq!(
            movements[0]["EndTime"],
            Value::Null,
            "case {case:?}: expected a movement that has not ended to carry no EndTime, got {:?}",
            movements[0]
        );
    }
    let successful = listed
        .iter()
        .filter(|activity| activity["StatusCode"] == json!(SUCCESSFUL))
        .count();
    assert!(
        successful >= 1,
        "case {case:?}: expected the log of a policy that moved capacity to hold a {SUCCESSFUL} \
         activity, got {listed:?}"
    );
}

/// The namespace a dimension's resource lives in.
fn namespace_of(dimension: &str) -> &str {
    dimension.split(':').next().unwrap_or_default()
}

/// Create the resource the row scales, and answer the `ResourceId` its scalable target names it
/// by: an ECS service in a cluster with or without a container instance, or the resource the
/// shared harness creates for the row's namespace.
async fn given_resource(emulator: &Emulator, row: &Row) -> String {
    if namespace_of(row.dimension) != "ecs" {
        let resource_id = resource_id_for(row.dimension);
        emulator
            .given_resource(namespace_of(row.dimension), &resource_id, row.starting)
            .await;
        return resource_id;
    }
    if row.runs_work {
        emulator
            .given_ecs_service(CLUSTER, SERVICE, row.starting)
            .await
    } else {
        emulator
            .given_ecs_service_without_capacity(CLUSTER, SERVICE, row.starting)
            .await
    }
}

/// Register the row's scalable target with its window.
async fn register(emulator: &Emulator, target: &Value, row: &Row) {
    let case = row.case;
    let mut request = target.clone();
    request["MinCapacity"] = json!(row.window.0);
    request["MaxCapacity"] = json!(row.window.1);
    let (status, body) = emulator.call("RegisterScalableTarget", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
    );
    let listed = activities(emulator, target, case).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: expected a registration inside the window to record nothing, got {listed:?}"
    );
}

/// Put the row's policy and raise the invocation: a customer alarm driven into `ALARM` for a step
/// row (answered as its name), and the published series a target-tracking row's own alarms grade.
async fn given_invoked_policy(emulator: &Emulator, target: &Value, row: &Row) -> Option<String> {
    let case = row.case;
    let mut request = target.clone();
    match row.invoked {
        Invoked::Step { adjustment, above } => {
            let mut step = json!({"ScalingAdjustment": adjustment});
            // "If the metric value is above the breach threshold, the lower bound is inclusive
            // […] Otherwise, it's exclusive" (`StepAdjustment$MetricIntervalLowerBound`), so the
            // step of a breach above the threshold is the interval that opens at it.
            if above {
                step["MetricIntervalLowerBound"] = json!(0);
            } else {
                step["MetricIntervalUpperBound"] = json!(0);
            }
            request["PolicyName"] = json!(STEP_POLICY);
            request["PolicyType"] = json!("StepScaling");
            request["StepScalingPolicyConfiguration"] = json!({
                "AdjustmentType": "ChangeInCapacity",
                // Nothing here is decided twice, so the wait a previous activity is given is
                // named rather than left to its default.
                "Cooldown": 0,
                "StepAdjustments": [step],
            });
            let policy_arn = put_policy(emulator, request, case).await;
            let alarm_name = format!("{}-alarm", row.case.replace(' ', "-"));
            emulator
                .given_policy_alarm(&PolicyAlarm {
                    name: &alarm_name,
                    policy_arn: &policy_arn,
                    metric_namespace: METRIC_NAMESPACE,
                    metric_name: STEP_METRIC_NAME,
                    threshold: THRESHOLD,
                    comparison_operator: if above {
                        "GreaterThanThreshold"
                    } else {
                        "LessThanThreshold"
                    },
                })
                .await;
            emulator.set_alarm_state(&alarm_name, "ALARM").await;
            Some(alarm_name)
        }
        Invoked::Tracking { measured } => {
            request["PolicyName"] = json!(TRACKING_POLICY);
            request["PolicyType"] = json!("TargetTrackingScaling");
            request["TargetTrackingScalingPolicyConfiguration"] = json!({
                "TargetValue": TRACKED_TARGET_VALUE,
                "ScaleOutCooldown": 0,
                "ScaleInCooldown": 0,
                "CustomizedMetricSpecification": {
                    "Namespace": METRIC_NAMESPACE,
                    "MetricName": TRACKED_METRIC_NAME,
                    "Dimensions": [{"Name": "ServiceName", "Value": SERVICE}],
                    "Statistic": TRACKED_STATISTIC,
                },
            });
            put_policy(emulator, request, case).await;
            publish_tracked_load(emulator, measured, case).await;
            None
        }
    }
}

/// Put one scaling policy and answer the `PolicyARN` an alarm invokes it by.
async fn put_policy(emulator: &Emulator, request: Value, case: &str) -> String {
    let (status, body) = emulator.call("PutScalingPolicy", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutScalingPolicy to answer 200, got {status} {body:?}"
    );
    body["PolicyARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a PolicyARN, got {body:?}"))
        .to_string()
}

/// Publish the tracked series into every closed window a target-tracking policy's alarms grade,
/// and into the window the clock is still in, the way a client publishes it.
async fn publish_tracked_load(emulator: &Emulator, measured: f64, case: &str) {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    // A metric is aggregated into periods anchored at multiples of the period and an alarm grades
    // the periods that are COMPLETE, so each datapoint is stamped inside a closed window.
    let period = 60.0;
    let data: Vec<Value> = (0..=TRACKED_WINDOWS)
        .map(|index| {
            json!({
                "MetricName": TRACKED_METRIC_NAME,
                "Dimensions": [{"Name": "ServiceName", "Value": SERVICE}],
                "Timestamp": ((now / period).floor() - index as f64) * period + period / 2.0,
                "Value": measured,
            })
        })
        .collect();
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricData",
            json!({"Namespace": METRIC_NAMESPACE, "MetricData": data}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricData to answer 200, got {status} {body:?}"
    );
}

/// The capacity the service that OWNS the row's resource reports for it.
async fn owned_capacity(emulator: &Emulator, row: &Row, resource_id: &str) -> i64 {
    match namespace_of(row.dimension) {
        "ecs" => emulator.ecs_desired_count(CLUSTER, SERVICE).await,
        _ => emulator.provisioned_capacity(resource_id, true).await,
    }
}

/// Poll until that capacity reaches the one the row lands on, answering what it last read.
///
/// The wait is on that CONDITION — the clock performs the invocation at an instant of its own and
/// nothing in the emulator sleeps for it — bounded by [`POLL_FOR`] so a failure is a failure
/// rather than a hang.
async fn awaited_capacity(emulator: &Emulator, row: &Row, resource_id: &str) -> i64 {
    let deadline = Instant::now() + POLL_FOR;
    let mut last = owned_capacity(emulator, row, resource_id).await;
    while last != row.landed && Instant::now() < deadline {
        tokio::time::sleep(POLL_EVERY).await;
        last = owned_capacity(emulator, row, resource_id).await;
    }
    last
}

/// Poll until the log holds at least `wanted` activities of `target`, and answer what it holds.
async fn awaited_activities(
    emulator: &Emulator,
    target: &Value,
    wanted: usize,
    case: &str,
) -> Vec<Value> {
    let deadline = Instant::now() + POLL_FOR;
    let mut listed = activities(emulator, target, case).await;
    while listed.len() < wanted && Instant::now() < deadline {
        tokio::time::sleep(POLL_EVERY).await;
        listed = activities(emulator, target, case).await;
    }
    listed
}

/// The scaling activities of `target`, newest first, as a client reads them by default.
async fn activities(emulator: &Emulator, target: &Value, case: &str) -> Vec<Value> {
    let (status, body) = emulator
        .call("DescribeScalingActivities", target.clone())
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalingActivities to answer 200, got {status} {body:?}"
    );
    body["ScalingActivities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}
