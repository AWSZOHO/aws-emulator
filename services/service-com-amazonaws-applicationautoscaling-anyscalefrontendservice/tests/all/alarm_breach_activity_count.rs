// SPDX-License-Identifier: CC0-1.0

//! HOW MANY scaling activities a client COUNTS for ONE alarm-triggered policy execution, and
//! what the one record it counts reports once that execution has settled.
//!
//! The rule under test: **one invocation of a step scaling policy by an alarm that moves the
//! capacity of its scalable target leaves exactly ONE scaling activity in that target's log —
//! the movement's own record — and that record is the one that SETTLES**: it reaches
//! `StatusCode` `Successful` with an `EndTime` after its `StartTime`, a `Description` naming
//! the capacity it set, a `Cause` naming the alarm and the policy, and a `StatusMessage`
//! reporting that capacity as fulfilled by the service that owns the scaled resource. The
//! fixed text that names the TRIGGER instead of a capacity belongs to a decision that moved
//! nothing — the record carrying `NotScaledReasons`, "only available when
//! IncludeNotScaledActivities is set to true" — so a delivered movement leaves no terminal
//! record of that shape beside its own, in either view of the log.
//!
//! Why the count and not only the wording: a client counts the records a policy's executions
//! left to learn how many times that policy fired (how a held cooldown is asserted, or how
//! alerting off scaling frequency is driven), so a second terminal record for one invocation
//! is read as a second firing. These suites therefore read the log the way such a client does
//! — poll until every record it holds is terminal, then COUNT — rather than filtering the
//! records by what they are described as.
//!
//! What they cover that the sibling suites do not: `crate::one_activity_per_movement` and
//! `crate::one_activity_per_scaling_decision` count the records of a breach forced with
//! `SetAlarmState` while the movement may still be in flight, and
//! `crate::published_breach_execution` reads a datapoint-driven breach but counts only the
//! records that are not described by the trigger. Here the count is over EVERY record a
//! settled execution left, on both drives.
//!
//! The rows differ along what the rule generalises over: how the alarm is driven into `ALARM`
//! (a datapoint published with `PutMetricData`, or the state forced with `SetAlarmState`), the
//! direction the capacity moves, and whether the capacity the step asked for lands inside the
//! registered window or is held at either bound — including the floor of zero, where the
//! capacity the movement names is nothing at all.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::emulator::{alarm_triggered_cause, Emulator, PolicyAlarm, NOT_SCALED_DESCRIPTION};

/// How long a row waits for the capacity its breach asks for and for the record of that
/// movement to settle, and how often it looks.
///
/// Nothing in the emulator sleeps for either: the poll is the TEST waiting for the evaluation
/// the clock owes a published datapoint, for the policy execution that follows it and for the
/// movement to be fulfilled by the service that owns the resource — so a row whose movement
/// never happens fails on what it last read. Generous: an alarm grades a period only once that
/// period has CLOSED, so the verdict a just-published datapoint decides is at most a period and
/// one evaluation away.
const CLOCK_WAIT: Duration = Duration::from_secs(90);
/// See [`CLOCK_WAIT`].
const CLOCK_POLL: Duration = Duration::from_millis(100);

/// How long a row keeps WATCHING a settled log, so a second record a later pass of the clock
/// writes is caught rather than missed by a single look. Several of the clock's own passes
/// wide.
const WATCH_FOR: Duration = Duration::from_secs(3);

/// The namespace an `ecs:service:DesiredCount` target is registered in.
const NAMESPACE: &str = "ecs";

/// The dimension every row scales: "ecs:service:DesiredCount - The task count of an ECS
/// service" (`RegisterScalableTarget$ScalableDimension`).
const DIMENSION: &str = "ecs:service:DesiredCount";

/// The capacity noun an activity of that dimension is described by, the scaling property of
/// the dimension read as words — the wording the model's own `DescribeScalingActivities`
/// example carries ("Setting desired count to 1.").
const NOUN: &str = "desired count";

/// The metric namespace the rows' alarms watch. A CUSTOMER namespace, so every datapoint a row
/// publishes goes over the wire exactly as a client's does.
const METRIC_NAMESPACE: &str = "Emulator/AlarmBreachActivityCount";

/// The metric inside it the rows' alarms watch.
const METRIC_NAME: &str = "Load";

/// The threshold every row's alarm carries, and the value a step adjustment's interval is
/// measured from.
const THRESHOLD: f64 = 50.0;

/// The name every row's policy is put under.
const POLICY_NAME: &str = "one-firing";

/// The cluster and the service every row scales.
const CLUSTER: &str = "counted";
/// See [`CLUSTER`].
const SERVICE: &str = "web";

/// The terminal status a delivered movement settles in.
const SUCCESSFUL: &str = "Successful";

/// HOW the row's alarm is driven into `ALARM`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Drive {
    /// A datapoint published the way a client publishes one — `PutMetricData` with no
    /// `Timestamp`, so it is stamped at the instant of the call ("If you do not specify a time
    /// stamp, the time stamp of the data point is the time that `PutMetricData` was called",
    /// `smithy_query(query="doc",shape="MetricDatum",member="Timestamp")`) — which the alarm
    /// then grades into `ALARM` itself.
    PublishedDatapoint,
    /// The alarm state forced with `SetAlarmState`, which is how a client breaches an alarm
    /// without publishing anything for it.
    ForcedState,
}

/// One alarm-triggered execution to count the records of.
struct Row {
    case: &'static str,
    drive: Drive,
    /// The `desiredCount` the ECS service is created with, inside the registered window.
    starting: i64,
    /// The `MinCapacity`/`MaxCapacity` the target is registered with.
    window: (i64, i64),
    /// The `ScalingAdjustment` of the policy's single step, read as `ChangeInCapacity`.
    adjustment: i64,
    /// Whether the step covers the interval ABOVE the threshold (its lower bound is zero)
    /// rather than the one below it, which is also the side the alarm's comparison breaches on.
    above: bool,
    /// The alarm's `Period`, in seconds — only read by a row whose breach is published.
    period: i64,
    /// The value the row publishes for the metric, likewise.
    value: f64,
    /// Where the capacity lands: the adjustment applied to `starting` and clamped into
    /// `window`.
    landed: i64,
}

/// The rows: two drives, both directions, and a landing inside the window as well as one at
/// each bound — the floor included, where the capacity set is zero.
const CATALOG: &[Row] = &[
    // A scale in to a floor of zero, asked for by a datapoint below the alarm's threshold:
    // the capacity the one record names is nothing at all.
    Row {
        case: "a published breach scaling in to a zero floor",
        drive: Drive::PublishedDatapoint,
        starting: 1,
        window: (0, 4),
        adjustment: -1,
        above: false,
        period: 10,
        value: 10.0,
        landed: 0,
    },
    // The other direction on the same drive, landing inside the window.
    Row {
        case: "a published breach scaling out inside the window",
        drive: Drive::PublishedDatapoint,
        starting: 2,
        window: (1, 10),
        adjustment: 3,
        above: true,
        period: 10,
        value: THRESHOLD + 25.0,
        landed: 5,
    },
    // The forced drive, with the step asking past the registered ceiling: the movement is
    // performed AT the ceiling and is still one record.
    Row {
        case: "a forced breach scaling out held at the ceiling",
        drive: Drive::ForcedState,
        starting: 3,
        window: (1, 5),
        adjustment: 7,
        above: true,
        period: 60,
        value: THRESHOLD + 1.0,
        landed: 5,
    },
    // And the mirror of it, held at a floor the capacity is above.
    Row {
        case: "a forced breach scaling in held at the floor",
        drive: Drive::ForcedState,
        starting: 6,
        window: (4, 10),
        adjustment: -10,
        above: false,
        period: 60,
        value: 1.0,
        landed: 4,
    },
];

/// The three identity members of the row's scalable target.
fn target(resource_id: &str) -> Value {
    json!({
        "ServiceNamespace": NAMESPACE,
        "ResourceId": resource_id,
        "ScalableDimension": DIMENSION,
    })
}

/// The scaling activities of the row's target, newest first, in the view
/// `include_not_scaled` asks for.
async fn activities(
    emulator: &Emulator,
    resource_id: &str,
    include_not_scaled: bool,
    case: &str,
) -> Vec<Value> {
    let mut request = target(resource_id);
    request["IncludeNotScaledActivities"] = json!(include_not_scaled);
    let (status, body) = emulator.call("DescribeScalingActivities", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalingActivities to answer 200, got {status} {body:?}"
    );
    body["ScalingActivities"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a ScalingActivities list, got {body:?}"))
        .clone()
}

/// Whether every record of `listed` has reached a terminal status, which is the predicate a
/// client that counts a policy's firings waits on: a log it has read to the end.
fn all_settled(listed: &[Value]) -> bool {
    !listed.is_empty()
        && listed
            .iter()
            .all(|activity| activity["StatusCode"] != json!("InProgress"))
}

/// Register the row's target with its window.
async fn register(emulator: &Emulator, row: &Row, resource_id: &str) {
    let case = row.case;
    let mut request = target(resource_id);
    request["MinCapacity"] = json!(row.window.0);
    request["MaxCapacity"] = json!(row.window.1);
    let (status, body) = emulator.call("RegisterScalableTarget", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
    );
}

/// Put the row's one-step `StepScaling` policy and answer the `PolicyARN` an alarm executes.
async fn put_policy(emulator: &Emulator, row: &Row, resource_id: &str) -> String {
    let case = row.case;
    // "If the metric value is above the breach threshold, the lower bound is inclusive […]
    // Otherwise, it's exclusive" (`StepAdjustment$MetricIntervalLowerBound`), so a breach above
    // the threshold is covered by the interval that opens at it and one below by the interval
    // that closes there.
    let mut step = json!({"ScalingAdjustment": row.adjustment});
    if row.above {
        step["MetricIntervalLowerBound"] = json!(0);
    } else {
        step["MetricIntervalUpperBound"] = json!(0);
    }
    let mut request = target(resource_id);
    request["PolicyName"] = json!(POLICY_NAME);
    request["PolicyType"] = json!("StepScaling");
    request["StepScalingPolicyConfiguration"] = json!({
        "AdjustmentType": "ChangeInCapacity",
        "MetricAggregationType": "Maximum",
        // No row breaches twice, so the wait a previous activity is given does not come into
        // it; it is named rather than defaulted so each row states it.
        "Cooldown": 0,
        "StepAdjustments": [step],
    });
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

/// Wire an alarm to `policy_arn`, breach it the way the row's drive says, and answer the
/// alarm's name.
async fn breach(emulator: &Emulator, row: &Row, policy_arn: &str) -> String {
    let case = row.case;
    let alarm_name = format!("{}-alarm", case.replace(' ', "-"));
    let comparison_operator = if row.above {
        "GreaterThanThreshold"
    } else {
        "LessThanThreshold"
    };
    match row.drive {
        Drive::ForcedState => {
            emulator
                .given_policy_alarm(&PolicyAlarm {
                    name: &alarm_name,
                    policy_arn,
                    metric_namespace: METRIC_NAMESPACE,
                    metric_name: METRIC_NAME,
                    threshold: THRESHOLD,
                    comparison_operator,
                })
                .await;
            emulator.set_alarm_state(&alarm_name, "ALARM").await;
        }
        Drive::PublishedDatapoint => {
            let (status, body) = emulator
                .call_cloudwatch(
                    "PutMetricAlarm",
                    json!({
                        "AlarmName": alarm_name,
                        "Namespace": METRIC_NAMESPACE,
                        "MetricName": METRIC_NAME,
                        "Dimensions": [{"Name": "ServiceName", "Value": SERVICE}],
                        "Statistic": "Maximum",
                        "Period": row.period,
                        "EvaluationPeriods": 1,
                        "DatapointsToAlarm": 1,
                        "Threshold": THRESHOLD,
                        "ComparisonOperator": comparison_operator,
                        // Nothing but a graded breaching datapoint can put this alarm in
                        // ALARM, so the execution the row counts the records of is one a
                        // measurement really asked for.
                        "TreatMissingData": "notBreaching",
                        "AlarmActions": [policy_arn],
                    }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected PutMetricAlarm to answer 200, got {status} {body:?}"
            );
            let (status, body) = emulator
                .call_cloudwatch(
                    "PutMetricData",
                    json!({
                        "Namespace": METRIC_NAMESPACE,
                        "MetricData": [{
                            "MetricName": METRIC_NAME,
                            "Dimensions": [{"Name": "ServiceName", "Value": SERVICE}],
                            "Value": row.value,
                        }],
                    }),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected PutMetricData to answer 200, got {status} {body:?}"
            );
        }
    }
    alarm_name
}

/// Poll until the ECS service reports `expected` as its `desiredCount`, answering what it last
/// read — the capacity read back from the service that OWNS the scaled resource.
async fn awaited_desired_count(emulator: &Emulator, expected: i64) -> i64 {
    let deadline = Instant::now() + CLOCK_WAIT;
    let mut last = emulator.ecs_desired_count(CLUSTER, SERVICE).await;
    while last != expected && Instant::now() < deadline {
        tokio::time::sleep(CLOCK_POLL).await;
        last = emulator.ecs_desired_count(CLUSTER, SERVICE).await;
    }
    last
}

/// Poll until every record the log holds has settled, answering what it last read.
async fn awaited_settled_activities(
    emulator: &Emulator,
    resource_id: &str,
    case: &str,
) -> Vec<Value> {
    let deadline = Instant::now() + CLOCK_WAIT;
    let mut listed = activities(emulator, resource_id, false, case).await;
    while !all_settled(&listed) && Instant::now() < deadline {
        tokio::time::sleep(CLOCK_POLL).await;
        listed = activities(emulator, resource_id, false, case).await;
    }
    listed
}

/// Drive ONE row end to end and assert the rule on it.
async fn one_breach_leaves_one_settled_activity(row: &Row) {
    let case = row.case;
    let emulator = Emulator::empty();
    let resource_id = emulator
        .given_ecs_service(CLUSTER, SERVICE, row.starting)
        .await;
    register(&emulator, row, &resource_id).await;
    let policy_arn = put_policy(&emulator, row, &resource_id).await;

    // Nothing has been decided yet: the log is empty until the alarm invokes the policy.
    let before = activities(&emulator, &resource_id, true, case).await;
    assert!(
        before.is_empty(),
        "case {case:?}: expected no activity before the alarm breached, got {before:?}"
    );

    let alarm_name = breach(&emulator, row, &policy_arn).await;

    // The capacity really moved, as the service that owns the resource reports it.
    let moved = awaited_desired_count(&emulator, row.landed).await;
    assert_eq!(
        moved, row.landed,
        "case {case:?}: expected the ECS desiredCount to reach {}, got {moved}",
        row.landed
    );

    // Read the way a client that counts a policy's firings reads it: wait for every record to
    // be terminal, then count.
    let listed = awaited_settled_activities(&emulator, &resource_id, case).await;
    assert!(
        all_settled(&listed),
        "case {case:?}: expected every record of the one invocation to settle, got {listed:?}"
    );
    assert_eq!(
        listed.len(),
        1,
        "case {case:?}: expected the one invocation to leave 1 settled activity, got {listed:?}"
    );

    let activity = &listed[0];
    let expected_description = format!("Setting {NOUN} to {}.", row.landed);
    assert_eq!(
        activity["Description"],
        json!(expected_description),
        "case {case:?}: expected Description {expected_description:?}, got {activity:?}"
    );
    assert_ne!(
        activity["Description"],
        json!(NOT_SCALED_DESCRIPTION),
        "case {case:?}: expected the delivered movement to be described by the capacity it set \
         rather than by the trigger, got {activity:?}"
    );
    let expected_cause = alarm_triggered_cause(&alarm_name, POLICY_NAME);
    assert_eq!(
        activity["Cause"],
        json!(expected_cause),
        "case {case:?}: expected Cause {expected_cause:?}, got {activity:?}"
    );
    assert_eq!(
        activity["StatusCode"],
        json!(SUCCESSFUL),
        "case {case:?}: expected the settled movement to report {SUCCESSFUL}, got {activity:?}"
    );
    let expected_message = format!(
        "Successfully set {NOUN} to {}. Change successfully fulfilled by {NAMESPACE}.",
        row.landed
    );
    assert_eq!(
        activity["StatusMessage"],
        json!(expected_message),
        "case {case:?}: expected StatusMessage {expected_message:?}, got {activity:?}"
    );
    assert_eq!(
        activity["NotScaledReasons"],
        Value::Null,
        "case {case:?}: expected a delivered movement to carry no NotScaledReasons, \
         got {activity:?}"
    );
    // A settled record spans the fulfilment of the capacity it set, so its end is strictly
    // after its start: the two instants are the window a client reads a firing's duration from.
    let start_time = activity["StartTime"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected a numeric StartTime, got {activity:?}")
    });
    let end_time = activity["EndTime"].as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected a settled movement to carry an EndTime, got {activity:?}")
    });
    assert!(
        end_time > start_time,
        "case {case:?}: expected EndTime {end_time} to be after StartTime {start_time}, \
         got {activity:?}"
    );

    // And it STAYS the one record, in either view of the log, while the alarm goes on standing
    // in `ALARM`: the record describing the trigger belongs to a decision that moved nothing,
    // so a delivered movement leaves none beside its own.
    let deadline = Instant::now() + WATCH_FOR;
    loop {
        for include_not_scaled in [false, true] {
            let held = activities(&emulator, &resource_id, include_not_scaled, case).await;
            assert_eq!(
                held.len(),
                1,
                "case {case:?}: expected the one record to stay the only one with \
                 IncludeNotScaledActivities {include_not_scaled}, got {held:?}"
            );
            assert_eq!(
                held[0]["ActivityId"], activity["ActivityId"],
                "case {case:?}: expected the same activity rather than a second one with \
                 IncludeNotScaledActivities {include_not_scaled}, got {held:?}"
            );
        }
        if Instant::now() >= deadline {
            break;
        }
        tokio::time::sleep(CLOCK_POLL).await;
    }
}

#[tokio::test]
async fn one_published_breach_leaves_one_settled_scaling_activity() {
    for row in CATALOG
        .iter()
        .filter(|row| row.drive == Drive::PublishedDatapoint)
    {
        one_breach_leaves_one_settled_activity(row).await;
    }
}

#[tokio::test]
async fn one_forced_breach_leaves_one_settled_scaling_activity() {
    for row in CATALOG.iter().filter(|row| row.drive == Drive::ForcedState) {
        one_breach_leaves_one_settled_activity(row).await;
    }
}
