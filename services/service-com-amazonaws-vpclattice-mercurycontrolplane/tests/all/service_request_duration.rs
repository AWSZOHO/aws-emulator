// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for a service's request-duration setting, driven through the router
//! the way a client drives it and read back out of a LATER request, so nothing here can
//! pass on a canned body.
//!
//! The harness (`Lattice`, `Answer`, `as_label`, …) is the one the service-slice suite
//! beside this file already builds; nothing is duplicated here.
//!
//! The rules under test, each asserted over a TABLE of inputs rather than one row:
//!
//! 1. A settings member the create call carries is PERSISTED and reported back
//!    unchanged by the create's own answer and by every later read; when the call omits
//!    it, the service fills in the default that member's own documentation gives it, and
//!    one settings member never stands in for another.
//! 2. A value outside the member's modelled `@range` is refused with the modelled
//!    `ValidationException` (400) and nothing is persisted for it.

use crate::vpclattice_service_slice::{as_label, Lattice};
use service_com_amazonaws_vpclattice_mercurycontrolplane::state;

/// The published bounds of `maxRequestDurationSeconds`.
///
/// SOURCE: the member's modelled `@range` —
/// `smithy_query(query="operation",operation="CreateService")` reports
/// `maxRequestDurationSeconds` as `range 60..1800`.
const MIN_MAX_REQUEST_DURATION_SECONDS: i64 = 60;
const MAX_MAX_REQUEST_DURATION_SECONDS: i64 = 1800;

/// The published bounds of `idleTimeoutSeconds`, the settings member beside it, from the
/// same model report (`range 60..600`). Here only so a case can send the two together and
/// prove neither is read as the other.
const MIN_IDLE_TIMEOUT_SECONDS: i64 = 60;
const MAX_IDLE_TIMEOUT_SECONDS: i64 = 600;

/// The member of a response body as an integer, refusing anything else: the member is
/// modelled as an `integer`, so a string or a missing member is not the modelled type.
fn int_of(case: &str, member: &str, body: &serde_json::Value) -> i64 {
    body[member].as_i64().unwrap_or_else(|| {
        panic!("case {case:?}: expected an integer member {member:?}, got {body}")
    })
}

/// One row of the round-trip table: what the create sends, and what every answer about
/// that service must then report.
struct Row {
    case: &'static str,
    name: &'static str,
    max_request: Option<i64>,
    idle: Option<i64>,
    expected_max_request: i64,
    expected_idle: i64,
}

#[tokio::test]
async fn a_services_duration_settings_round_trip_and_default_to_their_documented_values() {
    let lattice = Lattice::new();
    let default_max_request = i64::from(state::DEFAULT_MAX_REQUEST_DURATION_SECONDS);
    let default_idle = i64::from(state::DEFAULT_IDLE_TIMEOUT_SECONDS);

    let cases = vec![
        Row {
            case: "neither member sent: both take their documented defaults",
            name: "duration-defaults",
            max_request: None,
            idle: None,
            expected_max_request: default_max_request,
            expected_idle: default_idle,
        },
        Row {
            case: "the published minimum",
            name: "duration-min",
            max_request: Some(MIN_MAX_REQUEST_DURATION_SECONDS),
            idle: None,
            expected_max_request: MIN_MAX_REQUEST_DURATION_SECONDS,
            expected_idle: default_idle,
        },
        Row {
            case: "one second past the published minimum",
            name: "duration-min-plus-one",
            max_request: Some(MIN_MAX_REQUEST_DURATION_SECONDS + 1),
            idle: None,
            expected_max_request: MIN_MAX_REQUEST_DURATION_SECONDS + 1,
            expected_idle: default_idle,
        },
        Row {
            case: "the published maximum",
            name: "duration-max",
            max_request: Some(MAX_MAX_REQUEST_DURATION_SECONDS),
            idle: None,
            expected_max_request: MAX_MAX_REQUEST_DURATION_SECONDS,
            expected_idle: default_idle,
        },
        Row {
            case: "one second short of the published maximum",
            name: "duration-max-minus-one",
            max_request: Some(MAX_MAX_REQUEST_DURATION_SECONDS - 1),
            idle: None,
            expected_max_request: MAX_MAX_REQUEST_DURATION_SECONDS - 1,
            expected_idle: default_idle,
        },
        Row {
            case: "a value equal to the default, sent explicitly",
            name: "duration-explicit-default",
            max_request: Some(default_max_request),
            idle: None,
            expected_max_request: default_max_request,
            expected_idle: default_idle,
        },
        Row {
            case: "both settings members sent, neither standing in for the other",
            name: "duration-and-idle",
            max_request: Some(1200),
            idle: Some(MAX_IDLE_TIMEOUT_SECONDS),
            expected_max_request: 1200,
            expected_idle: MAX_IDLE_TIMEOUT_SECONDS,
        },
        Row {
            case: "only the idle timeout sent: the request duration still defaults",
            name: "idle-only",
            max_request: None,
            idle: Some(MIN_IDLE_TIMEOUT_SECONDS + 1),
            expected_max_request: default_max_request,
            expected_idle: MIN_IDLE_TIMEOUT_SECONDS + 1,
        },
    ];

    for Row {
        case,
        name,
        max_request,
        idle,
        expected_max_request,
        expected_idle,
    } in cases
    {
        let mut body = serde_json::json!({ "name": name });
        if let Some(value) = max_request {
            body["maxRequestDurationSeconds"] = serde_json::json!(value);
        }
        if let Some(value) = idle {
            body["idleTimeoutSeconds"] = serde_json::json!(value);
        }

        let created = lattice.create_service(body).await;
        assert_eq!(
            created.status, 201,
            "case {case:?}: expected 201, got {} / {}",
            created.status, created.body
        );
        assert_eq!(
            int_of(case, "maxRequestDurationSeconds", &created.body),
            expected_max_request,
            "case {case:?}: the create must answer with the stored request duration, got {}",
            created.body
        );
        assert_eq!(
            int_of(case, "idleTimeoutSeconds", &created.body),
            expected_idle,
            "case {case:?}: the create must answer with the stored idle timeout, got {}",
            created.body
        );

        // Read back through the implemented reader, in BOTH identifier forms the model
        // allows, so the answer comes out of persisted state and not out of the request.
        let id = created.str_field("id");
        let arn = created.str_field("arn");
        for identifier in [id.clone(), as_label(&arn)] {
            let read = lattice.get_service(&identifier).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected the read of {identifier:?} to be 200, got {} / {}",
                read.status, read.body
            );
            assert_eq!(
                int_of(case, "maxRequestDurationSeconds", &read.body),
                expected_max_request,
                "case {case:?}: the read of {identifier:?} must report the stored request \
                 duration, got {}",
                read.body
            );
            assert_eq!(
                int_of(case, "idleTimeoutSeconds", &read.body),
                expected_idle,
                "case {case:?}: the read of {identifier:?} must report the stored idle \
                 timeout, got {}",
                read.body
            );
        }
    }
}

#[tokio::test]
async fn a_duration_setting_outside_its_modelled_range_is_refused() {
    let lattice = Lattice::new();

    // One past each published bound of each member, plus values no caller may send at
    // all. (case, member, value)
    let cases: Vec<(&str, &str, i64)> = vec![
        (
            "one second short of the request duration's minimum",
            "maxRequestDurationSeconds",
            MIN_MAX_REQUEST_DURATION_SECONDS - 1,
        ),
        (
            "one second past the request duration's maximum",
            "maxRequestDurationSeconds",
            MAX_MAX_REQUEST_DURATION_SECONDS + 1,
        ),
        ("a zero request duration", "maxRequestDurationSeconds", 0),
        (
            "a negative request duration",
            "maxRequestDurationSeconds",
            -1,
        ),
        (
            "one second short of the idle timeout's minimum",
            "idleTimeoutSeconds",
            MIN_IDLE_TIMEOUT_SECONDS - 1,
        ),
        (
            "one second past the idle timeout's maximum",
            "idleTimeoutSeconds",
            MAX_IDLE_TIMEOUT_SECONDS + 1,
        ),
    ];

    for (case, member, value) in cases {
        let mut body = serde_json::json!({ "name": "duration-out-of-range" });
        body[member] = serde_json::json!(value);
        let answer = lattice.create_service(body).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected 400, got {} / {}",
            answer.status, answer.body
        );
        assert_eq!(
            answer.error_code.as_deref(),
            Some("ValidationException"),
            "case {case:?}: expected the ValidationException wire code, got {:?} / {}",
            answer.error_code,
            answer.body
        );
    }

    // A refused create persists nothing, so the name it asked for is still free.
    let accepted = lattice
        .create_service(serde_json::json!({
            "name": "duration-out-of-range",
            "maxRequestDurationSeconds": MAX_MAX_REQUEST_DURATION_SECONDS,
        }))
        .await;
    assert_eq!(
        accepted.status, 201,
        "case a create after refused ones: expected 201, got {} / {}",
        accepted.status, accepted.body
    );
}
