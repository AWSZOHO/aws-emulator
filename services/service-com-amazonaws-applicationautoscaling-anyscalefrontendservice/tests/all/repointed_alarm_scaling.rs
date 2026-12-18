// SPDX-License-Identifier: CC0-1.0

//! An alarm REPOINTED at another series, and the step scaling policy it drives.
//!
//! RULE: an alarm's state, its history and the actions it invokes follow the series its CURRENT
//! configuration names. An alarm watching a series the store holds no datapoint of decides
//! nothing — "if you specify `missing` […] the alarm transitions to INSUFFICIENT_DATA"
//! (`PutMetricAlarmInput$TreatMissingData`) — so it records no `StateUpdate` and invokes none of
//! its `AlarmActions`; and a later `PutMetricAlarm` that writes the SAME alarm name onto a series
//! that IS being published replaces the configuration completely ("the update completely
//! overwrites the previous configuration of the alarm", `PutMetricAlarm`), so the alarm is
//! evaluated against the series it now names, transitions into `ALARM`, and invokes the actions
//! that state names — which executes the step scaling policy whose `PolicyARN` is one of them and
//! records a scaling activity whose "Cause" "describes what caused the scaling activity to
//! happen" (`ScalingActivity$Cause`) by naming that alarm and that policy.
//!
//! The class the rows span is WHICH part of the watched series' identity the repair moves the
//! alarm across — the identity of a series being its namespace, its metric name and its dimension
//! set (`Metric$Namespace`, `$MetricName`, `$Dimensions`) — because the rule is about the series
//! the configuration NAMES and not about any one member of the configuration that names it. Each
//! row starts its subject alarm on a series differing from the fed one in exactly that respect,
//! holds it there, and then repairs it onto the fed series.
//!
//! Every leg goes through the front door a client uses: the cluster and service through Amazon
//! ECS, the target and the policies through Application Auto Scaling, the alarms, the datapoints
//! and the alarm history through CloudWatch, and every value asserted is read back with
//! `DescribeServices`, `DescribeAlarms`, `DescribeAlarmHistory`, `ListMetrics` and
//! `DescribeScalingActivities`.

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

/// The capacity the control policy's one step leaves the service at.
const CONTROL_ADJUSTMENT: i64 = 1;
const AFTER_CONTROL: i64 = STARTING_COUNT + CONTROL_ADJUSTMENT;

/// The step the subject policy asks for once its alarm is repaired.
const SUBJECT_ADJUSTMENT: i64 = 2;

/// The metric namespace the suite's own series live in, and the series the client FEEDS inside
/// it: a customer namespace, so its datapoints are published over the wire the way a client
/// publishes them.
const METRIC_NAMESPACE: &str = "Emulator/RepointedAlarm";
const METRIC_NAME: &str = "Load";
const DIMENSION_NAME: &str = "Driver";
const FED_DIMENSION_VALUE: &str = "fed";

/// The threshold both alarms compare against, and how far past it every published datapoint is.
const THRESHOLD: f64 = 50.0;
const BREACH: f64 = 25.0;

/// The cadence the alarms are evaluated at, in seconds: the shortest CloudWatch grades an alarm
/// on — "Valid values are 10, 20, 30, and any multiple of 60" (`PutMetricAlarmInput$Period`) — so
/// a datapoint published inside a poll is graded inside the same poll.
const ALARM_PERIOD_SECS: i32 = 10;

/// The policies, and the alarms wired to them.
const CONTROL_POLICY: &str = "control-out";
const CONTROL_ALARM: &str = "control-alarm";
const SUBJECT_POLICY: &str = "subject-out";
const SUBJECT_ALARM: &str = "subject-alarm";

/// How long a leg that expects something to move keeps looking, and how often it looks.
///
/// Nothing in the emulator sleeps for a leg: each poll is the TEST waiting for what the clock
/// owes (the alarm's evaluation, the execution that follows it, the capacity the owning service
/// then reports), so a leg that never arrives fails on the value it last read rather than on how
/// fast the host ran. Generous, so a loaded machine cannot turn a slow leg into a failure.
const LEG_WAIT: Duration = Duration::from_secs(90);
/// See [`LEG_WAIT`].
const LEG_POLL: Duration = Duration::from_millis(200);

/// How long the leg that expects NOTHING to move keeps watching the subject alarm: several
/// evaluation cadences of it, which is many passes of the scaling clock — far more than one pass
/// needs to move a capacity it is owed.
const QUIET_WATCH: Duration = Duration::from_secs(4);

/// One series a row's alarm watches: everything that identifies it.
#[derive(Clone, Copy)]
struct Series {
    namespace: &'static str,
    metric_name: &'static str,
    dimensions: &'static [(&'static str, &'static str)],
}

/// The series the client publishes into throughout every row.
const FED_SERIES: Series = Series {
    namespace: METRIC_NAMESPACE,
    metric_name: METRIC_NAME,
    dimensions: &[(DIMENSION_NAME, FED_DIMENSION_VALUE)],
};

/// One repair to pin: the series the subject alarm is created on, which nothing ever publishes.
struct RepairRow {
    case: &'static str,
    /// The part of the series' identity this row's alarm is repaired ACROSS.
    unfed: Series,
}

/// The rows differ in which part of the watched series' identity the repair moves the alarm
/// across: a dimension's VALUE, the metric NAME, the NAMESPACE, and a dimension set that carries
/// a further dimension — "the metrics with names that match exactly will be returned"
/// (`ListMetricsInput$MetricName`) and the dimension set beside it being what tells one series
/// from another.
const REPAIR_CATALOG: &[RepairRow] = &[
    RepairRow {
        case: "a dimension value nothing publishes",
        unfed: Series {
            namespace: METRIC_NAMESPACE,
            metric_name: METRIC_NAME,
            dimensions: &[(DIMENSION_NAME, "never-published")],
        },
    },
    RepairRow {
        case: "a metric name nothing publishes",
        unfed: Series {
            namespace: METRIC_NAMESPACE,
            metric_name: "LoadNeverPublished",
            dimensions: &[(DIMENSION_NAME, FED_DIMENSION_VALUE)],
        },
    },
    RepairRow {
        case: "a namespace nothing publishes",
        unfed: Series {
            namespace: "Emulator/RepointedAlarm/Absent",
            metric_name: METRIC_NAME,
            dimensions: &[(DIMENSION_NAME, FED_DIMENSION_VALUE)],
        },
    },
    RepairRow {
        case: "a dimension set carrying a dimension nothing publishes",
        unfed: Series {
            namespace: METRIC_NAMESPACE,
            metric_name: METRIC_NAME,
            dimensions: &[(DIMENSION_NAME, FED_DIMENSION_VALUE), ("Shard", "absent")],
        },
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

/// The dimension list a request carries for `series`.
fn dimension_list(series: &Series) -> Value {
    Value::Array(
        series
            .dimensions
            .iter()
            .map(|(name, value)| json!({"Name": name, "Value": value}))
            .collect(),
    )
}

/// The dimension FILTERS a `ListMetrics` call for `series` carries: "Only the dimensions with
/// names that match exactly will be returned" (`ListMetricsInput$Dimensions`).
fn dimension_filters(series: &Series) -> Value {
    dimension_list(series)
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

/// Register the scalable target the policies of a row scale.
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
/// "PolicyARN: The Amazon Resource Name (ARN) of the resulting scaling policy"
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

/// Write the alarm `alarm_name` onto `series`, with `policy_arn` among the actions its move into
/// `ALARM` executes — the one call that both CREATES such an alarm and REPOINTS an existing one,
/// "the update completely overwrites the previous configuration of the alarm".
async fn put_alarm(
    emulator: &Emulator,
    alarm_name: &str,
    series: &Series,
    policy_arn: &str,
    case: &str,
) {
    let (status, body) = emulator
        .call_cloudwatch(
            "PutMetricAlarm",
            json!({
                "AlarmName": alarm_name,
                "Namespace": series.namespace,
                "MetricName": series.metric_name,
                "Dimensions": dimension_list(series),
                "Statistic": "Maximum",
                "Period": ALARM_PERIOD_SECS,
                "EvaluationPeriods": 1,
                "DatapointsToAlarm": 1,
                "Threshold": THRESHOLD,
                "ComparisonOperator": "GreaterThanThreshold",
                // "If you specify `missing`, the alarm is treated as not breaching the
                // threshold": a window with no datapoint of its own decides nothing, which is
                // what leaves the alarm on the unfed series in INSUFFICIENT_DATA.
                "TreatMissingData": "missing",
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
                "Namespace": FED_SERIES.namespace,
                "MetricData": [{
                    "MetricName": FED_SERIES.metric_name,
                    "Dimensions": dimension_list(&FED_SERIES),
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

/// The `StateUpdate` items one alarm's history holds: the record of each state this alarm has
/// been MOVED into, which an alarm that has decided nothing has none of.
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

/// The series `ListMetrics` reports for `series`: the metrics the store really holds under that
/// identity, which for a series nothing has published is none.
async fn listed_metrics(emulator: &Emulator, series: &Series, case: &str) -> Vec<Value> {
    let (status, body) = emulator
        .call_cloudwatch(
            "ListMetrics",
            json!({
                "Namespace": series.namespace,
                "MetricName": series.metric_name,
                "Dimensions": dimension_filters(series),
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

/// Drive one row end to end: the estate, both policies, both alarms, the control breach that
/// scales, the hold that proves the alarm on the unfed series inert, and the repair that scales
/// again.
async fn drive_repair(row: &RepairRow) {
    let case = row.case;
    let emulator = Emulator::empty();
    let cluster = "repointed";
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

    // Two policies of that one target: the control one, whose long wait keeps it to its single
    // step, and the subject one the repaired alarm executes, which asks for no wait at all.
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
    put_alarm(&emulator, CONTROL_ALARM, &FED_SERIES, &control_arn, case).await;
    put_alarm(&emulator, SUBJECT_ALARM, &row.unfed, &subject_arn, case).await;

    // LEG ONE, the control: the fed series breaches, that alarm grades it into `ALARM`, and the
    // policy its action list names moves the capacity by its one step.
    let state = awaited_alarm_state(&emulator, CONTROL_ALARM, "ALARM", case).await;
    assert_eq!(
        state, "ALARM",
        "case {case:?}: expected the alarm on the fed series to grade the published datapoints \
         into ALARM, got {state:?}"
    );
    let readings =
        awaited_desired_count(&emulator, cluster, service, |count| count >= AFTER_CONTROL, case)
            .await;
    let reached = readings.last().copied().unwrap_or_default();
    assert_eq!(
        reached, AFTER_CONTROL,
        "case {case:?}: expected the control alarm's transition to move the desiredCount to \
         {AFTER_CONTROL}, got {reached} after reading {readings:?}"
    );

    // LEG TWO, the hold: the subject alarm watches a series the store holds nothing of, so it
    // decides nothing — no state, no history item, no action — however long the fed series goes
    // on breaching beside it. The invariant is WATCHED rather than looked at once, so a late
    // transition or a late execution fails here.
    let watch_until = Instant::now() + QUIET_WATCH;
    loop {
        publish_fed_breach(&emulator, case).await;
        let state = alarm_state(&emulator, SUBJECT_ALARM, case).await;
        assert_eq!(
            state, "INSUFFICIENT_DATA",
            "case {case:?}: expected the alarm on the series nothing publishes to stay in \
             INSUFFICIENT_DATA, got {state:?}"
        );
        let held = emulator.ecs_desired_count(cluster, service).await;
        assert_eq!(
            held, AFTER_CONTROL,
            "case {case:?}: expected the capacity to hold at {AFTER_CONTROL} while that alarm \
             decided nothing, got {held}"
        );
        let history = state_update_history(&emulator, SUBJECT_ALARM, case).await;
        assert!(
            history.is_empty(),
            "case {case:?}: expected the alarm on the series nothing publishes to record no \
             StateUpdate, got {history:?}"
        );
        let listed = listed_metrics(&emulator, &row.unfed, case).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: expected ListMetrics to report no series for the one nothing \
             publishes, got {listed:?}"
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

    // LEG THREE, the repair: the SAME alarm name is written again onto the fed series, with the
    // same action list. The update leaves its state unchanged, so it is still the alarm that has
    // graded nothing — and the first evaluation against the series it now names moves it into
    // `ALARM`, which executes its policy.
    put_alarm(&emulator, SUBJECT_ALARM, &FED_SERIES, &subject_arn, case).await;
    let state = awaited_alarm_state(&emulator, SUBJECT_ALARM, "ALARM", case).await;
    assert_eq!(
        state, "ALARM",
        "case {case:?}: expected the repointed alarm to be evaluated against the fed series and \
         reach ALARM, got {state:?}"
    );
    let readings =
        awaited_desired_count(&emulator, cluster, service, |count| count > AFTER_CONTROL, case)
            .await;
    let reached = readings.last().copied().unwrap_or_default();
    assert!(
        reached > AFTER_CONTROL,
        "case {case:?}: expected the repaired alarm's policy to move the desiredCount past \
         {AFTER_CONTROL}, got {reached} after reading {readings:?}"
    );
    assert!(
        reached <= MAX_CAPACITY,
        "case {case:?}: expected the movement to stay inside the registered window, got \
         {reached} after reading {readings:?}"
    );

    // And the log says WHY it moved: an activity whose cause names the repaired alarm and the
    // policy its action list named.
    let deadline = Instant::now() + LEG_WAIT;
    let wanted = alarm_triggered_cause(SUBJECT_ALARM, SUBJECT_POLICY);
    loop {
        let listed = activities(&emulator, &resource_id, case).await;
        let movements: Vec<&Value> = listed
            .iter()
            .filter(|activity| !describes_the_trigger(activity))
            .collect();
        let named = movements
            .iter()
            .any(|activity| activity["Cause"] == Value::String(wanted.clone()));
        if named {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a capacity movement caused by {wanted:?}, got {:?}",
            causes(&listed)
        );
        tokio::time::sleep(LEG_POLL).await;
    }
}

/// One test per row, so each repair drives its own estate and the rows do not share a clock.
#[tokio::test]
async fn an_alarm_repointed_across_a_dimension_value_scales_the_target() {
    drive_repair(&REPAIR_CATALOG[0]).await;
}

/// See [`an_alarm_repointed_across_a_dimension_value_scales_the_target`].
#[tokio::test]
async fn an_alarm_repointed_across_a_metric_name_scales_the_target() {
    drive_repair(&REPAIR_CATALOG[1]).await;
}

/// See [`an_alarm_repointed_across_a_dimension_value_scales_the_target`].
#[tokio::test]
async fn an_alarm_repointed_across_a_namespace_scales_the_target() {
    drive_repair(&REPAIR_CATALOG[2]).await;
}

/// See [`an_alarm_repointed_across_a_dimension_value_scales_the_target`].
#[tokio::test]
async fn an_alarm_repointed_off_a_wider_dimension_set_scales_the_target() {
    drive_repair(&REPAIR_CATALOG[3]).await;
}
