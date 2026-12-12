// SPDX-License-Identifier: CC0-1.0

//! The step of the multicast session lifecycle the CLOCK owes: a group whose start was
//! accepted reaching the in-session state, and the downlink that state serves.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rule under test: **an accepted `StartMulticastGroupSession` leaves the group waiting and
//! the service then opens that session by itself, so the group reports the in-session state
//! with nobody having called again and while the `SessionStartTime` the start asked for is
//! still ahead of the clock; the schedule the caller submitted is reported back unchanged; and
//! from that state on `SendDataToMulticastGroup` is served 201 with a `MessageId` the group
//! records, where before it was refused on the waiting state.**
//!
//! The rows differ along what the rule generalises over: how far ahead the start asked for its
//! session (the soonest and the furthest the published window admits, and a point inside it)
//! and how long that session runs (both ends of `SessionTimeout`'s published range) — so no row
//! can be passing because the requested instant happened to arrive.
//!
//! Nothing here waits a fixed time or asserts on elapsed time: the opening is waited for by
//! LOOKING AGAIN until the group reports it, under a deadline far longer than the span the
//! service takes, so the result does not depend on how fast the host runs.

use std::time::{Duration, Instant, SystemTime};

use http::StatusCode;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::destination_and_wireless_device_lifecycle::{error_code, is_uuid_shaped};
use super::multicast_group_downlink::{recorded, reported_status, send, state_refusal};
use super::multicast_group_lifecycle::{
    get_group, get_session, router_with_engine, seed_group, start_session,
};

/// The lifecycle tokens and the published schedule window the service declares, so the suite
/// asserts what the implementation publishes rather than values copied by hand.
use service_com_amazonaws_iotwireless_iotwireless::state::{
    MULTICAST_GROUP_STATUS_IN_SESSION, MULTICAST_GROUP_STATUS_PENDING,
    MULTICAST_GROUP_STATUS_SESSION_WAITING, MULTICAST_SESSION_MAX_LEAD, MULTICAST_SESSION_MIN_LEAD,
};

/// `LoRaWANMulticastSession$SessionTimeout`'s published range, in seconds.
/// Source: `smithy_query(query="shape", shape="LoRaWANMulticastSession")`.
const SESSION_TIMEOUT_MIN: i64 = 60;
const SESSION_TIMEOUT_MAX: i64 = 172_800;

/// The channel every session here is scheduled on, inside the published ranges of `DlDr`
/// (0..15) and `DlFreq` (100000000..1000000000), from that same source.
const DL_DR: i64 = 8;
const DL_FREQ: i64 = 923_300_000;

/// A base64 `PayloadData` and the LoRaWAN port the sends below go out on, inside
/// `LoRaWANMulticastMetadata$FPort`'s published range (1..223).
/// Source: `smithy_query(query="operation", operation="SendDataToMulticastGroup")`.
const PAYLOAD: &str = "QUJD";
const F_PORT: i64 = 42;

/// How long the suite is willing to look again for the opening, and how often.
///
/// The deadline is far longer than the span the service takes to open an accepted session, so a
/// loaded or slow host does not decide the outcome; the interval only bounds how often the
/// group is read while the wait stands.
const OPENING_DEADLINE: Duration = Duration::from_secs(60);
const LOOK_AGAIN: Duration = Duration::from_millis(25);

/// How far above the window's floor the "soonest" rows ask for their session.
///
/// The floor is read against the clock the HANDLER sees, so a request built for exactly the
/// floor arrives a hair below it; this margin is what a client leaves for the request to
/// travel, and it is far smaller than the lead the rule turns on.
const ABOVE_THE_FLOOR: Duration = Duration::from_secs(5);

/// One row: how far ahead the start asks for its session, and how long that session runs.
struct Row {
    case: &'static str,
    lead: Duration,
    timeout: i64,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the soonest start the window admits, at the shortest session",
            lead: MULTICAST_SESSION_MIN_LEAD + ABOVE_THE_FLOOR,
            timeout: SESSION_TIMEOUT_MIN,
        },
        Row {
            case: "a start an hour into the window, at the longest session",
            lead: MULTICAST_SESSION_MIN_LEAD + Duration::from_secs(3_600),
            timeout: SESSION_TIMEOUT_MAX,
        },
        Row {
            case: "the furthest start the window admits, at the shortest session",
            lead: MULTICAST_SESSION_MAX_LEAD,
            timeout: SESSION_TIMEOUT_MIN,
        },
    ]
}

/// `instant` in the RFC-3339 form `LoRaWANMulticastSession$SessionStartTime`'s
/// `@timestampFormat("date-time")` declares.
fn date_time_string(instant: SystemTime) -> String {
    aws_smithy_types::DateTime::from(instant)
        .fmt(aws_smithy_types::date_time::Format::DateTime)
        .expect("a representable instant")
}

/// Look again at the group until it reports the in-session state, or the deadline passes.
///
/// The condition is waited for, never a fixed time: the loop reads the group — which writes
/// nothing — and stops the moment the service has opened the session.
async fn wait_until_in_session(router: &MultiServiceRouter, case: &str, group: &str) {
    let deadline = Instant::now() + OPENING_DEADLINE;
    loop {
        let reported = reported_status(router, group).await;
        if reported == MULTICAST_GROUP_STATUS_IN_SESSION {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the group never reached {MULTICAST_GROUP_STATUS_IN_SESSION:?} on its \
             own; it still reports {reported:?}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
}

/// One send against `group`, as a client makes it.
fn downlink() -> Value {
    json!({
        "PayloadData": PAYLOAD,
        "WirelessMetadata": { "LoRaWAN": { "FPort": F_PORT } },
    })
}

/// A started session opens by itself, whatever instant the start asked for: the group leaves
/// the waiting state for the in-session state with nobody having called, the schedule it was
/// given is reported back unchanged, and the downlink the waiting state refused is then served
/// with a `MessageId` the group records.
#[tokio::test]
async fn a_started_session_opens_and_then_carries_a_downlink() {
    let (router, engine) = router_with_engine();

    for row in rows() {
        let case = row.case;
        let group = seed_group(&router, DL_DR, DL_FREQ).await;
        assert_eq!(
            reported_status(&router, &group).await,
            MULTICAST_GROUP_STATUS_PENDING,
            "case {case:?}: a created group holds no session yet"
        );

        // The schedule a client submits: an instant inside the published window, kept here so
        // what the reader reports can be compared against the very value that was sent.
        let requested_start = SystemTime::now() + row.lead;
        let session_start_time = date_time_string(requested_start);
        let (status, body) = start_session(
            &router,
            &group,
            json!({
                "DlDr": DL_DR,
                "DlFreq": DL_FREQ,
                "SessionStartTime": session_start_time.clone(),
                "SessionTimeout": row.timeout,
            }),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {case:?}: scheduling the session expected 204, got {status} {body}"
        );

        // The span is never zero, so a caller acting straight after the start still sees the
        // waiting state — and the send that state does not admit is refused on it.
        assert_eq!(
            reported_status(&router, &group).await,
            MULTICAST_GROUP_STATUS_SESSION_WAITING,
            "case {case:?}: an accepted start leaves the group waiting for its session"
        );
        let (status, refused) = send(&router, &group, downlink()).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case {case:?}: a send while the session is waiting expected 400, got {status} \
             {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {refused}"
        );
        assert_eq!(
            refused["Message"],
            json!(state_refusal(&group, MULTICAST_GROUP_STATUS_SESSION_WAITING)),
            "case {case:?}: expected the state refusal naming the waiting state, got {refused}"
        );
        assert!(
            refused.get("MessageId").is_none(),
            "case {case:?}: a refused send mints no MessageId, got {refused}"
        );
        assert!(
            recorded(&engine, &group).is_empty(),
            "case {case:?}: a refused send records nothing"
        );

        // Nobody calls anything that could move the lifecycle on: the group is read until the
        // service has opened the session it accepted.
        wait_until_in_session(&router, case, &group).await;

        // The group reached the open state ON ITS OWN, and did so while the instant the start
        // asked for is still ahead of the clock — so the opening is the service's own step and
        // not the requested instant arriving.
        assert!(
            SystemTime::now() < requested_start,
            "case {case:?}: the requested start instant must still be ahead when the session \
             opens, and it is not"
        );

        // The schedule is the caller's: the session reader answers with the instant the start
        // asked for and the length it asked for, whatever instant the service opened it at.
        let (status, session) = get_session(&router, &group).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: reading the session expected 200, got {status} {session}"
        );
        assert_eq!(
            session["LoRaWAN"],
            json!({
                "DlDr": DL_DR,
                "DlFreq": DL_FREQ,
                "SessionStartTime": session_start_time,
                "SessionTimeout": row.timeout,
            }),
            "case {case:?}: expected the accepted schedule reported back, got {session}"
        );

        // The downlink the waiting state refused is served now, 201 with a minted MessageId,
        // and the group holds the message that id names.
        let mut minted: Vec<String> = Vec::new();
        for attempt in ["the first downlink", "a second downlink"] {
            let (status, answered) = send(&router, &group, downlink()).await;
            assert_eq!(
                status,
                StatusCode::CREATED,
                "case {case:?} {attempt}: expected 201 while the session is open, got {status} \
                 {answered}"
            );
            let message_id = answered["MessageId"].as_str().unwrap_or_default().to_string();
            assert!(
                is_uuid_shaped(&message_id),
                "case {case:?} {attempt}: expected a minted MessageId, got {answered}"
            );
            assert!(
                !minted.contains(&message_id),
                "case {case:?} {attempt}: every send mints its own MessageId, got \
                 {message_id:?} twice"
            );
            minted.push(message_id);
        }
        let held: Vec<(String, String, Option<i32>)> = recorded(&engine, &group);
        assert_eq!(
            held,
            minted
                .iter()
                .map(|id| (
                    id.clone(),
                    PAYLOAD.to_string(),
                    Some(i32::try_from(F_PORT).expect("a modelled port"))
                ))
                .collect::<Vec<_>>(),
            "case {case:?}: the group must hold exactly the messages the sends answered with, \
             got {held:?}"
        );

        // The group is still in session after the sends, and still reports the status its own
        // reader derives rather than one a send wrote.
        let (status, fetched) = get_group(&router, &group).await;
        assert_eq!(
            (status, fetched["Status"].as_str()),
            (StatusCode::OK, Some(MULTICAST_GROUP_STATUS_IN_SESSION)),
            "case {case:?}: expected the group still in session, got {status} {fetched}"
        );
    }
}

/// The engine the suite observes is the one the router hands the handlers, so a message the
/// send answered with is a message the store holds — asserted here on a group whose session the
/// service opened, with no second store anywhere.
#[tokio::test]
async fn the_served_send_is_backed_by_the_groups_own_record() {
    let (router, engine) = router_with_engine();
    let group = seed_group(&router, DL_DR, DL_FREQ).await;
    let (status, body) = start_session(
        &router,
        &group,
        json!({
            "DlDr": DL_DR,
            "DlFreq": DL_FREQ,
            "SessionStartTime": date_time_string(
                SystemTime::now() + MULTICAST_SESSION_MIN_LEAD + ABOVE_THE_FLOOR,
            ),
            "SessionTimeout": SESSION_TIMEOUT_MIN,
        }),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "scheduling the session expected 204, got {status} {body}"
    );
    wait_until_in_session(&router, "the backing record", &group).await;

    let (status, answered) = send(&router, &group, downlink()).await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "the send expected 201, got {status} {answered}"
    );
    let message_id = answered["MessageId"].as_str().unwrap_or_default().to_string();
    let held: Vec<String> = recorded(&engine, &group)
        .into_iter()
        .map(|(id, _, _)| id)
        .collect();
    assert_eq!(
        held,
        vec![message_id.clone()],
        "the store must hold the message the send answered with ({message_id:?}), got {held:?}"
    );
}
