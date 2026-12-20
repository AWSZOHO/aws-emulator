// SPDX-License-Identifier: CC0-1.0

//! The WAIT a step scaling policy gives a previous scaling activity, as ONE alarm whose breach
//! grows walks a multi-step policy up.
//!
//! The rule under test: an action raised while the wait a step scaling policy asks for — "the
//! amount of time, in seconds, to wait for a previous scaling activity to take effect"
//! (`StepScalingPolicyConfiguration$Cooldown`) — is still running adds only the part of its own
//! step's adjustment that the movement in flight has not delivered yet, computed from the
//! capacity that movement started at; the wait runs from the instant that activity TOOK EFFECT,
//! which is the `EndTime` the movement's own record reports ("The Unix timestamp for when the
//! scaling activity ended", `ScalingActivity$EndTime`); and the first action after that instant
//! plus the wait applies the whole adjustment of its step to the capacity the target holds then.
//! Neither of the two ways of ignoring the arithmetic is the rule: a worsening breach inside the
//! wait is neither added on top of the movement in flight nor held back until the wait has
//! elapsed.
//!
//! The docs the rows are read off:
//!
//! * `StepScalingPolicyConfiguration$Cooldown`: "The amount of time, in seconds, to wait for a
//!   previous scaling activity to take effect. If not specified, the default value is 300."
//! * `StepScalingPolicyConfiguration$AdjustmentType`: "Specifies how the ScalingAdjustment value
//!   in a StepAdjustment is interpreted […] ChangeInCapacity, ExactCapacity, and
//!   PercentChangeInCapacity".
//! * `StepScalingPolicyConfiguration$MinAdjustmentMagnitude`: "The minimum value to scale by when
//!   the adjustment type is PercentChangeInCapacity."
//! * `StepScalingPolicyConfiguration$MetricAggregationType`: "The aggregation type for the
//!   CloudWatch metrics. Valid values are Minimum, Maximum, and Average."
//! * `StepAdjustment$MetricIntervalLowerBound`: "The lower bound for the difference between the
//!   alarm threshold and the CloudWatch metric. If the metric value is above the breach threshold,
//!   the lower bound is inclusive", against an upper bound that is exclusive on that side — so a
//!   difference landing exactly ON the bound the two steps meet at belongs to the step FARTHER
//!   from the threshold.
//! * `ScalingActivity$StartTime` / `$EndTime`: "The Unix timestamp for when the scaling activity
//!   began" and "ended", which is what a client derives the wait's window from.
//!
//! What this suite drives that its siblings do not is the SAME alarm throughout: a policy is
//! executed by the alarms that name it among their actions, and here one alarm grades one series
//! whose value GROWS, so the three legs are three transitions of one alarm rather than one alarm
//! per leg. Every leg goes through the front door a client uses — the policy, the alarm, the
//! datapoints and the read-back of the ECS service are all requests — and the capacity is read
//! out of ECS, so a capacity that is not computed from persisted state cannot pass.

use std::time::Duration;

use serde_json::{json, Value};

use crate::emulator::{describes_the_trigger, Emulator};

/// The namespace an `ecs:service:DesiredCount` target is registered in.
const NAMESPACE: &str = "ecs";

/// The dimension every row scales.
const DIMENSION: &str = "ecs:service:DesiredCount";

/// The metric namespace this suite's alarm watches. A customer namespace, so its datapoints are
/// published the way a client publishes them.
const METRIC_NAMESPACE: &str = "Emulator/StepScalingCooldownNetting";

/// The metric that alarm watches inside it: ONE series, whose value grows from the smaller step's
/// interval into the larger step's.
const METRIC_NAME: &str = "Load";

/// The threshold the alarm compares against, so a step's interval is a difference from this
/// value.
const THRESHOLD: f64 = 50.0;

/// The `Period` the alarm is evaluated on, in seconds: the shortest cadence CloudWatch grades a
/// series at — "Valid values are 10, 20, 30, and any multiple of 60"
/// (`PutMetricAlarmInput$Period`).
const PERIOD_SECS: i64 = 10;

/// How the alarm folds each window, and the `MetricAggregationType` the policy states for the
/// same series: the largest value of the window, so a window the breach GREW inside of reports
/// the load the series has reached rather than a blend of it with the load before.
const AGGREGATION: &str = "Maximum";

/// The policy every row puts, and the alarm that executes it.
const POLICY_NAME: &str = "step-policy";
/// See [`POLICY_NAME`].
const ALARM_NAME: &str = "cooldown-netting-alarm";

/// How long one leg keeps the breach alive waiting for the capacity it expects.
///
/// Generous: many evaluation cadences of the alarm, so a leg fails on a capacity that never
/// moved rather than on a host that was busy for one of them. Nothing in the emulator sleeps for
/// a movement.
const LEG_WAIT: Duration = Duration::from_secs(60);

/// How often a leg looks again, and publishes the datapoint that keeps its breach alive.
const LEG_POLL: Duration = Duration::from_millis(250);

/// How long one transition of the last leg is given before another is raised: an action that
/// lands inside the wait adds nothing, so the leg raises the next one rather than waiting on that
/// one for ever.
const TRANSITION_SETTLE: Duration = Duration::from_secs(4);

/// One walk up a two-step policy to pin: the window the target is registered with, the capacity
/// the ECS service starts at, the two steps and where their intervals meet, the breach each leg
/// publishes, the wait the policy asks for, and the capacity the target holds after each leg.
struct NettingRow {
    case: &'static str,
    /// The `desiredCount` the ECS service is created with, which the first leg's adjustment is
    /// computed from.
    starting: i64,
    min: i64,
    max: i64,
    adjustment_type: &'static str,
    /// `MinAdjustmentMagnitude`, for a row whose steps are percentages.
    min_adjustment_magnitude: Option<i64>,
    /// Where the two steps meet, as a difference from the threshold.
    boundary: f64,
    /// The `ScalingAdjustment` of the step at the threshold, whose interval ends at `boundary`.
    small_adjustment: i64,
    /// The `ScalingAdjustment` of the step beyond `boundary`, which has no upper bound.
    big_adjustment: i64,
    /// How far past the threshold the first leg's datapoints are: inside the smaller step's
    /// interval.
    first_breach: f64,
    /// How far past the threshold the later legs' datapoints are: inside the larger step's
    /// interval, which for a breach above the threshold includes the bound itself.
    later_breach: f64,
    /// The policy's `Cooldown`, in seconds: the wait the second leg lands inside and the third
    /// leg waits out.
    cooldown_secs: i64,
    /// The capacity the first leg lands the target on.
    after_first: i64,
    /// The capacity the second leg lands it on: the larger step computed from the capacity the
    /// movement in flight started at, which nets out what that movement already delivered.
    after_netted: i64,
    /// The capacity the third leg lands it on: the larger step's whole adjustment applied to the
    /// capacity the target holds once the wait has closed.
    after_window: i64,
}

/// The rows differ in the `AdjustmentType` the steps are interpreted by, in whether a minimum
/// magnitude raises the smaller step, in the magnitude of both steps, in the capacity the walk
/// starts from, in the registered window it happens inside, in how long the wait is, and in
/// whether the later legs' breach lands strictly inside the larger step's interval or exactly on
/// the bound the two steps meet at.
const NETTING_CATALOG: &[NettingRow] = &[
    // Two tasks, then the three-task step netted to one more, then the whole three-task step once
    // the wait has closed.
    NettingRow {
        case: "a +3 step netted against a +2 step's movement, then applied in full",
        starting: 4,
        min: 1,
        max: 20,
        adjustment_type: "ChangeInCapacity",
        min_adjustment_magnitude: None,
        boundary: 20.0,
        small_adjustment: 2,
        big_adjustment: 3,
        first_breach: 5.0,
        later_breach: 30.0,
        cooldown_secs: 30,
        after_first: 6,
        after_netted: 7,
        after_window: 10,
    },
    // The later legs breach EXACTLY on the bound the two steps meet at. Above the breach
    // threshold the lower bound is inclusive and the upper bound exclusive, so that difference
    // belongs to the step beyond the bound: the walk is the same, driven by the step farther from
    // the threshold.
    NettingRow {
        case: "a breach exactly on the step bound is netted by the step beyond it",
        starting: 2,
        min: 1,
        max: 20,
        adjustment_type: "ChangeInCapacity",
        min_adjustment_magnitude: None,
        boundary: 12.0,
        small_adjustment: 1,
        big_adjustment: 4,
        first_breach: 3.0,
        later_breach: 12.0,
        cooldown_secs: 35,
        after_first: 3,
        after_netted: 6,
        after_window: 10,
    },
    // A percentage is a percentage of the capacity the adjustment is computed FROM, and the
    // minimum magnitude is a floor on the units it comes to: 20% of the 5 tasks the target starts
    // at is 1, raised to 2; then 100% of those same 5 is 5, of which 2 are already delivered; then
    // 100% of the 10 the target holds once the wait has closed.
    NettingRow {
        case: "a 100% step netted against a floored 20% step, then applied in full",
        starting: 5,
        min: 1,
        max: 40,
        adjustment_type: "PercentChangeInCapacity",
        min_adjustment_magnitude: Some(2),
        boundary: 25.0,
        small_adjustment: 20,
        big_adjustment: 100,
        first_breach: 10.0,
        later_breach: 40.0,
        cooldown_secs: 40,
        after_first: 7,
        after_netted: 10,
        after_window: 20,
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

/// Put the row's two-step policy and answer the `PolicyARN` the alarm executes.
async fn put_step_policy(emulator: &Emulator, resource_id: &str, row: &NettingRow) -> String {
    let case = row.case;
    let mut configuration = json!({
        "AdjustmentType": row.adjustment_type,
        "MetricAggregationType": AGGREGATION,
        "Cooldown": row.cooldown_secs,
        "StepAdjustments": [
            {
                "MetricIntervalLowerBound": 0.0,
                "MetricIntervalUpperBound": row.boundary,
                "ScalingAdjustment": row.small_adjustment,
            },
            {
                "MetricIntervalLowerBound": row.boundary,
                "ScalingAdjustment": row.big_adjustment,
            },
        ],
    });
    if let Some(magnitude) = row.min_adjustment_magnitude {
        configuration["MinAdjustmentMagnitude"] = json!(magnitude);
    }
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

/// The `Cooldown` the stored policy reports, which is the span a client derives the window from.
async fn stored_cooldown(emulator: &Emulator, resource_id: &str, case: &str) -> Option<i64> {
    let mut request = target(resource_id);
    request["PolicyNames"] = json!([POLICY_NAME]);
    let (status, body) = emulator.call("DescribeScalingPolicies", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalingPolicies to answer 200, got {status} {body:?}"
    );
    body["ScalingPolicies"][0]["StepScalingPolicyConfiguration"]["Cooldown"].as_i64()
}

/// Create the alarm every leg's breach is graded by: one alarm on one series, executing the
/// policy as the action its `ALARM` state names.
async fn given_alarm(emulator: &Emulator, policy_arn: &str, case: &str) {
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricAlarm",
            json!({
                "AlarmName": ALARM_NAME,
                "Namespace": METRIC_NAMESPACE,
                "MetricName": METRIC_NAME,
                "Statistic": AGGREGATION,
                "Period": PERIOD_SECS,
                "EvaluationPeriods": 1,
                "Threshold": THRESHOLD,
                "ComparisonOperator": "GreaterThanThreshold",
                "AlarmActions": [policy_arn],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricAlarm to answer 200, got {status} {body:?}"
    );
}

/// A time stamp inside the newest `PERIOD_SECS`-second window the alarm's evaluation grades: the
/// middle of the newest window that has already CLOSED.
///
/// A metric is aggregated into periods anchored at multiples of the period and an alarm grades
/// the periods that are complete, so a datapoint meant to decide the alarm now is stamped here
/// rather than in the period the clock is still in.
fn graded_window_stamp() -> f64 {
    let period = PERIOD_SECS as f64;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    ((now / period).floor() - 1.0) * period + period / 2.0
}

/// Publish one datapoint `offset` past the threshold, the way a client under a load that does not
/// let up keeps publishing the series its alarm grades.
async fn publish_breach(emulator: &Emulator, offset: f64, case: &str) {
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricData",
            json!({
                "Namespace": METRIC_NAMESPACE,
                "MetricData": [{
                    "MetricName": METRIC_NAME,
                    "Value": THRESHOLD + offset,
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

/// The state the alarm reports now.
async fn alarm_state(emulator: &Emulator, case: &str) -> String {
    let (status, body) = emulator
        .call_cloudwatch("DescribeAlarms", json!({"AlarmNames": [ALARM_NAME]}))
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

/// Keep `offset` breaching and wait for the ECS service's `desiredCount` to reach `expected`,
/// answering what it last read.
///
/// The poll is the TEST waiting for the clock that executes a breach — nothing in the emulator
/// sleeps for a movement — and every look publishes the datapoint that keeps the series breaching,
/// so what a leg waits on is the execution its alarm's own transition raised.
async fn await_desired_count(
    emulator: &Emulator,
    cluster: &str,
    service: &str,
    offset: f64,
    expected: i64,
    wait: Duration,
    case: &str,
) -> i64 {
    let deadline = std::time::Instant::now() + wait;
    loop {
        publish_breach(emulator, offset, case).await;
        let last = emulator.ecs_desired_count(cluster, service).await;
        if last == expected || std::time::Instant::now() >= deadline {
            return last;
        }
        tokio::time::sleep(LEG_POLL).await;
    }
}

/// Let the breach UP and drive it back, so the ONE alarm transitions into `ALARM` afresh — the
/// state change that executes the actions it names again.
///
/// The letting up is `SetAlarmState`, the way a client moves an alarm without waiting for a series
/// to age out; the return is the alarm's OWN evaluation of the datapoints `offset` keeps
/// publishing, so the breach the invocation carries is the one that evaluation graded.
async fn given_fresh_transition(emulator: &Emulator, offset: f64, case: &str) {
    emulator.set_alarm_state(ALARM_NAME, "OK").await;
    let deadline = std::time::Instant::now() + LEG_WAIT;
    loop {
        publish_breach(emulator, offset, case).await;
        if alarm_state(emulator, case).await == "ALARM" {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the still-breaching datapoints to put {ALARM_NAME:?} back \
             in ALARM"
        );
        tokio::time::sleep(LEG_POLL).await;
    }
}

/// Raise fresh transitions until the ECS service's `desiredCount` reaches `expected`, answering
/// what it last read.
///
/// An action raised while the wait is still running is netted against the movement in flight and
/// adds nothing, so a leg waiting the wait OUT keeps raising actions: the first one after the
/// wait has closed is the one that moves the capacity.
async fn await_through_transitions(
    emulator: &Emulator,
    cluster: &str,
    service: &str,
    offset: f64,
    expected: i64,
    wait: Duration,
    case: &str,
) -> i64 {
    let deadline = std::time::Instant::now() + wait;
    loop {
        given_fresh_transition(emulator, offset, case).await;
        let last = await_desired_count(
            emulator,
            cluster,
            service,
            offset,
            expected,
            TRANSITION_SETTLE,
            case,
        )
        .await;
        if last == expected || std::time::Instant::now() >= deadline {
            return last;
        }
    }
}

/// One activity that MOVED capacity, as the log reports it.
#[derive(Debug, Clone)]
struct Movement {
    description: String,
    /// `ScalingActivity$StartTime`, in epoch seconds.
    start: f64,
    /// `ScalingActivity$EndTime`, absent while the movement has not taken effect yet.
    end: Option<f64>,
}

/// Every activity of one target that moved capacity, oldest first.
///
/// One kind of activity is not such a movement: a decision that moved nothing, recorded with the
/// fixed wording of a decision taken on an alarm beside the reason it was withheld
/// (`ScalingActivity$NotScaledReasons`).
async fn movements(emulator: &Emulator, resource_id: &str, case: &str) -> Vec<Movement> {
    let (status, body) = emulator
        .call("DescribeScalingActivities", target(resource_id))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeScalingActivities to answer 200, got {status} {body:?}"
    );
    let mut listed = body["ScalingActivities"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a ScalingActivities list, got {body:?}"))
        .clone();
    listed.reverse();
    listed
        .iter()
        .filter(|activity| !describes_the_trigger(activity))
        .filter(|activity| activity["NotScaledReasons"] == Value::Null)
        .map(|activity| Movement {
            description: activity["Description"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: expected a Description, got {activity:?}"))
                .to_string(),
            start: activity["StartTime"]
                .as_f64()
                .unwrap_or_else(|| panic!("case {case:?}: expected a StartTime, got {activity:?}")),
            end: activity["EndTime"].as_f64(),
        })
        .collect()
}

/// Wait for the movement onto `capacity` to report an `EndTime` and answer that record.
///
/// The wait a previous scaling activity is given runs from the instant it TOOK EFFECT, which is
/// the instant the owning service had realised the capacity — so this is the record the window is
/// anchored to, and a movement still on its way there has not started a window at all.
async fn await_fulfilled_movement(
    emulator: &Emulator,
    resource_id: &str,
    capacity: i64,
    case: &str,
) -> Movement {
    let described = format!("Setting desired count to {capacity}.");
    let deadline = std::time::Instant::now() + LEG_WAIT;
    loop {
        let found = movements(emulator, resource_id, case)
            .await
            .into_iter()
            .find(|movement| movement.description == described && movement.end.is_some());
        if let Some(found) = found {
            return found;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the movement described {described:?} to report an EndTime"
        );
        tokio::time::sleep(LEG_POLL).await;
    }
}

/// Drive one row's three legs through one alarm and hold the rule's assertions at each of them.
async fn drive_netting(row: &NettingRow) {
    let case = row.case;
    let emulator = Emulator::empty();
    let cluster = "netted";
    let service = "web";
    let resource_id = emulator
        .given_ecs_service(cluster, service, row.starting)
        .await;
    register(&emulator, &resource_id, row.min, row.max, case).await;
    let policy_arn = put_step_policy(&emulator, &resource_id, row).await;
    assert_eq!(
        stored_cooldown(&emulator, &resource_id, case).await,
        Some(row.cooldown_secs),
        "case {case:?}: expected the stored policy to report the Cooldown it was put with"
    );
    given_alarm(&emulator, &policy_arn, case).await;

    // LEG ONE: a breach inside the SMALLER step's interval, which moves the capacity by that step
    // and is the movement the wait is then a wait for.
    let first = await_desired_count(
        &emulator,
        cluster,
        service,
        row.first_breach,
        row.after_first,
        LEG_WAIT,
        case,
    )
    .await;
    assert_eq!(
        first, row.after_first,
        "case {case:?}: expected the first breach to move the ECS desiredCount to {}, got \
         {first:?}",
        row.after_first
    );

    // The window the next action is decided against opens when that movement TOOK EFFECT, which
    // the activity reports as its `EndTime` — an instant after the one it began at, since the
    // owning service had to realise the capacity in between.
    let started_the_wait = await_fulfilled_movement(&emulator, &resource_id, row.after_first, case)
        .await;
    let took_effect = started_the_wait
        .end
        .expect("the awaited movement reports an EndTime");
    assert!(
        took_effect > started_the_wait.start,
        "case {case:?}: expected the movement that started the wait to end after it began, got \
         {started_the_wait:?}"
    );
    let window_closes = took_effect + row.cooldown_secs as f64;

    // LEG TWO: the same alarm, breaching a step FURTHER UP, inside that window. What the movement
    // in flight has already delivered is netted out, so only the remainder is applied — and the
    // capacity is neither the sum of the two steps nor the one the first leg left.
    given_fresh_transition(&emulator, row.later_breach, case).await;
    let netted = await_desired_count(
        &emulator,
        cluster,
        service,
        row.later_breach,
        row.after_netted,
        LEG_WAIT,
        case,
    )
    .await;
    assert_eq!(
        netted, row.after_netted,
        "case {case:?}: expected the action inside the wait to add only what the movement in \
         flight had not delivered and land the ECS desiredCount on {}, got {netted:?}",
        row.after_netted
    );

    // LEG THREE: the same breach once the window has CLOSED. Delivering that remainder armed no
    // new wait, so the span runs out from the movement the wait was a wait for, and the first
    // action after it applies the larger step's whole adjustment to the capacity the target now
    // holds.
    let escalated = await_through_transitions(
        &emulator,
        cluster,
        service,
        row.later_breach,
        row.after_window,
        Duration::from_secs(row.cooldown_secs.unsigned_abs()) + LEG_WAIT,
        case,
    )
    .await;
    assert_eq!(
        escalated, row.after_window,
        "case {case:?}: expected the action after the window closed to add the whole adjustment \
         and land the ECS desiredCount on {}, got {escalated:?}",
        row.after_window
    );

    // And the log says what the capacity did: one activity per movement, in the order they
    // happened, each naming the capacity it set.
    let moved = movements(&emulator, &resource_id, case).await;
    let described: Vec<String> = moved
        .iter()
        .map(|movement| movement.description.clone())
        .collect();
    let expected: Vec<String> = [row.after_first, row.after_netted, row.after_window]
        .iter()
        .map(|capacity| format!("Setting desired count to {capacity}."))
        .collect();
    assert_eq!(
        described, expected,
        "case {case:?}: expected one activity per movement, got {moved:?}"
    );

    // The netted movement happened INSIDE the window and the escalating one at or after its
    // close, which is what tells a netted move from one the window merely delayed.
    let netted_at = moved[1].start;
    assert!(
        netted_at < window_closes,
        "case {case:?}: expected the netted movement to be recorded before the window closed at \
         {window_closes}, got {netted_at}"
    );
    let escalated_at = moved[2].start;
    assert!(
        escalated_at >= window_closes,
        "case {case:?}: expected the escalating movement to start no sooner than the wait of {} \
         seconds after the previous activity took effect at {took_effect}, so at {window_closes} \
         or later, got {escalated_at}",
        row.cooldown_secs
    );
}

/// The row of [`NETTING_CATALOG`] whose `case` is `case`.
///
/// The catalog stays ONE table — it is what states the class the rule has to hold over — while
/// each row is driven by a test of its own, so no single test carries the whole table's runtime.
fn netting_row(case: &str) -> &'static NettingRow {
    NETTING_CATALOG
        .iter()
        .find(|row| row.case == case)
        .unwrap_or_else(|| panic!("case {case:?}: expected a row of NETTING_CATALOG"))
}

#[tokio::test]
async fn a_change_in_capacity_step_inside_the_wait_adds_only_the_difference() {
    drive_netting(netting_row(
        "a +3 step netted against a +2 step's movement, then applied in full",
    ))
    .await;
}

#[tokio::test]
async fn a_breach_on_the_step_bound_is_netted_by_the_step_beyond_it() {
    drive_netting(netting_row(
        "a breach exactly on the step bound is netted by the step beyond it",
    ))
    .await;
}

#[tokio::test]
async fn a_percent_change_step_inside_the_wait_adds_only_the_difference() {
    drive_netting(netting_row(
        "a 100% step netted against a floored 20% step, then applied in full",
    ))
    .await;
}
