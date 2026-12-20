// SPDX-License-Identifier: CC0-1.0

//! The WHOLE arc a step scaling policy's wait describes, driven in one run: the first movement a
//! breach makes, the capacity that holds while the wait is in force, and the movement the first
//! invocation after the wait makes.
//!
//! The rule under test. A step scaling policy's `Cooldown` is "the amount of time, in seconds, to
//! wait for a previous scaling activity to take effect. If not specified, the default value is
//! 300" (`StepScalingPolicyConfiguration$Cooldown`), measured from the activity that previous
//! movement recorded. So, for a load that does not let up:
//!
//! 1. the alarm's move into `ALARM` invokes the policy, which applies the step adjustment whose
//!    threshold-relative interval the breach falls in and records ONE activity for the capacity
//!    it set;
//! 2. for the whole of the wait that activity starts, an alarm that goes on reporting `ALARM`
//!    moves NO further capacity and the ledger gains nothing — which is what makes the wait
//!    observable to a caller at all; and
//! 3. the first invocation after that wait has run applies the step adjustment AFRESH to the
//!    capacity the target then holds, clamped into the registered `MinCapacity`/`MaxCapacity`
//!    window, and records a second activity whose `StartTime` is no earlier than the wait's end.
//!
//! The three verdicts are taken against ONE target in ONE run, because that is the behaviour a
//! client verifying a cooldown sees: a suppression that is never released, or a release that is
//! never suppressed, would satisfy any one of them alone.
//!
//! Every case goes through the front door a client uses — the ECS service, the scalable target,
//! the policy, the alarm, the published datapoints and the read-back of the capacity are all
//! requests — so a capacity that is not computed from persisted state cannot pass.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::emulator::{alarm_triggered_cause, describes_the_trigger, Emulator};

/// The namespace an `ecs:service:DesiredCount` target is registered in.
const NAMESPACE: &str = "ecs";

/// The dimension every row scales: "ecs:service:DesiredCount - The task count of an ECS service"
/// (`RegisterScalableTarget$ScalableDimension`).
const DIMENSION: &str = "ecs:service:DesiredCount";

/// The metric namespace the suite's alarms watch: a customer namespace, so its datapoints are
/// published over the wire the way a client publishes them.
const METRIC_NAMESPACE: &str = "Emulator/CooldownArc";

/// The metric those alarms watch inside it.
const METRIC_NAME: &str = "Load";

/// The `Threshold` every alarm compares against, so a step's interval is a difference from this
/// value.
const THRESHOLD: f64 = 50.0;

/// The `Period` the suite's alarms are evaluated on, in seconds: "Valid values are 10, 20, 30,
/// and any multiple of 60" (`PutMetricAlarmInput$Period`), of which this is the shortest — so a
/// published datapoint is graded that often.
const ALARM_PERIOD_SECS: i64 = 10;

/// The ECS service every row scales, inside a cluster of its own.
const SERVICE: &str = "web";

/// The policy name every row puts.
const POLICY_NAME: &str = "step-policy";

/// How often a row publishes the datapoint that keeps its breach alive, and looks again at the
/// capacity that breach drives.
const POLL: Duration = Duration::from_millis(500);

/// How long a row waits for the movement the FIRST invocation makes.
///
/// The test waiting for clocks of the emulator's own — the alarm's evaluation, the policy's
/// execution and the ECS service's fulfilment — none of which anything sleeps for, so a row fails
/// on a capacity that never moved rather than on a host that was busy for a cadence of one of
/// them.
const FIRST_STEP_WAIT: Duration = Duration::from_secs(45);

/// How long a row waits for the movement the first invocation AFTER the wait makes.
const NEXT_STEP_WAIT: Duration = Duration::from_secs(60);

/// How much of the wait a row stops watching before its end.
///
/// The boundary is the instant the next step becomes due and a movement taken at it reaches the
/// ECS service a moment later, so what the watch pins is the capacity strictly INSIDE the wait
/// rather than the instant it closes on.
const WINDOW_MARGIN_SECS: f64 = 8.0;

/// One step adjustment of a row's policy: the bounds of the metric-to-threshold difference it
/// covers, and the adjustment it asks for.
struct Step {
    lower: Option<f64>,
    upper: Option<f64>,
    adjustment: i64,
}

/// One whole arc to pin: the window the target is registered with, the capacity its ECS service
/// starts at, the policy the breaching alarm invokes, and the two capacities the arc has to drive
/// it through.
struct ArcRow {
    case: &'static str,
    /// The cluster the row's own ECS service is created under, so two rows driven together cannot
    /// read each other's capacity.
    cluster: &'static str,
    /// The `desiredCount` the ECS service is created with.
    starting: i64,
    min: i64,
    max: i64,
    adjustment_type: &'static str,
    steps: &'static [Step],
    /// The policy's `Cooldown`, in seconds: the wait the first movement starts, which the second
    /// movement has to come after.
    cooldown: i64,
    /// The alarm's `ComparisonOperator`, which names the side of the threshold it breaches on.
    comparison_operator: &'static str,
    /// How far past the threshold each published datapoint is, signed in the direction of the
    /// breach.
    breach: f64,
    /// The capacity the first invocation lands the target on, and which it holds for the whole of
    /// the wait that movement starts.
    after_first: i64,
    /// The capacity the first invocation after that wait lands it on.
    after_wait: i64,
}

/// The rows differ along what the rule generalises over: the DIRECTION the policy moves capacity
/// in, how its adjustment is interpreted, the magnitude of the step, the length of the wait, and
/// whether the step after the wait lands inside the registered window or at its ceiling.
const ARC_CATALOG: &[ArcRow] = &[
    // One task per invocation, inside a wide window both times.
    ArcRow {
        case: "one task added, held for the wait, then one more",
        cluster: "arc-one",
        starting: 1,
        min: 1,
        max: 9,
        adjustment_type: "ChangeInCapacity",
        steps: &[Step { lower: Some(0.0), upper: None, adjustment: 1 }],
        cooldown: 30,
        comparison_operator: "GreaterThanThreshold",
        breach: 25.0,
        after_first: 2,
        after_wait: 3,
    },
    // The mirror of it: a breach BELOW the threshold removes tasks, and the step after the wait
    // is taken from the capacity the first one left.
    ArcRow {
        case: "three tasks removed, held for the wait, then three more",
        cluster: "arc-in",
        starting: 9,
        min: 1,
        max: 20,
        adjustment_type: "ChangeInCapacity",
        steps: &[Step { lower: None, upper: Some(0.0), adjustment: -3 }],
        cooldown: 30,
        comparison_operator: "LessThanThreshold",
        breach: -25.0,
        after_first: 6,
        after_wait: 3,
    },
    // A percentage is a percentage of the capacity the invocation FINDS, so the step after the
    // wait is larger than the one before it: 50% of 4 is 2, and 50% of the 6 the next invocation
    // finds is 3 — landing exactly on the registered ceiling.
    ArcRow {
        case: "a percentage added, held for the wait, then a larger percentage",
        cluster: "arc-percent",
        starting: 4,
        min: 1,
        max: 9,
        adjustment_type: "PercentChangeInCapacity",
        steps: &[Step { lower: Some(0.0), upper: None, adjustment: 50 }],
        cooldown: 35,
        comparison_operator: "GreaterThanThreshold",
        breach: 25.0,
        after_first: 6,
        after_wait: 9,
    },
];

/// The three identity members of an `ecs` scalable target on `resource_id`.
fn target(resource_id: &str) -> Value {
    json!({
        "ServiceNamespace": NAMESPACE,
        "ResourceId": resource_id,
        "ScalableDimension": DIMENSION,
    })
}

/// The `StepAdjustments` list a row's steps are sent as.
fn step_adjustments(steps: &[Step]) -> Value {
    Value::Array(
        steps
            .iter()
            .map(|step| {
                let mut adjustment = json!({"ScalingAdjustment": step.adjustment});
                if let Some(lower) = step.lower {
                    adjustment["MetricIntervalLowerBound"] = json!(lower);
                }
                if let Some(upper) = step.upper {
                    adjustment["MetricIntervalUpperBound"] = json!(upper);
                }
                adjustment
            })
            .collect(),
    )
}

/// Register the target `resource_id` names with the window `min`..`max`.
async fn register(emulator: &Emulator, resource_id: &str, min: i64, max: i64, case: &str) {
    let mut request = target(resource_id);
    request["MinCapacity"] = json!(min);
    request["MaxCapacity"] = json!(max);
    let (status, body) = emulator.call("RegisterScalableTarget", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
    );
}

/// Put the row's step scaling policy and answer the `PolicyARN` it reports, which is the action an
/// alarm executes to invoke it.
async fn put_step_policy(
    emulator: &Emulator,
    resource_id: &str,
    configuration: Value,
    case: &str,
) -> String {
    let mut request = target(resource_id);
    request["PolicyName"] = json!(POLICY_NAME);
    request["PolicyType"] = json!("StepScaling");
    request["StepScalingPolicyConfiguration"] = configuration;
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

/// Create the alarm whose move into `ALARM` invokes `policy_arn`: "the actions to execute when
/// this alarm transitions to the ALARM state from any other state"
/// (`PutMetricAlarmInput$AlarmActions`) is the whole of the wiring between an alarm and a step
/// scaling policy.
async fn given_alarm(
    emulator: &Emulator,
    alarm_name: &str,
    policy_arn: &str,
    comparison_operator: &str,
    case: &str,
) {
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricAlarm",
            json!({
                "AlarmName": alarm_name,
                "Namespace": METRIC_NAMESPACE,
                "MetricName": METRIC_NAME,
                "Statistic": "Average",
                "Period": ALARM_PERIOD_SECS,
                "EvaluationPeriods": 1,
                "DatapointsToAlarm": 1,
                "Threshold": THRESHOLD,
                "ComparisonOperator": comparison_operator,
                // The series is published into throughout, so no period of it is missing.
                "TreatMissingData": "notBreaching",
                "AlarmActions": [policy_arn],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricAlarm for {alarm_name:?} to answer 200, \
         got {status} {body:?}"
    );
}

/// The clock an activity's `StartTime` and `EndTime` are stamped on, in epoch seconds — which is
/// what a wait measured from an activity's end is measured ON.
fn now_secs() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64()
}

/// The middle of the newest [`ALARM_PERIOD_SECS`]-second window that has already CLOSED.
///
/// A metric is aggregated into periods anchored at multiples of the period and an alarm grades the
/// periods that are complete, so a datapoint meant to decide an alarm now is stamped here rather
/// than in the period the clock is still in.
fn graded_window_stamp() -> f64 {
    let period = ALARM_PERIOD_SECS as f64;
    ((now_secs() / period).floor() - 1.0) * period + period / 2.0
}

/// Publish one datapoint `breach` past the threshold, the way a client under a load that does not
/// let up keeps publishing the series its alarm grades.
///
/// High resolution, so the datapoint stands for the second it was taken at rather than for the
/// whole minute — which is what a sub-minute period grades.
async fn publish_breach(emulator: &Emulator, breach: f64, case: &str) {
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricData",
            json!({
                "Namespace": METRIC_NAMESPACE,
                "MetricData": [{
                    "MetricName": METRIC_NAME,
                    "Value": THRESHOLD + breach,
                    "Timestamp": graded_window_stamp(),
                    "StorageResolution": 1,
                }],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricData to answer 200, got {status} {body:?}"
    );
}

/// The state one alarm reports now.
async fn alarm_state(emulator: &Emulator, alarm_name: &str, case: &str) -> String {
    let (status, body) = emulator
        .call_cloudwatch("DescribeAlarms", json!({"AlarmNames": [alarm_name]}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeAlarms to answer 200, got {status} {body:?}"
    );
    body["MetricAlarms"][0]["StateValue"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Every scaling activity recorded for one target, newest first, as `DescribeScalingActivities`
/// answers it.
async fn activities(emulator: &Emulator, resource_id: &str, case: &str) -> Vec<Value> {
    let (status, body) = emulator
        .call("DescribeScalingActivities", target(resource_id))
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

/// The activities that record a capacity MOVEMENT, oldest first: a decision that moved nothing is
/// described by its trigger instead, so those are filtered out.
async fn movements(emulator: &Emulator, resource_id: &str, case: &str) -> Vec<Value> {
    let mut listed = activities(emulator, resource_id, case).await;
    listed.reverse();
    listed
        .into_iter()
        .filter(|activity| !describes_the_trigger(activity))
        .filter(|activity| activity["NotScaledReasons"] == Value::Null)
        .collect()
}

/// What each of those movements says it set the capacity to, oldest first.
fn descriptions(moved: &[Value]) -> Vec<String> {
    moved
        .iter()
        .map(|activity| {
            activity["Description"]
                .as_str()
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// Keep the row's breach alive and wait for the ECS service's `desiredCount` to reach `expected`,
/// answering what it last read.
///
/// The poll is the TEST waiting for the clock that executes a breach, and every look publishes the
/// datapoint that keeps the alarm breaching, so what the row waits on is the execution that
/// breach's own transition raised.
async fn await_while_breaching(
    emulator: &Emulator,
    row: &ArcRow,
    expected: i64,
    wait: Duration,
) -> i64 {
    let deadline = Instant::now() + wait;
    loop {
        publish_breach(emulator, row.breach, row.case).await;
        let last = emulator.ecs_desired_count(row.cluster, SERVICE).await;
        if last == expected || Instant::now() >= deadline {
            return last;
        }
        tokio::time::sleep(POLL).await;
    }
}

/// The `EndTime` of the first movement recorded for one target, waited for: a cooldown is measured
/// from the instant the activity it is a wait for ENDED.
async fn await_first_movement_end(emulator: &Emulator, resource_id: &str, row: &ArcRow) -> f64 {
    let case = row.case;
    let deadline = Instant::now() + FIRST_STEP_WAIT;
    loop {
        let moved = movements(emulator, resource_id, case).await;
        if let Some(end) = moved.first().and_then(|first| first["EndTime"].as_f64()) {
            return end;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the first movement to report an EndTime, got {moved:?}"
        );
        publish_breach(emulator, row.breach, case).await;
        tokio::time::sleep(POLL).await;
    }
}

/// Let the breach UP and drive it back, so the alarm transitions into `ALARM` afresh — the state
/// change that invokes the actions it names again.
async fn given_fresh_transition(emulator: &Emulator, alarm_name: &str, row: &ArcRow) {
    let case = row.case;
    emulator.set_alarm_state(alarm_name, "OK").await;
    let deadline = Instant::now() + NEXT_STEP_WAIT;
    loop {
        publish_breach(emulator, row.breach, case).await;
        if alarm_state(emulator, alarm_name, case).await == "ALARM" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the still-breaching datapoints to put {alarm_name:?} back \
             in ALARM"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// How long one fresh transition is given to be answered before another is raised.
const TRANSITION_SETTLE: Duration = Duration::from_secs(5);

/// Raise fresh transitions of the alarm until the ECS service's `desiredCount` reaches `expected`,
/// answering what it last read.
async fn await_through_transitions(
    emulator: &Emulator,
    alarm_name: &str,
    row: &ArcRow,
    expected: i64,
) -> i64 {
    let deadline = Instant::now() + NEXT_STEP_WAIT;
    loop {
        given_fresh_transition(emulator, alarm_name, row).await;
        let last = await_while_breaching(emulator, row, expected, TRANSITION_SETTLE).await;
        if last == expected || Instant::now() >= deadline {
            return last;
        }
    }
}

/// How long a row keeps looking at a wait that must hold, and then at a boundary that must pass,
/// before it gives up: the wait itself and a minute on top of it for the clocks that grade the
/// alarm, invoke the policy and deliver a movement.
fn arc_watch(cooldown: i64) -> Duration {
    Duration::from_secs(cooldown.unsigned_abs() + 60)
}

/// Drive one row of [`ARC_CATALOG`] through the whole arc and hold the rule at each of its three
/// verdicts.
async fn drive_arc(row: &ArcRow) {
    let case = row.case;
    let emulator = Emulator::empty();
    let resource_id = emulator
        .given_ecs_service(row.cluster, SERVICE, row.starting)
        .await;
    register(&emulator, &resource_id, row.min, row.max, case).await;
    let policy_arn = put_step_policy(
        &emulator,
        &resource_id,
        json!({
            "AdjustmentType": row.adjustment_type,
            "StepAdjustments": step_adjustments(row.steps),
            "Cooldown": row.cooldown,
        }),
        case,
    )
    .await;
    let alarm_name = format!("{}-alarm", row.cluster);
    given_alarm(
        &emulator,
        &alarm_name,
        &policy_arn,
        row.comparison_operator,
        case,
    )
    .await;

    // VERDICT ONE: the alarm's move into `ALARM` invokes the policy, and the step whose interval
    // the breach falls in moves the capacity of the resource the target scales.
    let first = await_while_breaching(&emulator, row, row.after_first, FIRST_STEP_WAIT).await;
    assert_eq!(
        first, row.after_first,
        "case {case:?}: expected the alarm's first invocation to move the ECS desiredCount to \
         {}, got {first:?}",
        row.after_first
    );
    let first_end = await_first_movement_end(&emulator, &resource_id, row).await;
    let state = alarm_state(&emulator, &alarm_name, case).await;
    assert_eq!(
        state, "ALARM",
        "case {case:?}: expected the alarm to report ALARM after the first step, got {state:?}"
    );

    // VERDICT TWO: the breach does not let up, and for the whole of the wait that movement started
    // the capacity holds where it left it. The window is read off the LEDGER — the policy's wait
    // after the instant the activity it is a wait for ended — rather than being a span of the
    // row's own.
    let closes = first_end + row.cooldown as f64;
    let give_up = Instant::now() + arc_watch(row.cooldown);
    let mut seen: Vec<i64> = vec![first];
    while now_secs() < closes - WINDOW_MARGIN_SECS && Instant::now() < give_up {
        publish_breach(&emulator, row.breach, case).await;
        let reading = emulator.ecs_desired_count(row.cluster, SERVICE).await;
        if seen.last() != Some(&reading) {
            seen.push(reading);
        }
        tokio::time::sleep(POLL).await;
    }
    assert_eq!(
        seen,
        vec![row.after_first],
        "case {case:?}: expected the capacity to hold at {} for the whole {}s wait the movement \
         ending at {first_end} started, got {seen:?}",
        row.after_first,
        row.cooldown
    );
    let held = movements(&emulator, &resource_id, case).await;
    assert_eq!(
        descriptions(&held),
        vec![format!("Setting desired count to {}.", row.after_first)],
        "case {case:?}: expected the ledger to hold just the one movement while the wait is in \
         force, got {held:?}"
    );

    // VERDICT THREE: once that wait has run, a further breach is answered again — the step applied
    // AFRESH to the capacity the target now holds, clamped into the registered window.
    while now_secs() < closes && Instant::now() < give_up {
        publish_breach(&emulator, row.breach, case).await;
        tokio::time::sleep(POLL).await;
    }
    let after = await_through_transitions(&emulator, &alarm_name, row, row.after_wait).await;
    assert_eq!(
        after, row.after_wait,
        "case {case:?}: expected the first invocation after the wait to move the ECS \
         desiredCount to {}, got {after:?}",
        row.after_wait
    );

    // And the ledger says what the capacity says: the two movements, in the order they happened,
    // the second starting no earlier than the end of the wait the first one armed, and each naming
    // the alarm and the policy that caused it.
    let moved = movements(&emulator, &resource_id, case).await;
    let expected: Vec<String> = [row.after_first, row.after_wait]
        .iter()
        .map(|capacity| format!("Setting desired count to {capacity}."))
        .collect();
    assert_eq!(
        descriptions(&moved),
        expected,
        "case {case:?}: expected one activity per movement of the arc, got {moved:?}"
    );
    let second_start = moved
        .get(1)
        .and_then(|second| second["StartTime"].as_f64())
        .unwrap_or_else(|| panic!("case {case:?}: expected a StartTime on the second movement"));
    assert!(
        second_start >= closes,
        "case {case:?}: expected the second movement to start no earlier than the {}s wait after \
         the first movement's EndTime {first_end} ({closes}), got {second_start}",
        row.cooldown
    );
    let cause = alarm_triggered_cause(&alarm_name, POLICY_NAME);
    for activity in &moved {
        assert_eq!(
            activity["Cause"],
            json!(cause),
            "case {case:?}: expected every movement's Cause to name the alarm and the policy as \
             {cause:?}, got {activity:?}"
        );
    }
}

#[tokio::test]
async fn one_task_is_added_then_held_for_the_wait_and_added_again_after_it() {
    drive_arc(&ARC_CATALOG[0]).await;
}

#[tokio::test]
async fn tasks_are_removed_then_held_for_the_wait_and_removed_again_after_it() {
    drive_arc(&ARC_CATALOG[1]).await;
}

#[tokio::test]
async fn a_percentage_is_added_then_held_for_the_wait_and_added_again_after_it() {
    drive_arc(&ARC_CATALOG[2]).await;
}
