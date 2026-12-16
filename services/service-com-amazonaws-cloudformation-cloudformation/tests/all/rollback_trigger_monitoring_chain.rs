// SPDX-License-Identifier: CC0-1.0

//! WHICH stack operation a rollback trigger monitors when a stack has been updated more than
//! once, and what the rollback its alarm forces puts back.
//!
//! RULE under test: **a stack operation is monitored only by the rollback triggers of the
//! configuration IT runs under, and only while it is in flight — the deployment itself plus the
//! `MonitoringTimeInMinutes` CloudFormation watches "after the stack creation or update
//! operation deploys all necessary resources"
//! (`RollbackConfiguration$MonitoringTimeInMinutes`) — so an alarm that enters `ALARM` inside
//! that period rolls back exactly the operation in flight, putting the resources back to what
//! the PREVIOUSLY COMPLETED operation left, while an alarm named only by the configuration of
//! an operation that has already concluded rolls nothing back.**
//!
//! "If any of the alarms you specify goes to ALARM state during the stack operation or this
//! monitoring period, CloudFormation rolls back the entire stack operation"
//! (`RollbackConfiguration$RollbackTriggers`): the monitoring period is the half of that
//! sentence that bites AFTER the change has landed, and the operation it rolls back is the one
//! being monitored — an earlier update that completed under its own configuration is over, and
//! a rollback puts the stack back to the configuration that update left, not to the one the
//! stack was created with.
//!
//! The rows differ along what the rule generalises over: how many updates COMPLETED before the
//! monitored one (so a rollback has more than one earlier revision to choose between), how many
//! triggers monitor it and which of them breaches, the `MonitoringTimeInMinutes` asked for
//! (including the maximum the member admits), and whether the breach also drives the concluded
//! updates' own trigger alarms into `ALARM`. The last test is the other side of the rule: a
//! breach of ONLY a concluded update's trigger, which must roll nothing back.
//!
//! No state is forced with `SetAlarmState`: each alarm starts in `OK` on Amazon CloudWatch's own
//! evaluation of a series nothing published a datapoint for, and reaches `ALARM` on its own
//! evaluation of the datapoints a breach publishes — so what rolls a stack back here is a state
//! CloudWatch really computed. Nothing is waited out either: an alarm's state and a stack's
//! terminal status are both due at instants this emulator records, so each is POLLED for until
//! it holds, and a monitoring period is made to ELAPSE by pulling the operation's due instant
//! into the past rather than by spending its minutes on the wall clock.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::{status, MAX_TRIGGER_MONITORING};

use crate::change_set_lifecycle::settle_the_store;
use crate::cloudwatch_alarm_and_ecs_service_resources::cloudwatch;
use crate::harness::{
    call, create_stack, member, router_with_engine, stack_event_reasons, stack_own_events, store,
    xml_blocks, xml_text, REGION, SETTLE_DEADLINE, SETTLE_POLL_INTERVAL,
};
use crate::stack_lifecycle::sns;

/// The `Type` a trigger naming a metric alarm carries ("Specify either AWS::CloudWatch::Alarm
/// or AWS::CloudWatch::CompositeAlarm resource types", `RollbackTrigger$Type`).
const TRIGGER_TYPE: &str = "AWS::CloudWatch::Alarm";

/// The namespace every alarm below watches a metric of its OWN in, so one breach moves one
/// alarm and nothing else.
const METRIC_NAMESPACE: &str = "Sim/Chained";

/// The alarm list `DescribeAlarms` reports a metric alarm in.
const METRIC_ALARMS: &str = "MetricAlarms";

/// The `Period` every alarm watches, in seconds, and the threshold a breach passes.
const ALARM_PERIOD: i32 = 60;
const ALARM_THRESHOLD: f64 = 1.0;
const BREACHING_VALUE: f64 = 5.0;

/// How many periods BACK a breach publishes a datapoint for, beside the one in the period the
/// clock is in: CloudWatch grades closed periods, so a canary publishing every period is what
/// takes an alarm into `ALARM`.
const BREACHED_PERIODS: i32 = 3;

/// The `TreatMissingData` that settles an alarm over a series with no datapoints in `OK`
/// ("notBreaching — the alarm doesn't go to ALARM").
const NOT_BREACHING: &str = "notBreaching";

/// The two `StateValue` values the alarms below are read in.
const OK_STATE: &str = "OK";
const ALARM_STATE: &str = "ALARM";

/// The topic property every deployment here changes: `DisplayName` is settable on a live topic,
/// so each revision is an in-place change and what Amazon SNS holds afterwards says which
/// revision is in force.
const WATCHED_ATTRIBUTE: &str = "DisplayName";

/// The `DisplayName` the monitored update declares — the one a rollback must NOT leave behind.
const MONITORED_REVISION: &str = "the revision the monitored update declares";

/// The `DisplayName` the create deploys, and the one the `nth` completed update deploys after
/// it: each revision is distinguishable, so a rollback that puts back the wrong one is caught.
fn deployed_revision(nth: usize) -> String {
    if nth == 0 {
        "the revision the create deployed".to_string()
    } else {
        format!("the revision completed update {nth} deployed")
    }
}

/// The reason a rollback its triggers forced reports, spelled out HERE rather than taken from
/// the service's own formatter: the fixed text "The following CloudWatch Alarms were in ALARM
/// state: " and then the alarms that were in that state, by NAME, comma-separated — nothing
/// around the list and nothing after it. (Recorded behaviour: the model carries no stack-event
/// reason strings.)
fn expected_reason(alarms: &[&str]) -> String {
    format!(
        "The following CloudWatch Alarms were in ALARM state: {}",
        alarms.join(", ")
    )
}

/// The one-topic template, with `display_name` as the topic's `DisplayName`.
fn template(topic: &str, display_name: &str) -> String {
    json!({
        "Resources": {
            "Topic": {
                "Type": "AWS::SNS::Topic",
                "Properties": {"TopicName": topic, "DisplayName": display_name},
            }
        }
    })
    .to_string()
}

/// A metric alarm over a series NOTHING has published a datapoint for, which CloudWatch's own
/// evaluation therefore settles in `OK`. Answers the ARN CloudWatch publishes for it, which is
/// what a rollback trigger names.
async fn quiet_alarm(router: &MultiServiceRouter, case: &str, name: &str, metric: &str) -> String {
    let (code, body) = cloudwatch(
        router,
        "PutMetricAlarm",
        &json!({
            "AlarmName": name,
            "Namespace": METRIC_NAMESPACE,
            "MetricName": metric,
            "Statistic": "Maximum",
            "Period": ALARM_PERIOD,
            "EvaluationPeriods": 1,
            "Threshold": ALARM_THRESHOLD,
            "ComparisonOperator": "GreaterThanOrEqualToThreshold",
            "TreatMissingData": NOT_BREACHING,
        }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: PutMetricAlarm({name:?}) must answer 200, got {code} {body}"
    );
    alarm_in_state(router, case, name, OK_STATE).await
}

/// Publish datapoints PAST the threshold of the alarm watching `metric`, over the periods that
/// alarm grades — the breach a client's canary reports once the change is live.
async fn breach(router: &MultiServiceRouter, case: &str, metric: &str) {
    let now_secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    let period = f64::from(ALARM_PERIOD);
    let data: Vec<Value> = (0..=BREACHED_PERIODS)
        .map(|back| {
            json!({
                "MetricName": metric,
                "Value": BREACHING_VALUE,
                "Unit": "Count",
                "Timestamp": now_secs - f64::from(back) * period,
            })
        })
        .collect();
    let (code, body) = cloudwatch(
        router,
        "PutMetricData",
        &json!({"Namespace": METRIC_NAMESPACE, "MetricData": data}),
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: PutMetricData({metric:?}) must answer 200, got {code} {body}"
    );
}

/// The alarm `name` once CloudWatch reports it in `expected`, answered with the ARN CloudWatch
/// publishes for it.
///
/// An alarm's state is EVALUATED rather than written here, and each evaluation is due at an
/// instant that service records, so the state is POLLED for until it holds.
async fn alarm_in_state(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    expected: &str,
) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (code, document) = cloudwatch(
            router,
            "DescribeAlarms",
            &json!({"AlarmNames": [name], "AlarmTypes": ["MetricAlarm"]}),
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeAlarms({name:?}) must answer 200, got {code} {document}"
        );
        let alarm = document
            .get(METRIC_ALARMS)
            .and_then(Value::as_array)
            .and_then(|alarms| alarms.first())
            .cloned()
            .unwrap_or(Value::Null);
        if alarm.get("StateValue").and_then(Value::as_str) == Some(expected) {
            let arn = alarm
                .get("AlarmArn")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                !arn.is_empty(),
                "case {case:?}: expected CloudWatch to report an ARN for {name:?}, got {alarm}"
            );
            return arn;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected CloudWatch to report {name:?} in {expected:?}, got {alarm}"
        );
        tokio::time::sleep(SETTLE_POLL_INTERVAL).await;
    }
}

/// The `RollbackConfiguration` members naming one trigger per entry of `arns`, with the
/// monitoring period `minutes` states.
fn rollback_configuration(arns: &[String], minutes: &str) -> Vec<(String, String)> {
    let mut members = vec![member(
        "RollbackConfiguration.MonitoringTimeInMinutes",
        minutes,
    )];
    for (index, arn) in arns.iter().enumerate() {
        let position = index + 1;
        members.push(member(
            &format!("RollbackConfiguration.RollbackTriggers.member.{position}.Arn"),
            arn,
        ));
        members.push(member(
            &format!("RollbackConfiguration.RollbackTriggers.member.{position}.Type"),
            TRIGGER_TYPE,
        ));
    }
    members
}

/// The `StackStatus` a plain read reports for `stack` right now — a read that materialises
/// whatever the clock has made due, and so would materialise a rollback a trigger forced.
async fn stack_status(case: &str, router: &MultiServiceRouter, stack: &str) -> String {
    let (code, body) = call(router, "DescribeStacks", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStacks({stack}) must answer 200, got {code} {body}"
    );
    xml_text(&body, "StackStatus").unwrap_or_default()
}

/// Settle every transition this store owes, and answer the `DescribeStacks` body the stack was
/// reported SETTLED by — the first read whose `StackStatus` is not an operation in flight.
///
/// Called only where a terminal status is what the rule expects: an operation still watching
/// its monitoring period is deliberately left in flight, and is read with [`stack_status`].
async fn settled_stack(
    case: &str,
    router: &MultiServiceRouter,
    engine: &::std::sync::Arc<engine::InMemoryEngine>,
    stack: &str,
) -> String {
    for _ in 0..512 {
        settle_the_store(router, engine).await;
        let (code, body) = call(router, "DescribeStacks", &[member("StackName", stack)]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: DescribeStacks({stack}) must answer 200, got {code} {body}"
        );
        let reported = xml_text(&body, "StackStatus").unwrap_or_default();
        if !reported.is_empty() && !reported.ends_with("_IN_PROGRESS") {
            return body;
        }
    }
    panic!("case {case:?}: the stack {stack} never settled");
}

/// Make the monitoring period of every operation in flight ELAPSE, by pulling the operation's
/// own due instant far enough into the past that the period it asked for is through, then let a
/// read materialise what is now due.
///
/// The period is watched from the instant the operation's resources are deployed and is bounded
/// by the ceiling this emulator holds one operation open for, so an instant that far back ends
/// any period a request can ask for. Spending those minutes on the wall clock instead would make
/// the case a race against the machine.
async fn let_the_monitoring_period_elapse(
    router: &MultiServiceRouter,
    engine: &::std::sync::Arc<engine::InMemoryEngine>,
) {
    {
        let state = store(engine);
        let mut held = state.lock();
        let past = SystemTime::now() - MAX_TRIGGER_MONITORING - Duration::from_secs(60);
        for stack in &mut held.stacks {
            if let Some(pending) = stack.pending.as_mut() {
                pending.due_at = past;
            }
        }
    }
    let (code, body) = call(router, "ListStacks", &[]).await;
    assert_eq!(
        code, 200,
        "the read that settles what is now due must succeed, got {code} {body}"
    );
}

/// The `DisplayName` Amazon SNS holds for the topic `arn` names — the owning service's own read,
/// which is what says which revision is really in force.
async fn display_name(case: &str, router: &MultiServiceRouter, arn: &str) -> String {
    let (code, body) = sns(router, "GetTopicAttributes", &[("TopicArn", arn)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: GetTopicAttributes({arn}) must answer 200, got {code} {body}"
    );
    xml_blocks(&body, "entry")
        .iter()
        .find(|entry| xml_text(entry, "key").as_deref() == Some(WATCHED_ATTRIBUTE))
        .and_then(|entry| xml_text(entry, "value"))
        .unwrap_or_default()
}

/// The ARN the stack published for its topic — the handle the owning service is read by.
async fn topic_arn(case: &str, router: &MultiServiceRouter, stack: &str) -> String {
    let (code, body) = call(
        router,
        "DescribeStackResource",
        &[
            member("StackName", stack),
            member("LogicalResourceId", "Topic"),
        ],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackResource({stack}) must answer 200, got {code} {body}"
    );
    xml_text(&body, "PhysicalResourceId").unwrap_or_default()
}

/// The `ResourceStatusReason` of every event the stack recorded for its OWN transition into
/// `wanted`.
async fn own_event_reasons(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    wanted: &str,
) -> Vec<String> {
    stack_own_events(router, case, stack)
        .await
        .into_iter()
        .filter(|event| event.resource_status == wanted)
        .map(|event| event.reason)
        .collect()
}

/// One row: how many updates COMPLETE before the monitored one, how many triggers monitor it,
/// which of those the row breaches, the period it asks for, and whether the breach also drives
/// the concluded updates' own trigger alarms into `ALARM`.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// Updates that complete, each under a configuration of its own, before the monitored one.
    completed_updates: usize,
    /// How many triggers the monitored update's configuration names.
    triggers: usize,
    /// Which of them (by index) the row drives into `ALARM` once the change has landed.
    breached: usize,
    /// `RollbackConfiguration$MonitoringTimeInMinutes`, as the request states it.
    monitoring: &'static str,
    /// Whether the breach also drives the concluded updates' trigger alarms into `ALARM`.
    breach_the_concluded_triggers: bool,
}

/// The rows, spanning the class the rule covers.
///
/// The periods are stated in minutes the member admits ("minimum value is 0" and a maximum of
/// 180, `RollbackConfiguration$MonitoringTimeInMinutes`), and every one of them is still being
/// watched when the row breaches — no row's outcome turns on how long a period runs for, which
/// the crate's own window table owns.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one completed update, then the monitored update's only trigger breaches",
            stack: "rbtc-one-completed",
            completed_updates: 1,
            triggers: 1,
            breached: 0,
            monitoring: "5",
            breach_the_concluded_triggers: true,
        },
        Row {
            case: "one completed update, then the second of two triggers breaches",
            stack: "rbtc-second-trigger",
            completed_updates: 1,
            triggers: 2,
            breached: 1,
            monitoring: "180",
            breach_the_concluded_triggers: false,
        },
        Row {
            case: "two completed updates, then the first of two triggers breaches",
            stack: "rbtc-two-completed",
            completed_updates: 2,
            triggers: 2,
            breached: 0,
            monitoring: "3",
            breach_the_concluded_triggers: true,
        },
    ]
}

/// Drive one row end to end and assert the rule over it.
async fn assert_the_row(row: &Row) {
    let case = row.case;
    let (router, engine) = router_with_engine();
    let topic = format!("{}-topic", row.stack);

    // The alarms: one per completed update, named as that update's own trigger, and the ones
    // monitoring the final update. Every one of them starts in `OK`, so nothing is in `ALARM`
    // when any of these operations begins.
    let mut concluded_alarms = Vec::new();
    let mut concluded_metrics = Vec::new();
    for index in 0..row.completed_updates {
        let name = format!("{}-done-{index}", row.stack);
        let metric = format!("{}-done-metric-{index}", row.stack);
        let arn = quiet_alarm(&router, case, &name, &metric).await;
        concluded_alarms.push((name, arn));
        concluded_metrics.push(metric);
    }
    let mut gate_names = Vec::new();
    let mut gate_arns = Vec::new();
    let mut gate_metrics = Vec::new();
    for index in 0..row.triggers {
        let name = format!("{}-gate-{index}", row.stack);
        let metric = format!("{}-gate-metric-{index}", row.stack);
        gate_arns.push(quiet_alarm(&router, case, &name, &metric).await);
        gate_names.push(name);
        gate_metrics.push(metric);
    }

    // The stack, carrying the revision the create deployed.
    let (code, body) = create_stack(
        &router,
        row.stack,
        &template(&topic, &deployed_revision(0)),
        &[],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack under test must be created, got {code} {body}"
    );
    let created = settled_stack(case, &router, &engine, row.stack).await;
    assert_eq!(
        xml_text(&created, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: the stack under test must reach CREATE_COMPLETE, got {created} because \
         {:?}",
        stack_event_reasons(&router, REGION, row.stack).await
    );
    let topic = topic_arn(case, &router, row.stack).await;

    // The updates that COMPLETE before the monitored one, each monitored by a trigger of its
    // own while it runs. The last of them is the revision a rollback of the monitored update
    // has to put back.
    for (index, (_, arn)) in concluded_alarms.iter().enumerate() {
        let revision = deployed_revision(index + 1);
        let members = [
            vec![
                member("StackName", row.stack),
                member("TemplateBody", &template(&format!("{}-topic", row.stack), &revision)),
            ],
            rollback_configuration(std::slice::from_ref(arn), "0"),
        ]
        .concat();
        let (code, body) = call(&router, "UpdateStack", &members).await;
        assert_eq!(
            code, 200,
            "case {case:?}: completed update {index} must be accepted, got {code} {body}"
        );
        let settled = settled_stack(case, &router, &engine, row.stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(status::UPDATE_COMPLETE),
            "case {case:?}: completed update {index} must reach UPDATE_COMPLETE, got {settled} \
             because {:?}",
            stack_event_reasons(&router, REGION, row.stack).await
        );
        let held = display_name(case, &router, &topic).await;
        assert_eq!(
            held, revision,
            "case {case:?}: completed update {index} must leave its revision in force, got \
             {held:?}"
        );
    }
    let last_completed = deployed_revision(row.completed_updates);

    // The MONITORED update. Its change lands at once — the owning service holds the revision it
    // declares from here on — which is what opens the monitoring period it asked for.
    let members = [
        vec![
            member("StackName", row.stack),
            member(
                "TemplateBody",
                &template(&format!("{}-topic", row.stack), MONITORED_REVISION),
            ),
        ],
        rollback_configuration(&gate_arns, row.monitoring),
    ]
    .concat();
    let (code, body) = call(&router, "UpdateStack", &members).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the monitored update must be accepted, got {code} {body}"
    );
    let applied = display_name(case, &router, &topic).await;
    assert_eq!(
        applied, MONITORED_REVISION,
        "case {case:?}: the monitored update's change must land before its period is watched, \
         got {applied:?}"
    );
    let in_flight = stack_status(case, &router, row.stack).await;
    assert!(
        in_flight.ends_with("_IN_PROGRESS"),
        "case {case:?}: an update watching its monitoring period is still in flight, got \
         {in_flight:?}"
    );

    // The breach, after the change has landed and inside the period: the monitored trigger's
    // alarm, and — where the row asks for it — the concluded updates' trigger alarms too.
    breach(&router, case, &gate_metrics[row.breached]).await;
    alarm_in_state(&router, case, &gate_names[row.breached], ALARM_STATE).await;
    if row.breach_the_concluded_triggers {
        for (index, metric) in concluded_metrics.iter().enumerate() {
            breach(&router, case, metric).await;
            alarm_in_state(&router, case, &concluded_alarms[index].0, ALARM_STATE).await;
        }
    }

    // The monitored update is rolled back WHOLE...
    let settled = settled_stack(case, &router, &engine, row.stack).await;
    let reported = xml_text(&settled, "StackStatus").unwrap_or_default();
    assert_eq!(
        reported,
        status::UPDATE_ROLLBACK_COMPLETE,
        "case {case:?}: an alarm firing inside the monitoring period rolls the update back, got \
         {reported:?} with the reasons {:?}",
        stack_event_reasons(&router, REGION, row.stack).await
    );

    // ...reported, exactly once, where a client reads WHICH alarm aborted the deploy, naming
    // the alarm the monitored configuration named — never one a concluded update's did.
    let expected = expected_reason(&[gate_names[row.breached].as_str()]);
    let rollback_events = own_event_reasons(
        case,
        &router,
        row.stack,
        status::UPDATE_ROLLBACK_IN_PROGRESS,
    )
    .await;
    assert_eq!(
        rollback_events,
        vec![expected],
        "case {case:?}: exactly one rollback event names the alarms that were in ALARM, got \
         {rollback_events:?}"
    );

    // ...and the revision in force afterwards is the one the PREVIOUS, completed update left.
    let restored = display_name(case, &router, &topic).await;
    assert_eq!(
        restored, last_completed,
        "case {case:?}: the rolled-back update must put back what the previous completed update \
         left, got {restored:?}"
    );
}

/// RULE (above): an alarm a trigger of the update IN FLIGHT names, entering `ALARM` inside the
/// monitoring period that update asked for, rolls that update back to the revision the
/// previously completed update left.
///
/// The rows with ONE completed update behind the monitored one.
#[tokio::test]
async fn a_breach_inside_the_period_rolls_back_to_the_previous_updates_revision() {
    for row in rows().iter().filter(|row| row.completed_updates == 1) {
        assert_the_row(row).await;
    }
}

/// RULE (above), over a stack with TWO completed updates behind the monitored one: the rollback
/// puts back the revision the LAST of them left, not the one the create deployed.
///
/// Driven as a test of its own so no single test carries every row's deployments.
#[tokio::test]
async fn a_breach_inside_the_period_rolls_back_to_the_latest_completed_revision() {
    for row in rows().iter().filter(|row| row.completed_updates == 2) {
        assert_the_row(row).await;
    }
}

/// RULE (above), the other side: an alarm named only by the configuration of an update that has
/// already CONCLUDED is monitored by nothing — the update in flight, whose own trigger is not in
/// that state, is carried out and completes, and the concluded update is never rolled back
/// again.
#[tokio::test]
async fn a_concluded_updates_trigger_alarm_rolls_nothing_back() {
    let case = "a concluded update's trigger alarm breaches while the next update is monitored";
    let stack = "rbtc-concluded-trigger";
    let (router, engine) = router_with_engine();
    let topic_name = format!("{stack}-topic");

    let stale = format!("{stack}-stale");
    let stale_metric = format!("{stack}-stale-metric");
    let stale_arn = quiet_alarm(&router, case, &stale, &stale_metric).await;
    let gate = format!("{stack}-gate");
    let gate_metric = format!("{stack}-gate-metric");
    let gate_arn = quiet_alarm(&router, case, &gate, &gate_metric).await;

    let (code, body) = create_stack(
        &router,
        stack,
        &template(&topic_name, &deployed_revision(0)),
        &[],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: the stack under test must be created, got {code} {body}"
    );
    let created = settled_stack(case, &router, &engine, stack).await;
    assert_eq!(
        xml_text(&created, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: the stack under test must reach CREATE_COMPLETE, got {created}"
    );
    let topic = topic_arn(case, &router, stack).await;

    // The update that COMPLETES under the stale alarm's trigger, for no monitoring period at
    // all: once it has concluded, nothing of it is monitored.
    let completed = deployed_revision(1);
    let members = [
        vec![
            member("StackName", stack),
            member("TemplateBody", &template(&topic_name, &completed)),
        ],
        rollback_configuration(std::slice::from_ref(&stale_arn), "0"),
    ]
    .concat();
    let (code, body) = call(&router, "UpdateStack", &members).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the first update must be accepted, got {code} {body}"
    );
    let settled = settled_stack(case, &router, &engine, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some(status::UPDATE_COMPLETE),
        "case {case:?}: the first update must reach UPDATE_COMPLETE, got {settled}"
    );

    // The next update, monitored by the gate alarm alone, watching a period of its own.
    let members = [
        vec![
            member("StackName", stack),
            member("TemplateBody", &template(&topic_name, MONITORED_REVISION)),
        ],
        rollback_configuration(std::slice::from_ref(&gate_arn), "2"),
    ]
    .concat();
    let (code, body) = call(&router, "UpdateStack", &members).await;
    assert_eq!(
        code, 200,
        "case {case:?}: the monitored update must be accepted, got {code} {body}"
    );
    let applied = display_name(case, &router, &topic).await;
    assert_eq!(
        applied, MONITORED_REVISION,
        "case {case:?}: the monitored update's change must land, got {applied:?}"
    );

    // ONLY the concluded update's alarm breaches, and the gate stays out of that state.
    breach(&router, case, &stale_metric).await;
    alarm_in_state(&router, case, &stale, ALARM_STATE).await;
    alarm_in_state(&router, case, &gate, OK_STATE).await;

    // Nothing is monitoring that alarm any more, so every read — the call that would
    // materialise a rollback the clock owed — reports the update still in flight.
    for look in 0..3 {
        let reported = stack_status(case, &router, stack).await;
        assert_eq!(
            reported,
            status::UPDATE_IN_PROGRESS,
            "case {case:?}: read {look}: a concluded update's trigger monitors nothing, got \
             {reported:?}"
        );
    }

    // ...and once the monitored update's own period is through it COMPLETES, with its revision
    // in force and no rollback event anywhere in the stack's stream.
    let_the_monitoring_period_elapse(&router, &engine).await;
    let settled = settled_stack(case, &router, &engine, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some(status::UPDATE_COMPLETE),
        "case {case:?}: an update no trigger of its own fired on completes, got {settled} \
         because {:?}",
        stack_event_reasons(&router, REGION, stack).await
    );
    let held = display_name(case, &router, &topic).await;
    assert_eq!(
        held, MONITORED_REVISION,
        "case {case:?}: the completed update's revision must stand, got {held:?}"
    );
    let rollback_events =
        own_event_reasons(case, &router, stack, status::UPDATE_ROLLBACK_IN_PROGRESS).await;
    assert!(
        rollback_events.is_empty(),
        "case {case:?}: expected no rollback event at all, got {rollback_events:?}"
    );
    // The revision the concluded update left is the one its own rollback would have put back,
    // so a stack that still reports the monitored revision never re-rolled that update back.
    assert_ne!(
        held, completed,
        "case {case:?}: the concluded update must not have been rolled back"
    );
}
