// SPDX-License-Identifier: CC0-1.0

//! This service's request-DESERIALIZATION layer for values bound to the QUERY STRING: how a
//! query value that cannot be converted to the modelled type of the member it is bound to is
//! refused.
//!
//! Two refusals happen before a handler runs, and they are NOT the same error class:
//!
//! * a value bound to the request (`@httpQuery`) that cannot be CONVERTED to its member's
//!   modelled type — `MaxResults=ten` where the member targets an integer — never becomes a
//!   value at all. It fails in the protocol/deserialization layer, ahead of the operation
//!   and ahead of every constraint, and is answered with the protocol-level
//!   [`SERIALIZATION_EXCEPTION`] (HTTP 400) whose body states the two facts the caller has
//!   to reconcile — the value it sent and the type that value could not become — under the
//!   body member [`MESSAGE_MEMBER`];
//! * a value that WAS converted and then broke a rule the model declares (an absent
//!   `@required` member, a `@length` / `@range` / `@pattern` / enum violation) is a
//!   constraint refusal, which this service answers as the modelled `ValidationException`
//!   (see [`crate::service`]).
//!
//! The framework renders BOTH as `400 ValidationException`, and the first of them with no
//! `Message` member at all — a `ValidationException` whose `Message` the model declares
//! `@required`, so the body is not even a serialisable instance of the shape it claims to
//! be. A client branching on the error code to decide whether to fix its serializer or fix a
//! value therefore takes the wrong branch, and one reading `Message` for its exception
//! string reports an empty error. The vendored tree is read-only from a service crate, so
//! the separation is made here, at the one seam a service has before dispatch
//! (`crate::service::EmulatedService::override_operation`).
//!
//! # What this module owns, and what it does not
//!
//! Only the three things this service's recordings decide: the error CODE, the body member
//! the sentence is carried in, and the framing of the response ([`serialization_exception`]).
//! Everything else is the tree's one reading of a query value
//! ([`service_common::query_value_coercion`]): WHICH members such a refusal can be about
//! (read off the operation's own input schema, so the MODEL decides and this module needs no
//! list of this service's operations), WHICH values convert (the framework's own
//! query-value reader's rule), and the SENTENCE itself — so this service and every other
//! cannot disagree about which values convert.
//!
//! # Where it runs
//!
//! [`refusal_for`] is called at the head of `crate::service::ConstraintRefusal::run`, the
//! wrapper this service already serves every modelled operation through, and
//! [`serialization_exception`] answers the request when it reports a sentence. That
//! placement is the ORDER the two layers run in: a value that cannot be converted never
//! becomes a value, so there are no constraint violations for that wrapper to state after
//! it. The wrapper is generic over the operation it serves, so `Op::INPUT_SCHEMA` is already
//! in hand and the refusal is computed exactly once per request.
//!
//! `this_layer_and_the_frameworks_own_reader_agree_on_every_query_value` pins the shared
//! reading against the vendored reader itself, driven over one of THIS service's operations,
//! and `tests/all/query_value_coercion.rs` pins the whole refusal end to end: a value this
//! layer accepts is never answered as a coercion failure, and a value it refuses never
//! reaches the constraint-refusal path.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use aws_smithy_schema::Schema;
use aws_smithy_types::body::SdkBody;

/// The error code a query value that cannot be converted to its modelled type is refused
/// with.
///
/// It is the PROTOCOL's error, not one of this service's modelled shapes: the request never
/// became an input, so no operation ran to answer with its own error. What it must NOT be
/// is the constraint-refusal code — that is the code for a value that was read and then
/// broke a modelled constraint, which is the branch a client takes to fix a VALUE rather
/// than its serializer.
pub const SERIALIZATION_EXCEPTION: &str = "SerializationException";

/// The body member this surface's protocol-level error carries its sentence in.
///
/// Capital `Message`, the member a client of this API reads an error's text from — the same
/// spelling the modelled errors of this service declare (`smithy_query(query="shape",
/// shape="ValidationException")`: one member, `Message`).
pub const MESSAGE_MEMBER: &str = "Message";

/// The HTTP status a protocol-level refusal of the request carries: the caller sent
/// something that cannot be read, so it is a client error.
pub const SERIALIZATION_EXCEPTION_STATUS: u16 = 400;

/// The media type every response of this restJson1 service carries.
const JSON_CONTENT_TYPE: &str = "application/json";

/// The wire answer to a query value this service cannot convert: `400
/// SerializationException`, with the sentence under the capital-[`MESSAGE_MEMBER`] body
/// member, plus the `__type` discriminator and the `x-amzn-errortype` header restJson1
/// resolves an error shape from. The two name the SAME shape, as every other error response
/// of this service does.
#[must_use]
pub fn serialization_exception(message: &str) -> RtResponse {
    let body = ::serde_json::json!({
        "__type": SERIALIZATION_EXCEPTION,
        MESSAGE_MEMBER: message,
    });
    let mut response = RtResponse::new(
        StatusCode::try_from(SERIALIZATION_EXCEPTION_STATUS)
            .expect("the status is a constant of this module"),
        SdkBody::from(body.to_string()),
    );
    response
        .headers_mut()
        .insert("content-type", JSON_CONTENT_TYPE);
    response
        .headers_mut()
        .insert("x-amzn-errortype", SERIALIZATION_EXCEPTION);
    response
}

/// The sentence this layer refuses `req` with, for the operation whose input `input_schema`
/// describes, or `None` when every query value the request carries converts.
///
/// The reading is the tree's one reading of a query value, called rather than restated, so
/// this service cannot refuse a value another service's front door accepts.
#[must_use]
pub fn refusal_for(input_schema: &'static Schema, req: &RtRequest) -> Option<String> {
    ::service_common::query_value_coercion::unconvertible_query_value(input_schema, req)
}

#[cfg(test)]
mod tests {
    use ::aws_smithy_schema::codec::Codec;
    use ::aws_smithy_schema::ShapeType;
    use ::aws_smithy_schema_server::json::JsonCodec;
    use ::aws_smithy_schema_server::HttpBindingDeserializer;
    use ::service_common::query_value_coercion::converts;
    use ::smithy_server_runtime::DeserializableStruct;

    /// Whether the FRAMEWORK's own reader binds `query` to `ListStreamGroups`'s input.
    ///
    /// Drives the vendored `HttpBindingDeserializer` over that operation's real input schema
    /// and generated input shape — the same reader, the same schema and the same
    /// `DeserializableStruct` the dispatch sequence uses — so its verdict here IS the verdict
    /// this layer has to agree with. The body is an empty JSON object because
    /// `ListStreamGroupsInput` binds every one of its members to the query string.
    fn reads_through_the_framework(query: &str) -> bool {
        let codec = JsonCodec::rest_json();
        let body = codec.create_deserializer(b"{}");
        let mut deserializer =
            HttpBindingDeserializer::new(None, "/streamgroups", query, Vec::new(), body);
        crate::ops::types::ListStreamGroupsInput::deserialize(&mut deserializer).is_ok()
    }

    /// The agreement this layer stands on: for every query value, the shared reading answers
    /// exactly what the vendored reader answers.
    ///
    /// This is the case that makes a change to that reader
    /// (`vendor/smithy-schema-server/src/http_binding.rs`'s `StringValueDeserializer`) fail
    /// loudly here instead of quietly sending a conversion failure back to the framework's
    /// constraint-refusal envelope — or, worse, refusing a value the framework would have
    /// accepted. The rows span the integer width `MaxResults` targets (its bound and one past
    /// it, a negative, a fractional and a word), the empty and bare forms of the same
    /// parameter, the two query decodings, and a member whose type this layer does not answer
    /// for.
    #[test]
    fn this_layer_and_the_frameworks_own_reader_agree_on_every_query_value() {
        // (case, query string, the value bound, its modelled target)
        let rows: &[(&str, &str, &str, ShapeType)] = &[
            ("the default page size", "MaxResults=25", "25", ShapeType::Integer),
            ("the declared maximum", "MaxResults=100", "100", ShapeType::Integer),
            ("a negative integer", "MaxResults=-1", "-1", ShapeType::Integer),
            (
                "the largest i32",
                "MaxResults=2147483647",
                "2147483647",
                ShapeType::Integer,
            ),
            (
                "one past the largest i32",
                "MaxResults=2147483648",
                "2147483648",
                ShapeType::Integer,
            ),
            ("a fractional integer", "MaxResults=2.5", "2.5", ShapeType::Integer),
            ("a word as an integer", "MaxResults=ten", "ten", ShapeType::Integer),
            ("an empty integer", "MaxResults=", "", ShapeType::Integer),
            // A bare key with no `=` at all: both readers see the empty value, so the bare
            // form is pinned beside the explicit one.
            ("a valueless integer key", "MaxResults", "", ShapeType::Integer),
            // `+` is a SPACE in a query component and `%2B` is a literal plus, so these two
            // rows pin the decoding rule through the framework's own reader.
            ("a plus-encoded sign", "MaxResults=%2B5", "+5", ShapeType::Integer),
            ("a plus read as a space", "MaxResults=+5", " 5", ShapeType::Integer),
            // A string member converts from any text, so neither layer refuses it.
            ("a string member", "NextToken=ten", "ten", ShapeType::String),
        ];

        for (case, query, value, target) in rows.iter().copied() {
            let framework = reads_through_the_framework(query);
            let layer = converts(value, target);
            assert_eq!(
                layer, framework,
                "case {case:?} ({query:?}): the shared reading says converts == {layer}, the \
                 framework's own reader says {framework}"
            );
        }

        // Non-vacuity: the rows must cover BOTH answers, or the agreement proves nothing.
        assert!(
            rows.iter().any(|row| converts(row.2, row.3))
                && rows.iter().any(|row| !converts(row.2, row.3)),
            "the rows must span both converting and non-converting values"
        );
    }
}
