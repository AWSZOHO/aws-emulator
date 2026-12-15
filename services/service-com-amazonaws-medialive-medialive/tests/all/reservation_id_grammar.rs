// SPDX-License-Identifier: CC0-1.0

//! The GRAMMAR of the `ReservationId` a request carries in its path, and what
//! this service answers a value outside it — end to end over the restJson1 wire.
//!
//! RULE: a reservation is named by the id this service minted for it, and every
//! such id is spelled the one way the mints spell it — one or more decimal digits
//! and nothing else. A value outside that grammar names no reservation and never
//! could, so it is a MALFORMED request rather than a request against one that is
//! absent: every operation that carries a `ReservationId` refuses it with
//! `BadRequestException` (HTTP 400) and the fixed sentence that states the
//! grammar, BEFORE any lookup — so no not-found answer is ever reached for it,
//! and the 404 keeps meaning "no such reservation".
//!
//! That is the same grammar, and the same wording, this service already holds
//! every path label naming a resource it mints a numeric id for to
//! (`crate::state::numeric_id`, which the channel and input reads apply), so the
//! table below spans the three operations that carry a `ReservationId` and a set
//! of spellings outside the grammar, with the ids the mints DO hand out as the
//! control: those reach the lookup and are answered by what the store holds.
//!
//! Every test drives the service the way a client does, through
//! `MultiServiceRouter::dispatch` with real HTTP requests, so what is asserted is
//! the emulator's wire behaviour and not an internal function's return value.
//!
//! The wire harness (`medialive`, `call`, `error_code`, `error_message`) and the
//! purchase helpers are the crate's shared ones — reused, not copied.

use serde_json::{json, Value};
use service_com_amazonaws_medialive_medialive::state::NON_NUMERIC_ID_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

use crate::reservation_purchase::{first_offering, purchase, RESERVATION_MEMBERS};
use crate::wire::{call, error_code, error_message, medialive, DEFAULT_REGION};

/// The collection every operation below addresses
/// (`smithy_query(query="operation",
/// operation="DescribeReservation,DeleteReservation,UpdateReservation")`: the
/// three bind `/prod/reservations/{ReservationId}`).
const RESERVATIONS: &str = "/prod/reservations";

/// The status a value outside the id grammar earns: "bad request", the
/// `@httpError` of `com.amazonaws.medialive#BadRequestException`, which all three
/// operations declare.
const BAD_REQUEST: u16 = 400;

/// The error class that status carries, as a client reads it off the wire.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";

/// One operation that carries a `ReservationId` in its path, as a client calls
/// it: its name, its method and the body it sends.
struct Addressing {
    op: &'static str,
    method: &'static str,
    body: fn() -> Option<Value>,
}

/// The three operations a `ReservationId` reaches this service through
/// (`smithy_query(query="digest")`, the operations whose input carries the
/// `ReservationId` `@httpLabel`).
fn addressings() -> Vec<Addressing> {
    vec![
        Addressing {
            op: "DescribeReservation",
            method: "GET",
            body: || None,
        },
        Addressing {
            op: "DeleteReservation",
            method: "DELETE",
            body: || None,
        },
        Addressing {
            op: "UpdateReservation",
            method: "PUT",
            // "Name of the reservation": the member an update names what it
            // changes with, so the request is a complete one and the refusal is
            // about the id in the path.
            body: || Some(json!({ "name": "renamed-by-the-grammar-suite" })),
        },
    ]
}

/// Issue one of those calls against `id`, answering its status and JSON body.
async fn address(router: &MultiServiceRouter, addressing: &Addressing, id: &str) -> (u16, Value) {
    let uri = format!("{RESERVATIONS}/{id}");
    call(router, addressing.method, &uri, (addressing.body)()).await
}

/// The spellings outside the grammar, each differing from the rest along what the
/// rule generalises over: a value of another resource family's id form, letters,
/// a signed number, a number with a decimal point, digits with a separator,
/// padded digits and a number written in another base.
///
/// A label the request leaves EMPTY is not among them: that request addresses the
/// collection rather than one reservation, and the listing answers it.
fn malformed_ids() -> Vec<(&'static str, &'static str)> {
    vec![
        ("another family's id form", "rsv-129198a257"),
        ("letters only", "reservation"),
        ("digits with a leading plus", "+9500000"),
        ("digits with a leading minus", "-9500000"),
        ("a decimal point", "9500000.0"),
        ("a thousands separator", "9,500,000"),
        ("digits with surrounding space", "%209500000%20"),
        ("hexadecimal digits", "0x90"),
    ]
}

/// Rule: every operation that carries a `ReservationId` refuses a value outside
/// the id grammar with `BadRequestException` (400) and the fixed sentence, and
/// reports no reservation.
#[tokio::test]
async fn a_reservation_id_outside_the_mint_grammar_is_a_bad_request() {
    let router = medialive();
    // A reservation DOES exist, so the refusals below are about the value the
    // request carried and not about an empty store.
    let offering_id = first_offering(&router, "the grammar suite", "resourceType=OUTPUT").await;
    let (status, purchased) = purchase(
        &router,
        DEFAULT_REGION,
        &offering_id,
        json!({ "count": 1, "name": "the-control-reservation" }),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: expected a purchase to answer 201, got {status}: {purchased}"
    );

    for addressing in addressings() {
        for (shape, id) in malformed_ids() {
            let case = format!("{}/{shape}", addressing.op);
            let (status, body) = address(&router, &addressing, id).await;
            assert_eq!(
                status, BAD_REQUEST,
                "case {case:?} ({id:?}): expected {BAD_REQUEST}, got {status}: {body}"
            );
            assert_eq!(
                error_code(status, &body),
                BAD_REQUEST_EXCEPTION,
                "case {case:?} ({id:?}): expected {BAD_REQUEST_EXCEPTION}, got {body}"
            );
            assert_eq!(
                error_message(&body),
                NON_NUMERIC_ID_MESSAGE,
                "case {case:?} ({id:?}): expected the fixed sentence {NON_NUMERIC_ID_MESSAGE:?}, \
                 got {:?}",
                error_message(&body)
            );
            for member in RESERVATION_MEMBERS {
                assert!(
                    body.get(member).is_none(),
                    "case {case:?} ({id:?}): expected a refusal to report no reservation, got \
                     {member} in {body}"
                );
            }
        }
    }

    // The refusals changed nothing: the reservation the account holds still
    // reads exactly as the purchase reported it.
    let reservation_id = purchased["reservation"]["reservationId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let (status, read) = call(
        &router,
        "GET",
        &format!("{RESERVATIONS}/{reservation_id}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected the held reservation to still be readable, got {status}: {read}"
    );
    assert_eq!(
        read["state"], purchased["reservation"]["state"],
        "expected the refused calls to leave the reservation alone, got {read}"
    );
}

/// Rule, the other side of it: an id INSIDE the grammar reaches the lookup, so
/// what it is answered with is what the store holds — the reservation itself for
/// an id the account holds, and the modelled 404 for one it does not. That is
/// what makes the 400 above about the grammar and not about absence.
#[tokio::test]
async fn an_id_inside_the_grammar_reaches_the_lookup() {
    let router = medialive();
    let offering_id = first_offering(&router, "the grammar suite", "resourceType=INPUT").await;
    let (status, purchased) = purchase(
        &router,
        DEFAULT_REGION,
        &offering_id,
        json!({ "count": 1, "name": "the-held-reservation" }),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup: expected a purchase to answer 201, got {status}: {purchased}"
    );
    let held = purchased["reservation"]["reservationId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !held.is_empty() && held.bytes().all(|digit| digit.is_ascii_digit()),
        "setup: expected the mint to hand out decimal digits, got {held:?}"
    );

    let (status, read) = call(&router, "GET", &format!("{RESERVATIONS}/{held}"), None).await;
    assert_eq!(
        status, 200,
        "case \"an id the account holds\": expected the reservation to be reported, got \
         {status}: {read}"
    );

    for (case, id) in [
        ("a number no reservation was minted under", "1".to_string()),
        ("zero", "0".to_string()),
        ("the held id with a digit appended", format!("{held}0")),
    ] {
        let (status, body) = call(&router, "GET", &format!("{RESERVATIONS}/{id}"), None).await;
        assert_eq!(
            status, 404,
            "case {case:?} ({id}): expected the lookup to report absence, got {status}: {body}"
        );
        assert_eq!(
            error_code(status, &body),
            "NotFoundException",
            "case {case:?} ({id}): expected NotFoundException, got {body}"
        );
    }
}
