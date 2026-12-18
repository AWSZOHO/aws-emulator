// SPDX-License-Identifier: CC0-1.0

//! Player-gateway availability, over the wire: every modelled report of ONE game session
//! carries the availability of the fleet location that session is hosted in.
//!
//! `GameSession$PlayerGatewayStatus` and `GameSessionPlacement$PlayerGatewayStatus` are
//! both "the current status of player gateway" for that session, and both carry the note
//! "even if a fleet has PlayerGatewayMode configured as ENABLED, player gateway might not
//! be available in a specific location" — so the value is the one the hosting fleet
//! LOCATION carries (`LocationState$PlayerGatewayStatus`, which
//! `fleet_attributes::every_fleet_location_reports_whether_player_gateway_is_available_there`
//! pins), and every reader of the session reports that same value.
//!
//! The harness (`GameLift`, `REGION`, `ec2_fleet`, `gamelift_arn`,
//! `settle_due_transitions`) is the one `hosting_loop` already drives the production
//! dispatch path with.

use std::collections::HashMap;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_gamelift_gamelift::state::WORKFLOW_DELAY;

use crate::game_session_placements::{describe_placement, queue_with};
use crate::hosting_loop::{
    ec2_fleet, gamelift_arn, settle_due_transitions, GameLift, REGION,
};

/// Every `PlayerGatewayMode` a fleet can be created with, and the `PlayerGatewayStatus`
/// its locations report in consequence.
///
/// The modes are the modelled catalog (`smithy_query shape=PlayerGatewayMode`: DISABLED |
/// ENABLED | REQUIRED) plus a create that names none, so the rows span the whole enum
/// rather than one example.
const MODE_ROWS: [(Option<&str>, &str); 4] = [
    (None, "DISABLED"),
    (Some("DISABLED"), "DISABLED"),
    (Some("ENABLED"), "ENABLED"),
    (Some("REQUIRED"), "ENABLED"),
];

/// A remote location added to the fleet after it was created, so a session hosted outside
/// the fleet's home Region is covered too. `LocationStringModel` is "expressed as an
/// Amazon Web Services Region code such as `us-west-2`" (`smithy_query shape=GameSession`
/// member `Location`), and this is a Region other than [`REGION`].
const REMOTE_LOCATION: &str = "us-east-1";

/// Hand the service's clock the instant every change the hosting workflows owe is due at,
/// `spans` workflow spans from now: `tick` is what materialises a change the clock has made
/// due, so a test drives it forward instead of waiting for the span to pass.
fn advance_clock(gamelift: &GameLift, spans: u32) {
    gamelift
        .state()
        .lock()
        .tick(SystemTime::now() + WORKFLOW_DELAY * spans);
}

/// The `PlayerGatewayStatus` the response member `value` reports, or `null` when it
/// carries none.
fn gateway_status(value: &Value) -> Value {
    value["PlayerGatewayStatus"].clone()
}

/// Create a fleet whose `PlayerGatewayMode` is `mode`, live and deploying to both
/// [`REGION`] and [`REMOTE_LOCATION`], and answer its `FleetId` together with the
/// `PlayerGatewayStatus` each of its locations reports — "the current status of player
/// gateway in this location for this fleet", as the create and the location add stated it.
async fn fleet_with_mode(
    gamelift: &GameLift,
    mode: Option<&str>,
) -> (String, HashMap<String, Value>) {
    let mut request = ec2_fleet("player-gateway-sessions");
    if let Some(mode) = mode {
        request["PlayerGatewayMode"] = json!(mode);
    }
    let created = gamelift.ok("CreateFleet", request).await;
    let fleet_id = created["FleetAttributes"]["FleetId"]
        .as_str()
        .expect("CreateFleet must report a FleetId")
        .to_string();
    // "The target fleet must be in ACTIVE status" before it can host a session, and a
    // location added to it is prepared on its own clock.
    settle_due_transitions(gamelift);
    let added = gamelift
        .ok(
            "CreateFleetLocations",
            json!({"FleetId": &fleet_id, "Locations": [{"Location": REMOTE_LOCATION}]}),
        )
        .await;
    settle_due_transitions(gamelift);

    // "If successful, this operation returns [...] the list of added locations with their
    // status", and the create's own list "includes an entry for the fleet's home Region".
    let mut reported = HashMap::new();
    for states in [&created["LocationStates"], &added["LocationStates"]] {
        for state in states.as_array().cloned().unwrap_or_default() {
            let location = state["Location"]
                .as_str()
                .expect("a reported location state names its location")
                .to_string();
            reported.insert(location, gateway_status(&state));
        }
    }
    (fleet_id, reported)
}

/// Every read and every write of a game session reports whether player gateway is
/// available where that session is hosted — the status its fleet location carries — so a
/// client that reads it to choose a connection path gets the same answer from each.
///
/// The rows span the modelled `PlayerGatewayMode` catalog ([`MODE_ROWS`]) and, within each
/// row, both the fleet's home Region and a location added to the fleet afterwards.
#[tokio::test]
async fn every_reading_of_a_game_session_reports_player_gateway_availability_at_its_location() {
    for (mode, expected) in MODE_ROWS {
        let mode_label = mode.unwrap_or("<no mode named>");
        let gamelift = GameLift::new();
        let (fleet_id, location_status) = fleet_with_mode(&gamelift, mode).await;

        for location in [REGION, REMOTE_LOCATION] {
            let label = format!("mode {mode_label:?} at location {location:?}");

            // The location's own state is the reading every report of a session hosted
            // there must agree with.
            assert_eq!(
                location_status.get(location),
                Some(&json!(expected)),
                "case {label}: expected the fleet location to report {expected}, got \
                 {location_status:?}"
            );

            let created = gamelift
                .ok(
                    "CreateGameSession",
                    json!({
                        "FleetId": &fleet_id,
                        "MaximumPlayerSessionCount": 4,
                        "Location": location,
                    }),
                )
                .await["GameSession"]
                .clone();
            let game_session_id = created["GameSessionId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {label}: CreateGameSession must report a GameSessionId, got {created}")
                })
                .to_string();
            // A search reports the sessions a fleet is running, so the session has to be
            // running before it can be read back that way.
            settle_due_transitions(&gamelift);

            let described = gamelift
                .ok(
                    "DescribeGameSessions",
                    json!({"GameSessionId": &game_session_id}),
                )
                .await["GameSessions"][0]
                .clone();
            let searched = gamelift
                .ok(
                    "SearchGameSessions",
                    json!({"FleetId": &fleet_id, "Location": location}),
                )
                .await["GameSessions"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .find(|session| session["GameSessionId"] == json!(&game_session_id))
                .unwrap_or_else(|| {
                    panic!("case {label}: a search of the fleet must report the session it hosts")
                });
            let updated = gamelift
                .ok(
                    "UpdateGameSession",
                    json!({"GameSessionId": &game_session_id, "Name": "renamed"}),
                )
                .await["GameSession"]
                .clone();
            let terminated = gamelift
                .ok(
                    "TerminateGameSession",
                    json!({
                        "GameSessionId": &game_session_id,
                        "TerminationMode": "FORCE_TERMINATE",
                    }),
                )
                .await["GameSession"]
                .clone();

            for (reader, session) in [
                ("CreateGameSession", &created),
                ("DescribeGameSessions", &described),
                ("SearchGameSessions", &searched),
                ("UpdateGameSession", &updated),
                ("TerminateGameSession", &terminated),
            ] {
                assert_eq!(
                    gateway_status(session),
                    json!(expected),
                    "case {label}: {reader} must report PlayerGatewayStatus {expected}, got \
                     {session}"
                );
            }
        }
    }
}

/// A game session placement reports the same availability as the session it started: none
/// while the queue is still working on it — "if the game session placement status is
/// PENDING, the properties for game session ID/ARN, region, IP address/DNS, and port
/// aren't final" — and the hosting location's status once it is FULFILLED.
#[tokio::test]
async fn a_fulfilled_placement_reports_the_availability_of_the_session_it_started() {
    for (mode, expected) in MODE_ROWS {
        let mode_label = mode.unwrap_or("<no mode named>");
        let gamelift = GameLift::new();
        let (fleet_id, location_status) = fleet_with_mode(&gamelift, mode).await;
        let queue = queue_with(
            &gamelift,
            "player-gateway-queue",
            &[gamelift_arn(&format!("fleet/{fleet_id}"))],
        )
        .await;

        let placement_id = "player-gateway-placement";
        let started = gamelift
            .ok(
                "StartGameSessionPlacement",
                json!({
                    "PlacementId": placement_id,
                    "GameSessionQueueName": &queue,
                    "MaximumPlayerSessionCount": 4,
                }),
            )
            .await["GameSessionPlacement"]
            .clone();
        assert!(
            gateway_status(&started).is_null(),
            "case mode {mode_label:?}: a PENDING placement has no session to report player \
             gateway for, got {started}"
        );

        // The queue's attempt and the session's own activation are each one span away, and
        // each is materialised by the tick that finds it due: look again until the placement
        // has been carried through both rather than waiting for the spans to pass.
        let mut placement = started;
        for spans in 1..=8 {
            if placement["Status"] == json!("FULFILLED") {
                break;
            }
            advance_clock(&gamelift, spans * 4);
            placement = describe_placement(&gamelift, placement_id).await;
        }
        assert_eq!(
            placement["Status"],
            json!("FULFILLED"),
            "case mode {mode_label:?}: the placement must be fulfilled on the fleet that can host \
             it, got {placement}"
        );
        assert_eq!(
            gateway_status(&placement),
            json!(expected),
            "case mode {mode_label:?}: a fulfilled placement must report PlayerGatewayStatus \
             {expected}, got {placement}"
        );

        // And the session the placement started reports exactly the same value: the two
        // readings are one state.
        let game_session_id = placement["GameSessionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case mode {mode_label:?}: a fulfilled placement reports its game session, got {placement}")
            })
            .to_string();
        let described = gamelift
            .ok(
                "DescribeGameSessions",
                json!({"GameSessionId": &game_session_id}),
            )
            .await["GameSessions"][0]
            .clone();
        assert_eq!(
            gateway_status(&described),
            gateway_status(&placement),
            "case mode {mode_label:?}: the placement and the session it started must agree, got \
             {described} and {placement}"
        );
        // Both report the availability of the location the session was placed in, which is
        // the one that location's own state carries.
        let session_location = described["Location"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case mode {mode_label:?}: a game session reports its location, got {described}")
            })
            .to_string();
        assert_eq!(
            location_status.get(&session_location),
            Some(&gateway_status(&placement)),
            "case mode {mode_label:?}: the placement must report what location \
             {session_location:?} carries, got {location_status:?} and {placement}"
        );
    }
}
