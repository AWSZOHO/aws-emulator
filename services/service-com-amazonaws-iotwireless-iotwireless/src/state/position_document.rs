// SPDX-License-Identifier: CC0-1.0

//! The GeoJSON DOCUMENT this service holds for a located resource: the properties every
//! recorded position carries, and the form the position's instant is reported in.
//!
//! Part of [`crate::state`], beside the records a position hangs off ([`super::positions`]):
//! that module holds WHICH resource a position call addresses, this one holds WHAT a
//! recorded position is.
//!
//! # The rule
//!
//! A position is recorded as a GeoJSON document and reported back as one. The geometry is
//! the caller's — whatever object the update submitted is held as submitted — but the
//! position's own attributes are the SERVICE's: every position it holds carries a
//! `properties` object, and that object always states the two accuracies and the instant the
//! position is for, whether or not the update spelled them out.
//!
//! * The accuracies are [`SPECIFIED_POSITION_ACCURACY`]. The model says what that value
//!   means: `Accuracy` is "the accuracy of the estimated position in meters. An empty
//!   value indicates that no position data is available. A value of '0.0' value indicates
//!   that position data is available. This data corresponds to the position information that
//!   you specified instead of the position computed by solver"
//!   (`smithy_query(query="doc", shape="Accuracy")`) — an accuracy is the error a SOLVER's
//!   estimate carries, and a position recorded through this API is one the caller SPECIFIED,
//!   so there is no estimate and no error to report, whatever an update stated under those
//!   members.
//! * The instant is the one the update's own `timestamp` property names, and the instant the
//!   position was recorded at for an update that names none — a position is always for some
//!   instant, and the one the service recorded it at is the only one it knows.
//! * The instant is reported as a printed DATE (`Wed Jan 01 00:00:00 UTC 2020`), the
//!   workspace's one rendering of that form
//!   ([`::service_common::validation::printed_instant`]), rather than as the RFC 3339 string
//!   an update may have submitted it as.
//!
//! The members are GeoJSON property names rather than Smithy members: `GeoJsonPayload` is an
//! opaque blob (`smithy_query(query="shape", shape="GeoJsonPayload")`), so the document
//! inside it is named by the GeoJSON form the member documents ("The position information of
//! the resource, displayed as a JSON payload. The payload uses the GeoJSON format") and not
//! by the model's own casing.
//!
//! Nothing here reads outside this store, and every step is total: a payload that is not a
//! JSON object carries no properties to state, so it is held exactly as it arrived.

use super::*;

use ::serde_json::{Map, Value};

/// The GeoJSON member a position's own attributes hang off.
const PROPERTIES: &str = "properties";

/// The property stating how far the position may be from the resource's real location,
/// horizontally, in meters.
const HORIZONTAL_ACCURACY: &str = "horizontalAccuracy";

/// The same, vertically.
const VERTICAL_ACCURACY: &str = "verticalAccuracy";

/// The property stating the instant the position is for.
const TIMESTAMP: &str = "timestamp";

/// The accuracy a position the CALLER specified carries: no part of it was estimated by a
/// solver, so there is no difference between the reported and the real location to state. See
/// the module header for the modelled sentence this reads off.
const SPECIFIED_POSITION_ACCURACY: i64 = 0;

/// The document this service HOLDS for the payload one update submitted, recorded at
/// `recorded_at`.
///
/// The caller's own object with the properties above stated on it — see the module header
/// for the rule. A payload that is not a JSON object (an empty one, a JSON array, bytes that
/// are not JSON at all) states nothing to hold a position's properties on, so it is held
/// byte for byte as it arrived rather than wrapped in a document the caller did not submit.
///
/// The result is bounded by the payload the update carried
/// ([`MAX_GEO_JSON_PAYLOAD_BYTES`]) plus the fixed properties stated here, so holding a
/// document instead of the submitted bytes keeps this store bounded.
#[must_use]
pub fn recorded_position_document(payload: &[u8], recorded_at: SystemTime) -> Vec<u8> {
    let Some(mut document) = json_object(payload) else {
        return payload.to_vec();
    };
    let mut properties = match document.remove(PROPERTIES) {
        Some(Value::Object(stated)) => stated,
        // A document carrying no properties object — or one carrying something that is not an
        // object under that member — is given the service's own, which is the only form a
        // position's attributes are reported in.
        _ => Map::new(),
    };
    for accuracy in [HORIZONTAL_ACCURACY, VERTICAL_ACCURACY] {
        properties.insert(
            accuracy.to_string(),
            Value::from(SPECIFIED_POSITION_ACCURACY),
        );
    }
    if let Some(at) = position_instant(properties.get(TIMESTAMP), recorded_at) {
        properties.insert(
            TIMESTAMP.to_string(),
            Value::String(::service_common::validation::printed_instant(&at)),
        );
    }
    document.insert(PROPERTIES.to_string(), Value::Object(properties));
    ::serde_json::to_vec(&Value::Object(document)).unwrap_or_else(|_| payload.to_vec())
}

/// `payload` as the JSON object it carries, or `None` for bytes that are not one.
fn json_object(payload: &[u8]) -> Option<Map<String, Value>> {
    match ::serde_json::from_slice(payload) {
        Ok(Value::Object(members)) => Some(members),
        _ => None,
    }
}

/// The instant a position whose submitted `timestamp` property is `submitted` is for, and
/// `None` for a submitted value this service cannot read as an instant.
///
/// An update that names no instant locates the resource as of the instant it was recorded at
/// (`recorded_at`); one that names an RFC 3339 instant — the form the submitted property
/// carries, the same `date-time` form this model's own string date-time members carry — names
/// that one, whatever offset it states it in. A value that is neither is reported back
/// exactly as the caller recorded it (`None`), because the service has no instant to report in
/// its place and inventing one would report a position for a time nothing located the
/// resource at.
fn position_instant(
    submitted: Option<&Value>,
    recorded_at: SystemTime,
) -> Option<::aws_smithy_types::DateTime> {
    match submitted {
        None | Some(Value::Null) => Some(::aws_smithy_types::DateTime::from(recorded_at)),
        // The calendar reading is the date library's: an instant at any offset is the same
        // instant, and which one it is is not arithmetic this emulator re-derives.
        Some(Value::String(text)) => ::chrono::DateTime::parse_from_rfc3339(text)
            .ok()
            .map(|at| ::aws_smithy_types::DateTime::from_secs(at.timestamp())),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    //! The document rule, driven on payloads built by hand with a fixed recording instant.
    //! The wire behaviour it adds up to is `tests/all/resource_position_recording.rs`.

    use super::*;

    /// One instant to record against, so the rendering is the same on every run:
    /// 2018-11-30T18:35:24Z.
    const RECORDED_AT_EPOCH_SECONDS: u64 = 1_543_602_924;

    /// The printed form of [`RECORDED_AT_EPOCH_SECONDS`].
    const RECORDED_AT_PRINTED: &str = "Fri Nov 30 18:35:24 UTC 2018";

    fn recorded_at() -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(RECORDED_AT_EPOCH_SECONDS)
    }

    /// The document held for `payload`, as JSON.
    fn held(payload: &Value) -> Value {
        let bytes = recorded_position_document(
            &::serde_json::to_vec(payload).expect("serialize the payload"),
            recorded_at(),
        );
        ::serde_json::from_slice(&bytes).expect("the held document is JSON")
    }

    /// RULE: every held position carries a properties object stating both accuracies and the
    /// instant. The rows differ along what the update's own properties stated.
    #[test]
    fn a_held_position_states_both_accuracies_and_an_instant() {
        // (case, the properties the update submitted) — the accuracies a caller-specified
        // position states are the same whatever the update stated under them.
        let rows: &[(&str, Value)] = &[
            ("no properties at all", Value::Null),
            (
                "properties naming neither accuracy",
                ::serde_json::json!({ "country": "DE" }),
            ),
            (
                "properties naming both accuracies",
                ::serde_json::json!({ "horizontalAccuracy": 12, "verticalAccuracy": 3 }),
            ),
            (
                "properties naming only the horizontal accuracy",
                ::serde_json::json!({ "horizontalAccuracy": 7 }),
            ),
            (
                "properties naming an accuracy that is not a number",
                ::serde_json::json!({ "verticalAccuracy": "high" }),
            ),
        ];

        for (case, submitted) in rows {
            let mut payload = ::serde_json::json!({
                "type": "Feature",
                "geometry": { "type": "Point", "coordinates": [1.5, -2.5] },
            });
            if !submitted.is_null() {
                payload[PROPERTIES] = submitted.clone();
            }
            let document = held(&payload);
            let properties = &document[PROPERTIES];
            for accuracy in [HORIZONTAL_ACCURACY, VERTICAL_ACCURACY] {
                assert_eq!(
                    properties[accuracy].as_i64(),
                    Some(SPECIFIED_POSITION_ACCURACY),
                    "case {case:?}: expected {accuracy} {SPECIFIED_POSITION_ACCURACY}, got \
                     {document}"
                );
            }
            assert_eq!(
                properties[TIMESTAMP].as_str(),
                Some(RECORDED_AT_PRINTED),
                "case {case:?}: expected the recording instant, got {document}"
            );
            // The geometry the caller submitted is held as submitted.
            assert_eq!(
                document["geometry"], payload["geometry"],
                "case {case:?}: expected the submitted geometry, got {document}"
            );
        }
    }

    /// RULE: a property the update stated that is not one of the three the service states is
    /// held exactly as submitted.
    #[test]
    fn a_stated_property_the_service_does_not_own_is_held() {
        let payload = ::serde_json::json!({
            "type": "Feature",
            "geometry": { "type": "Point", "coordinates": [0.0, 0.0] },
            "properties": {
                "country": "CH",
                "city": "Z\u{00fc}rich",
                "horizontalConfidenceLevel": 0.68,
            },
        });
        let document = held(&payload);
        for member in ["country", "city", "horizontalConfidenceLevel"] {
            assert_eq!(
                document[PROPERTIES][member], payload[PROPERTIES][member],
                "expected the stated property {member} held, got {document}"
            );
        }
    }

    /// RULE: the instant is the one the update's `timestamp` property names, printed as a
    /// date; a property this service cannot read as an instant is held as submitted. The rows
    /// differ along the value submitted under the member.
    #[test]
    fn the_instant_is_the_one_the_update_named() {
        // (case, the submitted timestamp, the timestamp the document states)
        let rows: &[(&str, Value, &str)] = &[
            (
                "an RFC 3339 instant",
                Value::String("2018-11-30T18:35:24Z".to_string()),
                RECORDED_AT_PRINTED,
            ),
            (
                "an RFC 3339 instant with a fraction",
                Value::String("2020-01-01T00:00:00.500Z".to_string()),
                "Wed Jan 01 00:00:00 UTC 2020",
            ),
            (
                "an RFC 3339 instant at an offset",
                Value::String("2021-07-04T12:00:00+02:00".to_string()),
                "Sun Jul 04 10:00:00 UTC 2021",
            ),
            (
                "no timestamp at all",
                Value::Null,
                RECORDED_AT_PRINTED,
            ),
            (
                "a string that is not an instant",
                Value::String("not a time".to_string()),
                "not a time",
            ),
        ];

        for (case, submitted, expected) in rows {
            let payload = ::serde_json::json!({
                "type": "Feature",
                "geometry": { "type": "Point", "coordinates": [0.0, 0.0] },
                "properties": { "timestamp": submitted.clone() },
            });
            let document = held(&payload);
            assert_eq!(
                document[PROPERTIES][TIMESTAMP].as_str(),
                Some(*expected),
                "case {case:?}: expected the timestamp {expected:?}, got {document}"
            );
        }
    }

    /// RULE: a payload that is not a JSON object has no properties to state, so it is held
    /// exactly as it arrived.
    #[test]
    fn a_payload_that_is_not_an_object_is_held_as_it_arrived() {
        for (case, payload) in [
            ("no bytes at all", &b""[..]),
            ("a JSON array", b"[1,2,3]"),
            ("a JSON string", b"\"somewhere\""),
            ("bytes that are not JSON", b"\x00\x01not json"),
        ] {
            assert_eq!(
                recorded_position_document(payload, recorded_at()),
                payload.to_vec(),
                "case {case:?}: the payload must be held byte for byte"
            );
        }
    }
}
