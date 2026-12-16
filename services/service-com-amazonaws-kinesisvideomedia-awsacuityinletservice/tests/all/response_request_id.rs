// SPDX-License-Identifier: CC0-1.0

//! The request a response of this media endpoint names, on every route and from every layer
//! that answers one.
//!
//! The rule under test, one level above any single recorded call:
//!
//! > Every response this endpoint sends names the request it answered, in the response field
//! > AWS carries a call's correlation id in — which this API's own documentation names
//! > beside the error-type field as what an error carries "in addition to the HTTP status
//! > code and the response body", and which an SDK surfaces as the call's response metadata.
//! > The id is freshly minted per response, so no two calls are named by one id, and it is
//! > there whichever layer rendered the answer: a success, a modelled error, a refusal a
//! > front end words itself, a value the boundary validator refused, and a request the
//! > endpoint binds no route for.
//!
//! The rows span what the rule generalises over: both routes of this endpoint (the modelled
//! read and the recorded ingest), the layer that rendered the answer (the handler, the
//! boundary validator, a front end's own refusal, the unroutable-request answer), the HTTP
//! status (200, 400, 403, 404) and the error class each refusal carries. The refused read
//! the issue recorded is one row.

use bytes::Bytes;

use crate::control_plane_stream_reads::error_code;
use crate::ingest_plane_addressing::{status, text, Harness};
use crate::put_media_ingest::{cluster, ingest_headers, Container};

/// The address the control-plane calls in this suite are made at: a client on the machine
/// this emulator runs on reaches its front door at a loopback address.
const CONTROL: &str = "127.0.0.1:9297";

/// The field a response names the request it answered in, matched case-insensitively as
/// HTTP field names are.
const REQUEST_ID_FIELD: &str = "x-amzn-requestid";

/// The producer clock every ingest session in this suite is stamped from: a whole second
/// well behind this machine's clock, so no fragment is refused for an instant that has not
/// happened.
fn producer_start() -> std::time::SystemTime {
    std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_millis(1_761_000_000_000)
}

/// The id a response names its request by, or the empty string when it names none.
fn reported_request_id(response: &http::Response<Bytes>) -> String {
    response
        .headers()
        .get(REQUEST_ID_FIELD)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string()
}

/// One answered call: the case it is, the status and error class it came back with, and the
/// id it named its request by.
#[derive(Debug, Clone)]
struct Answered {
    case: String,
    status: u16,
    code: String,
    request_id: String,
    body: String,
}

impl Answered {
    fn of(case: &str, response: &http::Response<Bytes>) -> Self {
        Self {
            case: case.to_string(),
            status: status(response),
            code: error_code(response),
            request_id: reported_request_id(response),
            body: text(response),
        }
    }
}

/// A `GetMedia` body reading `name` from the oldest chunk it holds.
fn read_from_the_start(name: &str) -> serde_json::Value {
    serde_json::json!({
        "StreamName": name,
        "StartSelector": { "StartSelectorType": "EARLIEST" },
    })
}

/// RULE: every response of this endpoint names the request it answered, freshly minted per
/// call, whichever route it came in on, whichever layer rendered it and whatever status and
/// error class it carries.
#[tokio::test]
async fn every_response_of_this_endpoint_names_the_request_it_answered() {
    let harness = Harness::new();
    harness.create_stream(CONTROL, "rid-stream").await;
    harness.create_stream(CONTROL, "rid-other").await;
    let read_plane = harness
        .announced_authority(CONTROL, "rid-stream", "GET_MEDIA")
        .await;
    let write_plane = harness
        .announced_authority(CONTROL, "rid-stream", "PUT_MEDIA")
        .await;
    let archive_plane = harness
        .announced_authority(CONTROL, "rid-stream", "GET_MEDIA_FOR_FRAGMENT_LIST")
        .await;

    let mut answered: Vec<Answered> = Vec::new();

    // ---- The MODELLED read route, served at the address announced for it. ----

    // A success: the handler's own answer, which carries the stream's media.
    answered.push(Answered::of(
        "a read of a stream the registry holds",
        &harness
            .call_at(&read_plane, "/getMedia", &read_from_the_start("rid-stream"))
            .await,
    ));

    // The refusal the issue recorded: an identifier the registry holds nothing for.
    answered.push(Answered::of(
        "a read of an identifier the registry does not hold",
        &harness
            .call_at(&read_plane, "/getMedia", &read_from_the_start("rid-absent"))
            .await,
    ));

    // A cursor this service never issued: the handler's other refusal class.
    answered.push(Answered::of(
        "a read resuming from a cursor this service never issued",
        &harness
            .call_at(
                &read_plane,
                "/getMedia",
                &serde_json::json!({
                    "StreamName": "rid-stream",
                    "StartSelector": {
                        "StartSelectorType": "CONTINUATION_TOKEN",
                        "ContinuationToken": "bogus-token-000",
                    },
                }),
            )
            .await,
    ));

    // A value a modelled constraint does not admit: refused by the boundary validator
    // ahead of the handler, so it is a response no handler of this service rendered.
    answered.push(Answered::of(
        "a read carrying a cursor the model's constraint does not admit",
        &harness
            .call_at(
                &read_plane,
                "/getMedia",
                &serde_json::json!({
                    "StreamName": "rid-stream",
                    "StartSelector": {
                        "StartSelectorType": "CONTINUATION_TOKEN",
                        "ContinuationToken": "token/one",
                    },
                }),
            )
            .await,
    ));

    // A stream that resolves, at an address announced for a different one.
    answered.push(Answered::of(
        "a read naming a stream this address was not announced for",
        &harness
            .call_at(&read_plane, "/getMedia", &read_from_the_start("rid-other"))
            .await,
    ));

    // A path under this service's own route that the model binds no operation for: the
    // endpoint's unroutable-request answer, which no operation produced.
    answered.push(Answered::of(
        "a path below the modelled route, which binds no operation",
        &harness
            .call_at(
                &read_plane,
                "/getMedia/extra",
                &read_from_the_start("rid-stream"),
            )
            .await,
    ));

    // The same read at an address that serves another plane of this emulator: an endpoint
    // that binds no operation for the path, answered ahead of every handler.
    answered.push(Answered::of(
        "a read sent to the announced archived-media address",
        &harness
            .call_at(
                &archive_plane,
                "/getMedia",
                &read_from_the_start("rid-stream"),
            )
            .await,
    ));

    // ---- The recorded INGEST route, served at the address announced for it. ----

    let container = Container::of(vec![cluster(0, 2, 33, 0xA1)]).bytes();

    // A session this plane takes: the acknowledgement stream its front end renders.
    answered.push(Answered::of(
        "an ingest session the plane takes",
        &harness
            .put_media_at(
                &write_plane,
                &ingest_headers(
                    ("x-amzn-stream-name", "rid-stream".to_string()),
                    "RELATIVE",
                    producer_start(),
                ),
                container.clone(),
            )
            .await,
    ));

    // A session whose signature covers no payload hash this front end can check.
    answered.push(Answered::of(
        "an ingest session declaring no payload hash",
        &harness
            .put_media_at(
                &write_plane,
                &vec![
                    ("x-amzn-stream-name", "rid-stream".to_string()),
                    ("x-amzn-fragment-timecode-type", "RELATIVE".to_string()),
                ],
                container.clone(),
            )
            .await,
    ));

    // A session naming a stream this address serves nothing for.
    answered.push(Answered::of(
        "an ingest session naming an identifier the registry does not hold",
        &harness
            .put_media_at(
                &write_plane,
                &ingest_headers(
                    ("x-amzn-stream-name", "rid-absent".to_string()),
                    "RELATIVE",
                    producer_start(),
                ),
                container.clone(),
            )
            .await,
    ));

    // The same session sent to an address that routes nothing for the ingest path at all.
    answered.push(Answered::of(
        "an ingest session sent to the control-plane front door",
        &harness
            .put_media_at(
                CONTROL,
                &ingest_headers(
                    ("x-amzn-stream-name", "rid-stream".to_string()),
                    "RELATIVE",
                    producer_start(),
                ),
                container,
            )
            .await,
    ));

    // What each row came back with, so the table is read as the set of layers it drives
    // rather than as one answer: (case, status, error class).
    let expected: &[(&str, u16, &str)] = &[
        ("a read of a stream the registry holds", 200, ""),
        (
            "a read of an identifier the registry does not hold",
            404,
            "ResourceNotFoundException",
        ),
        (
            "a read resuming from a cursor this service never issued",
            400,
            "InvalidArgumentException",
        ),
        (
            "a read carrying a cursor the model's constraint does not admit",
            400,
            "ValidationException",
        ),
        (
            "a read naming a stream this address was not announced for",
            400,
            "InvalidEndpointException",
        ),
        (
            "a path below the modelled route, which binds no operation",
            400,
            "",
        ),
        ("a read sent to the announced archived-media address", 400, ""),
        ("an ingest session the plane takes", 200, ""),
        (
            "an ingest session declaring no payload hash",
            403,
            "InvalidSignatureException",
        ),
        (
            "an ingest session naming an identifier the registry does not hold",
            404,
            "ResourceNotFoundException",
        ),
        (
            "an ingest session sent to the control-plane front door",
            404,
            "",
        ),
    ];
    assert_eq!(
        answered.len(),
        expected.len(),
        "case \"the table\": expected {} answered calls, got {}",
        expected.len(),
        answered.len()
    );

    for (answer, (case, expected_status, expected_code)) in answered.iter().zip(expected) {
        assert_eq!(
            answer.case, *case,
            "case {case:?}: the rows and their expectations must line up, got {:?}",
            answer.case
        );
        assert_eq!(
            answer.status, *expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {} ({}) {:?}",
            answer.status, answer.code, answer.body
        );
        assert_eq!(
            answer.code, *expected_code,
            "case {case:?}: expected the error class {expected_code:?}, got {:?}",
            answer.code
        );
        // The rule itself: the answer names the request it answered, and names it in the
        // form this emulator's responses carry a correlation id in
        // (`service_common::query_error_envelope::is_request_id`, the one statement of that
        // form).
        assert!(
            service_common::query_error_envelope::is_request_id(&answer.request_id),
            "case {case:?}: expected the answer to name the request it answered, got {:?}",
            answer.request_id
        );
        // And it is the response's own property: nothing of the request reaches it.
        assert!(
            !answer.body.contains(answer.request_id.as_str()),
            "case {case:?}: the id names the response, so the body must not restate it, got \
             {:?}",
            answer.body
        );
    }

    // Freshly minted per response: no two of the calls above are named by one id.
    for (left, right) in answered
        .iter()
        .enumerate()
        .flat_map(|(at, left)| answered[at + 1..].iter().map(move |right| (left, right)))
    {
        assert_ne!(
            left.request_id, right.request_id,
            "case {:?} vs {:?}: each call is named by its own id, got {:?} twice",
            left.case, right.case, left.request_id
        );
    }
}

/// RULE: the id names the RESPONSE, so repeating one identical request is answered under a
/// different id each time — on a success as much as on a refusal.
#[tokio::test]
async fn one_repeated_request_is_answered_under_a_different_id_each_time() {
    let harness = Harness::new();
    harness.create_stream(CONTROL, "rid-repeat").await;
    let read_plane = harness
        .announced_authority(CONTROL, "rid-repeat", "GET_MEDIA")
        .await;

    // Rows differ in the answer the repeated call earns: a served read and a refused one.
    let rows: [(&str, serde_json::Value, u16); 2] = [
        (
            "a served read",
            read_from_the_start("rid-repeat"),
            200,
        ),
        (
            "a refused read",
            read_from_the_start("rid-repeat-absent"),
            404,
        ),
    ];

    for (case, body, expected_status) in rows {
        let mut ids: Vec<String> = Vec::new();
        // Twice, which the published read rate of this operation serves: it admits five
        // calls a second per stream.
        for round in 0..2 {
            let response = harness.call_at(&read_plane, "/getMedia", &body).await;
            assert_eq!(
                status(&response),
                expected_status,
                "case {case:?} round {round}: expected HTTP {expected_status}, got {} ({})",
                status(&response),
                error_code(&response)
            );
            let id = reported_request_id(&response);
            assert!(
                service_common::query_error_envelope::is_request_id(&id),
                "case {case:?} round {round}: expected the answer to name its request, got \
                 {id:?}"
            );
            ids.push(id);
        }
        assert_ne!(
            ids[0], ids[1],
            "case {case:?}: the id belongs to the response, so two answers to one request \
             must not share it, got {:?} twice",
            ids[0]
        );
    }
}
