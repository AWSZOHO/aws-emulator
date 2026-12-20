// SPDX-License-Identifier: CC0-1.0

//! What a HANDLER reads back from `InvokeWithResponseStream` is the SAME event stream whichever
//! entry point ran that handler.
//!
//! RULE: `InvokeWithResponseStream` answers an `application/vnd.amazon.eventstream` body, which
//! the SDK a runtime ships hands its caller as the EVENTS those frames carry — one per frame,
//! keyed by the union member the frame names. Which entry point ran the CALLING handler (the
//! buffered invocation, or a response-streaming one) is nothing to that answer: a handler
//! iterating `EventStream` reads the invoked run's response off its `PayloadChunk` events and the
//! completion off the `InvokeComplete` that ends the stream in either case, and never a member
//! carrying nothing.
//!
//! The suite beside this one drives the same descent from the BUFFERED entry point only
//! ([`crate::handler_streaming_self_invoking_chain`]); the row this one adds is the
//! response-streaming entry point, where the handler that drains a stream is itself running
//! inside one.
//!
//! This test RUNS handlers, and a level waits on the level below it, so it takes the target's one
//! invocation stream ([`crate::invoke_request_id::one_invocation_stream_at_a_time`]).

use std::sync::Arc;

use aws_smithy_eventstream::frame::{DecodedFrame, MessageFrameDecoder};
use aws_smithy_types::event_stream::HeaderValue;
use base64::Engine as _;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::event_source_mappings::{await_function_active, call, router_on};

/// Where `CreateFunction` is bound.
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The region this suite's requests are addressed at and signed for.
const REGION: &str = "us-east-1";

/// A SigV4 credential scope naming this service's signing name. Nothing in it is verified: the
/// harness turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// The execution role the function runs as. No IAM is mounted here, so nothing is known about
/// the role and no call the handler makes is withheld for it.
const ROLE: &str = "arn:aws:iam::000000000000:role/service-role/lambda-exec";

/// The runtime the handler runs, and the entry the package writes its source at.
const RUNTIME: &str = "python3.13";
/// See [`RUNTIME`].
const HANDLER: &str = "lambda_function.lambda_handler";

/// The frame header naming which member of the output's `@streaming` union a frame carries.
const EVENT_TYPE_HEADER: &str = ":event-type";

/// The two events that union declares (`smithy_query(query="shape",
/// shape="InvokeWithResponseStreamResponseEvent")`): the chunk of the response and the
/// completion that ends the stream.
const CHUNK_EVENT: &str = "PayloadChunk";
/// See [`CHUNK_EVENT`].
const COMPLETE_EVENT: &str = "InvokeComplete";

/// The handler: it invokes its OWN function through `InvokeWithResponseStream`, DRAINS the
/// stream the SDK hands it, and reports what it drained. The deepest level answers a value, so
/// the stream the level above drains is the stream of a run that returned.
///
/// Nothing here is composed: every value reported is read off the events the SDK handed back.
const CHAIN_SOURCE: &str = r#"
import json

import boto3


def _drain(answered):
    """What one answer's event stream carried: the events, in order, and the response."""
    kinds = []
    chunks = []
    for event in answered["EventStream"]:
        for name in sorted(event.keys()):
            kinds.append(name)
        chunk = event.get("PayloadChunk")
        if chunk is not None:
            chunks.append(chunk["Payload"])
    return kinds, b"".join(chunks).decode()


def lambda_handler(event, context):
    level = event["level"]
    if level >= event["stop"]:
        return {"deepest": level, "echo": event.get("echo")}
    client = boto3.client("lambda")
    answered = client.invoke_with_response_stream(
        FunctionName=context.function_name,
        Payload=json.dumps(dict(event, level=level + 1)).encode(),
    )
    kinds, payload = _drain(answered)
    return {
        "deepest": level,
        "kinds": kinds,
        "payload": payload,
        "statusCode": answered.get("StatusCode"),
    }
"#;

/// What a dispatched request answered, with the body kept as the BYTES it arrived as: an event
/// stream is frames rather than a document.
struct Streamed {
    status: u16,
    body: bytes::Bytes,
}

impl Streamed {
    /// The body as text, for a failure message.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The frames of the event stream this answer's body is: the union member each names, and
    /// its payload.
    fn frames(&self, case: &str) -> Vec<(String, Vec<u8>)> {
        let mut decoder = MessageFrameDecoder::new();
        let mut remaining: &[u8] = &self.body;
        let mut frames = Vec::new();
        while !remaining.is_empty() {
            match decoder.decode_frame(&mut remaining) {
                Ok(DecodedFrame::Complete(message)) => {
                    let event_type = message
                        .headers()
                        .iter()
                        .find(|header| header.name().as_str() == EVENT_TYPE_HEADER)
                        .and_then(|header| match header.value() {
                            HeaderValue::String(value) => Some(value.as_str().to_string()),
                            _ => None,
                        })
                        .unwrap_or_default();
                    frames.push((event_type, message.payload().to_vec()));
                }
                Ok(DecodedFrame::Incomplete) => {
                    panic!("case {case:?}: the event stream ends mid-frame")
                }
                Err(error) => panic!(
                    "case {case:?}: the event stream is not decodable: {error}: {:?}",
                    self.text()
                ),
            }
        }
        frames
    }

    /// The response the stream's `PayloadChunk` frames carried, as the document it is.
    fn streamed_response(&self, case: &str) -> Value {
        let frames = self.frames(case);
        let kinds: Vec<&str> = frames.iter().map(|(kind, _)| kind.as_str()).collect();
        assert_eq!(
            kinds,
            vec![CHUNK_EVENT, COMPLETE_EVENT],
            "case {case:?}: expected the chunk and then the completion, got {kinds:?}"
        );
        let payload: Vec<u8> = frames
            .iter()
            .filter(|(kind, _)| kind == CHUNK_EVENT)
            .flat_map(|(_, payload)| payload.clone())
            .collect();
        serde_json::from_slice(&payload).unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the streamed response must be the run's own document: {error}: \
                 {:?}",
                String::from_utf8_lossy(&payload)
            )
        })
    }
}

/// One `InvokeWithResponseStream` of `name`, carrying `event` — kept here rather than shared
/// because this suite reads the answer's raw frames.
async fn invoke_with_response_stream(
    router: &MultiServiceRouter,
    name: &str,
    event: &Value,
) -> Streamed {
    let host = format!("lambda.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "http://{host}/2021-11-15/functions/{name}/response-streaming-invocations"
        ))
        .header("host", &host)
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(
            serde_json::to_vec(event).expect("the test event must serialize"),
        ))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Streamed {
        status: parts.status.as_u16(),
        body,
    }
}

/// Create the function running the handler above, and wait out the provisioning window the
/// create documents.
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
            // Far above what a level of the chain takes, so nothing asserted here is decided by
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
        created.status, 201,
        "case {case:?}: CreateFunction {name:?} must answer 201, got {} {}",
        created.status,
        created.text()
    );
    await_function_active(router, case, name).await;
}

/// RULE: a handler RUNNING INSIDE a response-streaming invocation drains its own
/// `InvokeWithResponseStream` call exactly as one running inside a buffered invocation does —
/// the events the union declares, in arrival order, carrying the invoked run's own response.
#[tokio::test]
async fn a_streamed_run_drains_the_events_of_its_own_response_stream() {
    const FUNCTION: &str = "streamed-run-drain";
    const CASE: &str = "the response-streaming entry point";

    let _stream = crate::invoke_request_id::one_invocation_stream_at_a_time().await;
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);
    given_function(&router, CASE, FUNCTION).await;

    let echo = "payload-0123456789";
    let answered = invoke_with_response_stream(
        &router,
        FUNCTION,
        &json!({ "level": 1, "stop": 2, "echo": echo }),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "case {CASE:?}: the invocation that starts the chain must be served, got {} {}",
        answered.status,
        answered.text()
    );

    // What the TOP level returned, which is what it read off the stream it drained.
    let drained = answered.streamed_response(CASE);
    let reported = |member: &str| drained.get(member).cloned().unwrap_or(Value::Null);
    assert_eq!(
        reported("kinds"),
        json!([CHUNK_EVENT, COMPLETE_EVENT]),
        "case {CASE:?}: expected the handler to have drained the chunk and then the \
         completion, got {drained}"
    );
    assert_eq!(
        serde_json::from_str::<Value>(reported("payload").as_str().unwrap_or_default())
            .unwrap_or(Value::Null),
        json!({ "deepest": 2, "echo": echo }),
        "case {CASE:?}: expected the invoked run's own response off the chunks, got {drained}"
    );
    assert_eq!(
        reported("statusCode"),
        json!(200),
        "case {CASE:?}: expected the answer's own bound members beside the stream, got {drained}"
    );
}
