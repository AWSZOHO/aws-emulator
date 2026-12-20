// SPDX-License-Identifier: CC0-1.0

//! A metric alarm whose ACTIONS ARE SWITCHED OFF withholds the Application Auto Scaling step
//! policy its action names — and switching them back on delivers the NEXT transition's step,
//! never the one that was withheld.
//!
//! RULE: "Indicates whether actions should be executed during any changes to the alarm state"
//! (`MetricAlarm$ActionsEnabled`) — so an alarm whose switch is off still evaluates its series
//! and still transitions, and invokes NONE of the actions that state names: no scaling activity
//! is recorded for the policy an action ARN points at, the alarm's history gains no `Action`
//! item, and the scaled resource keeps the capacity it holds. The actions belong to the
//! transition — "the actions to execute when this alarm transitions to the ALARM state from any
//! other state" (`PutMetricAlarmInput$AlarmActions`) — so they are invoked at it or not at all:
//! `EnableAlarmActions` does not carry out an invocation the alarm never made, and what the
//! policy then owes is the next transition into that state. That transition executes the policy
//! ONCE: one activity naming the capacity the step resolves to, the owning service holding that
//! capacity, and one `Action` history item naming the policy.
//!
//! The rows differ along what the rule generalises over: HOW the switch came to be off (the
//! create states it, and `DisableAlarmActions` turns it off on an alarm created with it on) and
//! the step the policy takes once the actions are back on.
//!
//! Why this suite is here rather than beside one service's own: the chain spans three services
//! over one engine — Amazon ECS holds the service whose task count is scaled, CloudWatch holds
//! the alarm, its action switch and the history the execution is recorded in, and Application
//! Auto Scaling owns the policy and the activity ledger — which is what `build_router` assembles.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "us-east-1";

/// The ECS cluster, task-definition family, container and service every row creates. Each row
/// builds its own emulator, so the names are the same from row to row.
const CLUSTER: &str = "mutedgate";
const FAMILY: &str = "mutedgatefamily";
const CONTAINER: &str = "app";
const SERVICE: &str = "web";

/// The namespace and dimension the target is registered in: "ecs:service:DesiredCount — The task
/// count of an ECS service" (`RegisterScalableTarget$ScalableDimension`).
const NAMESPACE: &str = "ecs";
const DIMENSION: &str = "ecs:service:DesiredCount";

/// The policy every row puts, and the alarm whose `AlarmActions` name it.
const POLICY: &str = "mutedgate-policy";
const ALARM: &str = "mutedgate-alarm";

/// The metric the alarm watches, in a customer namespace so it is one a client could publish
/// itself, and the threshold the published value crosses.
const METRIC_NAMESPACE: &str = "Emulator/MutedGate";
const METRIC_NAME: &str = "Load";
const THRESHOLD: f64 = 1.0;

/// The alarm's evaluation cadence, in seconds, and the value published against its threshold.
const ALARM_PERIOD_SECS: i64 = 60;
const BREACHING_VALUE: f64 = 2.0;

/// The account the container instance's identity document is read for, which is the account every
/// emulated ARN carries.
const ACCOUNT: &str = "000000000000";

/// The capacity window the target is registered with: a floor of none, so a row's scale-in is
/// never held at a bound.
const MIN_CAPACITY: i64 = 0;
const MAX_CAPACITY: i64 = 4;

/// The terminal `ScalingActivityStatusCode` of a movement whose capacity the owning service took
/// on, out of that enum's own values.
const SUCCESSFUL: &str = "Successful";

/// How often a poll re-reads, and how long it keeps trying.
///
/// Generous: every leg of the chain is owed by a clock — the alarm's evaluation, the reclaim of a
/// forced state, the execution that follows the transition, the fulfilment that ends the activity
/// — and each poll stops the instant its own condition holds, so the deadline only turns a
/// failure into a failure rather than a hang. Nothing is waited out by sleeping for it.
const POLL: Duration = Duration::from_millis(200);
const BUDGET: Duration = Duration::from_secs(90);

/// How long the muted leg is WATCHED for before it is called withheld: several poll rounds of the
/// alarm clock and the scaling clock, which is what would deliver an action if one were owed.
///
/// A watch and not a sleep: it re-reads the ledger, the alarm history and the scaled capacity on
/// every round and fails on the first one that shows a withheld action carried out.
const WATCH_ROUNDS: usize = 25;

/// One row: how the alarm's action switch came to be off, and the step the policy takes once it
/// is back on.
struct Row {
    case: &'static str,
    /// Whether the create states the switch off, as against `DisableAlarmActions` turning it off
    /// on an alarm created with it on.
    muted_at_creation: bool,
    /// The `desiredCount` the ECS service is created with.
    starting: i64,
    /// The `ScalingAdjustment` of the policy's single step, read as `ChangeInCapacity`.
    adjustment: i64,
    /// The capacity that step resolves to, which the activity's `Description` names.
    scaled: i64,
}

const ROWS: &[Row] = &[
    Row {
        // The recorded shape: a muted alarm over a service of one task, scaling in to none.
        case: "an alarm created with its actions switched off",
        muted_at_creation: true,
        starting: 1,
        adjustment: -1,
        scaled: 0,
    },
    Row {
        case: "an alarm whose actions DisableAlarmActions switched off",
        muted_at_creation: false,
        starting: 2,
        adjustment: 2,
        scaled: 4,
    },
];

/// The `Authorization` header a call carries while the router authenticates nothing: the
/// credential scope, which is what names the target service and its Region.
fn credential_scope(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}\
         /aws4_request, SignedHeaders=host, Signature=0"
    )
}

/// One emulator: every service the production router assembles, over one shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<aws_emulator_router::InMemoryEngine> =
        Arc::new(aws_emulator_router::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    router.set_request_authentication(false);
    router
}

/// One `awsJson1_1` call that must succeed, answered with the parsed body.
async fn json_call(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: Value,
    case: &str,
) -> Value {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header("host", &host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", credential_scope(signing_name))
        .body(Bytes::from(body.to_string().into_bytes()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = serde_json::from_slice(&payload)
        .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }));
    assert_eq!(
        status, 200,
        "case {case:?}: expected {operation} to answer 200, got {status} {parsed}"
    );
    parsed
}

/// One Amazon ECS call.
async fn ecs(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    json_call(
        router,
        "ecs",
        "AmazonEC2ContainerServiceV20141113",
        operation,
        body,
        case,
    )
    .await
}

/// One Application Auto Scaling call.
async fn aas(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    json_call(
        router,
        "application-autoscaling",
        "AnyScaleFrontendService",
        operation,
        body,
        case,
    )
    .await
}

/// One CloudWatch call.
async fn cloudwatch(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    case: &str,
) -> Value {
    json_call(
        router,
        "monitoring",
        "GraniteServiceVersion20100801",
        operation,
        body,
        case,
    )
    .await
}

/// Wall-clock now, as epoch seconds.
fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64())
}

/// A time stamp inside the newest period an evaluation GRADES: the middle of the newest window
/// that has already closed.
///
/// An evaluation grades the periods that have closed, so a datapoint meant to be graded at the
/// next evaluation is stamped here rather than in the period still being published into — which
/// is what keeps this suite's legs about the ACTION SWITCH rather than about where in a period it
/// happens to run.
fn graded_window_stamp() -> f64 {
    let period = ALARM_PERIOD_SECS as f64;
    (now_secs() / period).floor() * period - period / 2.0
}

/// The `ResourceId` an `ecs:service:DesiredCount` target names the service by: "the resource type
/// is service and the unique identifier is the cluster name and service name"
/// (`DescribeScalingActivities$ResourceId`).
fn resource_id() -> String {
    format!("service/{CLUSTER}/{SERVICE}")
}

/// The three identity members of the scalable target each row scales.
fn target() -> Value {
    json!({
        "ServiceNamespace": NAMESPACE,
        "ResourceId": resource_id(),
        "ScalableDimension": DIMENSION,
    })
}

/// Build the estate one row scales: the cluster, the revision its tasks run and the service
/// created at the row's starting count.
async fn given_estate(router: &MultiServiceRouter, row: &Row) {
    let case = row.case;
    ecs(router, "CreateCluster", json!({"clusterName": CLUSTER}), case).await;
    ecs(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": FAMILY,
            "networkMode": "bridge",
            "requiresCompatibilities": ["EC2"],
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": "public.ecr.aws/nginx/nginx:latest",
                "memory": 128,
            }],
        }),
        case,
    )
    .await;
    // "The EC2 launch type runs your tasks on Amazon EC2 instances registered to your cluster", so
    // the cluster is given one to place them on, the way the container agent registers it: a
    // movement is fulfilled once Amazon ECS is running the count it set, so a cluster with nowhere
    // to put a task would leave every row but a scale-in to none waiting on its scheduler.
    let identity_document = json!({
        "instanceId": "i-0c0ffee0c0ffee0c0",
        "region": REGION,
        "accountId": ACCOUNT,
        "imageId": "ami-00000000000000001",
        "instanceType": "m5.large",
        "availabilityZone": format!("{REGION}a"),
    })
    .to_string();
    ecs(
        router,
        "RegisterContainerInstance",
        json!({
            "cluster": CLUSTER,
            "instanceIdentityDocument": identity_document,
            // What a signature IS of cannot be checked without the key that produced it; this is
            // base64 text of the length a 2048-bit signature has.
            "instanceIdentityDocumentSignature": "ZXhhbXBsZQ".repeat(35),
        }),
        case,
    )
    .await;
    ecs(
        router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": SERVICE,
            "taskDefinition": FAMILY,
            "launchType": "EC2",
            "desiredCount": row.starting,
        }),
        case,
    )
    .await;
}

/// Register the target and put the row's step scaling policy, answering the `PolicyARN` the alarm
/// names as its action.
async fn given_policy(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    let mut registration = target();
    registration["MinCapacity"] = json!(MIN_CAPACITY);
    registration["MaxCapacity"] = json!(MAX_CAPACITY);
    aas(router, "RegisterScalableTarget", registration, case).await;

    let mut request = target();
    request["PolicyName"] = json!(POLICY);
    request["PolicyType"] = json!("StepScaling");
    request["StepScalingPolicyConfiguration"] = json!({
        "AdjustmentType": "ChangeInCapacity",
        "MetricAggregationType": "Maximum",
        // "The amount of time, in seconds, to wait for a previous scaling activity to take
        // effect": each row drives one movement, so nothing waits on another.
        "Cooldown": 0,
        // "If the metric value is above the breach threshold, the lower bound is inclusive": the
        // published value breaches ABOVE the threshold, so the step covers the interval upwards
        // from it whichever direction the adjustment moves capacity in.
        "StepAdjustments": [{
            "MetricIntervalLowerBound": 0.0,
            "ScalingAdjustment": row.adjustment,
        }],
    });
    let put = aas(router, "PutScalingPolicy", request, case).await;
    put["PolicyARN"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a PolicyARN, got {put}"))
        .to_string()
}

/// Create the alarm whose `AlarmActions` name `policy_arn`, with its action switch off as the row
/// states — either in the create, or by `DisableAlarmActions` afterwards.
async fn given_muted_alarm(router: &MultiServiceRouter, row: &Row, policy_arn: &str) {
    let case = row.case;
    cloudwatch(
        router,
        "PutMetricAlarm",
        json!({
            "AlarmName": ALARM,
            "Namespace": METRIC_NAMESPACE,
            "MetricName": METRIC_NAME,
            "Statistic": "Maximum",
            "Period": ALARM_PERIOD_SECS,
            "EvaluationPeriods": 1,
            "DatapointsToAlarm": 1,
            "Threshold": THRESHOLD,
            "ComparisonOperator": "GreaterThanOrEqualToThreshold",
            // "ignore — the current alarm state is maintained": the state this suite watches for
            // is one a graded datapoint decided rather than one an empty window stood in for.
            "TreatMissingData": "ignore",
            // The switch the row states: off in the create, or on and switched off below.
            "ActionsEnabled": !row.muted_at_creation,
            "AlarmActions": [policy_arn],
        }),
        case,
    )
    .await;
    if !row.muted_at_creation {
        cloudwatch(
            router,
            "DisableAlarmActions",
            json!({"AlarmNames": [ALARM]}),
            case,
        )
        .await;
    }
}

/// Publish one breaching datapoint of the series the alarm watches, in the newest window that
/// evaluation grades.
async fn publish_breach(router: &MultiServiceRouter, case: &str) {
    cloudwatch(
        router,
        "PutMetricData",
        json!({
            "Namespace": METRIC_NAMESPACE,
            "MetricData": [{
                "MetricName": METRIC_NAME,
                "Value": BREACHING_VALUE,
                "Timestamp": graded_window_stamp(),
            }],
        }),
        case,
    )
    .await;
}

/// The alarm's `StateValue` and `ActionsEnabled` as `DescribeAlarms` reports them.
async fn reported_alarm(router: &MultiServiceRouter, case: &str) -> (String, Option<bool>) {
    let described = cloudwatch(
        router,
        "DescribeAlarms",
        json!({"AlarmNames": [ALARM]}),
        case,
    )
    .await;
    let alarm = &described["MetricAlarms"][0];
    (
        alarm["StateValue"].as_str().unwrap_or_default().to_string(),
        alarm["ActionsEnabled"].as_bool(),
    )
}

/// The whole activity ledger of the row's target, the activities that were not scaled included.
async fn activities(router: &MultiServiceRouter, case: &str) -> Vec<Value> {
    let mut request = target();
    request["IncludeNotScaledActivities"] = json!(true);
    let body = aas(router, "DescribeScalingActivities", request, case).await;
    body["ScalingActivities"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// The `HistorySummary` of every `Action` item of the alarm's history: "Action" is the
/// `HistoryItemType` of the record that the alarm executed an action.
async fn action_summaries(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let body = cloudwatch(
        router,
        "DescribeAlarmHistory",
        json!({"AlarmName": ALARM, "HistoryItemType": "Action"}),
        case,
    )
    .await;
    body["AlarmHistoryItems"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|item| item["HistorySummary"].as_str().map(str::to_string))
        .collect()
}

/// The `desiredCount` Amazon ECS reports for the row's service: the capacity the dimension
/// scales.
async fn desired_count(router: &MultiServiceRouter, case: &str) -> i64 {
    let described = ecs(
        router,
        "DescribeServices",
        json!({"cluster": CLUSTER, "services": [SERVICE]}),
        case,
    )
    .await;
    described["services"][0]["desiredCount"]
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: expected a desiredCount, got {described}"))
}

/// Re-read the alarm until it reports `state`, answering what it last reported.
async fn until_alarm_state(router: &MultiServiceRouter, case: &str, state: &str) -> String {
    let deadline = Instant::now() + BUDGET;
    loop {
        let (reported, _) = reported_alarm(router, case).await;
        if reported == state || Instant::now() >= deadline {
            return reported;
        }
        tokio::time::sleep(POLL).await;
    }
}

#[tokio::test]
async fn a_muted_alarm_withholds_its_step_policy_until_its_actions_are_enabled() {
    for row in ROWS {
        the_switch_decides_whether_the_step_runs(row).await;
    }
}

/// Drive ONE row end to end and assert the rule on it.
async fn the_switch_decides_whether_the_step_runs(row: &Row) {
    let case = row.case;
    let router = emulator();
    given_estate(&router, row).await;
    let policy_arn = given_policy(&router, row).await;
    given_muted_alarm(&router, row, &policy_arn).await;
    publish_breach(&router, case).await;

    // The MUTED leg. The alarm still evaluates its series and still transitions.
    let state = until_alarm_state(&router, case, "ALARM").await;
    assert_eq!(
        state, "ALARM",
        "case {case:?}: expected the muted alarm to reach ALARM over its breaching datapoint, \
         got {state:?}"
    );
    let (_, switch) = reported_alarm(&router, case).await;
    assert_eq!(
        switch,
        Some(false),
        "case {case:?}: expected the alarm to report its actions switched off"
    );

    // And it invokes NONE of the actions that state names, for as long as the switch is off:
    // watched over several rounds of both clocks, because an action withheld is a thing that
    // does not happen rather than one that does.
    for round in 0..WATCH_ROUNDS {
        let withheld = activities(&router, case).await;
        assert!(
            withheld.is_empty(),
            "case {case:?}: round {round}: expected a muted alarm to record no scaling activity, \
             got {withheld:?}"
        );
        let summaries = action_summaries(&router, case).await;
        assert!(
            summaries.is_empty(),
            "case {case:?}: round {round}: expected a muted alarm to record no Action history \
             item, got {summaries:?}"
        );
        let held = desired_count(&router, case).await;
        assert_eq!(
            held, row.starting,
            "case {case:?}: round {round}: expected the scaled resource to keep its {} task(s), \
             got {held}",
            row.starting
        );
        tokio::time::sleep(POLL).await;
    }

    // The ENABLED leg: the switch goes back on, which carries out nothing that was withheld —
    // the actions belong to the transition — and the alarm is re-armed into `OK` so the next
    // transition into `ALARM` is the one the policy owes.
    cloudwatch(
        &router,
        "EnableAlarmActions",
        json!({"AlarmNames": [ALARM]}),
        case,
    )
    .await;
    let (_, switch) = reported_alarm(&router, case).await;
    assert_eq!(
        switch,
        Some(true),
        "case {case:?}: expected the alarm to report its actions switched on"
    );
    cloudwatch(
        &router,
        "SetAlarmState",
        json!({
            "AlarmName": ALARM,
            "StateValue": "OK",
            "StateReason": "re-arming the alarm the way a client drives the next transition",
        }),
        case,
    )
    .await;
    publish_breach(&router, case).await;

    // The alarm comes back to the state its series decides — "metric alarms returns to their
    // actual state quickly, often within seconds" (`SetAlarmState`) — and THAT transition
    // executes the policy: one activity, the capacity it names, and one Action history item.
    let state = until_alarm_state(&router, case, "ALARM").await;
    assert_eq!(
        state, "ALARM",
        "case {case:?}: expected the re-armed alarm to transition back into ALARM over its \
         breaching datapoint, got {state:?}"
    );
    let description = format!("Setting desired count to {}.", row.scaled);
    let deadline = Instant::now() + BUDGET;
    let settled = loop {
        let listed = activities(&router, case).await;
        let settled = listed.len() == 1 && listed[0]["StatusCode"] == json!(SUCCESSFUL);
        if settled || Instant::now() >= deadline {
            break listed;
        }
        tokio::time::sleep(POLL).await;
    };
    assert_eq!(
        settled.len(),
        1,
        "case {case:?}: expected the one transition made with the actions enabled to record \
         exactly one scaling activity, got {settled:?}"
    );
    assert_eq!(
        settled[0]["Description"],
        json!(description),
        "case {case:?}: expected the activity to name the capacity the step resolves to, got {:?}",
        settled[0]
    );
    assert_eq!(
        settled[0]["StatusCode"],
        json!(SUCCESSFUL),
        "case {case:?}: expected the fulfilled movement to report {SUCCESSFUL}, got {:?}",
        settled[0]
    );
    let moved = desired_count(&router, case).await;
    assert_eq!(
        moved, row.scaled,
        "case {case:?}: expected Amazon ECS to hold the {} task(s) the activity set, got {moved}",
        row.scaled
    );
    let summaries = action_summaries(&router, case).await;
    assert_eq!(
        summaries,
        vec![format!("Successfully executed action {policy_arn}")],
        "case {case:?}: expected exactly one Action history item naming the policy, got \
         {summaries:?}"
    );
}
