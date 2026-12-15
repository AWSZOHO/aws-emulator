// SPDX-License-Identifier: CC0-1.0

//! What a run that is BLOCKED on an invocation IT made costs: whose host time the wait is.
//!
//! RULE: a handler that invokes a Lambda function synchronously is blocked until that function
//! has answered, and the function it called is RUN by this same emulator under bounds of its
//! own — its own `Timeout`, its own concurrency slot, its own ceiling on the host time one run
//! may take. So that wait is the INVOKED run's host time and not the caller's: a caller spends
//! its own `Timeout` on it, exactly as it does on AWS, and nothing of the emulator's ceiling on
//! one run. What bounds such a chain is therefore Lambda's recursive-loop guardrail — one
//! request chain reaching the published depth of 16 invocations of one function is one Lambda
//! has detected a recursive loop in, and a `Terminate` function has that invocation refused
//! `RecursiveInvocationException` and metered as one `RecursiveInvocationsDropped` datapoint
//! (`crate::recursive_loop_guardrail`) — and the TOP of the chain is then answered what its own
//! handler returned, rather than a runtime-exit error this emulator gave up with.
//!
//! Charged the other way, a nested chain costs its top level the whole chain's host time: past
//! a few levels the top of a chain is given up on before the depth that bounds it is reached,
//! so a chain the guardrail is meant to stop is never served at all and the caller reads a
//! failure AWS never produces for it.
//!
//! The rows differ along what the rule generalises over: how deep the chain is asked to go —
//! one well inside the published depth, where every level runs, and one far past it, where the
//! guardrail stops exactly one invocation. The entry point driven is the RESPONSE-STREAMING
//! one, whose nested calls the buffered descent's suite does not cover
//! ([`crate::handler_self_invoking_chain`] drives the same rule over `Invoke`).
//!
//! CloudWatch is mounted beside Lambda on ONE engine (the shape `core/router/src/lib.rs`
//! mounts them in), because the datapoint the guardrail publishes is CloudWatch's and is read
//! through its own surface. The suite RUNS handlers, so it takes the one invocation stream the
//! suites that run handlers share ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;
use std::time::Instant;

use base64::Engine as _;
use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{
    await_function_active, call, call_signed_by, router_on, Answer, CLOCK_BUDGET, LOOK_AGAIN,
};

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// Where `InvokeWithResponseStream` is bound (`smithy_query(query="operation",
/// operation="InvokeWithResponseStream")`: `POST
/// /2021-11-15/functions/{FunctionName}/response-streaming-invocations`).
const STREAMING_URI: &str = "/2021-11-15/functions";

/// The execution role the function of this suite runs as.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The runtime it runs, and the handler its package ships at the entry
/// [`crate::synchronous_invoke_run::package`] writes the source as.
const RUNTIME: &str = "python3.13";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The depth AWS publishes for the guardrail: one request chain reaching this many invocations
/// of one function is one Lambda has detected a recursive loop in.
const PUBLISHED_DEPTH: u32 = 16;

/// The span the function's own `Timeout` allows each level: far above what a level takes, so
/// no row is decided by how fast this host happens to be running.
const TIMEOUT_SECONDS: i64 = 300;

/// The namespace Lambda's own metrics live in, the series the guardrail publishes and the unit
/// the AWS Lambda metric reference gives it.
const NAMESPACE: &str = "AWS/Lambda";
/// See [`NAMESPACE`].
const DROPPED_SERIES: &str = "RecursiveInvocationsDropped";
/// See [`NAMESPACE`].
const COUNT_UNIT: &str = "Count";

/// The dimension that reference reports the series per.
const FUNCTION_DIMENSION: &str = "FunctionName";

/// The `Period`, in seconds, the query reads at: the one-minute granularity Lambda's own
/// series are stored at.
const PERIOD_SECS: i64 = 60;

/// How far either side of now the query's window reaches, in seconds. Wide enough that every
/// minute the chain published in is inside it however it straddles a minute boundary.
const WINDOW_SECS: f64 = 600.0;

/// The handler of the chain: it invokes its OWN function at the next level through the
/// RESPONSE-STREAMING entry point and waits for the answer, then reports the level it ran at.
///
/// It does not read the child's stream: what every row asserts is how far the chain got and
/// what the TOP level was answered, which the markers and the guardrail's own datapoint state.
const CHAIN_SOURCE: &str = r#"
import json

import boto3


def lambda_handler(event, context):
    level = event["level"]
    stop = event["stop"]
    if level >= stop:
        return {"deepest": level, "code": None}
    client = boto3.client("lambda")
    try:
        client.invoke_with_response_stream(
            FunctionName=context.function_name,
            InvocationType="RequestResponse",
            Payload=json.dumps({"level": level + 1, "stop": stop}).encode(),
        )
    except Exception as error:
        reported = (getattr(error, "response", None) or {}).get("Error") or {}
        return {
            "deepest": level,
            "code": reported.get("Code") or type(error).__name__,
        }
    return {"deepest": level, "code": "served"}
"#;

/// Lambda and CloudWatch over ONE engine.
fn metered_router(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = router_on(engine);
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            Arc::clone(engine),
        ),
    );
    router
}

/// Create the function `name` running the chain's handler, and wait out the provisioning
/// window the create documents.
async fn given_function(router: &MultiServiceRouter, case: &str, name: &str) {
    let created = call(
        router,
        "POST",
        FUNCTIONS_URI,
        &json!({
            "FunctionName": name,
            "Role": ROLE,
            "Runtime": RUNTIME,
            "Handler": HANDLER,
            "Timeout": TIMEOUT_SECONDS,
            "MemorySize": 512,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(crate::synchronous_invoke_run::package(CHAIN_SOURCE)),
            },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {case:?}: CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        created.text()
    );
    await_function_active(router, case, name).await;
}

/// One `InvokeWithResponseStream` of `name`, starting the chain at level 1 and asking it to
/// descend until `stop`.
async fn invoke_chain(router: &MultiServiceRouter, name: &str, stop: u32) -> Answer {
    call_signed_by(
        router,
        None,
        "POST",
        &format!("{STREAMING_URI}/{name}/response-streaming-invocations"),
        &json!({ "level": 1, "stop": stop }),
        &[],
    )
    .await
}

/// The `Sum` of the [`DROPPED_SERIES`] series `function` holds, as `GetMetricStatistics`
/// reports it over a window covering the whole chain.
async fn dropped_sum(router: &MultiServiceRouter, case: &str, function: &str) -> f64 {
    let now = crate::recursive_loop_guardrail::now_secs();
    let (status, stats) = crate::recursive_loop_guardrail::cloudwatch(
        router,
        "GetMetricStatistics",
        &json!({
            "Namespace": NAMESPACE,
            "MetricName": DROPPED_SERIES,
            "Dimensions": [{ "Name": FUNCTION_DIMENSION, "Value": function }],
            "StartTime": now - WINDOW_SECS,
            "EndTime": now + WINDOW_SECS,
            "Period": PERIOD_SECS,
            "Statistics": ["Sum"],
            "Unit": COUNT_UNIT,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetMetricStatistics({DROPPED_SERIES}) answered {status} {stats}"
    );
    stats["Datapoints"]
        .as_array()
        .map(|points| {
            points
                .iter()
                .filter_map(|point| point["Sum"].as_f64())
                .sum()
        })
        .unwrap_or_default()
}

/// That sum, looked at again until it holds what the chain owes it or the budget passes — the
/// read a client polling for its own metrics makes. Nothing here waits a fixed time: it waits
/// for the CONDITION, and reports whatever it last saw if it never holds.
async fn settled_dropped(
    router: &MultiServiceRouter,
    case: &str,
    function: &str,
    owed: f64,
) -> f64 {
    let deadline = Instant::now() + CLOCK_BUDGET;
    loop {
        let seen = dropped_sum(router, case, function).await;
        if (seen - owed).abs() < f64::EPSILON || Instant::now() >= deadline {
            return seen;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// RULE (above): the top of a nested self-invocation chain is answered its own handler's
/// result rather than being given up on for host time, and what bounds the chain is the
/// guardrail's published depth — one invocation stopped for a chain asked to go past it, and
/// none at all for one that stays inside it.
#[tokio::test]
async fn a_nested_chain_is_bounded_by_the_guardrail_and_not_by_the_host_ceiling() {
    const FUNCTION: &str = "nested-invocation-host-time";

    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = metered_router(&engine);
    given_function(&router, "the chain's function", FUNCTION).await;

    // (case, how far the chain is asked to descend, how many invocations the guardrail stops)
    // The series is the FUNCTION's and carries every row, so what a row owes it is the running
    // total.
    let rows: [(&str, u32, f64); 2] = [
        ("a chain well inside the published depth", 3, 0.0),
        (
            "a chain asked to descend far past the published depth",
            PUBLISHED_DEPTH + 8,
            1.0,
        ),
    ];

    let mut dropped = 0.0;
    for (case, stop, drops) in rows {
        let answered = invoke_chain(&router, FUNCTION, stop).await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: the invocation that starts the chain must be served, got {} {}",
            answered.status,
            answered.text()
        );
        let streamed = answered.text();
        // The top level's own answer travels as the stream's payload, and the completion event
        // names no error: a top level this emulator gave up on for host time would carry the
        // runtime-exit failure instead.
        assert!(
            streamed.contains("\"deepest\": 1"),
            "case {case:?}: expected the top level's own answer in the stream, got {streamed:?}"
        );
        assert!(
            !streamed.contains("Runtime.ExitError") && !streamed.contains("ErrorCode"),
            "case {case:?}: the top of the chain must be answered no failure, got {streamed:?}"
        );

        // ... and the guardrail's own datapoint says how the chain ended: one invocation
        // stopped where it was asked to go past the published depth, and none where it was not.
        dropped += drops;
        let seen = settled_dropped(&router, case, FUNCTION, dropped).await;
        assert!(
            (seen - dropped).abs() < f64::EPSILON,
            "case {case:?}: expected {DROPPED_SERIES} to sum to {dropped} for {FUNCTION:?}, got \
             {seen}"
        );
    }
}
