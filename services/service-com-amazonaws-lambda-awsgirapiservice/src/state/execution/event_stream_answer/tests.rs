// SPDX-License-Identifier: CC0-1.0

//! What the reader above makes of one answer's frames, read against THIS service's own model —
//! the model a handler's call to Lambda is bound by ([`super::super::aws_api`]), so the events a
//! row expects are the events that model declares.

use ::base64::Engine as _;
use ::serde_json::{json, Value};

use super::super::aws_api::api_for;
use super::super::rest_json::RestApi;
use super::carried_events;

/// The operation whose answer IS an event stream: its output binds the `@streaming` union
/// `InvokeWithResponseStreamResponseEvent` to the whole body
/// (`smithy_query(query="shape", shape="InvokeWithResponseStreamResponse")`).
const STREAMED: &str = "InvokeWithResponseStream";

/// The member that stream is bound to, and the two events the union declares.
const STREAM_MEMBER: &str = "EventStream";
/// See [`STREAM_MEMBER`]: the event whose `Payload` blob is the frame's own payload
/// (`@eventPayload`).
const CHUNK: &str = "PayloadChunk";
/// See [`STREAM_MEMBER`]: the event whose members travel in the frame's payload as the
/// protocol's document.
const COMPLETE: &str = "InvokeComplete";

/// The document the answer's own bindings already stated, which every row's stream is read into.
const BOUND_MEMBERS: &str = r#"{"StatusCode":200,"EventStream":null}"#;

/// The service whose model the rows are read against: this one, reached through the table of
/// services a handler's call may address.
fn lambda() -> &'static RestApi {
    let api = api_for("lambda").expect("lambda is a service a handler's call can address");
    match &api.protocol {
        super::super::aws_api::Protocol::RestJson(rest) => rest,
        other => panic!("lambda is bound by restJson1, not by {other:?}"),
    }
}

/// One frame, as the service's own writer frames an event whose payload is already encoded.
fn frame(event_type: &str, payload: &[u8]) -> Vec<u8> {
    ::service_common::event_stream::frame_payload_event(
        event_type,
        "application/json",
        payload.to_vec(),
    )
    .expect("a frame of an encoded payload is written")
}

/// The frames of `events` concatenated, which is what one answer's body is.
fn body(events: &[(&str, &[u8])]) -> Vec<u8> {
    events
        .iter()
        .flat_map(|(event_type, payload)| frame(event_type, payload))
        .collect()
}

/// The base64 the bytes of a payload travel to the guest as.
fn encoded(payload: &[u8]) -> String {
    ::base64::engine::general_purpose::STANDARD.encode(payload)
}

/// RULE: an answer whose output binds a `@streaming` union to the whole body is handed over as
/// the EVENTS its frames carry — one entry per frame, keyed by the union member the frame names,
/// in arrival order, with each event's members read where its own shape binds them.
///
/// The rows differ along what the rule generalises over: which event a frame carries, how a
/// frame's payload binds that event's members (the frame's own bytes, or the protocol's
/// document), how many frames the stream carries, a frame naming no member of the union, and a
/// stream carrying no frame at all.
#[test]
fn an_answers_frames_are_handed_over_as_the_events_the_union_declares() {
    let chunk = b"{\"deepest\":3}".as_slice();
    let more = b"second-write".as_slice();
    let completion = br#"{"ErrorCode":"Unhandled","ErrorDetails":"{\"errorType\":\"TypeError\"}"}"#
        .as_slice();
    let rows: &[(&str, Vec<u8>, Value, Vec<Value>)] = &[
        (
            "a chunk, whose blob is the frame's own payload",
            body(&[(CHUNK, chunk)]),
            json!([{ CHUNK: { "Payload": encoded(chunk) } }]),
            vec![json!([STREAM_MEMBER, 0, CHUNK, "Payload"])],
        ),
        (
            "the completion, whose members travel as the frame's document",
            body(&[(COMPLETE, completion)]),
            json!([{
                COMPLETE: {
                    "ErrorCode": "Unhandled",
                    "ErrorDetails": "{\"errorType\":\"TypeError\"}",
                }
            }]),
            Vec::new(),
        ),
        (
            "two chunks and then the completion, in arrival order",
            body(&[(CHUNK, chunk), (CHUNK, more), (COMPLETE, b"{}")]),
            json!([
                { CHUNK: { "Payload": encoded(chunk) } },
                { CHUNK: { "Payload": encoded(more) } },
                { COMPLETE: {} },
            ]),
            vec![
                json!([STREAM_MEMBER, 0, CHUNK, "Payload"]),
                json!([STREAM_MEMBER, 1, CHUNK, "Payload"]),
            ],
        ),
        (
            "a frame naming no member of the union, which is no event of this stream",
            body(&[("NoSuchEvent", b"{}"), (COMPLETE, b"{}")]),
            json!([{ COMPLETE: {} }]),
            Vec::new(),
        ),
        (
            "a stream carrying no frame at all",
            Vec::new(),
            json!([]),
            Vec::new(),
        ),
    ];
    for (case, framed, events, blobs) in rows {
        let carried = carried_events(lambda(), STREAMED, BOUND_MEMBERS, framed)
            .unwrap_or_else(|| panic!("case {case:?}: {STREAMED} answers an event stream"));
        let document: Value = ::serde_json::from_str(&carried.document)
            .unwrap_or_else(|error| panic!("case {case:?}: the document must parse: {error}"));
        assert_eq!(
            document.get(STREAM_MEMBER),
            Some(events),
            "case {case:?}: expected {STREAM_MEMBER} to carry {events}, got {}",
            carried.document
        );
        assert_eq!(
            &carried.blobs, blobs,
            "case {case:?}: expected the bytes of this stream at {blobs:?}, got {:?}",
            carried.blobs
        );
        // What the answer's own bindings stated is untouched by the stream beside it.
        assert_eq!(
            document.get("StatusCode"),
            Some(&json!(200)),
            "case {case:?}: expected the status the answer bound to be kept, got {}",
            carried.document
        );
    }
}

/// RULE: the leading frame of a response carries the OUTPUT's own non-stream members, so what it
/// holds is stated beside the stream rather than inside it — and a member the answer's own
/// bindings already stated keeps the value that binding carried.
#[test]
fn the_leading_frame_states_the_outputs_own_members() {
    let leading = ::service_common::event_stream::INITIAL_RESPONSE_EVENT;
    let framed = body(&[
        (leading, br#"{"ExecutedVersion":"7","StatusCode":418}"#),
        (COMPLETE, b"{}"),
    ]);
    let carried = carried_events(lambda(), STREAMED, BOUND_MEMBERS, &framed)
        .expect("InvokeWithResponseStream answers an event stream");
    let document: Value =
        ::serde_json::from_str(&carried.document).expect("the document must parse");
    assert_eq!(
        document.get("ExecutedVersion"),
        Some(&json!("7")),
        "expected the leading frame's member beside the stream, got {}",
        carried.document
    );
    assert_eq!(
        document.get("StatusCode"),
        Some(&json!(200)),
        "expected the status the answer's own binding carried to be kept, got {}",
        carried.document
    );
    assert_eq!(
        document.get(STREAM_MEMBER),
        Some(&json!([{ COMPLETE: {} }])),
        "expected the leading frame to be no event of the stream, got {}",
        carried.document
    );
}

/// RULE: only an operation whose output binds a `@streaming` union to the whole body answers an
/// event stream; every other answer is the document it already is.
#[test]
fn an_operation_whose_answer_is_not_a_stream_has_none() {
    // The buffered invocation, whose payload member is a `@streaming` BLOB rather than a union,
    // and a control-plane read, whose output binds no payload at all
    // (`smithy_query(query="operation", operation="Invoke,GetFunction")`).
    for operation in ["Invoke", "GetFunction", "NoSuchOperation"] {
        let carried = carried_events(lambda(), operation, BOUND_MEMBERS, b"not a frame stream");
        assert!(
            carried.is_none(),
            "case {operation:?}: expected no event stream to be read, got {carried:?}"
        );
    }
}
