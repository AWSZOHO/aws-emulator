// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the IDENTITY a durable execution publishes and the two refusals a
//! read or a deletion of one answers, over real HTTP requests through the router.
//!
//! Three rules are under test.
//!
//! * **The function a durable execution reports is the function AT THE VERSION the execution
//!   runs under**, qualified even for the unpublished version — the very function part the
//!   execution's own `DurableExecutionArn` carries, whose modelled pattern admits
//!   `(\$LATEST(?:\.PUBLISHED)?|[0-9]+)` there and nothing unqualified
//!   (`smithy_query(query="shape",shape="DurableExecutionArn")`). So `FunctionArn` —
//!   "the ARN of the Lambda function that was invoked to start this durable execution" — is one
//!   string wherever the execution is reported, and the execution's own id is a UUID in its
//!   canonical hyphenated form.
//! * **A read reports the X-Ray tracing context the invocation that started the execution ran
//!   under** as `TraceHeader$XAmznTraceId`, "the X-Ray trace header associated with the durable
//!   execution" — so the chain a caller named is the chain the execution is correlated with.
//! * **The refusals carry the fixed sentence of their own error class and nothing of the
//!   request**: an execution a held function does not hold is the modelled 404 stating that the
//!   execution does not exist, and a deletion of one that has not reached a terminal state is
//!   the modelled 409 stating that rule — neither naming the handle the caller sent nor the
//!   status the execution is in.
//!
//! The rows differ along what the rules generalise over: the qualifier the execution runs under
//! (the unpublished version, a published version, an alias that resolves to one), the
//! function's `TracingConfig` mode, whether the caller named a chain of its own, whether the
//! read asks for the execution data, which part of a handle names nothing this emulator holds,
//! and which non-terminal status the deletion is refused from.
//!
//! Nothing here sleeps or waits on a span: the asynchronous run that would settle the execution
//! is held off by moving the instant its delivery attempt falls due out, so no row depends on
//! how fast the host runs.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState;
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{
    create_function, json_call, make_activation_due, package_bytes, router_on, send, zip_file,
    Answer, ACCOUNT, REGION, ROLE,
};

/// Where `Invoke` and `CreateAlias` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where the operations addressed by a `DurableExecutionArn` are bound
/// (`/2025-12-01/durable-executions/{DurableExecutionArn}`).
const DURABLE_EXECUTIONS_URI: &str = "/2025-12-01/durable-executions";

/// Where `ListDurableExecutionsByFunction` is bound
/// (`GET /2025-12-01/functions/{FunctionName}/durable-executions`).
const DURABLE_EXECUTIONS_BY_FUNCTION_URI: &str = "/2025-12-01/functions";

/// The response header `Invoke$DurableExecutionArn` is bound to.
const DURABLE_EXECUTION_ARN_HEADER: &str = "x-amz-durable-execution-arn";

/// The request header `Invoke$DurableExecutionName` is bound to.
const DURABLE_EXECUTION_NAME_HEADER: &str = "x-amz-durable-execution-name";

/// The header a caller's own X-Ray tracing context arrives on.
const TRACE_HEADER: &str = "x-amzn-trace-id";

/// The infix the model's `DurableExecutionArn` pattern puts between the function version and
/// the execution's name and id.
const ARN_INFIX: &str = "/durable-execution/";

/// A customer managed key ARN satisfying the model's `KMSKeyArn` pattern, which the durable
/// functions here name in their `DurableConfig`.
const KMS_KEY: &str = "arn:aws:kms:us-east-1:000000000000:key/durable-executions";

/// The unpublished version label, as the model's `Version` pattern spells it.
const VERSION_LATEST: &str = "$LATEST";

/// The `ExecutionStatus` values this suite asserts on, from
/// `smithy_query(query="shape", shape="ExecutionStatus")`.
const STATUS_RUNNING: &str = "RUNNING";
const STATUS_PAUSED: &str = "PAUSED";

/// The `TracingConfig$Mode` values, from `smithy_query(query="shape", shape="TracingMode")`
/// (`Active | PassThrough`).
const TRACING_ACTIVE: &str = "Active";
const TRACING_PASS_THROUGH: &str = "PassThrough";

/// The WHOLE sentence this API date answers for an execution a held function does not hold: it
/// names the missing resource and nothing of the handle the caller sent
/// (`crate::state::DURABLE_EXECUTION_DOES_NOT_EXIST_MESSAGE`).
const EXECUTION_DOES_NOT_EXIST: &str = "Durable Execution does not exist";

/// The sentence a deletion of an execution that has not ended is refused with: the rule
/// "the execution must be in a terminal state (SUCCEEDED, FAILED, STOPPED, or TIMED_OUT).
/// Otherwise, this operation returns a ResourceConflictException" stated as the fixed text that
/// refusal carries (`crate::state::durable_pause::DURABLE_EXECUTION_NOT_TERMINAL_MESSAGE`).
const NOT_TERMINAL_SENTENCE: &str =
    "Durable Execution is not in a terminal state and cannot be deleted.";

/// A tracing context of X-Ray's own form, for the rows where the CALLER names the chain: a
/// root of the documented `1-<8 hex>-<24 hex>` form and a 16-hex parent span.
const CALLER_TRACE: &str = "Root=1-67891233-abcdef012345678912345678;Parent=53995c3f42cd8ad8;\
                            Sampled=1";

/// The unqualified ARN a function of `name` carries.
fn function_arn(name: &str) -> String {
    format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:{name}")
}

/// The function a DURABLE EXECUTION of `version` belongs to: the function's ARN qualified by
/// that version, `$LATEST` included.
fn durable_function_arn(name: &str, version: &str) -> String {
    format!("{}:{version}", function_arn(name))
}

/// The path form of a `DurableExecutionArn`: the label is not greedy, so the slashes the ARN
/// carries are percent-encoded, exactly as an SDK encodes them.
fn in_path(arn: &str) -> String {
    arn.replace('/', "%2F")
}

/// Whether `value` is a UUID in its canonical hyphenated form: five lower-case hexadecimal
/// groups of 8-4-4-4-12 digits, which is the form the identifiers Lambda mints for a durable
/// execution carry and which the modelled `DurableExecutionArn` alphabet (`[a-zA-Z0-9_-]+`)
/// admits.
fn is_hyphenated_uuid(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    groups.len() == 5
        && groups.iter().map(|group| group.len()).eq([8, 4, 4, 4, 12])
        && groups
            .iter()
            .all(|group| group.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// The sentence a refusal carries, under either spelling this model's error shapes give the
/// member (`InvalidParameterValueException$message`, `ResourceNotFoundException$Message`).
fn message(answer: &Answer) -> String {
    let body = answer.json();
    for name in ["message", "Message"] {
        if let Some(stated) = body.get(name).and_then(Value::as_str) {
            return stated.to_string();
        }
    }
    String::new()
}

/// Create the durable function `name` under `tracing_mode`, publishing a version and an alias
/// so every qualifier form resolves, and bring it to `Active`.
async fn create_durable_function(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    tracing_mode: &str,
) {
    let created = create_function(
        router,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Publish": true,
            "TracingConfig": { "Mode": tracing_mode },
            "DurableConfig": { "KMSKeyArn": KMS_KEY, "ExecutionTimeout": 3_600 },
            "Code": { "ZipFile": zip_file(&package_bytes(64)) },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {name}: CreateFunction must answer 201, got {} {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    let alias = json_call(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/aliases"),
        &json!({ "Name": "live", "FunctionVersion": "1" }),
    )
    .await;
    assert_eq!(
        alias.status,
        201,
        "case {name}: CreateAlias must answer 201, got {} {}",
        alias.status,
        String::from_utf8_lossy(&alias.body)
    );
    make_activation_due(engine);
}

/// Start a durable execution of `function` named `execution`, with `query` appended to the
/// invocation and `trace` as the caller's own tracing context when it names one, and answer the
/// handle the invocation reported.
async fn start_execution(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    function: &str,
    query: &str,
    execution: &str,
    trace: Option<&str>,
) -> String {
    let mut headers = vec![
        ("x-amz-invocation-type", "Event".to_string()),
        (DURABLE_EXECUTION_NAME_HEADER, execution.to_string()),
    ];
    if let Some(trace) = trace {
        headers.push((TRACE_HEADER, trace.to_string()));
    }
    let started = send(
        router,
        "POST",
        &format!("{FUNCTIONS_URI}/{function}/invocations{query}"),
        "application/octet-stream",
        b"{}".to_vec(),
        &headers,
    )
    .await;
    assert_eq!(
        started.status,
        202,
        "case {execution:?}: the invocation must be accepted, got {} {}",
        started.status,
        String::from_utf8_lossy(&started.body)
    );
    hold_async_delivery(engine);
    let arn = started
        .header(DURABLE_EXECUTION_ARN_HEADER)
        .unwrap_or_default();
    assert!(
        !arn.is_empty(),
        "case {execution:?}: the invocation must answer the execution's own ARN, got {}",
        String::from_utf8_lossy(&started.body)
    );
    arn
}

/// Move the instant every queued asynchronous invocation's delivery attempt falls due far out,
/// so the RUN of the handler does not settle the execution while a row reads it.
///
/// The entry is the one place that instant lives and the delivery task LOOKS at it rather than
/// sleeping a span fixed when it started, so moving it is what holds the run off.
fn hold_async_delivery(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let far_out = SystemTime::now() + Duration::from_secs(3_600);
    for function in store.functions.values_mut() {
        for invocation in &mut function.async_invocations {
            invocation.attempt_due = far_out;
        }
    }
}

/// `GetDurableExecution` on the execution `arn` addresses, with `query` appended.
async fn get_execution(router: &MultiServiceRouter, arn: &str, query: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_URI}/{}{query}", in_path(arn)),
        &Value::Null,
    )
    .await
}

/// `DeleteDurableExecution` on the same handle.
async fn delete(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "DELETE",
        &format!("{DURABLE_EXECUTIONS_URI}/{}", in_path(arn)),
        &Value::Null,
    )
    .await
}

/// `PauseDurableExecution` on the same handle.
async fn pause(router: &MultiServiceRouter, arn: &str) -> Answer {
    json_call(
        router,
        "POST",
        &format!("{DURABLE_EXECUTIONS_URI}/{}/pause", in_path(arn)),
        &json!({}),
    )
    .await
}

/// Move every pause that is still falling due into the past, so the next read materialises the
/// `RUNNING` -> `PAUSED` transition the clock owes — what waiting the pause out would do,
/// without waiting.
fn make_pause_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let past = SystemTime::now() - Duration::from_secs(600);
    for function in store.functions.values_mut() {
        for execution in function.durable_executions.values_mut() {
            if execution.lifecycle.paused_due.is_some() {
                execution.lifecycle.paused_due = Some(past);
            }
        }
    }
}

/// `ListDurableExecutionsByFunction` on `function`.
async fn list(router: &MultiServiceRouter, function: &str) -> Answer {
    json_call(
        router,
        "GET",
        &format!("{DURABLE_EXECUTIONS_BY_FUNCTION_URI}/{function}/durable-executions"),
        &Value::Null,
    )
    .await
}

/// One row of the identity table: how the execution is addressed and configured, and the
/// version it must therefore run under.
struct IdentityCase {
    case: &'static str,
    /// The query the invocation that starts the execution carries.
    query: &'static str,
    /// The version the execution runs under, which its ARN and its `FunctionArn` carry.
    version: &'static str,
    /// The function's `TracingConfig$Mode`.
    tracing_mode: &'static str,
    /// The tracing context the CALLER names, and `None` for a caller that names none.
    supplied_trace: Option<&'static str>,
    execution: &'static str,
}

/// The rows: each qualifier form the handle admits, under each `TracingConfig` mode, with and
/// without a chain the caller named.
fn identity_cases() -> Vec<IdentityCase> {
    vec![
        IdentityCase {
            case: "the unpublished version, a caller that named no chain",
            query: "",
            version: VERSION_LATEST,
            tracing_mode: TRACING_PASS_THROUGH,
            supplied_trace: None,
            execution: "unpublished-untraced",
        },
        IdentityCase {
            case: "a published version, a caller that named its own chain",
            query: "?Qualifier=1",
            version: "1",
            tracing_mode: TRACING_PASS_THROUGH,
            supplied_trace: Some(CALLER_TRACE),
            execution: "published-traced",
        },
        IdentityCase {
            case: "an alias, which resolves to the version it invokes, on a traced function",
            query: "?Qualifier=live",
            version: "1",
            tracing_mode: TRACING_ACTIVE,
            supplied_trace: Some(CALLER_TRACE),
            execution: "alias-traced",
        },
        IdentityCase {
            case: "the unpublished version of a traced function, a caller that named no chain",
            query: "",
            version: VERSION_LATEST,
            tracing_mode: TRACING_ACTIVE,
            supplied_trace: None,
            execution: "unpublished-traced",
        },
    ]
}

#[tokio::test]
async fn a_durable_execution_reports_the_version_it_runs_under_and_the_chain_it_started_in() {
    for case in identity_cases() {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = "durable-identity";
        create_durable_function(&router, &engine, function, case.tracing_mode).await;
        let arn = start_execution(
            &router,
            &engine,
            function,
            case.query,
            case.execution,
            case.supplied_trace,
        )
        .await;

        // The handle itself: the function AT the version the call resolved, the infix, the
        // execution's name and the id this emulator minted for it.
        let expected_function = durable_function_arn(function, case.version);
        let prefix = format!("{expected_function}{ARN_INFIX}{}/", case.execution);
        let id = arn.strip_prefix(&prefix).unwrap_or_default();
        assert!(
            is_hyphenated_uuid(id),
            "case {:?}: expected a handle {prefix}<uuid> whose id is a hyphenated UUID, got \
             {arn:?}",
            case.case
        );

        // The read reports that same function, whether or not the execution data is asked for:
        // the function the execution belongs to is metadata.
        for (read_case, query) in [
            ("the read at its modelled default", ""),
            ("the metadata-only read", "?IncludeExecutionData=false"),
        ] {
            let read = get_execution(&router, &arn, query).await;
            assert_eq!(
                read.status,
                200,
                "case {:?}: {read_case} must answer 200, got {} {}",
                case.case,
                read.status,
                String::from_utf8_lossy(&read.body)
            );
            let body = read.json();
            assert_eq!(
                (
                    body.get("DurableExecutionArn").and_then(Value::as_str),
                    body.get("FunctionArn").and_then(Value::as_str),
                    body.get("Version").and_then(Value::as_str),
                ),
                (
                    Some(arn.as_str()),
                    Some(expected_function.as_str()),
                    Some(case.version),
                ),
                "case {:?}: {read_case} must name the function at the version the execution \
                 runs under, got {body}",
                case.case
            );

            // "The trace headers associated with the durable execution": the context the
            // invocation that started it ran under, which every invocation has.
            let reported_trace = body
                .get("TraceHeader")
                .and_then(|header| header.get("XAmznTraceId"))
                .and_then(Value::as_str)
                .unwrap_or_default();
            let root = service_common::xray_trace::trace_root(reported_trace).unwrap_or_default();
            assert!(
                service_common::xray_trace::is_trace_id(root),
                "case {:?}: {read_case} must report the chain the execution started in, got \
                 {body}",
                case.case
            );
            assert!(
                service_common::xray_trace::parent_span(reported_trace)
                    .is_some_and(service_common::xray_trace::is_span_id),
                "case {:?}: {read_case} must report the span the execution hangs from, got \
                 {body}",
                case.case
            );
            // A caller that named its own chain is correlated with THAT chain, which is what a
            // client reading this member follows the execution by.
            if let Some(supplied) = case.supplied_trace {
                assert_eq!(
                    Some(root),
                    service_common::xray_trace::trace_root(supplied),
                    "case {:?}: {read_case} must continue the chain the caller named, got {body}",
                    case.case
                );
            }
        }

        // And the listing reports the one function ARN the read does, for the same execution.
        let listed = list(&router, function).await;
        let reported = listed.json()["DurableExecutions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            reported
                .iter()
                .map(|execution| {
                    (
                        execution.get("DurableExecutionArn").and_then(Value::as_str),
                        execution.get("FunctionArn").and_then(Value::as_str),
                    )
                })
                .collect::<Vec<(Option<&str>, Option<&str>)>>(),
            vec![(Some(arn.as_str()), Some(expected_function.as_str()))],
            "case {:?}: the listing must report the same execution and function, got {}",
            case.case,
            String::from_utf8_lossy(&listed.body)
        );
    }
}

#[tokio::test]
async fn an_execution_a_held_function_does_not_hold_is_refused_with_the_one_fixed_sentence() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    let function = "durable-identity-absent";
    create_durable_function(&router, &engine, function, TRACING_PASS_THROUGH).await;
    let handle = start_execution(&router, &engine, function, "", "held-execution", None).await;
    let (held_prefix, held_id) = handle
        .rsplit_once('/')
        .expect("the handle carries the execution's id last");

    // Each row names a function this account HOLDS and an execution it does not: a name nothing
    // started, the right name under an id nothing minted, and a name of another shape
    // altogether.
    let rows: Vec<(&str, String)> = vec![
        (
            "an execution name nothing started",
            handle.replace("/held-execution/", "/no-such-execution/"),
        ),
        (
            "the right name under an id nothing minted",
            format!("{held_prefix}/4f0d4e3a-0000-4000-8000-00000000c0de"),
        ),
        (
            "an execution name of another shape altogether",
            handle.replace("/held-execution/", "/Held_Execution-2/"),
        ),
    ];

    for (case, arn) in rows {
        assert_ne!(
            arn, handle,
            "case {case:?}: the row must name something other than the held execution"
        );
        for (operation, answer) in [
            ("GetDurableExecution", get_execution(&router, &arn, "").await),
            ("DeleteDurableExecution", delete(&router, &arn).await),
        ] {
            assert_eq!(
                (
                    answer.status,
                    answer.error_code().contains("ResourceNotFoundException"),
                    message(&answer),
                ),
                (404, true, EXECUTION_DOES_NOT_EXIST.to_string()),
                "case {case:?}: {operation} must answer the fixed sentence for an execution \
                 that does not exist, got {} {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
        }
    }

    // The execution the rows were derived from is untouched by any of them.
    let read = get_execution(&router, &handle, "").await;
    assert_eq!(
        (read.status, read.string("DurableExecutionArn")),
        (200, Some(handle.clone())),
        "the held execution must still be served, got {} {}",
        read.status,
        String::from_utf8_lossy(&read.body)
    );
    assert!(
        !held_id.is_empty(),
        "the handle must carry an id, got {handle:?}"
    );
}

#[tokio::test]
async fn a_deletion_of_an_execution_that_has_not_ended_is_refused_with_the_terminal_state_rule() {
    // The rows: each non-terminal status a deletion can reach the execution in without any
    // clock the host runs deciding it.
    for (case, paused, status) in [
        ("an execution still running", false, STATUS_RUNNING),
        ("an execution the clock has paused", true, STATUS_PAUSED),
    ] {
        let engine = Arc::new(engine::InMemoryEngine::new());
        let router = router_on(&engine);
        let function = "durable-identity-live";
        create_durable_function(&router, &engine, function, TRACING_PASS_THROUGH).await;
        let arn = start_execution(&router, &engine, function, "", "live-execution", None).await;
        if paused {
            let accepted = pause(&router, &arn).await;
            assert_eq!(
                accepted.status,
                202,
                "case {case:?}: the pause must be accepted, got {} {}",
                accepted.status,
                String::from_utf8_lossy(&accepted.body)
            );
            make_pause_due(&engine);
        }
        let before = get_execution(&router, &arn, "").await;
        assert_eq!(
            before.string("Status"),
            Some(status.to_string()),
            "case {case:?}: the row must reach {status}, got {}",
            String::from_utf8_lossy(&before.body)
        );

        let refused = delete(&router, &arn).await;
        let stated = message(&refused);
        assert_eq!(
            (
                refused.status,
                refused.error_code().contains("ResourceConflictException"),
                stated.clone(),
            ),
            (409, true, NOT_TERMINAL_SENTENCE.to_string()),
            "case {case:?}: a deletion of a {status} execution must state the terminal-state \
             rule, got {} {}",
            refused.status,
            String::from_utf8_lossy(&refused.body)
        );
        // The refusal states the rule and nothing of the execution asked about.
        assert!(
            !stated.contains(&arn) && !stated.contains(status),
            "case {case:?}: the refusal must name neither the handle nor the status, got \
             {stated:?}"
        );

        // …and the execution it was asked about is exactly where it was.
        let after = get_execution(&router, &arn, "").await;
        assert_eq!(
            after.string("Status"),
            Some(status.to_string()),
            "case {case:?}: a refused deletion must leave the execution where it was, got {}",
            String::from_utf8_lossy(&after.body)
        );
    }
}
