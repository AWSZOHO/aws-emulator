// SPDX-License-Identifier: CC0-1.0

//! What `StartMatchBackfill` does with a game session identifier, and what teardown of the
//! matchmaking resources then answers, over the wire.
//!
//! The rule this suite pins: a backfill request is served only when the identifier it
//! carries matches the matchmaker's mode — a matchmaker that places its matches in a game
//! session MUST be told which session is being filled, and a matchmaker that places none
//! (`FlexMatchMode` `STANDALONE`) must NOT be given one, which is refused with HTTP 400 and
//! the modelled `InvalidRequestException` before any ticket exists. The second half of the
//! suite pins the teardown that follows: deleting a matchmaking configuration that exists
//! succeeds with an empty body, and the one condition that blocks either delete — an active
//! ticket for the configuration, a configuration still referencing the rule set — is
//! recomputed from the state that is actually there when the delete arrives.
//!
//! The table rows differ along what the rule generalises over — which identifier form names
//! the matchmaker, the form and length of the game session identifier, how many players the
//! request carries, and whether it names its own ticket id — so the recorded case (a
//! standalone matchmaker named by name, given a home-Region game session ARN) is one row
//! among many.
//!
//! The harness (`GameLift`, `error_code`, `error_message`, `gamelift_arn`, `create_fleet`,
//! `ec2_fleet`) is the one `hosting_loop.rs` drives the production dispatch path with, and
//! the two ARN helpers are `matchmaking.rs`'.

use serde_json::{json, Value};
use service_com_amazonaws_gamelift_gamelift::state::WORKFLOW_DELAY;

use crate::hosting_loop::{
    create_fleet, ec2_fleet, error_code, error_message, gamelift_arn, GameLift,
};
use crate::matchmaking::{configuration_arn, rule_set_arn};

/// The sentence the service answers a backfill request that hands a game session identifier
/// to a matchmaker which places no match in a game session. The whole text is fixed:
/// `GameSessionArn` is the modelled input member, and nothing in it comes from the request
/// or from the store.
const GAME_SESSION_ARN_NOT_ALLOWED: &str =
    "GameSessionArn is not allowed for standalone matchmaker configurations";

/// The sentence the service answers a backfill request that hands NO game session identifier
/// to a matchmaker whose matches are placed in one.
const GAME_SESSION_ARN_NOT_VALID: &str = "GameSessionArn is not valid.";

/// The modelled maximum length of `StartMatchBackfillInput$GameSessionArn`
/// (`smithy_query shape=ArnStringModel`: length 1..512, pattern `^[a-zA-Z0-9:/-]+$`).
const MAX_GAME_SESSION_ARN_LENGTH: usize = 512;

/// A rule set body declaring one team of `min_players`, in the FlexMatch rule language
/// `CreateMatchmakingRuleSet` accepts.
fn rule_set_body(min_players: u32) -> String {
    json!({
        "ruleLanguageVersion": "1.0",
        "teams": [{"name": "crew", "minPlayers": min_players, "maxPlayers": 4}],
    })
    .to_string()
}

/// Create a rule set declaring one team of `min_players` and a matchmaking configuration on
/// it, with `settings` merged into the create request, and answer the configuration's name.
///
/// `crate::matchmaking::matchmaker` does not serve these rows: it fixes the team at one
/// player (so every request it starts is matched at once) and the mode at `STANDALONE`,
/// while the rule here is about the MODE and needs a matchmaker whose request stays in
/// process.
async fn matchmaker_with(
    gamelift: &GameLift,
    name: &str,
    min_players: u32,
    settings: Value,
) -> String {
    gamelift
        .ok(
            "CreateMatchmakingRuleSet",
            json!({
                "Name": format!("{name}-rules"),
                "RuleSetBody": rule_set_body(min_players),
            }),
        )
        .await;
    let mut request = json!({
        "Name": name,
        "RuleSetName": format!("{name}-rules"),
        "RequestTimeoutSeconds": 43200,
        "AcceptanceRequired": false,
        "FlexMatchMode": "STANDALONE",
    });
    for (key, value) in settings.as_object().cloned().unwrap_or_default() {
        request[key] = value;
    }
    gamelift.ok("CreateMatchmakingConfiguration", request).await;
    name.to_string()
}

/// `Players` carrying `count` players, each with the team membership a backfill request must
/// specify, so every row below is refused (or served) for its game session identifier rather
/// than for its players.
fn players(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|index| json!({"PlayerId": format!("backfill-player-{index}"), "Team": "crew"}))
            .collect(),
    )
}

/// A game session identifier of the modelled maximum length, padded with characters the
/// member's pattern admits.
fn longest_game_session_arn() -> String {
    let mut arn = gamelift_arn("gamesession/fleet-9876543210/");
    assert!(
        arn.len() <= MAX_GAME_SESSION_ARN_LENGTH,
        "the padded identifier must start from one that fits, got {} characters",
        arn.len()
    );
    while arn.len() < MAX_GAME_SESSION_ARN_LENGTH {
        arn.push('a');
    }
    arn
}

/// One row of the refusal table: how the request names the matchmaker and the session.
struct Case {
    label: &'static str,
    /// Whether the request names the matchmaker by its ARN rather than by its name.
    by_arn: bool,
    /// The game session identifier the request carries.
    game_session_arn: String,
    /// How many players the request carries.
    player_count: usize,
    /// The ticket id the request names, or `None` to let the service mint one.
    ticket_id: Option<&'static str>,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "a home-Region game session ARN, the matchmaker named by name",
            by_arn: false,
            game_session_arn: gamelift_arn("gamesession/fleet-1111/session-1"),
            player_count: 2,
            ticket_id: Some("standalone-backfill-home"),
        },
        Case {
            label: "the matchmaker named by its ARN",
            by_arn: true,
            game_session_arn: gamelift_arn("gamesession/fleet-1111/session-2"),
            player_count: 2,
            ticket_id: Some("standalone-backfill-by-arn"),
        },
        Case {
            label: "a remote-location game session ARN",
            by_arn: false,
            game_session_arn: gamelift_arn("gamesession/fleet-1111/eu-central-1/session-3"),
            player_count: 1,
            ticket_id: Some("standalone-backfill-remote"),
        },
        Case {
            label: "a one-character identifier, the modelled minimum length",
            by_arn: false,
            game_session_arn: "9".to_string(),
            player_count: 4,
            ticket_id: Some("standalone-backfill-shortest"),
        },
        Case {
            label: "an identifier at the modelled maximum length",
            by_arn: true,
            game_session_arn: longest_game_session_arn(),
            player_count: 3,
            ticket_id: Some("standalone-backfill-longest"),
        },
        Case {
            label: "no ticket id, so the service would mint one",
            by_arn: false,
            game_session_arn: gamelift_arn("gamesession/fleet-1111/session-4"),
            player_count: 2,
            ticket_id: None,
        },
    ]
}

/// A standalone matchmaker refuses every backfill that names a game session, whatever the
/// request names it with, and stores no ticket for it.
#[tokio::test]
async fn a_standalone_matchmaker_refuses_a_backfill_that_names_a_game_session() {
    let gamelift = GameLift::new();
    let standalone =
        matchmaker_with(&gamelift, "standalone-backfill-matchmaker", 4, json!({})).await;

    for case in cases() {
        let label = case.label;
        let selector = if case.by_arn {
            configuration_arn(&standalone)
        } else {
            standalone.clone()
        };
        let mut request = json!({
            "ConfigurationName": &selector,
            "GameSessionArn": &case.game_session_arn,
            "Players": players(case.player_count),
        });
        if let Some(ticket_id) = case.ticket_id {
            request["TicketId"] = json!(ticket_id);
        }

        let (status, parsed) = gamelift.call("StartMatchBackfill", &request).await;
        let code = error_code(&parsed);
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidRequestException"),
            "case {label:?}: a standalone matchmaker must refuse a backfill naming a game \
             session, got {status} {code} with body {parsed}"
        );
        let message = error_message(&parsed);
        assert_eq!(
            message, GAME_SESSION_ARN_NOT_ALLOWED,
            "case {label:?}: expected Message {GAME_SESSION_ARN_NOT_ALLOWED:?}, got {message:?}"
        );
        // The two values the sentence has no slot for: the identifier the request carried
        // and the matchmaker it addressed.
        assert!(
            !message.contains(&case.game_session_arn) && !message.contains(&selector),
            "case {label:?}: the refusal must carry neither the identifier nor the matchmaker \
             the request supplied, got {message:?}"
        );
        assert!(
            parsed.get("MatchmakingTicket").is_none(),
            "case {label:?}: a refused backfill must report no ticket, got {parsed}"
        );

        // Nothing was persisted for the refused request: a read of the ticket id it named
        // reports no ticket under it, whether this service answers an absent id with an
        // empty report or refuses the read.
        if let Some(ticket_id) = case.ticket_id {
            let (_, parsed) = gamelift
                .call("DescribeMatchmaking", &json!({"TicketIds": [ticket_id]}))
                .await;
            let reported = parsed["TicketList"]
                .as_array()
                .is_some_and(|tickets| tickets.iter().any(|ticket| ticket["TicketId"] == json!(ticket_id)));
            assert!(
                !reported,
                "case {label:?}: a refused backfill must store no ticket, got {parsed}"
            );
        }
    }
}

/// The refusal is about the matchmaker's MODE, not about the identifier resolving to
/// nothing: a session this emulator really hosts is refused for a standalone matchmaker just
/// the same, while the matchmaker that places its matches in a queue is served with it — and
/// is refused when the request carries none.
#[tokio::test]
async fn the_identifier_a_backfill_may_carry_follows_the_matchmakers_mode() {
    let gamelift = GameLift::new();
    let fleet_id = create_fleet(&gamelift, ec2_fleet("backfill-mode-fleet")).await;
    // A game session can only be placed on an ACTIVE fleet: hand the store the instant the
    // provisioning transitions come due rather than waiting for it.
    gamelift
        .state()
        .lock()
        .tick(std::time::SystemTime::now() + WORKFLOW_DELAY * 4);
    let hosted = gamelift
        .ok(
            "CreateGameSession",
            json!({"FleetId": &fleet_id, "MaximumPlayerSessionCount": 4}),
        )
        .await["GameSession"]["GameSessionId"]
        .as_str()
        .expect("CreateGameSession must report a GameSessionId")
        .to_string();

    let standalone = matchmaker_with(&gamelift, "mode-standalone-matchmaker", 4, json!({})).await;
    let queued = matchmaker_with(
        &gamelift,
        "mode-queued-matchmaker",
        4,
        json!({
            "FlexMatchMode": "WITH_QUEUE",
            "GameSessionQueueArns": [gamelift_arn("gamesessionqueue/mode-queue")],
        }),
    )
    .await;

    // A session this service is hosting, handed to the standalone matchmaker: still refused.
    let (status, parsed) = gamelift
        .call(
            "StartMatchBackfill",
            &json!({
                "TicketId": "mode-standalone-hosted",
                "ConfigurationName": &standalone,
                "GameSessionArn": &hosted,
                "Players": players(2),
            }),
        )
        .await;
    assert_eq!(
        (status, error_message(&parsed).as_str()),
        (400, GAME_SESSION_ARN_NOT_ALLOWED),
        "a session the service hosts must be refused for a standalone matchmaker too, got \
         {status} with body {parsed}"
    );

    // The same matchmaker, with no identifier: "when using FlexMatch as a standalone
    // component, request a backfill match by calling this operation without a game session
    // identifier."
    let ticket = gamelift
        .ok(
            "StartMatchBackfill",
            json!({
                "TicketId": "mode-standalone-served",
                "ConfigurationName": &standalone,
                "Players": players(2),
            }),
        )
        .await["MatchmakingTicket"]
        .clone();
    assert_eq!(
        (ticket["TicketId"].clone(), ticket["Status"].clone()),
        (json!("mode-standalone-served"), json!("QUEUED")),
        "a standalone backfill carrying no identifier must be served, got {ticket}"
    );

    // The queue-mode matchmaker is the converse: the identifier is what it needs.
    let ticket = gamelift
        .ok(
            "StartMatchBackfill",
            json!({
                "TicketId": "mode-queued-served",
                "ConfigurationName": &queued,
                "GameSessionArn": &hosted,
                "Players": players(2),
            }),
        )
        .await["MatchmakingTicket"]
        .clone();
    assert_eq!(
        (
            ticket["Status"].clone(),
            ticket["GameSessionConnectionInfo"]["GameSessionArn"].clone(),
        ),
        (json!("QUEUED"), json!(&hosted)),
        "a queue-mode backfill must be served for the session it names, got {ticket}"
    );
    let (status, parsed) = gamelift
        .call(
            "StartMatchBackfill",
            &json!({
                "TicketId": "mode-queued-refused",
                "ConfigurationName": &queued,
                "Players": players(2),
            }),
        )
        .await;
    assert_eq!(
        (status, error_message(&parsed).as_str()),
        (400, GAME_SESSION_ARN_NOT_VALID),
        "a queue-mode backfill carrying no identifier must be refused, got {status} with body \
         {parsed}"
    );
}

/// The status and body of a delete that must be served: HTTP 200 and the empty body the
/// operation's output shape (which has no members) renders as.
fn assert_served_delete(label: &str, operation: &str, status: u16, body: &Value) {
    assert_eq!(
        status, 200,
        "case {label:?}: {operation} must be served, got {status} with body {body}"
    );
    assert!(
        body.is_null() || body.as_object().is_some_and(|members| members.is_empty()),
        "case {label:?}: {operation} has no output members, so its body must be empty, got \
         {body}"
    );
}

/// One row of the teardown table: how each delete names its resource, and whether a
/// matchmaking request was outstanding against the configuration first.
struct Teardown {
    label: &'static str,
    /// The matchmaking configuration's name, which is also the stem of its rule set's.
    matchmaker: &'static str,
    /// Whether each delete names its resource by ARN rather than by name.
    by_arn: bool,
    /// Whether a backfill that the matchmaker's mode refuses is sent before the teardown.
    refused_backfill: bool,
    /// Whether a matchmaking request is started — and then stopped — before the teardown.
    stopped_ticket: bool,
}

fn teardowns() -> Vec<Teardown> {
    vec![
        Teardown {
            label: "a refused backfill, both resources deleted by name",
            matchmaker: "teardown-refused-by-name",
            by_arn: false,
            refused_backfill: true,
            stopped_ticket: false,
        },
        Teardown {
            label: "a refused backfill, both resources deleted by ARN",
            matchmaker: "teardown-refused-by-arn",
            by_arn: true,
            refused_backfill: true,
            stopped_ticket: false,
        },
        Teardown {
            label: "nothing was ever asked of the matchmaker",
            matchmaker: "teardown-untouched",
            by_arn: false,
            refused_backfill: false,
            stopped_ticket: false,
        },
        Teardown {
            label: "a request that was started and then stopped",
            matchmaker: "teardown-stopped-ticket",
            by_arn: true,
            refused_backfill: false,
            stopped_ticket: true,
        },
        Teardown {
            label: "a refused backfill and a stopped request",
            matchmaker: "teardown-both",
            by_arn: false,
            refused_backfill: true,
            stopped_ticket: true,
        },
    ]
}

/// Teardown of the matchmaking resources is served once nothing is actually outstanding:
/// a configuration that exists is deleted with an empty body, and the rule set it referenced
/// is deleted right after it.
#[tokio::test]
async fn matchmaking_teardown_is_served_for_the_resources_that_exist() {
    for case in teardowns() {
        let label = case.label;
        let gamelift = GameLift::new();
        let configuration = matchmaker_with(&gamelift, case.matchmaker, 4, json!({})).await;
        let rule_set = format!("{configuration}-rules");

        if case.refused_backfill {
            let (status, _) = gamelift
                .call(
                    "StartMatchBackfill",
                    &json!({
                        "TicketId": "teardown-refused-backfill",
                        "ConfigurationName": &configuration,
                        "GameSessionArn": gamelift_arn("gamesession/fleet-2222/session-1"),
                        "Players": players(2),
                    }),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {label:?}: the backfill the matchmaker's mode refuses must be refused"
            );
        }
        if case.stopped_ticket {
            gamelift
                .ok(
                    "StartMatchmaking",
                    json!({
                        "TicketId": "teardown-stopped",
                        "ConfigurationName": &configuration,
                        "Players": players(1),
                    }),
                )
                .await;
            // While that request is being matched the configuration is in use, so the delete
            // is refused — and the refusal is the modelled client error, not a server one.
            let (status, parsed) = gamelift
                .call(
                    "DeleteMatchmakingConfiguration",
                    &json!({"Name": &configuration}),
                )
                .await;
            let code = error_code(&parsed);
            assert_eq!(
                (status, code.as_str()),
                (400, "InvalidRequestException"),
                "case {label:?}: a configuration with a request in process must not be \
                 deleted, got {status} {code} with body {parsed}"
            );
            gamelift
                .ok("StopMatchmaking", json!({"TicketId": "teardown-stopped"}))
                .await;
        }

        let (configuration_selector, rule_set_selector) = if case.by_arn {
            (configuration_arn(&configuration), rule_set_arn(&rule_set))
        } else {
            (configuration.clone(), rule_set.clone())
        };

        // The rule set is still referenced, so it is the ONE condition that blocks its
        // delete; the configuration goes first.
        let (status, parsed) = gamelift
            .call(
                "DeleteMatchmakingRuleSet",
                &json!({"Name": &rule_set_selector}),
            )
            .await;
        assert_eq!(
            (status, error_code(&parsed).as_str()),
            (400, "InvalidRequestException"),
            "case {label:?}: a rule set a configuration still references must not be deleted, \
             got {status} with body {parsed}"
        );

        let (status, body) = gamelift
            .call(
                "DeleteMatchmakingConfiguration",
                &json!({"Name": &configuration_selector}),
            )
            .await;
        assert_served_delete(label, "DeleteMatchmakingConfiguration", status, &body);
        let (status, parsed) = gamelift
            .call(
                "DescribeMatchmakingConfigurations",
                &json!({"Names": [&configuration]}),
            )
            .await;
        let reported = parsed["Configurations"].as_array().map(Vec::len);
        assert!(
            status != 200 || reported == Some(0),
            "case {label:?}: the deleted configuration must no longer be served, got {status} \
             with body {parsed}"
        );

        // Nothing references the rule set now, and the in-use condition is read from the
        // configurations that are actually there: the same delete is served.
        let (status, body) = gamelift
            .call(
                "DeleteMatchmakingRuleSet",
                &json!({"Name": &rule_set_selector}),
            )
            .await;
        assert_served_delete(label, "DeleteMatchmakingRuleSet", status, &body);

        // Both names are free again, so each delete now answers the absent resource.
        for (operation, selector) in [
            ("DeleteMatchmakingConfiguration", &configuration_selector),
            ("DeleteMatchmakingRuleSet", &rule_set_selector),
        ] {
            let (status, parsed) = gamelift.call(operation, &json!({"Name": selector})).await;
            let code = error_code(&parsed);
            assert_eq!(
                (status, code.as_str()),
                (400, "NotFoundException"),
                "case {label:?}: {operation} for a resource that is gone must be not-found, \
                 got {status} {code} with body {parsed}"
            );
        }
    }
}
