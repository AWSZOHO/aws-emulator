// SPDX-License-Identifier: CC0-1.0

//! How the service WORDS the refusal of a request that does not name exactly one of a set
//! of mutually exclusive identifier members, over the wire.
//!
//! Several operations take a target that can be named in more than one way and in only one
//! way at a time: `DescribeGameSessions` chooses between a game session, an alias and a
//! fleet, while `CreateGameSession` and `SearchGameSessions` choose between an alias and a
//! fleet. Whichever of them is called, and whichever way the arity is wrong (none of the
//! alternatives, two of them, or all of them), the refusal is HTTP 400
//! `InvalidRequestException` carrying one fixed sentence: the opening "Request must contain
//! one and only one of ", the alternatives by their modelled member names in the order the
//! service lists them, the last preceded by "& ", and a terminating period. No part of the
//! sentence comes from the request — neither the members it did supply nor their values —
//! so the same operation refuses every wrong arity with the same text.
//!
//! The harness (`GameLift`, `create_fleet`, `ec2_fleet`) is the one `hosting_loop` drives
//! the production dispatch path with.

use serde_json::{json, Value};

use super::hosting_loop::{
    create_fleet, ec2_fleet, error_code, error_message, settle_due_transitions, GameLift,
};

/// The sentence `DescribeGameSessions` refuses a wrong selector arity with: its three
/// modelled selectors (`smithy_query operation=DescribeGameSessions`: GameSessionId,
/// AliasId, FleetId), the last conjoined, the sentence terminated.
const THREE_SELECTOR_REFUSAL: &str =
    "Request must contain one and only one of GameSessionId, AliasId, & FleetId.";

/// The same sentence for the operations whose target is ONE fleet, named either way
/// (`smithy_query operation=CreateGameSession,SearchGameSessions`: AliasId, FleetId).
const TWO_SELECTOR_REFUSAL: &str = "Request must contain one and only one of AliasId & FleetId.";

/// One refused request: which operation it reaches, which selectors it names, and the
/// sentence the service answers it with.
struct Case {
    label: &'static str,
    operation: &'static str,
    /// The request, with `<fleet>`, `<alias>` and `<session>` standing for the stored
    /// resources this suite creates.
    request: Value,
    expected: &'static str,
}

/// Fill the placeholders of a case's request with the stored resources' identifiers.
fn resolve(request: &Value, fleet_id: &str, alias_id: &str, game_session_id: &str) -> Value {
    let mut resolved = request.clone();
    let members = resolved
        .as_object_mut()
        .unwrap_or_else(|| panic!("a case's request is an object, got {request}"));
    for value in members.values_mut() {
        if let Some(text) = value.as_str() {
            *value = match text {
                "<fleet>" => json!(fleet_id),
                "<alias>" => json!(alias_id),
                "<session>" => json!(game_session_id),
                other => json!(other),
            };
        }
    }
    resolved
}

/// Every operation that chooses between mutually exclusive selectors refuses a request
/// naming the wrong number of them with the one fixed sentence naming its alternatives.
///
/// The rows differ along what the rule generalises over: which operation was called, how
/// many of its alternatives the request names (none, two, all three), WHICH of them it
/// names, and whether the identifiers it does carry name stored resources or absent ones —
/// none of which changes the sentence, because none of it comes from the request. A row
/// also carries members that are not selectors at all (a location, a status filter, a
/// search expression, the required player count), so the refusal is about the selector
/// arity and nothing else.
#[tokio::test]
async fn a_wrong_selector_arity_is_refused_with_the_one_fixed_sentence() {
    let gamelift = GameLift::new();
    let fleet_id = create_fleet(&gamelift, ec2_fleet("selector-wording")).await;
    // A game session can only be placed on an ACTIVE fleet.
    settle_due_transitions(&gamelift);
    let created = gamelift
        .ok(
            "CreateGameSession",
            json!({"FleetId": &fleet_id, "MaximumPlayerSessionCount": 2}),
        )
        .await;
    let game_session_id = created["GameSession"]["GameSessionId"]
        .as_str()
        .expect("CreateGameSession must report a GameSessionId")
        .to_string();
    let alias = gamelift
        .ok(
            "CreateAlias",
            json!({
                "Name": "selector-wording-alias",
                "RoutingStrategy": {"Type": "SIMPLE", "FleetId": &fleet_id},
            }),
        )
        .await;
    let alias_id = alias["Alias"]["AliasId"]
        .as_str()
        .expect("CreateAlias must report an AliasId")
        .to_string();

    let cases = [
        Case {
            label: "describe with no selector at all",
            operation: "DescribeGameSessions",
            request: json!({}),
            expected: THREE_SELECTOR_REFUSAL,
        },
        Case {
            label: "describe with a fleet and a session",
            operation: "DescribeGameSessions",
            request: json!({"FleetId": "<fleet>", "GameSessionId": "<session>"}),
            expected: THREE_SELECTOR_REFUSAL,
        },
        Case {
            label: "describe with an alias and a session",
            operation: "DescribeGameSessions",
            request: json!({"AliasId": "<alias>", "GameSessionId": "<session>"}),
            expected: THREE_SELECTOR_REFUSAL,
        },
        Case {
            label: "describe with all three, none of which is stored",
            operation: "DescribeGameSessions",
            request: json!({
                "FleetId": "fleet-not-stored",
                "AliasId": "alias-not-stored",
                "GameSessionId": "gamesession-not-stored",
            }),
            expected: THREE_SELECTOR_REFUSAL,
        },
        Case {
            label: "describe with no selector, but a location and a status filter",
            operation: "DescribeGameSessions",
            request: json!({"Location": "us-west-2", "StatusFilter": "ACTIVE"}),
            expected: THREE_SELECTOR_REFUSAL,
        },
        Case {
            label: "search with no selector, but a filter expression",
            operation: "SearchGameSessions",
            request: json!({"FilterExpression": "gameSessionName = 'beta'"}),
            expected: TWO_SELECTOR_REFUSAL,
        },
        Case {
            label: "search with a fleet and an alias",
            operation: "SearchGameSessions",
            request: json!({"FleetId": "<fleet>", "AliasId": "<alias>"}),
            expected: TWO_SELECTOR_REFUSAL,
        },
        Case {
            label: "create a session naming neither a fleet nor an alias",
            operation: "CreateGameSession",
            request: json!({"MaximumPlayerSessionCount": 2}),
            expected: TWO_SELECTOR_REFUSAL,
        },
        Case {
            label: "create a session naming both, the alias absent",
            operation: "CreateGameSession",
            request: json!({
                "FleetId": "<fleet>",
                "AliasId": "alias-not-stored",
                "MaximumPlayerSessionCount": 2,
            }),
            expected: TWO_SELECTOR_REFUSAL,
        },
    ];

    for case in &cases {
        let request = resolve(&case.request, &fleet_id, &alias_id, &game_session_id);
        let (status, body) = gamelift.call(case.operation, &request).await;
        let code = error_code(&body);
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidRequestException"),
            "case {:?}: expected 400 InvalidRequestException, got {status} {code} with body {body}",
            case.label
        );
        let message = error_message(&body);
        assert_eq!(
            message,
            case.expected,
            "case {:?}: expected Message {:?}, got {message:?}",
            case.label,
            case.expected
        );
    }

    // The sentence carries nothing from the request, so the stored resources it named are
    // untouched and still serve a request that names exactly one selector.
    let reported = gamelift
        .ok("DescribeGameSessions", json!({"FleetId": &fleet_id}))
        .await;
    assert_eq!(
        reported["GameSessions"][0]["GameSessionId"],
        json!(&game_session_id),
        "the refused requests must leave the stored session readable, got {reported}"
    );
}
