// SPDX-License-Identifier: CC0-1.0

//! The media type the POSITION a resource-position read answers with is labelled.
//!
//! `GetResourcePosition` answers with the position document itself: its output binds
//! `GeoJsonPayload` as the response's whole `@httpPayload`, and the model types that member
//! as an opaque blob (`smithy_query(query="operation", operation="GetResourcePosition")`).
//! Smithy maps a blob payload to `application/octet-stream`, which is what the framework's
//! serializer labels the response with — the media type of an opaque download.
//!
//! RECORDED behaviour: the position payload is labelled `application/json`. The bytes are a
//! JSON document the caller parses — the member documents them as "a JSON payload. The
//! payload uses the GeoJSON format" — rather than an opaque download, so an HTTP client is
//! told to parse it rather than to save it.
//!
//! The re-announcement itself is the shared rule of [`::service_common::response_media_type`]
//! — this service states only its own pair, [`PAYLOAD_MEDIA_TYPE`] ->
//! [`ANNOUNCED_MEDIA_TYPE`], and only for the reads whose body IS such a document
//! ([`GEO_JSON_PAYLOAD_READS`]), so every other response (every JSON document this
//! `restJson1` service's renderer already stamps, a modelled refusal among them) is left
//! exactly as its producer wrote it.

use ::aws_smithy_runtime_api::http::Response as RtResponse;
use ::service_common::response_media_type::ResponseMediaType;

/// The operations whose success body IS a GeoJSON position document. The position WRITE
/// answers 204 with no body at all, and the position-estimate read is not implemented yet, so
/// one row today; an operation that grows such a body needs a row, not a second rule.
const GEO_JSON_PAYLOAD_READS: [&str; 1] = ["GetResourcePosition"];

/// The media type the `restJson1` renderer stamps on a response whose body is a blob
/// `@httpPayload` — Smithy's default for a blob, and the only value this service
/// re-announces.
const PAYLOAD_MEDIA_TYPE: &str = "application/octet-stream";

/// The media type the position payload is labelled with.
const ANNOUNCED_MEDIA_TYPE: &str = "application/json";

/// The pair this service's position payload is re-announced across.
const MEDIA_TYPE: ResponseMediaType =
    ResponseMediaType::new(PAYLOAD_MEDIA_TYPE, ANNOUNCED_MEDIA_TYPE);

/// `resp` as this service announces it for `operation`: re-announced across the pair when the
/// body is a position document, and exactly as the renderer wrote it otherwise.
///
/// The status, the body and every other header stay the renderer's, and a response the
/// renderer did not stamp the payload-implied media type on — the read of a resource carrying
/// no position, whose body the framing leaves empty, and every refusal — keeps the value its
/// own producer wrote.
#[must_use]
pub fn announced(operation: &str, resp: RtResponse) -> RtResponse {
    if GEO_JSON_PAYLOAD_READS.contains(&operation) {
        MEDIA_TYPE.announce(resp)
    } else {
        resp
    }
}

#[cfg(test)]
mod tests {
    //! The announcing rule, driven on responses built by hand. The wire behaviour it adds up
    //! to is `tests/all/resource_position_recording.rs`.

    use super::*;
    use ::aws_smithy_runtime_api::http::StatusCode;
    use ::aws_smithy_types::body::SdkBody;

    /// One response carrying `content_type`.
    fn response(status: u16, content_type: &str) -> RtResponse {
        let mut resp = RtResponse::new(
            StatusCode::try_from(status).expect("a status"),
            SdkBody::from(r#"{"type":"Point"}"#),
        );
        resp.headers_mut().insert("content-type", content_type.to_string());
        resp
    }

    /// RULE: the payload-implied media type is re-announced on the position read alone, and
    /// every other value and every other operation is left as its producer wrote it.
    #[test]
    fn only_a_position_payload_is_re_announced() {
        // (case, the operation, the media type the renderer stamped, the announced one)
        let rows: &[(&str, &str, &str, &str)] = &[
            (
                "the position read's own payload",
                "GetResourcePosition",
                PAYLOAD_MEDIA_TYPE,
                ANNOUNCED_MEDIA_TYPE,
            ),
            (
                "the position read's JSON envelope",
                "GetResourcePosition",
                ANNOUNCED_MEDIA_TYPE,
                ANNOUNCED_MEDIA_TYPE,
            ),
            (
                "another operation's blob payload",
                "GetWirelessGateway",
                PAYLOAD_MEDIA_TYPE,
                PAYLOAD_MEDIA_TYPE,
            ),
            (
                "the position write",
                "UpdateResourcePosition",
                PAYLOAD_MEDIA_TYPE,
                PAYLOAD_MEDIA_TYPE,
            ),
        ];

        for (case, operation, stamped, expected) in rows {
            let answered = announced(operation, response(200, stamped));
            assert_eq!(
                answered.headers().get("content-type"),
                Some(*expected),
                "case {case:?}: expected the media type {expected:?}, got {:?}",
                answered.headers().get("content-type")
            );
        }
    }
}
