// SPDX-License-Identifier: CC0-1.0

//! What the service SAYS when a placement request cannot be served, and how a placement's
//! instants are rendered — the two things a caller reads off a game session placement
//! besides its status.
//!
//! The rules asserted here, over tables rather than over one request:
//!
//! * a `StartGameSessionPlacement` whose `PlacementId` is already held by a stored
//!   placement is refused as a reservation id that is taken, whatever status that stored
//!   placement holds and whatever the new request carried — "the value must be unique
//!   across all Regions and cannot be reused";
//! * a `StopGameSessionPlacement` naming a placement whose status is not `PENDING` is
//!   refused with the cancellation rule and the status the stored placement currently
//!   holds — "cancels a game session placement that's in `PENDING` status";
//! * every placement timestamp is rendered to the millisecond and no finer, the precision
//!   `GameSessionPlacement$StartTime` and `$EndTime` document ("Format is a number
//!   expressed in Unix time as milliseconds (for example `"1469498468.057"`)"), on the
//!   start, the stop and the describe path alike.
//!
//! The harness (`GameLift`, `error_code`, `error_message`) is the one `hosting_loop`
//! drives the production dispatch path with, and `describe_placement` / `queue_with` are
//! the placement helpers `game_session_placements` defines.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::game_session_placements::{describe_placement, queue_with};
use crate::hosting_loop::{error_code, error_message, GameLift};

/// Past the span in which a placement `queue_with` queued can still be in its queue: that
/// helper creates its queues with a `TimeoutInSeconds` of 60, so a clock reading this far
/// on owes the timeout of every placement those queues are still working on.
const PAST_EVERY_QUEUE_TIMEOUT: Duration = Duration::from_secs(120);

/// Materialise every status change the clock has made due by [`PAST_EVERY_QUEUE_TIMEOUT`]
/// from now, without waiting for that span to pass: the store's own `tick` is what applies
/// a change the clock owes, so a test hands it the instant the change comes due instead of
/// sleeping until then.
fn settle_past_every_queue_timeout(gamelift: &GameLift) {
    gamelift
        .state()
        .lock()
        .tick(SystemTime::now() + PAST_EVERY_QUEUE_TIMEOUT);
}

/// Queue a placement for `placement_id` on `queue` and bring it to `status`, which is the
/// status the stored placement holds when the call under test is made.
async fn placement_in_status(
    gamelift: &GameLift,
    queue: &str,
    placement_id: &str,
    status: &str,
) -> Value {
    gamelift
        .ok(
            "StartGameSessionPlacement",
            json!({
                "PlacementId": placement_id,
                "GameSessionQueueName": queue,
                "MaximumPlayerSessionCount": 4,
            }),
        )
        .await;
    match status {
        // A queued placement is PENDING until the queue finishes with it.
        "PENDING" => {}
        // The caller withdrew the request.
        "CANCELLED" => {
            gamelift
                .ok(
                    "StopGameSessionPlacement",
                    json!({"PlacementId": placement_id}),
                )
                .await;
        }
        // The queue's timeout came due with no destination able to host the session.
        "TIMED_OUT" => settle_past_every_queue_timeout(gamelift),
        other => panic!("{other:?} is not a status this helper can bring a placement to"),
    }
    let placement = describe_placement(gamelift, placement_id).await;
    assert_eq!(
        placement["Status"],
        json!(status),
        "the stored placement must hold {status} before the call under test, got {placement}"
    );
    placement
}

/// How many fractional digits the JSON number `value` is rendered with, trailing zeros
/// aside — the precision a client reading this member off the wire sees.
fn fractional_digits(value: &Value) -> usize {
    let text = value.to_string();
    assert!(
        value.is_number() && !text.contains(['e', 'E']),
        "expected a plain decimal timestamp, got {text}"
    );
    text.split_once('.')
        .map_or(0, |(_whole, fraction)| fraction.trim_end_matches('0').len())
}

/// Every timestamp member of `placement` is rendered to the millisecond and no finer.
fn assert_millisecond_timestamps(label: &str, placement: &Value) {
    for member in ["StartTime", "EndTime"] {
        let value = &placement[member];
        if value.is_null() {
            continue;
        }
        let digits = fractional_digits(value);
        assert!(
            digits <= 3,
            "case {label:?}: {member} is reported in Unix time as milliseconds, so it carries \
             at most 3 fractional digits, got {value} with {digits}"
        );
    }
}

/// A placement id a stored placement already holds cannot be taken again: the refusal names
/// the reservation id the request carried and says it exists, and the stored placement is
/// left exactly as it was.
///
/// The rows differ along the status the stored placement holds when the id is re-used (the
/// queue still working on it, a cancelled request, a request its queue timed out), the form
/// and length of the placement id — at both modelled bounds of `IdStringModel` (len 1..48,
/// `^[a-zA-Z0-9-]+$`) — and what the second request carried.
#[tokio::test]
async fn a_reused_placement_id_is_refused_as_an_existing_reservation() {
    let gamelift = GameLift::new();
    let queue = queue_with(&gamelift, "reused-id-queue", &[]).await;

    let rows: Vec<(&str, String, &str, Value)> = vec![
        (
            "the queue is still working on the placement that holds the id",
            "reused-pending-placement".to_string(),
            "PENDING",
            json!({"MaximumPlayerSessionCount": 8}),
        ),
        (
            "one character, the shortest id the model allows",
            "r".to_string(),
            "PENDING",
            json!({}),
        ),
        (
            "48 characters, the longest id the model allows",
            "r".repeat(48),
            "PENDING",
            json!({}),
        ),
        (
            "digits only",
            "20261209".to_string(),
            "PENDING",
            json!({"GameSessionName": "a second attempt at the same reservation"}),
        ),
        (
            "mixed case",
            "ReUsedPlacement".to_string(),
            "PENDING",
            json!({"GameProperties": [{"Key": "map", "Value": "arena"}]}),
        ),
        (
            "the id of a placement the caller cancelled",
            "reused-cancelled-placement".to_string(),
            "CANCELLED",
            json!({}),
        ),
        (
            "the id of a placement its queue timed out",
            "reused-timed-out-placement".to_string(),
            "TIMED_OUT",
            json!({"DesiredPlayerSessions": [{"PlayerId": "player-1"}]}),
        ),
    ];

    for (label, placement_id, status, extra) in &rows {
        let stored = placement_in_status(&gamelift, &queue, placement_id, status).await;

        let mut request = json!({
            "PlacementId": placement_id,
            "GameSessionQueueName": &queue,
            "MaximumPlayerSessionCount": 4,
        });
        for (member, value) in extra.as_object().expect("the extra members are an object") {
            request[member] = value.clone();
        }
        let (http_status, body) = gamelift
            .call("StartGameSessionPlacement", &request)
            .await;
        let code = error_code(&body);
        assert_eq!(
            (http_status, code.as_str()),
            (400, "InvalidRequestException"),
            "case {label:?}: expected 400 InvalidRequestException, got {http_status} {code} with \
             body {body}"
        );
        let message = error_message(&body);
        let expected = format!("Reservation id {placement_id} already exists");
        assert_eq!(
            message, expected,
            "case {label:?}: expected Message {expected:?}, got {message:?}"
        );

        let after = describe_placement(&gamelift, placement_id).await;
        assert_eq!(
            after, stored,
            "case {label:?}: the refused start must leave the stored placement untouched, got \
             {after}"
        );
    }
}

/// Cancelling a placement whose status is not `PENDING` is refused with the rule it breaks
/// and the status that breaks it, read off the stored record — and the placement keeps the
/// status it was in.
///
/// The rows span the terminal statuses a placement with no game session can hold (the one a
/// cancel put it in, the one its queue's timeout put it in) across the identifiers
/// `IdStringModel` (len 1..48) allows, including both of its length bounds.
#[tokio::test]
async fn stopping_a_placement_that_is_not_pending_names_the_rule_and_the_status() {
    let gamelift = GameLift::new();
    let queue = queue_with(&gamelift, "not-pending-queue", &[]).await;

    let rows: Vec<(&str, String, &str)> = vec![
        (
            "a placement already cancelled",
            "cancelled-placement".to_string(),
            "CANCELLED",
        ),
        (
            "a cancelled placement under the shortest id the model allows",
            "s".to_string(),
            "CANCELLED",
        ),
        (
            "a cancelled placement under the longest id the model allows",
            "s".repeat(48),
            "CANCELLED",
        ),
        (
            "a placement its queue timed out",
            "timed-out-placement".to_string(),
            "TIMED_OUT",
        ),
        (
            "a timed-out placement under a mixed-case id",
            "TimedOutPlacement".to_string(),
            "TIMED_OUT",
        ),
    ];

    for (label, placement_id, status) in &rows {
        let stored = placement_in_status(&gamelift, &queue, placement_id, status).await;

        let (http_status, body) = gamelift
            .call(
                "StopGameSessionPlacement",
                &json!({"PlacementId": placement_id}),
            )
            .await;
        let code = error_code(&body);
        assert_eq!(
            (http_status, code.as_str()),
            (400, "InvalidRequestException"),
            "case {label:?}: expected 400 InvalidRequestException, got {http_status} {code} with \
             body {body}"
        );
        let message = error_message(&body);
        let expected = format!(
            "Only reservations in PENDING state may be cancelled. Reservation {placement_id} in \
             {status} state"
        );
        assert_eq!(
            message, expected,
            "case {label:?}: expected Message {expected:?}, got {message:?}"
        );

        let after = describe_placement(&gamelift, placement_id).await;
        assert_eq!(
            after, stored,
            "case {label:?}: a refused stop must leave the placement in the status it ended in, \
             got {after}"
        );
    }
}

/// A placement's instants are reported in Unix time as milliseconds on every path that
/// reports a placement — the start, the stop and the describe — however fine the host clock
/// reads them.
///
/// The rows differ along which instants a placement carries: one the queue is still working
/// on (a start time only), one a cancel stamped an end time on, and one its queue's timeout
/// stamped an end time on.
#[tokio::test]
async fn placement_timestamps_are_reported_in_unix_milliseconds() {
    let gamelift = GameLift::new();
    let queue = queue_with(&gamelift, "timestamp-queue", &[]).await;

    // The start path: the response the request that queued the placement answered.
    for (label, placement_id) in [
        ("a bare queued placement", "timestamp-pending"),
        ("a placement to be cancelled", "timestamp-cancelled"),
        ("a placement to be timed out", "timestamp-timed-out"),
    ] {
        let started = gamelift
            .ok(
                "StartGameSessionPlacement",
                json!({
                    "PlacementId": placement_id,
                    "GameSessionQueueName": &queue,
                    "MaximumPlayerSessionCount": 4,
                }),
            )
            .await;
        let placement = started["GameSessionPlacement"].clone();
        assert!(
            placement["StartTime"].is_number(),
            "case {label:?}: a queued placement reports the instant it was queued, got {placement}"
        );
        assert_millisecond_timestamps(&format!("{label} (start)"), &placement);
        assert_millisecond_timestamps(
            &format!("{label} (describe)"),
            &describe_placement(&gamelift, placement_id).await,
        );
    }

    // The stop path, which stamps the end time the response then reports.
    let stopped = gamelift
        .ok(
            "StopGameSessionPlacement",
            json!({"PlacementId": "timestamp-cancelled"}),
        )
        .await;
    let cancelled = stopped["GameSessionPlacement"].clone();
    assert!(
        cancelled["EndTime"].is_number(),
        "a cancelled placement reports the instant it ended, got {cancelled}"
    );
    assert_millisecond_timestamps("a cancelled placement (stop)", &cancelled);
    assert_millisecond_timestamps(
        "a cancelled placement (describe)",
        &describe_placement(&gamelift, "timestamp-cancelled").await,
    );

    // The timeout the queue owes is stamped by the clock rather than by a call, and is
    // reported at the same precision.
    settle_past_every_queue_timeout(&gamelift);
    let timed_out = describe_placement(&gamelift, "timestamp-timed-out").await;
    assert_eq!(
        timed_out["Status"],
        json!("TIMED_OUT"),
        "the placement must have timed out, got {timed_out}"
    );
    assert!(
        timed_out["EndTime"].is_number(),
        "a timed-out placement reports the instant it ended, got {timed_out}"
    );
    assert_millisecond_timestamps("a timed-out placement (describe)", &timed_out);
}
