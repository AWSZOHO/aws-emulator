// SPDX-License-Identifier: CC0-1.0

//! What a HANDLER reads back when it invokes a function through `InvokeWithResponseStream` with
//! the AWS SDK its runtime ships — the events of the answer's stream — and what Lambda's
//! recursive-loop guardrail makes of a function that drives such a chain into ITSELF.
//!
//! RULE: an operation whose output binds a `@streaming` union to the whole body answers an
//! `application/vnd.amazon.eventstream` body, and the SDK hands its caller the EVENTS those
//! frames carry — one per frame, keyed by the union member the frame names, in arrival order,
//! each event's members read where its own shape binds them: a member marked `@eventPayload` is
//! the frame's own bytes, and every other member travels in the frame's payload as the
//! protocol's document. So a handler draining
//! `InvokeWithResponseStream`'s stream reads the invoked run's response off the `PayloadChunk`
//! events as BYTES and the run's own error off the `InvokeComplete` that ends the stream, and
//! never a member carrying nothing.
//!
//! RULE: a response-streaming invocation is an invocation of the function, so the chain it
//! belongs to is counted exactly as a buffered one's is: at the published depth of 16
//! invocations of one function in one request chain Lambda has detected a recursive loop, and a
//! function whose recursive loop detection configuration is `Terminate` has that invocation
//! stopped — the modelled `RecursiveInvocationException` at HTTP 400 with the fixed sentence
//! "The invocation request exceeded maximum recursion depth.", which is what the handler's own
//! call is answered with.
//!
//! The suites beside this one pin the guardrail's counting and metering over both invoking
//! surfaces ([`crate::recursive_loop_guardrail`]) and the descent a handler drives through the
//! BUFFERED invocation ([`crate::handler_self_invoking_chain`]). What this one adds is the
//! RESPONSE-STREAMING descent: the events the draining handler really read, and the refusal its
//! own streaming call is answered with once the chain has come round sixteen times.
//!
//! This test RUNS handlers, and a level waits on the level below it, so it takes the target's
//! one invocation stream ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;

use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{await_function_active, call, call_signed_by, router_on, Answer};

/// Where `CreateFunction` and `Invoke` are bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The execution role the function of this suite runs as. No IAM is mounted here, so nothing is
/// known about the role and no call the handler makes is withheld for it.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The runtime the chain runs, and the handler its package ships at the entry
/// [`crate::synchronous_invoke_run::package`] writes the source as.
const RUNTIME: &str = "python3.13";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The depth AWS publishes for the guardrail: one request chain reaching this many invocations
/// of one function is one Lambda has detected a recursive loop in.
const PUBLISHED_DEPTH: u32 = 16;

/// The request header a tracing header arrives on, as X-Ray spells it — which is how this suite
/// names the CHAIN its invocations belong to.
const TRACE_HEADER: &str = "x-amzn-trace-id";

/// The wire code and the sentence an invocation the guardrail stopped is refused with
/// (`smithy_query(query="shape", shape="RecursiveInvocationException")`: a client error at HTTP
/// 400; the sentence is fixed text with no variable part).
const STOPPED_CODE: &str = "RecursiveInvocationException";
/// See [`STOPPED_CODE`].
const STOPPED_MESSAGE: &str = "The invocation request exceeded maximum recursion depth.";

/// The handler of the chain: it invokes its OWN function through `InvokeWithResponseStream`,
/// DRAINS the stream the SDK hands it, and reports what it drained — the events it saw, in the
/// order it saw them, the payload the chunks carried and whether each chunk's payload was bytes,
/// and the completion's own members. The deepest level returns a value or raises, as the row
/// asks, so the stream the level above drains is the stream of a run that returned and of a run
/// that failed.
///
/// Nothing here is composed: every value reported is read off the events the SDK handed back, or
/// off the error it raised for the answer this emulator gave.
const CHAIN_SOURCE: &str = r#"
import json

import boto3


def _drain(stream):
    """What one answer's event stream carried: the events, the payload and the completion."""
    kinds = []
    chunks = []
    complete = None
    for event in stream:
        for name in sorted(event.keys()):
            kinds.append(name)
        chunk = event.get("PayloadChunk")
        if chunk is not None:
            chunks.append(chunk["Payload"])
        if event.get("InvokeComplete") is not None:
            complete = event["InvokeComplete"]
    return kinds, chunks, complete


def lambda_handler(event, context):
    level = event["level"]
    stop = event["stop"]
    if level >= stop:
        if event.get("mode") == "raise":
            raise RuntimeError("the deepest level raised")
        return {"deepest": level, "echo": event.get("echo")}
    client = boto3.client("lambda")
    nested = dict(event, level=level + 1)
    try:
        answered = client.invoke_with_response_stream(
            FunctionName=context.function_name,
            Payload=json.dumps(nested).encode(),
        )
    except Exception as error:
        reported = (getattr(error, "response", None) or {}).get("Error") or {}
        return {
            "deepest": level,
            "code": reported.get("Code") or type(error).__name__,
            "message": reported.get("Message") or str(error),
        }
    kinds, chunks, complete = _drain(answered["EventStream"])
    return {
        "deepest": level,
        "kinds": kinds,
        "chunks": len(chunks),
        "bytes": all(isinstance(chunk, bytes) for chunk in chunks),
        "payload": b"".join(chunks).decode(),
        "errorCode": (complete or {}).get("ErrorCode"),
        "completed": complete is not None,
        "statusCode": answered.get("StatusCode"),
        "executedVersion": answered.get("ExecutedVersion"),
    }
"#;

/// Create the function `name` running the chain's handler, and wait out the provisioning window
/// the create documents.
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
            // Far above what a level of the chain takes, so nothing a row asserts is decided by
            // how fast this host happens to be running.
            "Timeout": 120,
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

/// One BUFFERED invocation of `name` carrying `event`, as part of the chain `header` names — the
/// client's own call, which starts the chain the handler then carries on.
async fn invoke(
    router: &MultiServiceRouter,
    name: &str,
    header: Option<&str>,
    event: &Value,
) -> Answer {
    let headers: Vec<(&str, &str)> = header
        .map(|value| vec![(TRACE_HEADER, value)])
        .unwrap_or_default();
    call_signed_by(
        router,
        None,
        "POST",
        &format!("{FUNCTIONS_URI}/{name}/invocations"),
        event,
        &headers,
    )
    .await
}

/// A tracing header naming one chain, in the form X-Ray documents (`Root=1-<8 hex>-<24 hex>`).
fn chain_header(nth: u32) -> String {
    format!("Root=1-5759e988-bd862e3fe1be46a99427{nth:04};Sampled=1")
}

/// One row of the drained stream: what the deepest level does, and what the level above it must
/// therefore have read off the stream it drained.
struct Drained {
    case: &'static str,
    /// The value the deepest level echoes back in its response, which is what the chunk the level
    /// above drains carries, and how many times it is repeated — a response of one short document
    /// and one far larger than that.
    echo: &'static str,
    /// See [`Self::echo`].
    repeat: usize,
    /// Whether that level RAISES instead of returning, which is what the completion then names.
    raised: bool,
    /// The `ErrorCode` the completion must carry: the error class of a handler that raised, and
    /// none at all for a run that returned.
    error_code: Option<&'static str>,
}

/// The rows, differing along what the rule generalises over: what the invoked run produced — a
/// small response, a response far larger than one write, and a run that failed instead.
const ROWS: &[Drained] = &[
    Drained {
        case: "a run that returned a small response",
        echo: "one",
        repeat: 1,
        raised: false,
        error_code: None,
    },
    Drained {
        case: "a run whose response is far larger than a short document",
        echo: "payload-0123456789",
        repeat: 256,
        raised: false,
        error_code: None,
    },
    Drained {
        case: "a run that raised, whose error the completion names",
        echo: "unused",
        repeat: 1,
        raised: true,
        // The class Lambda reports for a handler that raised an exception of its own, which is
        // the `FunctionError` of such a run.
        error_code: Some("Unhandled"),
    },
];

/// RULE: a handler draining the stream of its own `InvokeWithResponseStream` call reads the
/// invoked run's response off the `PayloadChunk` events as BYTES and that run's own error off the
/// `InvokeComplete` that ends the stream — the events the union declares, in arrival order,
/// beside the output members the answer bound outside the body.
#[tokio::test]
async fn a_handler_drains_the_events_of_its_own_response_stream() {
    const FUNCTION: &str = "response-stream-drain";

    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_function(&router, "the draining function", FUNCTION).await;

    for row in ROWS {
        let case = row.case;
        let echo = row.echo.repeat(row.repeat);
        let answered = invoke(
            &router,
            FUNCTION,
            None,
            &json!({
                "level": 1,
                "stop": 2,
                "echo": echo,
                "mode": if row.raised { "raise" } else { "value" },
            }),
        )
        .await;
        assert_eq!(
            (answered.status, answered.header("x-amz-function-error")),
            (200, None),
            "case {case:?}: the invocation that starts the chain must be served, got {} {}",
            answered.status,
            answered.text()
        );
        let document = answered.json();
        let reported = |member: &str| document.get(member).cloned().unwrap_or(Value::Null);

        // The events of the stream, in the order the handler saw them: the chunk the invoked run
        // produced and then the completion that ends the stream.
        assert_eq!(
            reported("kinds"),
            json!(["PayloadChunk", "InvokeComplete"]),
            "case {case:?}: expected the chunk and then the completion, got {}",
            answered.text()
        );
        assert_eq!(
            reported("bytes"),
            json!(true),
            "case {case:?}: expected every chunk's payload to be bytes, got {}",
            answered.text()
        );
        assert_eq!(
            reported("completed"),
            json!(true),
            "case {case:?}: expected the stream to end with its completion, got {}",
            answered.text()
        );

        // The payload those chunks carried IS the invoked run's own response.
        let payload: Value = serde_json::from_str(
            reported("payload")
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no payload: {}", answered.text())),
        )
        .unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the drained payload must be the run's response: {error}: {}",
                answered.text()
            )
        });
        if row.raised {
            assert_eq!(
                payload.get("errorType").and_then(Value::as_str),
                Some("RuntimeError"),
                "case {case:?}: expected the raised error's own document, got {payload}"
            );
        } else {
            assert_eq!(
                payload,
                json!({ "deepest": 2, "echo": echo }),
                "case {case:?}: expected the invoked run's response, got {payload}"
            );
        }

        // ... and the completion names the error of a run that failed, and nothing for one that
        // returned.
        assert_eq!(
            reported("errorCode"),
            row.error_code.map_or(Value::Null, Value::from),
            "case {case:?}: expected the completion to name {:?}, got {}",
            row.error_code,
            answered.text()
        );

        // The output members the answer bound outside its body stand beside the stream.
        assert_eq!(
            (reported("statusCode"), reported("executedVersion")),
            (json!(200), json!("$LATEST")),
            "case {case:?}: expected the answer's own bound members, got {}",
            answered.text()
        );
    }
}

/// RULE: a response-streaming invocation is counted against the request chain it belongs to like
/// any other, so a function invoking ITSELF through `InvokeWithResponseStream` is stopped at the
/// published depth of 16 — its own call refused `RecursiveInvocationException` with the fixed
/// sentence, which is what the handler reads.
#[tokio::test]
async fn a_streaming_self_invocation_is_stopped_at_the_published_depth() {
    const FUNCTION: &str = "response-stream-recursion";

    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_function(&router, "the self-invoking function", FUNCTION).await;

    // The chain is primed to one hop short of the depth: each hop invokes nothing itself, so what
    // they move is the depth the chain is at and nothing else. The client's own invocation below
    // is then the fifteenth hop, and the streaming call its handler makes the sixteenth — the one
    // Lambda has detected a loop at.
    let header = chain_header(1);
    let primed = PUBLISHED_DEPTH - 2;
    for hop in 0..primed {
        let answered = invoke(
            &router,
            FUNCTION,
            Some(&header),
            &json!({ "level": 1, "stop": 1, "echo": "primed" }),
        )
        .await;
        assert_eq!(
            (answered.status, answered.header("x-amz-function-error")),
            (200, None),
            "hop {hop} of the chain must be served, got {} {}",
            answered.status,
            answered.text()
        );
    }

    let answered = invoke(
        &router,
        FUNCTION,
        Some(&header),
        &json!({ "level": 1, "stop": 2, "echo": "stopped" }),
    )
    .await;
    assert_eq!(
        (answered.status, answered.header("x-amz-function-error")),
        (200, None),
        "the invocation that drives the chain into itself must be served, got {} {}",
        answered.status,
        answered.text()
    );
    let document = answered.json();
    let reported = |member: &str| {
        document
            .get(member)
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    assert_eq!(
        reported("code").zip(reported("message")),
        Some((STOPPED_CODE.to_string(), STOPPED_MESSAGE.to_string())),
        "expected the handler's own streaming call refused {STOPPED_CODE} with its fixed \
         sentence, got {}",
        answered.text()
    );
    assert_eq!(
        document.get("deepest"),
        Some(&json!(1)),
        "expected the stopped invocation to have reached no handler at all, got {}",
        answered.text()
    );
}
