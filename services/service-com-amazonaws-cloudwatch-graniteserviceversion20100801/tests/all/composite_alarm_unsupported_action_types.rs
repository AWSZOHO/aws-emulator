// SPDX-License-Identifier: CC0-1.0

//! Which action TYPES a composite alarm may carry.
//!
//! The rule asserted here: **"Composite alarms can take the following actions: Notify Amazon SNS
//! topics. Invoke Lambda functions. Create OpsItems in Systems Manager Ops Center. Create
//! incidents in Systems Manager Incident Manager."
//! (`smithy_query(query="operation",operation="PutCompositeAlarm")`, and the writer's own action
//! members list those targets beside the operational-investigation group,
//! `smithy_query(query="doc",shape="PutCompositeAlarmInput",member="AlarmActions")`) — every type
//! a composite alarm takes is a MESSAGE to a target, so an action of a type CloudWatch carries
//! out itself against the resource an alarm's own metric names (one of the four EC2 instance
//! actions) or hands to the service that scales that resource (a scaling policy) is refused, on a
//! create as on an update, with HTTP 400 in the request-validation class and a sentence naming
//! the type, and nothing is stored or changed. The METRIC writer, whose own members document both
//! of those types, takes the very same ARNs.**
//!
//! The rows differ along what the rule generalises over: the action TYPE and the form it is
//! written in (a policy of either scaling service that mints one under the single scaling vendor,
//! including a scaled resource whose id carries colons; each of the four EC2 instance actions, in
//! the `automate` and in the Simple Workflow form), which of the three action-list members
//! carries it, where it sits among actions of types a composite alarm does take, and whether the
//! write creates the alarm or updates one that already exists.
//!
//! Beside them the ACCEPTED sides, which are what make the refusal about the kind of alarm rather
//! than about the ARN or the member: every type the composite writer's own members document is
//! stored on a composite alarm and read back through `DescribeAlarms`, and each refused ARN is
//! stored by the metric writer.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{
    build_router, call, call_in_query_mode, described_alarm, error_code, error_message, merged,
    metric_alarm_request, ok, AlarmKind, DEFAULT_REGION,
};

/// The account the action ARNs of this suite name: the one the emulator mints its own under.
const ACCOUNT: &str = "000000000000";

/// The three action-list members every alarm writer carries; each one's documentation lists the
/// same action values.
const ACTION_MEMBERS: [&str; 3] = ["AlarmActions", "OKActions", "InsufficientDataActions"];

/// The header a query-compatible client reads the legacy error code and the fault side in.
const QUERY_ERROR_HEADER: &str = "x-amzn-query-error";

/// The shape id the body names the request-validation class under.
const VALIDATION_SHAPE_ID: &str = "com.amazon.coral.validate#ValidationException";

/// The legacy query report of that class: its `awsQueryError` code and the fault side.
const VALIDATION_REPORT: &str = "ValidationError;Sender";

/// How CloudWatch names the type of a scaling-policy action.
const AUTO_SCALING_TYPE: &str = "Auto Scaling";

/// How CloudWatch names the type of an EC2 instance action.
const EC2_TYPE: &str = "EC2";

/// The refusal a composite alarm write carrying an action of `action_type` is answered with:
/// the type in brackets, then fixed text — nothing of the request is interpolated.
fn refusal(action_type: &str) -> String {
    format!("[{action_type}] action type(s) not supported for Composite Alarms")
}

/// The policy id the scaling-policy ARNs of this suite are written with.
const POLICY_ID: &str = "7bb0e3a5-0000-4000-8000-000000000000";

/// One action a composite alarm cannot carry: what the row varies, the type CloudWatch names it
/// as, and the ARN itself.
struct Unsupported {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// The type the refusal states for it.
    action_type: &'static str,
    /// The action ARN the row sends.
    arn: String,
}

/// Every action type a composite alarm does NOT take, in each form it is written in.
///
/// The scaling rows are the published policy form —
/// "arn:aws:autoscaling:`region`:`account-id`:scalingPolicy:`policy-id`:autoScalingGroupName/`group-friendly-name`:policyName/`policy-friendly-name`"
/// (`smithy_query(query="doc",shape="PutMetricAlarmInput",member="AlarmActions")`) — and the
/// scalable-target form Application Auto Scaling mints its own `PolicyARN` under, both minted
/// under the one scaling vendor. The EC2 rows are the four instance actions that member lists,
/// in both of the two forms it writes them in ("arn:aws:automate:`region`:ec2:stop … :terminate …
/// :reboot … :recover", "arn:aws:swf:`region`:`account-id`:action/actions/AWS_EC2.InstanceId.Stop/1.0
/// …"), with `Recover` — a verb the issue's own case did not carry — among them.
fn unsupported_actions() -> Vec<Unsupported> {
    let mut rows = vec![
        Unsupported {
            case: "an Amazon EC2 Auto Scaling policy",
            action_type: AUTO_SCALING_TYPE,
            arn: policy_arn("autoScalingGroupName/web:policyName/scale-out-on-latency"),
        },
        Unsupported {
            case: "an Application Auto Scaling policy over an ECS service",
            action_type: AUTO_SCALING_TYPE,
            arn: policy_arn("resource/ecs/service/default/api:policyName/track-cpu"),
        },
        Unsupported {
            case: "an Application Auto Scaling policy whose scaled resource carries colons",
            action_type: AUTO_SCALING_TYPE,
            arn: policy_arn("resource/lambda/function:send-mail:BLUE:policyName/track-concurrency"),
        },
    ];
    for (case, verb) in [
        ("an instance stopped, in the automate form", "stop"),
        ("an instance terminated, in the automate form", "terminate"),
        ("an instance rebooted, in the automate form", "reboot"),
        ("an instance recovered, in the automate form", "recover"),
    ] {
        rows.push(Unsupported {
            case,
            action_type: EC2_TYPE,
            arn: format!("arn:aws:automate:{DEFAULT_REGION}:ec2:{verb}"),
        });
    }
    for (case, verb) in [
        ("an instance stopped, in the Simple Workflow form", "Stop"),
        ("an instance recovered, in the Simple Workflow form", "Recover"),
    ] {
        rows.push(Unsupported {
            case,
            action_type: EC2_TYPE,
            arn: format!(
                "arn:aws:swf:{DEFAULT_REGION}:{ACCOUNT}:action/actions/AWS_EC2.InstanceId.{verb}/1.0"
            ),
        });
    }
    rows
}

/// A scaling-policy ARN whose relative id names `scaled_and_policy`: the resource the policy
/// scales and the policy's own name, the two fields that follow the policy id.
fn policy_arn(scaled_and_policy: &str) -> String {
    format!("arn:aws:autoscaling:{DEFAULT_REGION}:{ACCOUNT}:scalingPolicy:{POLICY_ID}:{scaled_and_policy}")
}

/// Every action type a composite alarm DOES take, as its own members document them: an SNS
/// topic, a Lambda function in each of the three ways one is named, an OpsItem, an Incident
/// Manager response plan (the operation's own documentation lists it, and its ARN names no
/// Region) and an operational-investigation group.
fn supported_actions() -> Vec<(&'static str, String)> {
    vec![
        (
            "an SNS topic",
            format!("arn:aws:sns:{DEFAULT_REGION}:{ACCOUNT}:oncall"),
        ),
        (
            "the latest version of a Lambda function",
            format!("arn:aws:lambda:{DEFAULT_REGION}:{ACCOUNT}:function:page-oncall"),
        ),
        (
            "a specific version of a Lambda function",
            format!("arn:aws:lambda:{DEFAULT_REGION}:{ACCOUNT}:function:page-oncall:7"),
        ),
        (
            "an alias of a Lambda function",
            format!("arn:aws:lambda:{DEFAULT_REGION}:{ACCOUNT}:function:page-oncall:live"),
        ),
        (
            "an OpsItem",
            format!("arn:aws:ssm:{DEFAULT_REGION}:{ACCOUNT}:opsitem:3#CATEGORY=Availability"),
        ),
        (
            "an Incident Manager response plan",
            format!("arn:aws:ssm-incidents::{ACCOUNT}:responseplan/web-outage"),
        ),
        (
            "an operational investigation group",
            format!("arn:aws:aiops:{DEFAULT_REGION}:{ACCOUNT}:investigation-group:workloads"),
        ),
    ]
}

/// The metric alarm every composite rule of this suite references.
const CHILD: &str = "action-type-child";

/// Create the child alarm a composite rule names, so a write that passes this rule is not then
/// refused for naming an alarm that does not exist.
async fn given_the_child(router: &MultiServiceRouter) {
    ok(router, "PutMetricAlarm", &metric_alarm_request(CHILD)).await;
}

/// A `PutCompositeAlarm` request for `name` over that child, carrying `patch`.
fn composite_request(name: &str, patch: &Value) -> Value {
    merged(
        json!({"AlarmName": name, "AlarmRule": format!("ALARM(\"{CHILD}\")")}),
        patch,
    )
}

/// Drive `PutCompositeAlarm` with `request` and require the refusal for `action_type`.
async fn assert_refused(
    router: &MultiServiceRouter,
    case: &str,
    request: &Value,
    action_type: &str,
) {
    let (status, body) = call(router, "PutCompositeAlarm", request).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        "ValidationException",
        "case {case:?}: expected the request-validation class, got {body}"
    );
    assert_eq!(
        error_message(&body),
        refusal(action_type),
        "case {case:?}: expected {:?}, got {body}",
        refusal(action_type)
    );
}

#[tokio::test]
async fn a_composite_alarm_write_is_refused_for_an_action_type_it_cannot_carry() {
    let router = build_router();
    given_the_child(&router).await;

    let topic = format!("arn:aws:sns:{DEFAULT_REGION}:{ACCOUNT}:oncall");
    let mut index = 0usize;
    for row in unsupported_actions() {
        for member in ACTION_MEMBERS {
            // Where the unsupported action sits among actions of types a composite alarm does
            // take: one of them refuses the whole write whatever surrounds it.
            let arrangements = [
                ("alone", vec![row.arn.clone()]),
                ("first", vec![row.arn.clone(), topic.clone()]),
                ("last", vec![topic.clone(), row.arn.clone()]),
            ];
            for (arrangement, actions) in arrangements {
                let name = format!("composite-refused-{index}");
                index += 1;
                let case = format!("{} {arrangement} in {member}", row.case);
                let request = composite_request(&name, &json!({member: actions}));
                assert_refused(&router, &case, &request, row.action_type).await;

                // Nothing was written: the refusal is answered before the store is touched.
                let stored = described_alarm(&router, AlarmKind::Composite, &name).await;
                assert!(
                    stored.is_none(),
                    "case {case:?}: a refused write must store no alarm, got {stored:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn an_update_carrying_an_unsupported_action_type_leaves_the_alarm_as_it_was() {
    let router = build_router();
    given_the_child(&router).await;

    let topic = format!("arn:aws:sns:{DEFAULT_REGION}:{ACCOUNT}:oncall");
    for (index, row) in unsupported_actions().into_iter().enumerate() {
        // An alarm that already exists, carrying a type a composite alarm does take. The rows
        // alternate between a configured action and none at all, so the rule is asserted over an
        // update to an action-free alarm as well as to one with actions.
        let name = format!("composite-configured-{index}");
        let configured = if index % 2 == 0 {
            json!({"AlarmActions": [topic.clone()]})
        } else {
            json!({})
        };
        ok(
            &router,
            "PutCompositeAlarm",
            &composite_request(&name, &configured),
        )
        .await;
        let before = described_alarm(&router, AlarmKind::Composite, &name)
            .await
            .unwrap_or_else(|| panic!("case {:?}: the created alarm is reported", row.case));

        let case = format!("an update to {name} carrying {}", row.case);
        let update = composite_request(&name, &json!({"AlarmActions": [row.arn.clone()]}));
        assert_refused(&router, &case, &update, row.action_type).await;

        let after = described_alarm(&router, AlarmKind::Composite, &name)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: the alarm must still be there"));
        assert_eq!(
            after.get("AlarmActions"),
            before.get("AlarmActions"),
            "case {case:?}: a refused update must leave the stored actions, got {after}"
        );
        assert_eq!(
            after.get("AlarmRule"),
            before.get("AlarmRule"),
            "case {case:?}: a refused update must leave the stored rule, got {after}"
        );
    }
}

#[tokio::test]
async fn a_composite_alarm_takes_every_action_type_its_members_document() {
    let router = build_router();
    given_the_child(&router).await;

    let mut index = 0usize;
    for (form, arn) in supported_actions() {
        for member in ACTION_MEMBERS {
            let name = format!("composite-served-{index}");
            index += 1;
            let case = format!("{form} in {member}");
            let request = composite_request(&name, &json!({member: [arn.clone()]}));
            let (status, body) = call(&router, "PutCompositeAlarm", &request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} with body {body}"
            );
            let stored = described_alarm(&router, AlarmKind::Composite, &name)
                .await
                .unwrap_or_else(|| panic!("case {case:?}: the created alarm is reported"));
            assert_eq!(
                stored.get(member),
                Some(&json!([arn.clone()])),
                "case {case:?}: expected the action to round-trip verbatim, got {stored}"
            );
        }
    }
}

#[tokio::test]
async fn the_metric_writer_takes_the_action_types_a_composite_alarm_cannot() {
    let router = build_router();

    for (index, row) in unsupported_actions().into_iter().enumerate() {
        let name = format!("metric-action-{index}");
        // An EC2 instance action is accepted only on an alarm that monitors an EC2 instance
        // ("An EC2 action can only be used if the alarm is monitoring an EC2 instance"), so the
        // metric rows watch a per-instance metric whichever type they carry.
        let request = merged(
            metric_alarm_request(&name),
            &json!({
                "Namespace": "AWS/EC2",
                "MetricName": "StatusCheckFailed",
                "Dimensions": [{"Name": "InstanceId", "Value": "i-0123456789abcdef0"}],
                "AlarmActions": [row.arn.clone()],
            }),
        );
        let (status, body) = call(&router, "PutMetricAlarm", &request).await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the metric writer to take the action, got {status} with body \
             {body}",
            row.case
        );
        let stored = described_alarm(&router, AlarmKind::Metric, &name)
            .await
            .unwrap_or_else(|| panic!("case {:?}: the created alarm is reported", row.case));
        assert_eq!(
            stored.get("AlarmActions"),
            Some(&json!([row.arn.clone()])),
            "case {:?}: expected the action to round-trip verbatim, got {stored}",
            row.case
        );
    }
}

#[tokio::test]
async fn the_refusal_reaches_a_query_compatible_client_in_its_legacy_class() {
    let router = build_router();
    given_the_child(&router).await;

    for (index, row) in unsupported_actions().into_iter().enumerate() {
        let name = format!("composite-query-{index}");
        let request = composite_request(&name, &json!({"AlarmActions": [row.arn.clone()]}));
        let (status, headers, body) =
            call_in_query_mode(&router, "PutCompositeAlarm", &request).await;
        assert_eq!(
            status, 400,
            "case {:?}: expected HTTP 400, got {status} with body {body}",
            row.case
        );
        let reported_type = body
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            reported_type, VALIDATION_SHAPE_ID,
            "case {:?}: expected the body to name {VALIDATION_SHAPE_ID}, got {reported_type:?} in \
             {body}",
            row.case
        );
        let reported = headers
            .get(QUERY_ERROR_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(
            reported, VALIDATION_REPORT,
            "case {:?}: expected {QUERY_ERROR_HEADER} to read {VALIDATION_REPORT:?}, got \
             {reported:?}",
            row.case
        );
        assert_eq!(
            error_message(&body),
            refusal(row.action_type),
            "case {:?}: expected {:?}, got {body}",
            row.case,
            refusal(row.action_type)
        );
    }
}
