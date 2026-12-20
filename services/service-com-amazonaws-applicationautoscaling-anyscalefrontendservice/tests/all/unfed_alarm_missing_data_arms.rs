// SPDX-License-Identifier: CC0-1.0

//! A step scaling policy driven by an alarm whose series is NEVER published, beside a twin
//! alarm on a series that IS: what the never-fed alarm does is decided by its missing-data
//! treatment alone.
//!
//! RULE: an alarm whose watched series holds no datapoint at all is resolved by its
//! `TreatMissingData` arm — "Valid Values: breaching | notBreaching | ignore | missing"
//! (`PutMetricAlarmInput$TreatMissingData`) — so only the arm that counts an empty period as
//! breaching puts such an alarm in `ALARM` and thereby executes the step scaling policy its
//! `AlarmActions` names ("The actions to execute when this alarm transitions to the ALARM state
//! from any other state", `PutMetricAlarmInput$AlarmActions`); under every other arm the alarm
//! reaches no `ALARM`, invokes none of those actions, and the scalable target's capacity does not
//! move for it. Independently of that arm, a twin alarm on a series the client IS publishing a
//! breaching value into reaches `ALARM` and its own policy moves the capacity of the resource the
//! scalable target scales, recorded as a scaling activity whose `Cause` "describes what caused
//! the scaling activity to happen" (`ScalingActivity$Cause`) by naming the alarm and the policy.
//!
//! The class the rows span is therefore the missing-data arm itself: the catalog is the four
//! values the member above documents, and three of its entries — `breaching`, `notBreaching` and
//! `ignore` — are ones the default-`missing` configuration the sibling suites drive never
//! reaches. Each row stands up one estate, wires one policy to a never-fed alarm carrying that
//! arm and another to a fed twin, and reads back through the front door a client uses: the
//! cluster and the service through Amazon ECS, the target and the policies through Application
//! Auto Scaling, the alarms, the datapoints and the alarm history through CloudWatch.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::emulator::{alarm_triggered_cause, describes_the_trigger, Emulator};

/// The namespace and dimension of the scalable target the policies scale: "ecs:service:
/// DesiredCount - The task count of an ECS service"
/// (`RegisterScalableTargetRequest$ScalableDimension`).
const NAMESPACE: &str = "ecs";
const DIMENSION: &str = "ecs:service:DesiredCount";

/// The window the target is registered with, and the task count the service starts at.
const MIN_CAPACITY: i64 = 1;
const MAX_CAPACITY: i64 = 6;
const STARTING_COUNT: i64 = 1;

/// The step the alarm on the FED series asks for, and the capacity it leaves behind.
const CONTROL_ADJUSTMENT: i64 = 1;
const AFTER_CONTROL: i64 = STARTING_COUNT + CONTROL_ADJUSTMENT;

/// The step the alarm on the NEVER-published series asks for, in the one arm that lets it ask.
const SUBJECT_ADJUSTMENT: i64 = 2;

/// The customer metric namespace the suite publishes into, the metric inside it, and the
/// dimension that tells the fed series from the one nothing is ever published into.
const METRIC_NAMESPACE: &str = "Emulator/UnfedAlarmArms";
const METRIC_NAME: &str = "Load";
const DIMENSION_NAME: &str = "Driver";
const FED_DIMENSION_VALUE: &str = "fed";
const UNFED_DIMENSION_VALUE: &str = "never-published";

/// The threshold both alarms compare against, and how far past it every published datapoint is.
const THRESHOLD: f64 = 50.0;
const BREACH: f64 = 25.0;

/// The cadence the alarms are evaluated at, in seconds: the shortest CloudWatch grades an alarm
/// on — "Valid values are 10, 20, 30, and any multiple of 60" (`PutMetricAlarmInput$Period`).
const ALARM_PERIOD_SECS: i32 = 10;

/// The policies, and the alarms wired to them.
const CONTROL_POLICY: &str = "fed-out";
const CONTROL_ALARM: &str = "fed-alarm";
const SUBJECT_POLICY: &str = "unfed-out";
const SUBJECT_ALARM: &str = "unfed-alarm";

/// How long a leg that expects something to move keeps looking, and how often it looks.
///
/// Nothing in the emulator sleeps for a leg: each poll is the TEST waiting for what the clock
/// owes (the alarm's evaluation, the execution that follows it, the capacity the owning service
/// then reports), so a leg that never arrives fails on the value it last read rather than on how
/// fast the host ran. Generous, so a loaded machine cannot turn a slow leg into a failure.
const LEG_WAIT: Duration = Duration::from_secs(90);
/// See [`LEG_WAIT`].
const LEG_POLL: Duration = Duration::from_millis(200);

/// How long a row that expects NOTHING to move keeps watching the never-fed alarm: several of
/// its evaluation cadences, which is many passes of the scaling clock — far more than one pass
/// needs to move a capacity it is owed.
const QUIET_WATCH: Duration = Duration::from_secs(4);

/// The state an alarm reports while no evaluation has decided anything for it.
const INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";
/// The state an alarm reports once an evaluation decided its comparison is satisfied.
const ALARM: &str = "ALARM";
/// The state an alarm reports once an evaluation decided its comparison is not satisfied.
const OK: &str = "OK";

/// One row: the missing-data arm the never-fed alarm carries, and what that arm leaves it doing.
struct ArmRow {
    case: &'static str,
    /// The `TreatMissingData` value the never-fed alarm is written with.
    treat_missing_data: &'static str,
    /// The state that alarm must report while its series stays empty.
    state: &'static str,
    /// Whether that state executes the policy the alarm's action list names.
    executes: bool,
    /// Whether the alarm must have recorded a `StateUpdate` — "Describes the history of a
    /// specific alarm" (`DescribeAlarmHistory`): an arm that MOVES such an alarm out of the
    /// state it was created in records that move, and an arm that leaves it there records
    /// nothing, because a state an alarm was never moved into is a state no item records.
    records_state_update: bool,
}

/// The catalog: the four values `TreatMissingData` takes ("Valid Values: breaching |
/// notBreaching | ignore | missing",
/// `smithy_query(query="doc",shape="PutMetricAlarmInput",member="TreatMissingData")`), each
/// against a series nothing is ever published into.
const ARM_CATALOG: &[ArmRow] = &[
    // "breaching — the alarm goes to ALARM": the arm counts every empty period as a breach, so
    // the comparison is satisfied over a series that holds nothing, and the actions that
    // transition names are executed.
    ArmRow {
        case: "breaching counts the empty periods as breaches",
        treat_missing_data: "breaching",
        state: ALARM,
        executes: true,
        records_state_update: true,
    },
    // "notBreaching — the alarm goes to OK": the arm counts them as not breaching, which is a
    // verdict, so the alarm leaves INSUFFICIENT_DATA — but it is not the ALARM transition the
    // action list is attached to.
    ArmRow {
        case: "notBreaching counts the empty periods as non-breaches",
        treat_missing_data: "notBreaching",
        state: OK,
        executes: false,
        records_state_update: true,
    },
    // "ignore — the current alarm state is maintained": nothing stands in for the empty
    // periods, so no evaluation decides anything and the alarm keeps the state it was created
    // in.
    ArmRow {
        case: "ignore maintains the state the alarm was created in",
        treat_missing_data: "ignore",
        state: INSUFFICIENT_DATA,
        executes: false,
        records_state_update: false,
    },
    // "missing — the alarm transitions to INSUFFICIENT_DATA", the default arm, and the one the
    // recorded configuration names.
    ArmRow {
        case: "missing leaves the alarm without data to decide on",
        treat_missing_data: "missing",
        state: INSUFFICIENT_DATA,
        executes: false,
        records_state_update: false,
    },
];

/// The three identity members of the `ecs` scalable target on `resource_id`.
fn target(resource_id: &str) -> Value {
    json!({
        "ServiceNamespace": NAMESPACE,
        "ResourceId": resource_id,
        "ScalableDimension": DIMENSION,
    })
}

/// The dimension list that identifies one of the two series.
fn dimensions(driver: &str) -> Value {
    json!([{"Name": DIMENSION_NAME, "Value": driver}])
}

/// A time stamp inside the newest period the alarms' evaluation grades: the middle of the newest
/// window that has already CLOSED.
///
/// A metric is aggregated into periods anchored at multiples of the period and an alarm is graded
/// over the periods that are complete, so a datapoint meant to decide an alarm now is stamped
/// here rather than in the period the clock is still in.
fn graded_window_stamp() -> f64 {
    let period = f64::from(ALARM_PERIOD_SECS);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    ((now / period).floor() - 1.0) * period + period / 2.0
}

/// Register the scalable target both policies of a row scale.
async fn register(emulator: &Emulator, resource_id: &str, case: &str) {
    let mut request = target(resource_id);
    request["MinCapacity"] = json!(MIN_CAPACITY);
    request["MaxCapacity"] = json!(MAX_CAPACITY);
    let (status, body) = emulator.call("RegisterScalableTarget", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected RegisterScalableTarget to answer 200, got {status} {body:?}"
    );
}

/// Put one `StepScaling` policy of a single `ChangeInCapacity` step and answer its `PolicyARN` —
/// "The Amazon Resource Name (ARN) of the resulting scaling policy"
/// (`PutScalingPolicyResponse$PolicyARN`), which is what an alarm's action list names.
async fn put_step_policy(
    emulator: &Emulator,
    resource_id: &str,
    policy_name: &str,
    adjustment: i64,
    cooldown: i64,
    case: &str,
) -> String {
    let mut request = target(resource_id);
    request["PolicyName"] = json!(policy_name);
    request["PolicyType"] = json!("StepScaling");
    request["StepScalingPolicyConfiguration"] = json!({
        "AdjustmentType": "ChangeInCapacity",
        "MetricAggregationType": "Maximum",
        "Cooldown": cooldown,
        "StepAdjustments": [{
            "MetricIntervalLowerBound": 0.0,
            "ScalingAdjustment": adjustment,
        }],
    });
    let (status, body) = emulator.call("PutScalingPolicy", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutScalingPolicy for {policy_name:?} to answer 200, got \
         {status} {body:?}"
    );
    body["PolicyARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a PolicyARN, got {body:?}"))
        .to_string()
}

/// Write one alarm over the series `driver` identifies, treating a period that series holds
/// nothing for as `treat_missing_data`, with `policy_arn` among the actions its move into `ALARM`
/// executes.
async fn put_alarm(
    emulator: &Emulator,
    alarm_name: &str,
    driver: &str,
    treat_missing_data: &str,
    policy_arn: &str,
    case: &str,
) {
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricAlarm",
            json!({
                "AlarmName": alarm_name,
                "Namespace": METRIC_NAMESPACE,
                "MetricName": METRIC_NAME,
                "Dimensions": dimensions(driver),
                "Statistic": "Maximum",
                "Period": ALARM_PERIOD_SECS,
                "EvaluationPeriods": 1,
                "DatapointsToAlarm": 1,
                "Threshold": THRESHOLD,
                "ComparisonOperator": "GreaterThanThreshold",
                "TreatMissingData": treat_missing_data,
                "AlarmActions": [policy_arn],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected PutMetricAlarm for {alarm_name:?} to answer 200, got {status} \
         {body:?}"
    );
}

/// Publish one datapoint past the threshold on the FED series, the way a client under a load that
/// does not let up keeps publishing the series its alarm grades.
///
/// High resolution, because "data points with a period of less than 60 seconds are available only
/// for custom metrics defined with a StorageResolution of 1"
/// (`MetricDatum$StorageResolution`), and stamped inside the newest graded period.
async fn publish_fed_breach(emulator: &Emulator, case: &str) {
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricData",
            json!({
                "Namespace": METRIC_NAMESPACE,
                "MetricData": [{
                    "MetricName": METRIC_NAME,
                    "Dimensions": dimensions(FED_DIMENSION_VALUE),
                    "Value": THRESHOLD + BREACH,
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

/// The state CloudWatch reports for one alarm now.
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

/// The `StateUpdate` items one alarm's history holds: the record of each state it has been MOVED
/// into, which an alarm no evaluation has decided anything for has none of.
async fn state_update_history(emulator: &Emulator, alarm_name: &str, case: &str) -> Vec<Value> {
    let (status, body) = emulator
        .call_cloudwatch(
            "DescribeAlarmHistory",
            json!({"AlarmName": alarm_name, "HistoryItemType": "StateUpdate"}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected DescribeAlarmHistory to answer 200, got {status} {body:?}"
    );
    body["AlarmHistoryItems"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The series `ListMetrics` reports for the dimension nothing publishes into: the metrics the
/// store really holds under that identity, which for such a series is none.
async fn listed_unfed_metrics(emulator: &Emulator, case: &str) -> Vec<Value> {
    let (status, body) = emulator
        .call_cloudwatch(
            "ListMetrics",
            json!({
                "Namespace": METRIC_NAMESPACE,
                "MetricName": METRIC_NAME,
                "Dimensions": dimensions(UNFED_DIMENSION_VALUE),
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected ListMetrics to answer 200, got {status} {body:?}"
    );
    body["Metrics"].as_array().cloned().unwrap_or_default()
}

/// The scaling activities the target's log holds.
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

/// The `Cause` of every activity the log holds.
fn causes(listed: &[Value]) -> Vec<String> {
    listed
        .iter()
        .map(|activity| activity["Cause"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// Keep the fed series breaching until `alarm_name` reports `wanted`, answering what it last
/// read.
async fn awaited_alarm_state(
    emulator: &Emulator,
    alarm_name: &str,
    wanted: &str,
    case: &str,
) -> String {
    let deadline = Instant::now() + LEG_WAIT;
    loop {
        publish_fed_breach(emulator, case).await;
        let last = alarm_state(emulator, alarm_name, case).await;
        if last == wanted || Instant::now() >= deadline {
            return last;
        }
        tokio::time::sleep(LEG_POLL).await;
    }
}

/// Keep the fed series breaching until the ECS service's `desiredCount` satisfies `reached`,
/// answering every DISTINCT count it was reported at in the order they were read.
async fn awaited_desired_count(
    emulator: &Emulator,
    cluster: &str,
    service: &str,
    reached: impl Fn(i64) -> bool,
    case: &str,
) -> Vec<i64> {
    let deadline = Instant::now() + LEG_WAIT;
    let mut readings: Vec<i64> = Vec::new();
    loop {
        publish_fed_breach(emulator, case).await;
        let count = emulator.ecs_desired_count(cluster, service).await;
        if readings.last() != Some(&count) {
            readings.push(count);
        }
        if reached(count) || Instant::now() >= deadline {
            return readings;
        }
        tokio::time::sleep(LEG_POLL).await;
    }
}

/// Keep the fed series breaching until some capacity movement of the target was caused by
/// `wanted`.
async fn await_movement_caused_by(
    emulator: &Emulator,
    resource_id: &str,
    wanted: &str,
    case: &str,
) {
    let deadline = Instant::now() + LEG_WAIT;
    loop {
        publish_fed_breach(emulator, case).await;
        let listed = activities(emulator, resource_id, case).await;
        let named = listed
            .iter()
            .filter(|activity| !describes_the_trigger(activity))
            .any(|activity| activity["Cause"] == Value::String(wanted.to_string()));
        if named {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a capacity movement caused by {wanted:?}, got {:?}",
            causes(&listed)
        );
        tokio::time::sleep(LEG_POLL).await;
    }
}

/// Drive one row end to end: the estate, both policies, both alarms, and what the arm the
/// never-fed alarm carries leaves that alarm doing while the fed twin keeps breaching beside it.
async fn drive_arm(row: &ArmRow) {
    let case = row.case;
    let emulator = Emulator::empty();
    let cluster = "unfed-arms";
    let service = "web";
    let resource_id = emulator
        .given_ecs_service(cluster, service, STARTING_COUNT)
        .await;
    let started = emulator.ecs_desired_count(cluster, service).await;
    assert_eq!(
        started, STARTING_COUNT,
        "case {case:?}: expected the service to be created wanting {STARTING_COUNT} task(s), got \
         {started}"
    );
    register(&emulator, &resource_id, case).await;

    // Two policies of that one target: the one the FED alarm drives, whose long wait keeps it to
    // its single step, and the one the never-fed alarm would drive, which asks for no wait at
    // all — so an execution the arm does not authorise would show up at once.
    let control_arn = put_step_policy(
        &emulator,
        &resource_id,
        CONTROL_POLICY,
        CONTROL_ADJUSTMENT,
        3_600,
        case,
    )
    .await;
    let subject_arn = put_step_policy(
        &emulator,
        &resource_id,
        SUBJECT_POLICY,
        SUBJECT_ADJUSTMENT,
        0,
        case,
    )
    .await;
    // The fed twin names the default arm, so nothing but a graded, really published datapoint
    // can move it; the subject names the arm this row is about.
    put_alarm(
        &emulator,
        CONTROL_ALARM,
        FED_DIMENSION_VALUE,
        "missing",
        &control_arn,
        case,
    )
    .await;
    put_alarm(
        &emulator,
        SUBJECT_ALARM,
        UNFED_DIMENSION_VALUE,
        row.treat_missing_data,
        &subject_arn,
        case,
    )
    .await;

    // Whatever the arm says, the series nothing publishes into is a series the store holds
    // nothing of.
    let listed = listed_unfed_metrics(&emulator, case).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: expected ListMetrics to report no series for the dimension nothing \
         publishes into, got {listed:?}"
    );

    if row.executes {
        // The arm that counts an empty period as a breach satisfies the comparison over a series
        // that holds nothing, so the alarm transitions and the policy its action list names
        // moves the capacity — which the log says WHY about.
        let state = awaited_alarm_state(&emulator, SUBJECT_ALARM, ALARM, case).await;
        assert_eq!(
            state, ALARM,
            "case {case:?}: expected the alarm over the never-published series to be put in \
             {ALARM} by its missing-data arm, got {state:?}"
        );
        let history = state_update_history(&emulator, SUBJECT_ALARM, case).await;
        assert_eq!(
            !history.is_empty(),
            row.records_state_update,
            "case {case:?}: expected recording a StateUpdate for that alarm to be {}, got \
             {history:?}",
            row.records_state_update
        );
        let wanted = alarm_triggered_cause(SUBJECT_ALARM, SUBJECT_POLICY);
        await_movement_caused_by(&emulator, &resource_id, &wanted, case).await;
        let readings = awaited_desired_count(
            &emulator,
            cluster,
            service,
            |count| count >= STARTING_COUNT + SUBJECT_ADJUSTMENT,
            case,
        )
        .await;
        let reached = readings.last().copied().unwrap_or_default();
        assert!(
            reached >= STARTING_COUNT + SUBJECT_ADJUSTMENT,
            "case {case:?}: expected that alarm's policy to move the desiredCount to at least \
             {}, got {reached} after reading {readings:?}",
            STARTING_COUNT + SUBJECT_ADJUSTMENT
        );
        assert!(
            reached <= MAX_CAPACITY,
            "case {case:?}: expected the movement to stay inside the registered window, got \
             {reached} after reading {readings:?}"
        );
        return;
    }

    // Every other arm: the POSITIVE control first, so "nothing moved" is a statement about an
    // emulator that does act on a breaching alarm. The fed series breaches, its alarm grades the
    // datapoints into ALARM, and the policy that alarm names moves the capacity by its one step.
    let state = awaited_alarm_state(&emulator, CONTROL_ALARM, ALARM, case).await;
    assert_eq!(
        state, ALARM,
        "case {case:?}: expected the alarm on the fed series to grade the published datapoints \
         into {ALARM}, got {state:?}"
    );
    let readings =
        awaited_desired_count(&emulator, cluster, service, |count| count >= AFTER_CONTROL, case)
            .await;
    let reached = readings.last().copied().unwrap_or_default();
    assert_eq!(
        reached, AFTER_CONTROL,
        "case {case:?}: expected the fed alarm's transition to move the desiredCount to \
         {AFTER_CONTROL}, got {reached} after reading {readings:?}"
    );

    // And then the invariant the arm owes, WATCHED rather than looked at once, so a late
    // transition or a late execution fails here.
    let watch_until = Instant::now() + QUIET_WATCH;
    loop {
        publish_fed_breach(&emulator, case).await;
        let state = alarm_state(&emulator, SUBJECT_ALARM, case).await;
        assert_eq!(
            state, row.state,
            "case {case:?}: expected the alarm over the never-published series to report {:?}, \
             got {state:?}",
            row.state
        );
        let held = emulator.ecs_desired_count(cluster, service).await;
        assert_eq!(
            held, AFTER_CONTROL,
            "case {case:?}: expected the capacity to hold at {AFTER_CONTROL} while that alarm \
             executed nothing, got {held}"
        );
        let history = state_update_history(&emulator, SUBJECT_ALARM, case).await;
        assert_eq!(
            !history.is_empty(),
            row.records_state_update,
            "case {case:?}: expected recording a StateUpdate for that alarm to be {}, got \
             {history:?}",
            row.records_state_update
        );
        let into_alarm: Vec<&Value> = history
            .iter()
            .filter(|item| {
                item["HistorySummary"]
                    .as_str()
                    .is_some_and(|summary| summary.contains(ALARM))
            })
            .collect();
        assert!(
            into_alarm.is_empty(),
            "case {case:?}: expected no history item recording a move into {ALARM} for that \
             alarm, got {into_alarm:?}"
        );
        let named: Vec<String> = causes(&activities(&emulator, &resource_id, case).await)
            .into_iter()
            .filter(|cause| cause.contains(SUBJECT_ALARM))
            .collect();
        assert!(
            named.is_empty(),
            "case {case:?}: expected no scaling activity to name that alarm in its Cause, got \
             {named:?}"
        );
        if Instant::now() >= watch_until {
            break;
        }
        tokio::time::sleep(LEG_POLL).await;
    }
}

/// One test per row, so each arm drives its own estate and the rows do not share a clock.
#[tokio::test]
async fn a_breaching_arm_executes_the_policy_of_an_alarm_over_an_empty_series() {
    drive_arm(&ARM_CATALOG[0]).await;
}

/// See [`a_breaching_arm_executes_the_policy_of_an_alarm_over_an_empty_series`].
#[tokio::test]
async fn a_not_breaching_arm_executes_nothing_for_an_alarm_over_an_empty_series() {
    drive_arm(&ARM_CATALOG[1]).await;
}

/// See [`a_breaching_arm_executes_the_policy_of_an_alarm_over_an_empty_series`].
#[tokio::test]
async fn an_ignore_arm_executes_nothing_for_an_alarm_over_an_empty_series() {
    drive_arm(&ARM_CATALOG[2]).await;
}

/// See [`a_breaching_arm_executes_the_policy_of_an_alarm_over_an_empty_series`].
#[tokio::test]
async fn a_missing_arm_executes_nothing_for_an_alarm_over_an_empty_series() {
    drive_arm(&ARM_CATALOG[3]).await;
}
