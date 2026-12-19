// SPDX-License-Identifier: CC0-1.0

//! The framing of the POSITION a resource-position read answers with: the payload IS the
//! body, so a resource carrying no position answers no body.
//!
//! `GetResourcePosition` binds `GeoJsonPayload` as the response's whole `@httpPayload` and
//! marks it optional (`smithy_query(query="operation", operation="GetResourcePosition")`), so
//! the body of that answer is the position document and nothing else. A resource the account
//! holds that nothing has located carries no such document, and the handler writes no payload
//! for it; the protocol's serializer then renders the output STRUCTURE instead — the empty
//! JSON object `{}` — because a structure with no member written is still a structure, which
//! is the same correction the workspace already states for an answer that carries no content
//! at all ([`::service_common::no_content_responses`]).
//!
//! RECORDED behaviour: a read of a resource with no position answers 200 with a body of no
//! bytes, which is what the payload binding means — the caller reads "no position recorded"
//! from an empty body rather than from an object the service did not put a document in.
//!
//! Only the empty envelope is dropped: a body carrying a document, a refusal and every other
//! operation's answer are left exactly as their producer wrote them.

use ::aws_smithy_runtime_api::http::Response as RtResponse;
use ::service_common::success_body_members::with_rewritten_success_body;

/// The operations whose body IS one optional `@httpPayload` document, so an answer that
/// carries none carries no body. The position WRITE answers 204 with no body at all (framed
/// by the status rule), so one row today.
const PAYLOAD_IS_THE_BODY: [&str; 1] = ["GetResourcePosition"];

/// The body a protocol serializer renders for an output structure none of whose members was
/// written.
const EMPTY_ENVELOPE: &[u8] = b"{}";

/// `resp` as this service frames it for `operation`: a success whose body is the empty
/// envelope carries no payload, so it carries no body either, and its advertised length is
/// corrected to describe it.
///
/// Every other response is returned untouched — a body with a document in it, a refusal, a
/// streamed body, and every operation outside [`PAYLOAD_IS_THE_BODY`].
#[must_use]
pub fn framed(operation: &str, resp: RtResponse) -> RtResponse {
    if !PAYLOAD_IS_THE_BODY.contains(&operation) {
        return resp;
    }
    with_rewritten_success_body(resp, |body| (body == EMPTY_ENVELOPE).then(Vec::new))
}

#[cfg(test)]
mod tests {
    //! The framing rule, driven on responses built by hand. The wire behaviour it adds up to
    //! is `tests/all/resource_position_recording.rs`.

    use super::*;
    use ::aws_smithy_runtime_api::http::StatusCode;
    use ::aws_smithy_types::body::SdkBody;

    /// One response as a serializer hands it back, advertising the length of its body.
    fn rendered(status: u16, body: &'static str) -> RtResponse {
        let mut resp = RtResponse::new(
            StatusCode::try_from(status).expect("a status"),
            SdkBody::from(body),
        );
        resp.headers_mut()
            .insert("content-length", body.len().to_string());
        resp
    }

    /// RULE: the empty envelope is dropped from the position read's success, and every other
    /// body is left as its producer wrote it. The rows differ along the body and the status.
    #[test]
    fn only_the_empty_envelope_of_a_position_read_is_dropped() {
        // (case, the operation, the status, the rendered body, the body answered)
        let rows: &[(&str, &str, u16, &'static str, &str)] = &[
            (
                "a position read carrying no document",
                "GetResourcePosition",
                200,
                "{}",
                "",
            ),
            (
                "a position read carrying a document",
                "GetResourcePosition",
                200,
                r#"{"type":"Point","coordinates":[1,2]}"#,
                r#"{"type":"Point","coordinates":[1,2]}"#,
            ),
            (
                "a position read's refusal",
                "GetResourcePosition",
                404,
                r#"{"Message":"Resource not found."}"#,
                r#"{"Message":"Resource not found."}"#,
            ),
            (
                "another operation's members-less success",
                "AssociateWirelessGatewayWithThing",
                200,
                "{}",
                "{}",
            ),
        ];

        for (case, operation, status, body, expected) in rows {
            let answered = framed(operation, rendered(*status, body));
            assert_eq!(
                answered.body().bytes(),
                Some(expected.as_bytes()),
                "case {case:?}: expected the body {expected:?}, got {:?}",
                answered.body().bytes()
            );
            assert_eq!(
                answered.headers().get("content-length"),
                Some(expected.len().to_string().as_str()),
                "case {case:?}: the advertised length must describe the body, got {:?}",
                answered.headers().get("content-length")
            );
        }
    }
}
