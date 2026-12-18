// SPDX-License-Identifier: CC0-1.0

//! What an operation that names ONE game session by `GameSessionId` does, over the wire:
//!
//! * an identifier no stored session answers to is REFUSED with `NotFoundException`, whichever
//!   operation named it — a reporting one included — rather than reported as an empty page;
//! * `UpdateGameSession` writes the mutable properties the request supplies onto the stored
//!   session, leaves the ones it omits alone, and a later read serves the same record;
//! * `TerminateGameSession` ends the session it names: `TERMINATING` at once, then
//!   `TERMINATED` with the status reason the termination mode names once the clock has
//!   stopped the server process.
//!
//! The harness (`GameLift`, `gamelift_arn`, `create_fleet`, `ec2_fleet`) is the one
//! `hosting_loop` drives the production dispatch path with.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::hosting_loop::{
    create_fleet, ec2_fleet, error_code, error_message, gamelift_arn, settle_due_transitions,
    GameLift,
};

/// The `PlayerSessionCreationPolicy` values the model declares
/// (`smithy_query shape=PlayerSessionCreationPolicy`).
const PLAYER_SESSION_CREATION_POLICIES: [&str; 2] = ["ACCEPT_ALL", "DENY_ALL"];

/// The `ProtectionPolicy` values the model declares
/// (`smithy_query shape=ProtectionPolicy`).
const PROTECTION_POLICIES: [&str; 2] = ["NoProtection", "FullProtection"];

/// "The maximum number of players per game session is 200. It is not adjustable"
/// (`CreatePlayerSession`'s own doc); the model bounds `MaximumPlayerSessionCount` only
/// below (`WholeNumber`, range 0..).
const MAX_PLAYERS_PER_GAME_SESSION: i32 = 200;

/// How long a poll for a change the service owes its own clock waits before giving up.
/// Generous on purpose: nothing here asserts how long a transition took.
const POLL_DEADLINE: Duration = Duration::from_secs(30);

/// A fleet that is ACTIVE and can host sessions, with its `FleetId`.
async fn active_fleet(gamelift: &GameLift, name: &str) -> String {
    let fleet_id = create_fleet(gamelift, ec2_fleet(name)).await;
    settle_due_transitions(gamelift);
    fleet_id
}

/// Create one game session on `fleet_id` and return its `GameSessionId`, with the session
/// already running.
async fn running_session(gamelift: &GameLift, fleet_id: &str, request: Value) -> String {
    let mut body = request;
    body["FleetId"] = json!(fleet_id);
    let created = gamelift.ok("CreateGameSession", body).await;
    let game_session_id = created["GameSession"]["GameSessionId"]
        .as_str()
        .expect("CreateGameSession must report a GameSessionId")
        .to_string();
    settle_due_transitions(gamelift);
    game_session_id
}

/// The one stored session a `DescribeGameSessions` by id reports.
async fn described(gamelift: &GameLift, game_session_id: &str) -> Value {
    let reported = gamelift
        .ok(
            "DescribeGameSessions",
            json!({"GameSessionId": game_session_id}),
        )
        .await;
    reported["GameSessions"][0].clone()
}

/// Every operation that names ONE game session refuses an identifier no stored session
/// answers to with `NotFoundException` and the one message template — the identifier the
/// CALLER supplied, verbatim.
///
/// The rows differ along what the rule generalises over: which operation named the session,
/// the ARN form of the identifier (home Region and remote location), whether the fleet in it
/// is a stored one, and an identifier that is not an ARN at all (the modelled
/// `ArnStringModel` pattern `^[a-zA-Z0-9:/-]+$` admits it).
#[tokio::test]
async fn naming_a_game_session_that_does_not_exist_is_refused_as_not_found() {
    let gamelift = GameLift::new();
    let fleet_id = active_fleet(&gamelift, "absent-session-lookup").await;
    // A stored, running session, so the refusals below are about the identifier and not
    // about an empty store.
    let stored = running_session(
        &gamelift,
        &fleet_id,
        json!({"MaximumPlayerSessionCount": 4}),
    )
    .await;

    // Each absent identifier is well formed against the modelled pattern and names no
    // stored session.
    let absent: Vec<(&str, String)> = vec![
        (
            "the home-Region ARN form on the stored fleet",
            gamelift_arn(&format!("gamesession/{fleet_id}/gsess-absent-1")),
        ),
        (
            "the remote-location ARN form on the stored fleet",
            gamelift_arn(&format!("gamesession/{fleet_id}/eu-west-1/gsess-absent-2")),
        ),
        (
            "an ARN naming a fleet nothing stored",
            gamelift_arn("gamesession/fleet-absent/gsess-absent-3"),
        ),
        (
            "an identifier that is not an ARN",
            "gsess-absent-4".to_string(),
        ),
    ];

    // Each operation that selects ONE session by id, with the request it needs beside the
    // identifier.
    let operations: [(&str, Value); 4] = [
        ("DescribeGameSessions", json!({})),
        (
            "UpdateGameSession",
            json!({"MaximumPlayerSessionCount": 6, "ProtectionPolicy": "FullProtection"}),
        ),
        (
            "TerminateGameSession",
            json!({"TerminationMode": "FORCE_TERMINATE"}),
        ),
        ("CreatePlayerSession", json!({"PlayerId": "player-1"})),
    ];

    for (form, game_session_id) in &absent {
        for (operation, extra) in &operations {
            let mut request = extra.clone();
            request["GameSessionId"] = json!(game_session_id);
            let case = format!("{operation} on {form}");
            let (status, body) = gamelift.call(operation, &request).await;
            let code = error_code(&body);
            assert_eq!(
                (status, code.as_str()),
                (400, "NotFoundException"),
                "case {case:?}: expected 400 NotFoundException, got {status} {code} with body \
                 {body}"
            );
            let message = error_message(&body);
            let expected = format!("GameSession {game_session_id} does not exist");
            assert_eq!(
                message, expected,
                "case {case:?}: expected Message {expected:?}, got {message:?}"
            );
        }
    }

    // None of those refusals touched the session that IS there, nor invented one: the stored
    // session still reads back ACTIVE, and the store still holds exactly it.
    let reported = gamelift
        .ok("DescribeGameSessions", json!({"FleetId": &fleet_id}))
        .await;
    let sessions = reported["GameSessions"]
        .as_array()
        .unwrap_or_else(|| panic!("GameSessions must be a list, got {reported}"));
    assert_eq!(
        sessions.len(),
        1,
        "the refused requests must leave the one stored session, got {reported}"
    );
    assert_eq!(
        (
            sessions[0]["GameSessionId"].clone(),
            sessions[0]["Status"].clone()
        ),
        (json!(&stored), json!("ACTIVE")),
        "the stored session must survive the refused requests, got {reported}"
    );
}

/// A request that does not name exactly ONE selector — none of the three, or more than one
/// — is refused with `InvalidRequestException` and the fixed sentence naming the three
/// alternatives.
#[tokio::test]
async fn describing_game_sessions_takes_exactly_one_selector() {
    let gamelift = GameLift::new();
    let fleet_id = active_fleet(&gamelift, "selector-arity").await;
    let game_session_id = running_session(
        &gamelift,
        &fleet_id,
        json!({"MaximumPlayerSessionCount": 2}),
    )
    .await;
    let alias = gamelift
        .ok(
            "CreateAlias",
            json!({
                "Name": "selector-alias",
                "RoutingStrategy": {"Type": "SIMPLE", "FleetId": &fleet_id},
            }),
        )
        .await;
    let alias_id = alias["Alias"]["AliasId"]
        .as_str()
        .expect("CreateAlias must report an AliasId")
        .to_string();

    const ONE_SELECTOR: &str = "Request must contain one and only one of GameSessionId, AliasId, \
                                & FleetId.";

    let cases: Vec<(&str, Value)> = vec![
        ("no selector at all", json!({})),
        (
            "a fleet and a game session together",
            json!({"FleetId": &fleet_id, "GameSessionId": &game_session_id}),
        ),
        (
            "a fleet and an alias together",
            json!({"FleetId": &fleet_id, "AliasId": &alias_id}),
        ),
        (
            "an alias and a game session together",
            json!({"AliasId": &alias_id, "GameSessionId": &game_session_id}),
        ),
        (
            "all three together",
            json!({
                "FleetId": &fleet_id,
                "AliasId": &alias_id,
                "GameSessionId": &game_session_id,
            }),
        ),
        (
            "no selector, but a location and a status filter",
            json!({"Location": "us-west-2", "StatusFilter": "ACTIVE"}),
        ),
    ];

    for (case, request) in &cases {
        let (status, body) = gamelift.call("DescribeGameSessions", request).await;
        let code = error_code(&body);
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidRequestException"),
            "case {case:?}: expected 400 InvalidRequestException, got {status} {code} with body \
             {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, ONE_SELECTOR,
            "case {case:?}: expected Message {ONE_SELECTOR:?}, got {message:?}"
        );
    }

    // Each selector ON ITS OWN still reports the stored session, so the refusals above are
    // about the arity and not about the selectors themselves.
    for (case, request) in [
        ("the fleet alone", json!({"FleetId": &fleet_id})),
        ("the alias alone", json!({"AliasId": &alias_id})),
        ("the session alone", json!({"GameSessionId": &game_session_id})),
    ] {
        let reported = gamelift.ok("DescribeGameSessions", request).await;
        assert_eq!(
            reported["GameSessions"][0]["GameSessionId"],
            json!(&game_session_id),
            "case {case:?}: one selector must report the stored session, got {reported}"
        );
    }
}

/// `UpdateGameSession` writes the mutable properties the request supplies onto the stored
/// session and leaves every property it omits where it was; the response is the stored
/// record, which a later `DescribeGameSessions` serves again.
///
/// The rows differ along what the rule generalises over: which member the request supplies,
/// how many it supplies at once, the modelled values of each enumerated member, the bounds of
/// the player count, and whether a supplied game property adds a key or modifies one the
/// session already carries ("this action adds new properties and modifies existing
/// properties. There is no way to delete properties").
#[tokio::test]
async fn updating_a_game_session_writes_the_supplied_properties_only() {
    struct Case {
        label: &'static str,
        /// The update request, beside the session id.
        update: Value,
        /// The members the stored session must carry afterwards.
        expected: Value,
        /// The protection policy the stored session must carry afterwards: a per-session
        /// value the modelled `GameSession` has no member for, so it is read from the store
        /// the way `DescribeGameSessionDetails` will report it. A session starts out with
        /// the policy its fleet hands new sessions, which for this fleet is the documented
        /// default.
        protection: &'static str,
    }

    let cases = [
        Case {
            label: "a new name only",
            update: json!({"Name": "renamed-session"}),
            expected: json!({
                "Name": "renamed-session",
                "MaximumPlayerSessionCount": 4,
                "PlayerSessionCreationPolicy": PLAYER_SESSION_CREATION_POLICIES[0],
                "GameProperties": [{"Key": "difficulty", "Value": "novice"}],
            }),
            protection: PROTECTION_POLICIES[0],
        },
        Case {
            label: "the player cap at the documented maximum",
            update: json!({"MaximumPlayerSessionCount": MAX_PLAYERS_PER_GAME_SESSION}),
            expected: json!({
                "Name": "update-target",
                "MaximumPlayerSessionCount": MAX_PLAYERS_PER_GAME_SESSION,
                "PlayerSessionCreationPolicy": PLAYER_SESSION_CREATION_POLICIES[0],
                "GameProperties": [{"Key": "difficulty", "Value": "novice"}],
            }),
            protection: PROTECTION_POLICIES[0],
        },
        Case {
            label: "the player cap at the modelled minimum",
            update: json!({"MaximumPlayerSessionCount": 0}),
            expected: json!({
                "Name": "update-target",
                "MaximumPlayerSessionCount": 0,
                "PlayerSessionCreationPolicy": PLAYER_SESSION_CREATION_POLICIES[0],
                "GameProperties": [{"Key": "difficulty", "Value": "novice"}],
            }),
            protection: PROTECTION_POLICIES[0],
        },
        Case {
            label: "closing the session to new players",
            update: json!({"PlayerSessionCreationPolicy": PLAYER_SESSION_CREATION_POLICIES[1]}),
            expected: json!({
                "Name": "update-target",
                "MaximumPlayerSessionCount": 4,
                "PlayerSessionCreationPolicy": PLAYER_SESSION_CREATION_POLICIES[1],
                "GameProperties": [{"Key": "difficulty", "Value": "novice"}],
            }),
            protection: PROTECTION_POLICIES[0],
        },
        Case {
            label: "a protection policy, which the modelled GameSession has no member for",
            update: json!({"ProtectionPolicy": PROTECTION_POLICIES[1]}),
            expected: json!({
                "Name": "update-target",
                "MaximumPlayerSessionCount": 4,
                "PlayerSessionCreationPolicy": PLAYER_SESSION_CREATION_POLICIES[0],
                "GameProperties": [{"Key": "difficulty", "Value": "novice"}],
            }),
            protection: PROTECTION_POLICIES[1],
        },
        Case {
            label: "a game property that modifies the one the session carries",
            update: json!({"GameProperties": [{"Key": "difficulty", "Value": "expert"}]}),
            expected: json!({
                "Name": "update-target",
                "MaximumPlayerSessionCount": 4,
                "PlayerSessionCreationPolicy": PLAYER_SESSION_CREATION_POLICIES[0],
                "GameProperties": [{"Key": "difficulty", "Value": "expert"}],
            }),
            protection: PROTECTION_POLICIES[0],
        },
        Case {
            label: "a game property that adds a key, keeping the one already there",
            update: json!({"GameProperties": [{"Key": "map", "Value": "dunes"}]}),
            expected: json!({
                "Name": "update-target",
                "MaximumPlayerSessionCount": 4,
                "PlayerSessionCreationPolicy": PLAYER_SESSION_CREATION_POLICIES[0],
                "GameProperties": [
                    {"Key": "difficulty", "Value": "novice"},
                    {"Key": "map", "Value": "dunes"},
                ],
            }),
            protection: PROTECTION_POLICIES[0],
        },
        Case {
            label: "every mutable member at once",
            update: json!({
                "Name": "fully-updated",
                "MaximumPlayerSessionCount": 12,
                "PlayerSessionCreationPolicy": PLAYER_SESSION_CREATION_POLICIES[1],
                "ProtectionPolicy": PROTECTION_POLICIES[0],
                "GameProperties": [
                    {"Key": "difficulty", "Value": "expert"},
                    {"Key": "map", "Value": "canyon"},
                ],
            }),
            expected: json!({
                "Name": "fully-updated",
                "MaximumPlayerSessionCount": 12,
                "PlayerSessionCreationPolicy": PLAYER_SESSION_CREATION_POLICIES[1],
                "GameProperties": [
                    {"Key": "difficulty", "Value": "expert"},
                    {"Key": "map", "Value": "canyon"},
                ],
            }),
            protection: PROTECTION_POLICIES[0],
        },
        Case {
            label: "a request that supplies nothing to change",
            update: json!({}),
            expected: json!({
                "Name": "update-target",
                "MaximumPlayerSessionCount": 4,
                "PlayerSessionCreationPolicy": PLAYER_SESSION_CREATION_POLICIES[0],
                "GameProperties": [{"Key": "difficulty", "Value": "novice"}],
            }),
            protection: PROTECTION_POLICIES[0],
        },
    ];

    let gamelift = GameLift::new();
    let fleet_id = active_fleet(&gamelift, "session-updates").await;

    for case in &cases {
        let label = case.label;
        // Each row updates its OWN session, created with the same properties, so the rows
        // cannot see each other's writes.
        let game_session_id = running_session(
            &gamelift,
            &fleet_id,
            json!({
                "Name": "update-target",
                "MaximumPlayerSessionCount": 4,
                "GameProperties": [{"Key": "difficulty", "Value": "novice"}],
            }),
        )
        .await;

        let mut request = case.update.clone();
        request["GameSessionId"] = json!(&game_session_id);
        let updated = gamelift.ok("UpdateGameSession", request).await["GameSession"].clone();

        // The response is the stored record, and a later read serves the same one.
        let read_back = described(&gamelift, &game_session_id).await;
        assert_eq!(
            read_back, updated,
            "case {label:?}: a later describe must report what the update reported, got \
             {read_back}"
        );
        for (member, value) in case
            .expected
            .as_object()
            .expect("the expectation is an object")
        {
            assert_eq!(
                &updated[member], value,
                "case {label:?}: expected {member} {value}, got {}",
                updated[member]
            );
        }
        // The members an update never carries are the session's own identity, which no row
        // may change.
        assert_eq!(
            (updated["GameSessionId"].clone(), updated["Status"].clone()),
            (json!(&game_session_id), json!("ACTIVE")),
            "case {label:?}: an update must not change the session's identity or status, got \
             {updated}"
        );
        // The protection policy the update left on the stored session.
        let stored_protection = gamelift
            .state()
            .lock()
            .game_sessions
            .get(&game_session_id)
            .map(|session| session.protection_policy.clone())
            .unwrap_or_else(|| panic!("case {label:?}: the store must hold the session"));
        assert_eq!(
            stored_protection, case.protection,
            "case {label:?}: expected the stored ProtectionPolicy {:?}, got {stored_protection:?}",
            case.protection
        );
    }
}

/// A player cap past the documented maximum is refused with `InvalidRequestException`, and
/// nothing is written: the session keeps the cap it had.
#[tokio::test]
async fn updating_a_game_session_refuses_a_player_cap_past_the_maximum() {
    let gamelift = GameLift::new();
    let fleet_id = active_fleet(&gamelift, "session-update-bounds").await;
    let game_session_id = running_session(
        &gamelift,
        &fleet_id,
        json!({"Name": "capped", "MaximumPlayerSessionCount": 4}),
    )
    .await;

    // The published bound, and one past it; the modelled minimum and the bound itself are
    // accepted (see the table above).
    for maximum in [
        MAX_PLAYERS_PER_GAME_SESSION + 1,
        MAX_PLAYERS_PER_GAME_SESSION * 2,
    ] {
        let (status, body) = gamelift
            .call(
                "UpdateGameSession",
                &json!({
                    "GameSessionId": &game_session_id,
                    "MaximumPlayerSessionCount": maximum,
                }),
            )
            .await;
        let code = error_code(&body);
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidRequestException"),
            "case {maximum} players: expected 400 InvalidRequestException, got {status} {code} \
             with body {body}"
        );
    }

    let read_back = described(&gamelift, &game_session_id).await;
    assert_eq!(
        read_back["MaximumPlayerSessionCount"],
        json!(4),
        "a refused update must leave the stored player cap alone, got {read_back}"
    );
}

/// `TerminateGameSession` ends the session it names: the call leaves it `TERMINATING`, and
/// the clock then carries it to `TERMINATED` with the status reason that names the
/// termination mode used and the instant it ended.
///
/// The rows are the two modelled termination modes, each with the status reason its own doc
/// gives it.
#[tokio::test]
async fn terminating_a_game_session_ends_it_with_the_reason_its_mode_names() {
    let cases: [(&str, &str); 2] = [
        ("TRIGGER_ON_PROCESS_TERMINATE", "TRIGGERED_ON_PROCESS_TERMINATE"),
        ("FORCE_TERMINATE", "FORCE_TERMINATED"),
    ];

    let gamelift = GameLift::new();
    let fleet_id = active_fleet(&gamelift, "session-termination").await;

    for (mode, expected_reason) in cases {
        let game_session_id = running_session(
            &gamelift,
            &fleet_id,
            json!({"Name": mode, "MaximumPlayerSessionCount": 2}),
        )
        .await;

        let terminated = gamelift
            .ok(
                "TerminateGameSession",
                json!({"GameSessionId": &game_session_id, "TerminationMode": mode}),
            )
            .await["GameSession"]
            .clone();
        // "During this activity, the game session status is changed to TERMINATING": a
        // caller reading straight after the call still sees that status, and the reason the
        // termination will leave on the session is not reported until it has ended.
        assert_eq!(
            terminated["Status"],
            json!("TERMINATING"),
            "case {mode:?}: a terminated session is TERMINATING first, got {terminated}"
        );
        assert_eq!(
            terminated["StatusReason"],
            Value::Null,
            "case {mode:?}: a session that is still ending carries no StatusReason, got \
             {terminated}"
        );

        // A second termination has nothing in progress to end.
        let (status, body) = gamelift
            .call(
                "TerminateGameSession",
                &json!({"GameSessionId": &game_session_id, "TerminationMode": mode}),
            )
            .await;
        let code = error_code(&body);
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidGameSessionStatusException"),
            "case {mode:?}: terminating a session that is already ending must be refused, got \
             {status} {code} with body {body}"
        );

        // The clock stops the server process, and the ended session reports when it ended.
        // The wait is for the CONDITION the service owes, never for a span.
        let deadline = Instant::now() + POLL_DEADLINE;
        let ended = loop {
            settle_due_transitions(&gamelift);
            let read_back = described(&gamelift, &game_session_id).await;
            if read_back["Status"] == json!("TERMINATED") {
                break read_back;
            }
            assert!(
                Instant::now() < deadline,
                "case {mode:?}: the session must reach TERMINATED, got {read_back}"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        assert_eq!(
            ended["StatusReason"],
            json!(expected_reason),
            "case {mode:?}: an ended session reports the reason it ended for, got {ended}"
        );
        assert!(
            ended["TerminationTime"].is_number(),
            "case {mode:?}: an ended session carries a TerminationTime, got {ended}"
        );
        // Reading it again changes nothing.
        let again = described(&gamelift, &game_session_id).await;
        assert_eq!(
            again, ended,
            "case {mode:?}: reading an ended session must not change it, got {again}"
        );
    }
}
