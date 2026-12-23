// SPDX-License-Identifier: CC0-1.0

//! An `AWS_LAMBDA` deployment lifecycle hook RUNS: the rollout invokes the function the hook
//! names at the stage the hook is configured for, hands it the hook's own details, and travels
//! on only on the status that function reports.
//!
//! The rule under test: `DeploymentLifecycleHook$targetType` `AWS_LAMBDA` "invokes a Lambda
//! function at the specified lifecycle stage", the function it invokes is the one
//! `hookTargetArn` names ("For `AWS_LAMBDA` hooks, this is the Lambda function ARN"), and
//! `hookDetails` carries "custom parameters that Amazon ECS passes to your Lambda function on
//! each invocation". The rollout is HELD at that stage while the hook reports it has not
//! finished, and what it does when the hook reaches a terminal status is the status's: a hook
//! that SUCCEEDED takes the rollout to the stage after it, and one that FAILED fails the
//! rollout, which is rolled back to the previous service revision.
//!
//! How each row OBSERVES the invocation: the function answers `SUCCEEDED` only when the event
//! it was handed carries the hook's own details and names the stage that hook is configured at
//! — and the status it answers is the one those details ask it for — so what
//! `DescribeServiceDeployments` reports of each hook, and where the rollout ends, is evidence
//! about the invocation that was really made. Nothing reaches into either store: the function
//! is created through AWS Lambda's own `CreateFunction` and every ECS call goes through the
//! same front door a client uses.
//!
//! The suite mounts AWS Lambda beside Amazon ECS on one engine, because the function a hook
//! names lives in that service and the invocation is made over the in-process callback.

use std::io::Write as _;
use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, list, ok, poll_until, refusal, register_definition, string,
    SIGNED_REGION,
};

/// The cluster every service below is created in.
const CLUSTER: &str = "lambdahooks";

/// The `DeploymentLifecycleHookTargetType` under test.
const AWS_LAMBDA: &str = "AWS_LAMBDA";

/// The `DeploymentLifecycleHookStatus` of a hook whose function has not finished.
const IN_PROGRESS: &str = "IN_PROGRESS";

/// The status of a hook whose function reported success, and the one it reported failure with.
const SUCCEEDED: &str = "SUCCEEDED";
const FAILED: &str = "FAILED";

/// The marker the hook's own `hookDetails` carry, which the function requires of the event
/// before it reports anything at all: a function invoked without the hook's details reports no
/// success.
const MARKER: &str = "hooked";

/// The handler every row deploys: it reports the status its own `hookDetails` ask for, and
/// only when the event it was handed is the one the hook it belongs to would produce — every
/// member above present, the marker its details carry, and the stage those details name.
const HANDLER_SOURCE: &str = r#"
REQUIRED = (
    "executionId",
    "lifecycleStage",
    "serviceDeploymentArn",
    "serviceArn",
    "targetServiceRevisionArn",
)


def lambda_handler(event, context):
    details = event.get("hookDetails") or {}
    for member in REQUIRED:
        if not event.get(member):
            return {"hookStatus": "FAILED", "missing": member}
    if details.get("marker") != "hooked":
        return {"hookStatus": "FAILED", "missing": "hookDetails"}
    if event.get("lifecycleStage") != details.get("stage"):
        return {"hookStatus": "FAILED", "stage": event.get("lifecycleStage")}
    return {"hookStatus": details.get("answer")}
"#;

/// Amazon ECS and AWS Lambda over ONE shared engine, as the production router mounts them: the
/// invocation a lifecycle hook makes reaches that service's own `Invoke`, which runs the
/// function `CreateFunction` created.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(engine),
    );
    router
}

/// One AWS Lambda call over its `restJson1` wire; the credential scope is what routes it there
/// rather than to Amazon ECS.
async fn lambda(router: &MultiServiceRouter, method: &str, path: &str, body: Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://lambda.{SIGNED_REGION}.amazonaws.com{path}"))
        .header("host", format!("lambda.{SIGNED_REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDECSTEST/20260101/{SIGNED_REGION}\
                 /lambda/aws4_request, SignedHeaders=host, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed restJson1 request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let answered: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, answered)
}

/// A .zip deployment package holding a handler as `lambda_function.py`, written in memory the
/// way a caller uploads one.
///
/// `pub(crate)` because the suite whose fixture is an ALB-backed blue/green rollout builds the
/// same package for the function its own hook invokes
/// ([`crate::blue_green_traffic_shift`]).
pub(crate) fn package_of(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// Create the function `name` running `source` and wait out the activation window AWS Lambda's
/// own clock owes it ("During this time, you can't invoke or modify the function"), answering
/// the ARN that service assigned it.
///
/// Waited out by LOOKING at the function's own `State` through that service's API, so nothing
/// here reaches into its store and no row depends on how fast the host gets there.
///
/// `pub(crate)` for the same reason [`package_of`] is.
pub(crate) async fn given_function(
    router: &MultiServiceRouter,
    name: &str,
    source: &str,
    case: &str,
) -> String {
    let (status, created) = lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        json!({
            "FunctionName": name,
            "Role": format!("arn:aws:iam::{}:role/hook", engine::emulator_account_id()),
            "Runtime": "python3.12",
            "Handler": "lambda_function.lambda_handler",
            "Timeout": 20,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD.encode(package_of(source)),
            },
        }),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected HTTP 201 from Lambda CreateFunction, got {status} ({created})"
    );
    poll_until(
        case,
        "the function to become Active",
        || async {
            let (_, configuration) = lambda(
                router,
                "GET",
                &format!("/2015-03-31/functions/{name}/configuration"),
                Value::Null,
            )
            .await;
            configuration
        },
        |configuration| configuration["State"] == json!("Active"),
    )
    .await;
    created["FunctionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a FunctionArn, got {created}"))
        .to_string()
}

/// One `AWS_LAMBDA` lifecycle hook: the function it invokes, the one stage it runs at, and the
/// custom parameters it passes — the stage it names and the status it asks the function to
/// report.
///
/// `pub(crate)` for the same reason [`package_of`] is.
pub(crate) fn lambda_hook(function: &str, stage: &str, answer: &str) -> Value {
    json!({
        "targetType": AWS_LAMBDA,
        "hookTargetArn": function,
        "roleArn": format!("arn:aws:iam::{}:role/hook-caller", engine::emulator_account_id()),
        "lifecycleStages": [stage],
        "hookDetails": { "marker": MARKER, "stage": stage, "answer": answer },
    })
}

/// A blue/green deployment configuration carrying `hooks`.
fn configuration(hooks: Vec<Value>) -> Value {
    json!({
        "strategy": "BLUE_GREEN",
        // "You must provide this parameter when you use the BLUE_GREEN deployment strategy."
        "bakeTimeInMinutes": 0,
        "lifecycleHooks": hooks,
    })
}

/// Create a service running `definition` under `deployment_configuration`, and answer the ARN
/// of the service deployment its rollout is recorded as.
async fn create_service(
    router: &MultiServiceRouter,
    name: &str,
    definition: &str,
    deployment_configuration: Option<Value>,
    case: &str,
) -> String {
    let mut request = json!({
        "cluster": CLUSTER,
        "serviceName": name,
        "taskDefinition": definition,
        "desiredCount": 1,
        "launchType": "EC2",
    });
    if let Some(configuration) = deployment_configuration {
        request["deploymentConfiguration"] = configuration;
    }
    let body = ok(router, "CreateService", request, case).await;
    string(&body["service"], "currentServiceDeployment", case)
}

/// Update that service onto `definition` under `deployment_configuration`, and answer the ARN
/// of the rollout the update started.
async fn update_service(
    router: &MultiServiceRouter,
    name: &str,
    definition: &str,
    deployment_configuration: Value,
    case: &str,
) -> String {
    let body = ok(
        router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": name,
            "taskDefinition": definition,
            "deploymentConfiguration": deployment_configuration,
        }),
        case,
    )
    .await;
    string(&body["service"], "currentServiceDeployment", case)
}

/// One service deployment, as `DescribeServiceDeployments` reports it.
async fn describe(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeServiceDeployments",
        json!({ "serviceDeploymentArns": [arn] }),
        case,
    )
    .await;
    list(&body, "serviceDeployments", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the rollout {arn} back, got {body}"))
}

/// The hook details that rollout reports, keyed by nothing: the list as it stands.
fn hook_details(deployment: &Value) -> Vec<Value> {
    deployment["lifecycleHookDetails"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// RULE: every `AWS_LAMBDA` hook a rollout reaches is reported as a hook of that target type
/// naming the function it invokes, with NO `hookId` — "Use this value when calling
/// `ContinueServiceDeployment`", which only a `PAUSE` hook is continued through — and the
/// status it carries is the one the function reported.
fn assert_lambda_hook(hook: &Value, function: &str, status: &str, case: &str) {
    assert_eq!(
        hook["targetType"],
        json!(AWS_LAMBDA),
        "case {case:?}: expected an {AWS_LAMBDA} hook, got {hook}"
    );
    assert_eq!(
        hook["targetArn"],
        json!(function),
        "case {case:?}: expected the hook to name the function it invokes, got {hook}"
    );
    assert_eq!(
        hook["status"],
        json!(status),
        "case {case:?}: expected the hook to report {status}, got {hook}"
    );
    assert!(
        hook["hookId"].is_null(),
        "case {case:?}: a function hook takes no hookId to act on, got {hook}"
    );
}

/// RULE: a rollout invokes the function of each `AWS_LAMBDA` hook its configuration puts at a
/// stage, with that hook's own details, and travels on to the stage after it once the function
/// reports the hook SUCCEEDED.
///
/// The rows differ along the number of hooked stages and which stages they are, so what is
/// asserted is one invocation per configured stage rather than one invocation.
#[tokio::test]
async fn a_function_hook_runs_at_each_stage_it_is_configured_for() {
    let rows: &[(&str, &[&str])] = &[
        ("one hooked stage", &["PRE_SCALE_UP"]),
        ("two hooked stages", &["PRE_SCALE_UP", "POST_SCALE_UP"]),
        (
            "a hooked stage of each half of the rollout",
            &["RECONCILE_SERVICE", "TEST_TRAFFIC_SHIFT", "POST_PRODUCTION_TRAFFIC_SHIFT"],
        ),
    ];

    let router = emulator();
    cluster_with_capacity(&router, CLUSTER, "capacity").await;
    let function = given_function(&router, "hook-succeeds", HANDLER_SOURCE, "setup").await;

    for (index, (case, stages)) in rows.iter().enumerate() {
        let definition = register_definition(&router, &format!("lambdahooked-{index}"), case).await;
        let hooks = stages
            .iter()
            .map(|stage| lambda_hook(&function, stage, SUCCEEDED))
            .collect();
        let arn = create_service(
            &router,
            &format!("lambdahooked-{index}"),
            &definition,
            Some(configuration(hooks)),
            case,
        )
        .await;

        // The rollout ends SUCCESSFUL only once every hook has reported success, and the
        // function reports success only for an event carrying that hook's own details.
        let settled = poll_until(
            case,
            "the rollout to reach SUCCESSFUL once its hooks have run",
            || describe(&router, &arn, case),
            |deployment| deployment["status"] == json!("SUCCESSFUL"),
        )
        .await;
        let details = hook_details(&settled);
        assert_eq!(
            details.len(),
            stages.len(),
            "case {case:?}: expected one reported hook per configured stage, got {settled}"
        );
        for hook in &details {
            assert_lambda_hook(hook, &function, SUCCEEDED, case);
        }
    }
}

/// RULE: a rollout whose function hook reports FAILED is failed — rolled back to the service
/// revision the rollout before it released — and the hook keeps the status the function gave
/// it.
#[tokio::test]
async fn a_function_hook_that_reports_a_failure_rolls_the_rollout_back() {
    let case = "a hook reporting a failure";
    let router = emulator();
    cluster_with_capacity(&router, CLUSTER, "capacity").await;
    let function = given_function(&router, "hook-fails", HANDLER_SOURCE, case).await;

    // The revision the service runs first, and the one the hooked rollout then releases: a
    // rollback puts the previous service revision back, so there has to be one.
    let first = register_definition(&router, "lambdafailed", case).await;
    let second = register_definition(&router, "lambdafailed", case).await;
    let released = create_service(&router, "lambdafailed", &first, None, case).await;
    poll_until(
        case,
        "the first rollout to settle",
        || describe(&router, &released, case),
        |deployment| deployment["status"] == json!("SUCCESSFUL"),
    )
    .await;

    let rolled_back = update_service(
        &router,
        "lambdafailed",
        &second,
        configuration(vec![lambda_hook(&function, "POST_SCALE_UP", FAILED)]),
        case,
    )
    .await;
    let ended = poll_until(
        case,
        "the rollout the failed hook ended to report its rollback",
        || describe(&router, &rolled_back, case),
        |deployment| deployment["status"] == json!("ROLLBACK_SUCCESSFUL"),
    )
    .await;
    let details = hook_details(&ended);
    assert_eq!(
        details.len(),
        1,
        "case {case:?}: expected the one reached hook, got {ended}"
    );
    assert_lambda_hook(&details[0], &function, FAILED, case);
    assert!(
        !ended["rollback"].is_null(),
        "case {case:?}: expected the rollback the failed hook earned, got {ended}"
    );
}

/// RULE: a rollout whose function hook reports IN_PROGRESS is HELD at that stage — the hook
/// reports it is running and the rollout reaches no end — because the deployment advances only
/// when the hook reports a terminal status.
#[tokio::test]
async fn a_function_hook_that_has_not_finished_holds_the_rollout() {
    let case = "a hook that has not finished";
    let router = emulator();
    cluster_with_capacity(&router, CLUSTER, "capacity").await;
    let function = given_function(&router, "hook-running", HANDLER_SOURCE, case).await;
    let definition = register_definition(&router, "lambdaheld", case).await;
    let held_arn = create_service(
        &router,
        "lambdaheld",
        &definition,
        Some(configuration(vec![lambda_hook(
            &function,
            "POST_SCALE_UP",
            IN_PROGRESS,
        )])),
        case,
    )
    .await;
    // A rollout of the SAME shape whose hook reports success instead, which is what tells the
    // hold apart from a rollout that is merely slow: the two travel the same stages under the
    // same clock, so the one whose hook finished is the condition this row waits on rather than
    // a span of its own.
    let settling_arn = create_service(
        &router,
        "lambdasettled",
        &definition,
        Some(configuration(vec![lambda_hook(
            &function,
            "POST_SCALE_UP",
            SUCCEEDED,
        )])),
        case,
    )
    .await;

    // The hook is REACHED by the clock, so the row waits for the hook rather than for a span.
    let held = poll_until(
        case,
        "the hook to report that its function is running",
        || describe(&router, &held_arn, case),
        |deployment| {
            hook_details(deployment)
                .first()
                .is_some_and(|hook| hook["status"] == json!(IN_PROGRESS))
        },
    )
    .await;
    let reached = hook_details(&held);
    assert_eq!(
        reached.len(),
        1,
        "case {case:?}: expected the one reached hook, got {held}"
    );
    assert_lambda_hook(&reached[0], &function, IN_PROGRESS, case);

    // And it STAYS held: the rollout whose hook REPORTED has reached its end by now, and the one
    // whose function keeps reporting that it is running still stands at that stage.
    poll_until(
        case,
        "the rollout whose hook succeeded to reach its end",
        || describe(&router, &settling_arn, case),
        |deployment| deployment["status"] == json!("SUCCESSFUL"),
    )
    .await;
    let deployment = describe(&router, &held_arn, case).await;
    assert_eq!(
        deployment["status"],
        json!("IN_PROGRESS"),
        "case {case:?}: expected the rollout to be held while its hook runs, got {deployment}"
    );
    assert_eq!(
        deployment["lifecycleStage"],
        json!("POST_SCALE_UP"),
        "case {case:?}: expected the rollout to stand at the hooked stage, got {deployment}"
    );
    let details = hook_details(&deployment);
    assert_eq!(
        details.len(),
        1,
        "case {case:?}: expected the one reached hook, got {deployment}"
    );
    assert_lambda_hook(&details[0], &function, IN_PROGRESS, case);
}

/// RULE: a `PAUSE` hook may not be configured at a stage the model reserves for function hooks
/// — "`PAUSE` hooks cannot be configured at `TEST_TRAFFIC_SHIFT` or
/// `PRODUCTION_TRAFFIC_SHIFT` stages. These stages are only valid for `AWS_LAMBDA` hooks" — so
/// `CreateService` and `UpdateService` refuse such a configuration `400`
/// `InvalidParameterException` and write nothing, while the same stage carries a function hook
/// and a stage the rule does not reserve carries either.
///
/// The rows span both reserved stages against both target types and both operations, with a
/// stage that admits a pause as the control; each refusal's other half asserts that nothing was
/// written — no service for the refused create, and the configuration it already had for the
/// service the refused update named.
#[tokio::test]
async fn a_pause_hook_is_refused_at_the_stages_reserved_for_function_hooks() {
    const REFUSAL: &str = "Invalid lifecycle stage provided for Pause Hook";
    let reserved: [&str; 2] = ["TEST_TRAFFIC_SHIFT", "PRODUCTION_TRAFFIC_SHIFT"];

    let router = emulator();
    cluster_with_capacity(&router, CLUSTER, "capacity").await;
    let function = given_function(&router, "stage-rule-hook", HANDLER_SOURCE, "setup").await;
    let definition = register_definition(&router, "stagerule", "setup").await;

    // The service a refused UPDATE below names: it keeps the configuration it was created with.
    let kept = configuration(vec![lambda_hook(&function, "POST_SCALE_UP", SUCCEEDED)]);
    create_service(
        &router,
        "stagerule",
        &definition,
        Some(kept.clone()),
        "setup",
    )
    .await;

    for (index, stage) in reserved.into_iter().enumerate() {
        let case = format!("a PAUSE hook at {stage}");
        let pause = json!({ "targetType": "PAUSE", "lifecycleStages": [stage] });
        let answered = refusal(
            &router,
            "CreateService",
            json!({
                "cluster": CLUSTER,
                "serviceName": format!("stagerule-refused-{index}"),
                "taskDefinition": definition,
                "desiredCount": 1,
                "launchType": "EC2",
                "deploymentConfiguration": configuration(vec![pause.clone()]),
            }),
            &case,
        )
        .await;
        assert_eq!(
            answered,
            ("InvalidParameterException".to_string(), REFUSAL.to_string()),
            "case {case:?}: expected the reserved-stage refusal from CreateService, got \
             {answered:?}"
        );
        let described = ok(
            &router,
            "DescribeServices",
            json!({ "cluster": CLUSTER, "services": [format!("stagerule-refused-{index}")] }),
            &case,
        )
        .await;
        assert!(
            list(&described, "services", &case).is_empty(),
            "case {case:?}: expected the refused create to have written no service, got \
             {described}"
        );

        let answered = refusal(
            &router,
            "UpdateService",
            json!({
                "cluster": CLUSTER,
                "service": "stagerule",
                "deploymentConfiguration": configuration(vec![pause]),
            }),
            &case,
        )
        .await;
        assert_eq!(
            answered,
            ("InvalidParameterException".to_string(), REFUSAL.to_string()),
            "case {case:?}: expected the reserved-stage refusal from UpdateService, got \
             {answered:?}"
        );
        let described = ok(
            &router,
            "DescribeServices",
            json!({ "cluster": CLUSTER, "services": ["stagerule"] }),
            &case,
        )
        .await;
        let held = list(&described, "services", &case)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: expected the service back, got {described}"));
        assert_eq!(
            held["deploymentConfiguration"]["lifecycleHooks"],
            kept["lifecycleHooks"],
            "case {case:?}: expected the refused update to have changed nothing, got {held}"
        );

        // And the SAME stage carries a function hook, which is what the rule reserves it for.
        let case = format!("an {AWS_LAMBDA} hook at {stage}");
        let arn = create_service(
            &router,
            &format!("stagerule-admitted-{index}"),
            &definition,
            Some(configuration(vec![lambda_hook(&function, stage, SUCCEEDED)])),
            &case,
        )
        .await;
        assert!(
            !arn.is_empty(),
            "case {case:?}: expected the create to be accepted, got no rollout"
        );
    }

    // The control: a PAUSE hook at a stage the rule does not reserve is accepted.
    let case = "a PAUSE hook at a stage that admits it";
    let arn = create_service(
        &router,
        "stagerule-paused",
        &definition,
        Some(configuration(vec![
            json!({ "targetType": "PAUSE", "lifecycleStages": ["POST_SCALE_UP"] }),
        ])),
        case,
    )
    .await;
    assert!(
        !arn.is_empty(),
        "case {case:?}: expected the create to be accepted, got no rollout"
    );
}

/// A handler that RECORDS every event it is handed, so what the rollout invoked it with can be
/// read back by invoking it again: each invocation appends the event to a file of the
/// function's own (`/tmp`, "ephemeral storage" every Lambda function has), and an invocation
/// carrying the probe member answers with what that file holds.
///
/// `pub(crate)` because the suite whose fixture is an ALB-backed blue/green rollout reads the
/// invocations its own hook made the same way ([`crate::blue_green_traffic_shift`]).
pub(crate) const RECORDING_SOURCE: &str = r#"
import json
import os

RECORD = "/tmp/hook-events.jsonl"


def lambda_handler(event, context):
    if event.get("probe"):
        if not os.path.exists(RECORD):
            return {"events": []}
        with open(RECORD) as held:
            return {"events": [json.loads(line) for line in held if line.strip()]}
    with open(RECORD, "a") as held:
        held.write(json.dumps(event) + "\n")
    return {"hookStatus": "SUCCEEDED"}
"#;

/// What the function named `name` has RECORDED, read back by invoking it with the probe member.
///
/// `pub(crate)` for the same reason [`RECORDING_SOURCE`] is.
pub(crate) async fn recorded_events(
    router: &MultiServiceRouter,
    name: &str,
    case: &str,
) -> Vec<Value> {
    let (status, answered) = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{name}/invocations"),
        json!({ "probe": true }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the probe invocation to be served, got {status} ({answered})"
    );
    answered["events"].as_array().cloned().unwrap_or_default()
}

/// RULE: the hook's function is REALLY invoked, with the hook's own details — read back from
/// the function itself, which records every event it was handed.
///
/// The strongest reading of the rule: what the rollout did is evidence from the FUNCTION's
/// side rather than from the status Amazon ECS reports for the hook, so a hook that is
/// reported as having run and invoked nothing cannot pass.
#[tokio::test]
async fn the_hooks_function_is_handed_the_event_the_rollout_invoked_it_with() {
    let case = "the recorded invocation";
    let router = emulator();
    cluster_with_capacity(&router, CLUSTER, "capacity").await;
    let function = given_function(&router, "hook-records", RECORDING_SOURCE, case).await;
    let definition = register_definition(&router, "lambdarecorded", case).await;
    let arn = create_service(
        &router,
        "lambdarecorded",
        &definition,
        Some(configuration(vec![lambda_hook(
            &function,
            "POST_SCALE_UP",
            SUCCEEDED,
        )])),
        case,
    )
    .await;
    poll_until(
        case,
        "the rollout to reach SUCCESSFUL once its hook has run",
        || describe(&router, &arn, case),
        |deployment| deployment["status"] == json!("SUCCESSFUL"),
    )
    .await;

    // What the FUNCTION recorded of that invocation.
    let events = recorded_events(&router, "hook-records", case).await;
    assert_eq!(
        events.len(),
        1,
        "case {case:?}: expected the one event the hook invoked the function with, got \
         {events:?}"
    );
    let event = &events[0];
    assert_eq!(
        event["lifecycleStage"],
        json!("POST_SCALE_UP"),
        "case {case:?}: expected the stage the hook is configured at, got {event}"
    );
    assert_eq!(
        event["serviceDeploymentArn"],
        json!(arn),
        "case {case:?}: expected the rollout the hook is about, got {event}"
    );
    assert_eq!(
        event["hookDetails"]["marker"],
        json!(MARKER),
        "case {case:?}: expected the hook's own custom parameters, got {event}"
    );
    assert!(
        event["executionId"].as_str().is_some_and(|id| !id.is_empty()),
        "case {case:?}: expected the hook execution the function was invoked for, got {event}"
    );
}
