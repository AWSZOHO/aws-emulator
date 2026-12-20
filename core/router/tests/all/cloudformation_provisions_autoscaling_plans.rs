// SPDX-License-Identifier: CC0-1.0

//! A CloudFormation stack that declares an `AWS::AutoScalingPlans::ScalingPlan` deploys: the
//! scaling plan is created through AWS Auto Scaling's own API, that service's own
//! `DescribeScalingPlans` answers what the template asked for, the stack publishes the name it
//! created the plan under, a changed declaration reaches the SAME plan, deleting the stack takes
//! the plan away — and a declaration AWS Auto Scaling REFUSES fails the resource with its own
//! refusal and rolls the stack back.
//!
//! RULE: **a resource type AWS publishes is one a template may declare, and a declaration of it
//! is deployed by calling the service that OWNS the type — so what a client reads back from that
//! service is what the template declared, what the stack publishes is the identity the resource
//! was created under, what the stack's deletion removes is what it created, and what that
//! service refuses is a FAILED RESOURCE rather than a template-format error.** Two crates have to
//! agree for that to hold (CloudFormation submits the template and makes the calls, AWS Auto
//! Scaling serves them), so the suite lives here: a crate-local test can only ever see one side
//! of it.
//!
//! The rows differ along what the rule generalises over: how many scaling instructions one plan
//! carries, which service namespace and scalable dimension each of them names, which optional
//! members the instruction states, how the application source identifies the application (the
//! stack itself, or a set of tags), whether the template spells its capacities as numbers or as
//! the quoted text "all property values in a template are strings" admits, and the template
//! spelling itself (JSON and block YAML).
//!
//! The refusal rows differ along the CLASS of declaration AWS Auto Scaling refuses: a capacity
//! band whose maximum is below its minimum (over several bands), a minimum below the floor a
//! capacity can take, and an application source that identifies no application. Each must carry
//! that service's own sentence, the diagnostic its SDK appends to the exception it raises, and
//! the `HandlerErrorCode` class this type's provider files a refused request under.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_autoscalingplans_anyscalescalingplannerfrontendservice::state::{
    EMPTY_APPLICATION_SOURCE, MAXIMUM_CAPACITY_BELOW_MINIMUM, MINIMUM_CAPACITY_BELOW_FLOOR,
    STATUS_ACTIVE,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::{elements, form_encode, opt_element, outputs_of};

/// The Region every request here is signed for, and so the Region the stacks belong to.
const REGION: &str = "us-east-1";

/// The resource type under test, spelled as AWS's own resource-type reference publishes it (the
/// middle segment is that service model's `awsService.cloudFormationName`).
const PLAN_TYPE: &str = "AWS::AutoScalingPlans::ScalingPlan";

/// The fixed form of the refusal a type CloudFormation does not know is answered with, which no
/// row here may ever see.
const UNRECOGNIZED_TYPES: &str = "Unrecognized resource types";

/// The statuses a stack operation settles in, and the suffix one still running carries.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_COMPLETE: &str = "UPDATE_COMPLETE";
const ROLLBACK_COMPLETE: &str = "ROLLBACK_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";
const IN_PROGRESS_SUFFIX: &str = "_IN_PROGRESS";

/// How long a wait for a condition to hold runs before the case fails, and how often it looks
/// again.
///
/// Generous: a stack's deployment makes further requests of this emulator, each with the span the
/// clock owes it, so the budget is far above anything that flow takes even on a host running the
/// whole workspace at once. Nothing is waited OUT — every wait looks again until the condition
/// holds.
const STACK_BUDGET: Duration = Duration::from_secs(120);
const LOOK: Duration = Duration::from_millis(25);

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_autoscalingplans_anyscalescalingplannerfrontendservice::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what
/// routes the request; the signature is never checked, since this router runs with request
/// authentication off.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host, Signature=0000"
    )
}

/// Call one CloudFormation operation over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (name, value) in members {
        body.push('&');
        body.push_str(&form_encode(name));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cloudformation.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("cloudformation"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one AWS Auto Scaling operation over the awsJson1_1 wire its model declares, which an SDK
/// addresses by `X-Amz-Target: AnyScaleScalingPlannerFrontendService.<Operation>` on `POST /`.
async fn autoscaling_plans(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let host = format!("autoscaling-plans.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", &host)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AnyScaleScalingPlannerFrontendService.{operation}"),
        )
        .header("authorization", authorization("autoscaling-plans"))
        .body(Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, answered)
}

/// Every plan AWS Auto Scaling reports for one filter, read from that service rather than from
/// CloudFormation's record of what it created.
async fn reported_plans(router: &MultiServiceRouter, case: &str, filter: &Value) -> Vec<Value> {
    let (status, body) = autoscaling_plans(router, "DescribeScalingPlans", filter).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DescribeScalingPlans({filter}) must answer 200, got {status} with {body}"
    );
    body.get("ScalingPlans")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// The plan AWS Auto Scaling reports for the application source the stack itself is, which is
/// how a client finds the plan a stack deployed. `None` where it reports none.
async fn plan_of_stack(router: &MultiServiceRouter, case: &str, stack_id: &str) -> Option<Value> {
    let filter = json!({
        "ApplicationSources": [{ "CloudFormationStackARN": stack_id }],
    });
    reported_plans(router, case, &filter).await.into_iter().next()
}

/// The plan that service reports under one NAME, polled until it is reported (or until the
/// budget runs out), so a case never races the span the clock owes a plan that was just created.
async fn plan_named(router: &MultiServiceRouter, case: &str, name: &str) -> Value {
    let filter = json!({ "ScalingPlanNames": [name] });
    let started = Instant::now();
    loop {
        if let Some(plan) = reported_plans(router, case, &filter).await.into_iter().next() {
            return plan;
        }
        assert!(
            started.elapsed() < STACK_BUDGET,
            "case {case:?}: AWS Auto Scaling never reported a plan named {name:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Look until that service reports NO plan under `name`, which is what a deletion leaves behind:
/// the delete moves the plan to `DeletionInProgress` and the clock then takes it away, so the
/// condition is polled rather than timed.
async fn plan_is_gone(router: &MultiServiceRouter, case: &str, name: &str) {
    let filter = json!({ "ScalingPlanNames": [name] });
    let started = Instant::now();
    loop {
        if reported_plans(router, case, &filter).await.is_empty() {
            return;
        }
        assert!(
            started.elapsed() < STACK_BUDGET,
            "case {case:?}: AWS Auto Scaling still holds a plan named {name:?} after the stack \
             was deleted"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Submit a template and read the stack until it reports a status that is no longer in progress,
/// answering `(StackStatus, the whole DescribeStacks answer)`.
async fn deployed(
    router: &MultiServiceRouter,
    case: &str,
    stack: &str,
    template: &str,
) -> (String, String) {
    let (status, body) = cloudformation(
        router,
        "CreateStack",
        &[("StackName", stack), ("TemplateBody", template)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateStack({stack}) — {PLAN_TYPE} is a type a \
         template may declare — got {status} with {body}"
    );
    assert!(
        !body.contains(UNRECOGNIZED_TYPES),
        "case {case:?}: expected the declared type to be recognised, got {body}"
    );
    settled(router, case, stack).await
}

/// Read one stack until it reports a status that is no longer in progress.
async fn settled(router: &MultiServiceRouter, case: &str, stack: &str) -> (String, String) {
    let started = Instant::now();
    loop {
        let (status, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks({stack}), got {status} with \
             {described}"
        );
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reported.ends_with(IN_PROGRESS_SUFFIX) {
            return (reported, described);
        }
        assert!(
            started.elapsed() < STACK_BUDGET,
            "case {case:?}: the deployment of {stack} never settled; last status {reported:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Delete one stack and read it until its deletion has settled, answering the status it settled
/// in — `DELETE_COMPLETE` for a stack CloudFormation no longer holds, which `DescribeStacks` by
/// NAME stops answering for, so a stack that has gone reports as deleted.
async fn deleted(router: &MultiServiceRouter, case: &str, stack: &str) -> String {
    let (status, body) = cloudformation(router, "DeleteStack", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteStack({stack}), got {status} with {body}"
    );
    let started = Instant::now();
    loop {
        let (status, described) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack)]).await;
        if status != 200 {
            return DELETE_COMPLETE.to_string();
        }
        let reported = opt_element(&described, "StackStatus").unwrap_or_default();
        if !reported.ends_with(IN_PROGRESS_SUFFIX) {
            return reported;
        }
        assert!(
            started.elapsed() < STACK_BUDGET,
            "case {case:?}: the deletion of {stack} never settled; last status {reported:?}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Every `ResourceStatusReason` one stack's event stream carries, which is where the refusal an
/// owning service answered a resource with is recorded.
async fn failure_reasons(router: &MultiServiceRouter, case: &str, stack: &str) -> Vec<String> {
    let (status, body) =
        cloudformation(router, "DescribeStackEvents", &[("StackName", stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeStackEvents({stack}), got {status} with \
         {body}"
    );
    elements(&body, "ResourceStatusReason")
}

/// The logical id every row's plan is declared under.
const LOGICAL_ID: &str = "BoundPlan";

/// One scalable resource a row's instruction covers: the namespace the service is published
/// under, the resource id that namespace addresses it by and the scalable dimension the
/// instruction steers.
///
/// Source: `ScalingInstruction$ResourceId` and `$ScalableDimension`'s own documentation
/// (`smithy_query(query="shape",shape="ScalingInstruction")`) — "DynamoDB table - the resource
/// type is `table` … Example: `table/my-table`", "ECS service - the resource type is `service`
/// … Example: `service/default/sample-webapp`" — paired with the predefined scaling metric each
/// of those services publishes.
struct Scalable {
    namespace: &'static str,
    resource_id: &'static str,
    dimension: &'static str,
    metric: &'static str,
}

/// The scalable resources this suite's instructions cover, one per namespace they name.
const SCALABLES: &[Scalable] = &[
    Scalable {
        namespace: "dynamodb",
        resource_id: "table/asp-orders",
        dimension: "dynamodb:table:ReadCapacityUnits",
        metric: "DynamoDBReadCapacityUtilization",
    },
    Scalable {
        namespace: "ecs",
        resource_id: "service/default/asp-webapp",
        dimension: "ecs:service:DesiredCount",
        metric: "ECSServiceAverageCPUUtilization",
    },
];

/// How a row's capacities are SPELLED in the template: as JSON numbers, or as the quoted text
/// "all property values in a template are strings" admits — which the deployment has to read as
/// the numbers the owning model declares those members as.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Capacities {
    Numbers,
    Quoted,
}

/// One row of the deploy table.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// How many of [`SCALABLES`] the plan's instructions cover.
    instructions: usize,
    /// Whether the instruction states the optional members the type publishes beside the
    /// required set.
    states_optional: bool,
    /// How the capacities are spelled.
    capacities: Capacities,
    /// Whether the body is written in block YAML rather than JSON.
    yaml: bool,
    /// Whether the application source is a set of TAGS rather than the stack itself.
    tag_source: bool,
}

/// The deploy table.
const ROWS: &[Row] = &[
    Row {
        case: "one instruction, the required set alone, capacities as numbers",
        stack: "asp-required",
        instructions: 1,
        states_optional: false,
        capacities: Capacities::Numbers,
        yaml: false,
        tag_source: false,
    },
    Row {
        case: "two instructions over two namespaces, every optional member, quoted capacities",
        stack: "asp-full",
        instructions: 2,
        states_optional: true,
        capacities: Capacities::Quoted,
        yaml: false,
        tag_source: false,
    },
    Row {
        case: "the block YAML spelling, with a tag-filter application source",
        stack: "asp-yaml",
        instructions: 1,
        states_optional: false,
        capacities: Capacities::Numbers,
        yaml: true,
        tag_source: true,
    },
];

/// The capacity band a row's instruction registers: a minimum below its maximum, which is the
/// only ordering AWS Auto Scaling accepts.
const MIN_CAPACITY: i64 = 3;
const MAX_CAPACITY: i64 = 6;

/// The utilisation a row's target tracking configuration holds its metric at.
const TARGET_VALUE: f64 = 70.0;

/// One capacity as the row spells it.
fn capacity(capacities: Capacities, value: i64) -> Value {
    match capacities {
        Capacities::Numbers => json!(value),
        Capacities::Quoted => json!(value.to_string()),
    }
}

/// The scaling instructions one row declares, as a template states them: the owning API's own
/// members, which a resource type publishes under exactly those names.
fn scaling_instructions(row: &Row, max_capacity: i64) -> Value {
    let instructions: Vec<Value> = SCALABLES
        .iter()
        .take(row.instructions)
        .map(|scalable| {
            let mut instruction = json!({
                "ServiceNamespace": scalable.namespace,
                "ResourceId": scalable.resource_id,
                "ScalableDimension": scalable.dimension,
                "MinCapacity": capacity(row.capacities, MIN_CAPACITY),
                "MaxCapacity": capacity(row.capacities, max_capacity),
                "TargetTrackingConfigurations": [{
                    "PredefinedScalingMetricSpecification": {
                        "PredefinedScalingMetricType": scalable.metric,
                    },
                    "TargetValue": TARGET_VALUE,
                }],
            });
            if row.states_optional {
                instruction["ScalingPolicyUpdateBehavior"] = json!("ReplaceExternalPolicies");
                instruction["TargetTrackingConfigurations"][0]["ScaleOutCooldown"] = json!(60);
                instruction["TargetTrackingConfigurations"][0]["ScaleInCooldown"] = json!(300);
                instruction["TargetTrackingConfigurations"][0]["DisableScaleIn"] = json!(false);
            }
            instruction
        })
        .collect();
    Value::Array(instructions)
}

/// The application source one row declares: the stack itself — the only way to bind a plan to a
/// stack, which `ApplicationSource$CloudFormationStackARN` names — or the set of tags that
/// member's alternative is.
fn application_source(row: &Row) -> Value {
    if row.tag_source {
        return json!({ "TagFilters": [{ "Key": "asp-suite", "Values": [row.stack] }] });
    }
    json!({ "CloudFormationStackARN": { "Ref": "AWS::StackId" } })
}

/// The whole template body one row submits, in the spelling the row asks for.
fn template(row: &Row, max_capacity: i64) -> String {
    let properties = json!({
        "ApplicationSource": application_source(row),
        "ScalingInstructions": scaling_instructions(row, max_capacity),
    });
    let body = json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": { LOGICAL_ID: { "Type": PLAN_TYPE, "Properties": properties } },
        "Outputs": {
            "PlanRef": { "Value": { "Ref": LOGICAL_ID } },
            "PlanArn": { "Value": { "Fn::GetAtt": [LOGICAL_ID, "ScalingPlanArn"] } },
            "PlanName": { "Value": { "Fn::GetAtt": [LOGICAL_ID, "ScalingPlanName"] } },
            "PlanVersion": { "Value": { "Fn::GetAtt": [LOGICAL_ID, "ScalingPlanVersion"] } },
        },
    });
    if !row.yaml {
        return body.to_string();
    }
    // YAML is a superset of JSON, so the same document in a YAML body is the same declaration
    // read by the other parser — which is the spelling difference the rule generalises over.
    format!("# a scaling plan, spelled as YAML\n{body}\n")
}

/// Look until that service reports every instruction of one plan at `max_capacity`.
///
/// The change the stack asked for is applied by AWS Auto Scaling on its own clock — the plan
/// moves through `UpdateInProgress` and the staged configuration then takes — so the condition is
/// polled rather than timed, and what is asserted is that it holds, never how long it took.
async fn plan_applies_max_capacity(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    max_capacity: i64,
) {
    let started = Instant::now();
    loop {
        let plan = plan_named(router, case, name).await;
        let instructions = plan
            .get("ScalingInstructions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !instructions.is_empty()
            && instructions.iter().all(|instruction| {
                reported_capacity(instruction, "MaxCapacity") == Some(max_capacity)
            })
        {
            return;
        }
        assert!(
            started.elapsed() < STACK_BUDGET,
            "case {case:?}: AWS Auto Scaling never applied the maximum capacity \
             {max_capacity} to {name:?}; last reported {plan}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// The capacity bound one reported instruction carries, read off that service's own report.
fn reported_capacity(instruction: &Value, member: &str) -> Option<i64> {
    instruction.get(member).and_then(Value::as_i64)
}

#[tokio::test]
async fn a_declared_scaling_plan_is_created_read_back_changed_and_removed_with_the_stack() {
    for row in ROWS {
        let router = build_router();
        let case = row.case;

        let (status, described) =
            deployed(&router, case, row.stack, &template(row, MAX_CAPACITY)).await;
        assert_eq!(
            status, CREATE_COMPLETE,
            "case {case:?}: expected the create to complete, got {described}"
        );
        let stack_id = opt_element(&described, "StackId").unwrap_or_default();
        let outputs: BTreeMap<String, String> = outputs_of(&described);
        let published = outputs
            .get("PlanRef")
            .unwrap_or_else(|| panic!("case {case:?}: no PlanRef output in {described}"))
            .clone();
        let plan_name = outputs
            .get("PlanName")
            .unwrap_or_else(|| panic!("case {case:?}: no PlanName output in {described}"))
            .clone();
        // The identity a plan's resource publishes is its ARN: that service's own ARN namespace,
        // the stack's Region, the account, and the plan's name and version under the segments the
        // ARN names them by.
        let expected_arn = format!(
            "arn:aws:autoscaling-plans:{REGION}:{}:scalingPlan:scalingPlanName/{plan_name}:\
             scalingPlanVersion/1",
            engine::emulator_account_id()
        );
        assert_eq!(
            published, expected_arn,
            "case {case:?}: expected Ref to return the plan's ARN, got {described}"
        );
        // What `Ref` returns and what the type's own `ScalingPlanArn` attribute carries are the
        // one identity, so the two readers of it cannot disagree.
        assert_eq!(
            outputs.get("PlanArn"),
            Some(&published),
            "case {case:?}: expected Ref and ScalingPlanArn to be the one identity, got \
             {outputs:?}"
        );
        assert_eq!(
            outputs.get("PlanVersion").map(String::as_str),
            Some("1"),
            "case {case:?}: expected the version that service assigns a created plan, got \
             {outputs:?}"
        );

        // What that service itself reports for the plan is what the template declared.
        let plan = plan_named(&router, case, &plan_name).await;
        assert_eq!(
            plan.get("ScalingPlanName").and_then(Value::as_str),
            Some(plan_name.as_str()),
            "case {case:?}: expected the plan the stack published, got {plan}"
        );
        assert_eq!(
            plan.get("StatusCode").and_then(Value::as_str),
            Some(STATUS_ACTIVE),
            "case {case:?}: expected a completed stack to leave the plan active, got {plan}"
        );
        let reported = plan
            .get("ScalingInstructions")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: no instructions in {plan}"));
        assert_eq!(
            reported.len(),
            row.instructions,
            "case {case:?}: expected the declared instruction count, got {plan}"
        );
        for (instruction, scalable) in reported.iter().zip(SCALABLES) {
            assert_eq!(
                instruction.get("ResourceId").and_then(Value::as_str),
                Some(scalable.resource_id),
                "case {case:?}: expected the declared resource, got {instruction}"
            );
            assert_eq!(
                instruction.get("ScalableDimension").and_then(Value::as_str),
                Some(scalable.dimension),
                "case {case:?}: expected the declared dimension, got {instruction}"
            );
            // The capacities reach that service as the NUMBERS its model declares them as,
            // however the template spelled them.
            assert_eq!(
                reported_capacity(instruction, "MinCapacity"),
                Some(MIN_CAPACITY),
                "case {case:?}: expected the declared minimum capacity, got {instruction}"
            );
            assert_eq!(
                reported_capacity(instruction, "MaxCapacity"),
                Some(MAX_CAPACITY),
                "case {case:?}: expected the declared maximum capacity, got {instruction}"
            );
            if row.states_optional {
                assert_eq!(
                    instruction
                        .get("ScalingPolicyUpdateBehavior")
                        .and_then(Value::as_str),
                    Some("ReplaceExternalPolicies"),
                    "case {case:?}: expected the declared policy update behaviour, got \
                     {instruction}"
                );
                // The members nested inside a target tracking configuration reach that service
                // too, each as the type its model declares it: a plan created with less than its
                // declaration asked for is the shallow success this rule rules out.
                let configuration = instruction
                    .get("TargetTrackingConfigurations")
                    .and_then(|list| list.get(0))
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: no target tracking configuration in {instruction}")
                    });
                for (member, expected) in [("ScaleOutCooldown", 60), ("ScaleInCooldown", 300)] {
                    assert_eq!(
                        configuration.get(member).and_then(Value::as_i64),
                        Some(expected),
                        "case {case:?}: expected the declared {member}, got {configuration}"
                    );
                }
                assert_eq!(
                    configuration.get("DisableScaleIn").and_then(Value::as_bool),
                    Some(false),
                    "case {case:?}: expected the declared scale-in posture, got {configuration}"
                );
            }
        }

        // A plan whose source is the STACK is the one a client finds by asking that service for
        // the stack's own application source, which is the whole point of the binding.
        if !row.tag_source {
            let bound = plan_of_stack(&router, case, &stack_id)
                .await
                .unwrap_or_else(|| {
                    panic!("case {case:?}: no plan reported for the source {stack_id:?}")
                });
            assert_eq!(
                bound.get("ScalingPlanName").and_then(Value::as_str),
                Some(plan_name.as_str()),
                "case {case:?}: expected the stack-sourced plan, got {bound}"
            );
        }

        // A CHANGED declaration reaches the SAME plan: the band's maximum is raised and the plan
        // keeps the identity the stack published.
        let raised = MAX_CAPACITY + 4;
        let (status, body) = cloudformation(
            &router,
            "UpdateStack",
            &[
                ("StackName", row.stack),
                ("TemplateBody", &template(row, raised)),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from UpdateStack({}), got {status} with {body}",
            row.stack
        );
        let (status, described) = settled(&router, case, row.stack).await;
        assert_eq!(
            status, UPDATE_COMPLETE,
            "case {case:?}: expected the update to complete, got {described}"
        );
        assert_eq!(
            outputs_of(&described).get("PlanRef"),
            Some(&published),
            "case {case:?}: expected the changed declaration to keep the plan, got {described}"
        );
        let changed = plan_named(&router, case, &plan_name).await;
        assert_eq!(
            changed.get("ScalingPlanVersion").and_then(Value::as_i64),
            plan.get("ScalingPlanVersion").and_then(Value::as_i64),
            "case {case:?}: expected an in-place change to keep the plan's version, got {changed}"
        );
        plan_applies_max_capacity(&router, case, &plan_name, raised).await;

        // Deleting the stack takes the plan away: that service reports none under the name the
        // stack published.
        let deletion = deleted(&router, case, row.stack).await;
        assert_eq!(
            deletion, DELETE_COMPLETE,
            "case {case:?}: expected the stack's deletion to complete, got {deletion:?}"
        );
        plan_is_gone(&router, case, &plan_name).await;
    }
}

/// One row of the refusal table: a declaration AWS Auto Scaling refuses, and the sentence the
/// failed resource's recorded reason must carry.
struct Refused {
    case: &'static str,
    stack: &'static str,
    properties: fn() -> Value,
    /// Text the failed resource's recorded reason must carry, which is that service's own.
    quoted: &'static str,
}

/// The head of the diagnostic AWS Auto Scaling's own SDK appends to the message of the exception
/// it raises for a refused call: the SDK's name for the service and the status it answered.
const SDK_DIAGNOSTIC_OPENS: &str = " (Service: AutoScalingPlans, Status Code: 400, Request ID: ";

/// The `HandlerErrorCode` class this type's provider files a refusal of the REQUEST under.
const REFUSED_REQUEST_CLASS: &str = "HandlerErrorCode: InvalidRequest)";

/// The opener CloudFormation quotes a resource provider's own answer inside.
const HANDLER_ENVELOPE: &str = "Resource handler returned message: \"";

/// The declarations AWS Auto Scaling refuses. Each must fail the RESOURCE and roll the stack
/// back carrying that service's own refusal — never the template-format error a type
/// CloudFormation does not know is refused with, and never a stack that completed while nothing
/// was created.
///
/// The first three rows are the INVERTED-BAND class, which that service answers with one fixed
/// sentence whatever the two capacities are: the rows differ along the band they state. The last
/// two are other classes of value it refuses — a minimum below the floor a capacity can take, and
/// an application source that identifies no application at all.
const REFUSED: &[Refused] = &[
    Refused {
        case: "a maximum one below the minimum",
        stack: "asp-max-below-min",
        properties: || refused_properties(|instruction| {
            instruction["MinCapacity"] = json!(3);
            instruction["MaxCapacity"] = json!(2);
        }),
        quoted: MAXIMUM_CAPACITY_BELOW_MINIMUM,
    },
    Refused {
        case: "a maximum far below the minimum",
        stack: "asp-max-far-below-min",
        properties: || refused_properties(|instruction| {
            instruction["MinCapacity"] = json!(40);
            instruction["MaxCapacity"] = json!(1);
        }),
        quoted: MAXIMUM_CAPACITY_BELOW_MINIMUM,
    },
    Refused {
        case: "an inverted band spelled as quoted text",
        stack: "asp-max-below-min-quoted",
        properties: || refused_properties(|instruction| {
            instruction["MinCapacity"] = json!("8");
            instruction["MaxCapacity"] = json!("4");
        }),
        quoted: MAXIMUM_CAPACITY_BELOW_MINIMUM,
    },
    Refused {
        case: "a minimum below the floor a capacity can take",
        stack: "asp-negative-min",
        properties: || refused_properties(|instruction| {
            instruction["MinCapacity"] = json!(-1);
        }),
        quoted: MINIMUM_CAPACITY_BELOW_FLOOR,
    },
    Refused {
        case: "an application source that identifies no application",
        stack: "asp-empty-source",
        properties: || {
            let mut properties = refused_properties(|_| {});
            properties["ApplicationSource"] = json!({});
            properties
        },
    quoted: EMPTY_APPLICATION_SOURCE,
    },
];

/// The properties of a refused row: the deploy table's own document, with the one value the row
/// breaks written over its single instruction.
fn refused_properties(break_one: fn(&mut Value)) -> Value {
    let row = Row {
        case: "refused",
        stack: "refused",
        instructions: 1,
        states_optional: false,
        capacities: Capacities::Numbers,
        yaml: false,
        tag_source: false,
    };
    let mut instructions = scaling_instructions(&row, MAX_CAPACITY);
    break_one(&mut instructions[0]);
    json!({
        "ApplicationSource": application_source(&row),
        "ScalingInstructions": instructions,
    })
}

#[tokio::test]
async fn a_declaration_aws_auto_scaling_refuses_rolls_the_stack_back() {
    for row in REFUSED {
        let router = build_router();
        let case = row.case;
        let body = json!({
            "Resources": { LOGICAL_ID: { "Type": PLAN_TYPE, "Properties": (row.properties)() } },
            "Outputs": { "PlanRef": { "Value": { "Ref": LOGICAL_ID } } },
        })
        .to_string();

        let (status, described) = deployed(&router, case, row.stack, &body).await;
        assert_eq!(
            status, ROLLBACK_COMPLETE,
            "case {case:?}: expected the failed create to be rolled back rather than report a \
             plan nothing created, got {described}"
        );
        assert!(
            outputs_of(&described).is_empty(),
            "case {case:?}: expected no output for a resource nothing created, got {described}"
        );

        // The resource's recorded reason is that SERVICE's refusal, not a template-format error:
        // CloudFormation quotes the provider's answer, carrying that service's own sentence, the
        // diagnostic its SDK appends to the exception it raises, and the class this type's
        // provider files a refused request under.
        let reasons = failure_reasons(&router, case, row.stack).await;
        assert!(
            !reasons
                .iter()
                .any(|reason| reason.contains(UNRECOGNIZED_TYPES)),
            "case {case:?}: expected the declared type to be recognised, got {reasons:?}"
        );
        let refusal = reasons
            .iter()
            .find(|reason| reason.contains(SDK_DIAGNOSTIC_OPENS))
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected a reason carrying {SDK_DIAGNOSTIC_OPENS:?}, got \
                     {reasons:?}"
                )
            });
        assert!(
            refusal.starts_with(HANDLER_ENVELOPE),
            "case {case:?}: expected the provider's answer quoted, got {refusal:?}"
        );
        assert!(
            refusal.contains(REFUSED_REQUEST_CLASS),
            "case {case:?}: expected the refusal filed under {REFUSED_REQUEST_CLASS:?}, got \
             {refusal:?}"
        );
        assert!(
            refusal.contains(row.quoted),
            "case {case:?}: expected a recorded reason carrying {:?}, got {refusal:?}",
            row.quoted
        );

        // And nothing was left behind: that service holds no plan at all.
        assert!(
            reported_plans(&router, case, &json!({})).await.is_empty(),
            "case {case:?}: expected a refused declaration to create no plan"
        );
    }
}
