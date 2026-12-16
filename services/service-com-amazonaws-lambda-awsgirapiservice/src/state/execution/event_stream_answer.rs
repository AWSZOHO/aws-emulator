// SPDX-License-Identifier: CC0-1.0

//! The answer of a call whose OUTPUT IS AN EVENT STREAM, read back as the events it carries.
//!
//! A REST-bound operation whose output binds a `@streaming` union to the whole body answers an
//! `application/vnd.amazon.eventstream` body: a sequence of frames, each naming in its
//! `:event-type` header the union member it carries. That body is not a document, so the seam
//! that reads an answer's members off a JSON body ([`super::rest_json::read`]) has nothing to
//! read the member out of — and an SDK client does not hand such a member over as a document
//! either: it hands the caller the EVENTS, one per frame, keyed by the union member the frame
//! names, which is what a handler iterates.
//!
//! So this module reads the frames and states that member as those events. Every fact about a
//! frame comes from the CALLED service's own model:
//!
//! * WHICH output member is the stream, and which events the union declares, is the model's
//!   ([`event_stream_member`]);
//! * WHERE one event's members travel is the event shape's own binding — a member marked
//!   `@eventPayload` IS the frame's payload (a blob's bytes, text's own text, a document's
//!   document), a member marked `@eventHeader` is a header of that same frame, and an event
//!   that binds neither carries its members in the frame's payload as the protocol's document
//!   ([`event_of`]);
//! * the frame an event-stream response may OPEN with
//!   ([`::service_common::event_stream::INITIAL_RESPONSE_EVENT`]) carries the output's own
//!   non-stream members rather than an event, so those members are stated beside the stream
//!   instead of inside it.
//!
//! The bytes of an event's payload travel to the guest as base64, which is how this seam
//! carries bytes in either direction, and the paths they sit at are reported beside the
//! document so the SDK the guest calls materialises them as the bytes they are
//! ([`super::aws_api::Answer::blobs`]) — the same reporting every other byte-carrying value of
//! an answer uses, so no SDK needs a second reading for an event.
//!
//! Nothing is synthesised: an event is reported only where a frame carried it, and a member
//! only where that frame carried a value for it.
//!
//! The work one answer makes here is BOUNDED before a frame is read: the answer's own bytes are
//! checked against [`super::aws_api::MAX_RESPONSE_BYTES`] first ([`super::aws_api`] reads an
//! answer), and the frames, the events and their base64 all come out of those bytes.

use ::aws_smithy_eventstream::frame::read_message_from;
use ::aws_smithy_types::event_stream::{Header, HeaderValue, Message};
use ::bytes::Buf;
use ::serde_json::{json, Map, Value};

use super::rest_json::{from_wire, member_trait, target, Model, RestApi};

/// The trait that makes a union the STREAM of an answer rather than one more document member.
const STREAMING: &str = "smithy.api#streaming";

/// The trait binding a member to the WHOLE body.
const PAYLOAD: &str = "smithy.api#httpPayload";

/// The trait that makes one member of an event shape the FRAME's own payload.
const EVENT_PAYLOAD: &str = "smithy.api#eventPayload";

/// The trait that binds one member of an event shape to a header of its own frame.
const EVENT_HEADER: &str = "smithy.api#eventHeader";

/// The frame header naming which member of the union a frame carries.
const EVENT_TYPE_HEADER: &str = ":event-type";

/// One answer's event stream: the answer's document with the stream member stated as its
/// events, and where in that document bytes sit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CarriedEvents {
    /// The document, with the stream member carrying one entry per frame.
    pub document: String,
    /// The path of every event value carrying BYTES, in the form
    /// [`super::aws_api::Answer::blobs`] takes: the object keys and array indices that reach it
    /// from the document's root.
    pub blobs: Vec<Value>,
}

/// The events the answer of `operation` carries, for an operation whose output binds an event
/// stream — `None` for every other operation, whose answer is the document `document` already
/// is.
pub(super) fn carried_events(
    api: &RestApi,
    operation: &str,
    document: &str,
    body: &[u8],
) -> Option<CarriedEvents> {
    let model = api.model();
    let (member, union_shape) = event_stream_member(model, operation)?;
    let mut read = ::serde_json::from_str::<Map<String, Value>>(document).unwrap_or_default();
    let mut events: Vec<Value> = Vec::new();
    let mut blobs: Vec<Value> = Vec::new();
    for frame in frames(body) {
        let Some(event_type) = header_text(&frame, EVENT_TYPE_HEADER) else {
            continue;
        };
        // The leading frame of a response carries the output's own non-stream members, so what
        // it holds belongs beside the stream rather than in it. A member the answer already
        // stated — one the wire bound to a header or to the status — stays as that binding
        // carried it.
        if event_type == ::service_common::event_stream::INITIAL_RESPONSE_EVENT {
            for (name, value) in initial_members(model, operation, frame.payload()) {
                read.entry(name).or_insert(value);
            }
            continue;
        }
        // A frame naming no member of the union is no event of this stream: an SDK hands its
        // caller the events the model declares, so one it does not declare is passed over
        // rather than reported as an event nothing describes.
        let Some(event_member) = model.members(&union_shape).get(&event_type) else {
            continue;
        };
        let at = events.len();
        let (event, bytes) = event_of(model, target(event_member), &frame);
        for carrying in bytes {
            blobs.push(json!([member.clone(), at, event_type.clone(), carrying]));
        }
        let mut entry = Map::new();
        entry.insert(event_type, event);
        events.push(Value::Object(entry));
    }
    read.insert(member, Value::Array(events));
    Some(CarriedEvents {
        document: Value::Object(read).to_string(),
        blobs,
    })
}

/// The output member of `operation` that IS the answer's event stream, with the union it
/// targets: the member bound to the whole body whose shape is a `@streaming` union.
fn event_stream_member(model: &Model, operation: &str) -> Option<(String, String)> {
    let output = output_shape(model, operation)?;
    model.members(&output).iter().find_map(|(name, member)| {
        let shape = target(member);
        let streamed = model
            .shape(shape)
            .is_some_and(|declared| member_trait(declared, STREAMING).is_some())
            || member_trait(member, STREAMING).is_some();
        (member_trait(member, PAYLOAD).is_some() && model.kind(shape) == "union" && streamed)
            .then(|| (name.clone(), shape.to_string()))
    })
}

/// The shape `operation`'s output names.
fn output_shape(model: &Model, operation: &str) -> Option<String> {
    model
        .operation(operation)?
        .get("output")
        .and_then(|output| output.get("target"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// ONE event, as the SDK hands it over, and the names of its members carrying BYTES.
///
/// Where each member travels is the event shape's own binding: the `@eventPayload` member is the
/// frame's payload, an `@eventHeader` member a header of that frame, and every other member a
/// value of the document the frame's payload carries — which is what the frame holds for an
/// event binding no payload of its own.
fn event_of(model: &Model, shape: &str, frame: &Message) -> (Value, Vec<String>) {
    let members = model.members(shape);
    let payload = members
        .iter()
        .find(|(_name, member)| member_trait(member, EVENT_PAYLOAD).is_some());
    let mut built = match payload {
        Some(_) => Map::new(),
        None => document_members(model, shape, frame.payload()),
    };
    let mut bytes: Vec<String> = Vec::new();
    if let Some((name, member)) = payload {
        let (value, carries_bytes) = payload_value(model, target(member), frame.payload());
        if carries_bytes {
            bytes.push(name.clone());
        }
        built.insert(name.clone(), value);
    }
    for (name, member) in members {
        if member_trait(member, EVENT_HEADER).is_none() {
            continue;
        }
        if let Some((value, carries_bytes)) = header_value(frame, name) {
            if carries_bytes {
                bytes.push(name.clone());
            }
            built.insert(name.clone(), value);
        }
    }
    (Value::Object(built), bytes)
}

/// The value of a member the event binds to the frame's PAYLOAD, and whether it carries bytes: a
/// blob is the payload's own bytes, as the base64 this seam travels bytes in; text is the text
/// those bytes are; anything else is the document the payload carries, read against the member's
/// own shape.
fn payload_value(model: &Model, shape: &str, payload: &[u8]) -> (Value, bool) {
    use ::base64::Engine as _;

    match model.kind(shape) {
        "blob" => (
            Value::String(::base64::engine::general_purpose::STANDARD.encode(payload)),
            true,
        ),
        "string" | "enum" => (
            Value::String(String::from_utf8_lossy(payload).into_owned()),
            false,
        ),
        _ => (
            from_wire(
                model,
                shape,
                &::serde_json::from_slice(payload).unwrap_or(Value::Null),
            ),
            false,
        ),
    }
}

/// The members the document in a frame's payload carries, read against the event's own shape.
fn document_members(model: &Model, shape: &str, payload: &[u8]) -> Map<String, Value> {
    let carried = ::serde_json::from_slice::<Value>(payload).unwrap_or(Value::Null);
    match from_wire(model, shape, &carried) {
        Value::Object(members) => members,
        _ => Map::new(),
    }
}

/// The members the LEADING frame of a response carries, which are the output's own non-stream
/// members in the form the protocol's body carries them.
fn initial_members(model: &Model, operation: &str, payload: &[u8]) -> Map<String, Value> {
    let Some(output) = output_shape(model, operation) else {
        return Map::new();
    };
    document_members(model, &output, payload)
}

/// The text of the frame header `name`, for the `:`-prefixed headers a frame states itself with.
fn header_text(frame: &Message, name: &str) -> Option<String> {
    match named_header(frame, name)? {
        HeaderValue::String(text) => Some(text.as_str().to_string()),
        _ => None,
    }
}

/// The value of the frame header a member is bound to, in the form a JSON body carries that kind
/// of value, and whether it carries bytes.
fn header_value(frame: &Message, name: &str) -> Option<(Value, bool)> {
    use ::base64::Engine as _;

    let carried = match named_header(frame, name)? {
        HeaderValue::Bool(flag) => (Value::Bool(*flag), false),
        HeaderValue::Byte(number) => (Value::from(*number), false),
        HeaderValue::Int16(number) => (Value::from(*number), false),
        HeaderValue::Int32(number) => (Value::from(*number), false),
        HeaderValue::Int64(number) => (Value::from(*number), false),
        HeaderValue::String(text) => (Value::String(text.as_str().to_string()), false),
        HeaderValue::Uuid(id) => (Value::String(id.to_string()), false),
        // The two the protocol's body states in a form of its own: an instant as the seconds
        // since the epoch, and bytes as their base64.
        HeaderValue::Timestamp(at) => (Value::from(at.as_secs_f64()), false),
        HeaderValue::ByteArray(bytes) => (
            Value::String(::base64::engine::general_purpose::STANDARD.encode(bytes)),
            true,
        ),
        _ => return None,
    };
    Some(carried)
}

/// The header `name` of `frame`, if it carries one.
fn named_header<'a>(frame: &'a Message, name: &str) -> Option<&'a HeaderValue> {
    frame
        .headers()
        .iter()
        .find(|header| header.name().as_str() == name)
        .map(Header::value)
}

/// The frames `body` carries, in arrival order.
///
/// A body this reader cannot frame ends the stream where it stops being one, exactly as a
/// client's own decoder ends on a stream that is cut short: the events read before it are the
/// events the answer delivered.
fn frames(body: &[u8]) -> Vec<Message> {
    let mut buffer = ::bytes::Bytes::copy_from_slice(body);
    let mut frames = Vec::new();
    while Buf::has_remaining(&buffer) {
        let before = Buf::remaining(&buffer);
        let Ok(frame) = read_message_from(&mut buffer) else {
            break;
        };
        // A frame that consumed nothing cannot be followed by another: stop rather than read it
        // again without end.
        if Buf::remaining(&buffer) >= before {
            break;
        }
        frames.push(frame);
    }
    frames
}

#[cfg(test)]
mod tests;
