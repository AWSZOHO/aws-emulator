// SPDX-License-Identifier: CC0-1.0

//! Forming a FlexMatch match, over the wire: the matchmaking requests a matchmaker is
//! searching become a match as soon as they provide enough players to fill every team its
//! rule set declares, and the tickets that track those requests then carry the match
//! forward — through the players' acceptance when the matchmaker requires it, through the
//! game session the match is placed in when it has a queue, and into the modelled
//! `COMPLETED` status with each player's assigned team.
//!
//! The suite also pins what a request that CANNOT be matched does (it keeps being searched
//! for until the players its teams need arrive), what a dropped proposal does to the
//! tickets it was built from, and what a backfill request — "finds new players to fill open
//! slots in [a] currently running game session" — reports for the session it names.
//!
//! The harness (`GameLift`, `create_fleet`, `ec2_fleet`, `gamelift_arn`, `error_code`,
//! `error_message`, `wait_for_due_transitions`) is the one `hosting_loop` already drives the
//! production dispatch path with; `queue_with` is `game_session_placements`'.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::game_session_placements::queue_with;
use crate::hosting_loop::{
    create_fleet, ec2_fleet, error_code, error_message, gamelift_arn, wait_for_due_transitions,
    GameLift,
};

/// How long a poll of a ticket's status waits for the condition it is looking for: far
/// longer than every span this service's matchmaking progression is owed at, so a loaded
/// host slows the test down rather than failing it.
const TICKET_DEADLINE: Duration = Duration::from_secs(90);

/// The one fixed sentence `StopMatchmaking` and `AcceptMatch` answer for a ticket id that
/// resolves to nothing.
const TICKET_NOT_FOUND: &str = "Specified matchmaking ticket does not exist.";

/// The `StatusMessage` of a ticket a caller stopped.
const CANCELLED_BY_REQUEST: &str = "Cancelled by request.";

/// A rule set body declaring `teams`, in the FlexMatch rule language
/// `CreateMatchmakingRuleSet` accepts.
fn rule_set_body(teams: &Value) -> String {
    json!({"ruleLanguageVersion": "1.0", "teams": teams}).to_string()
}

/// Create a rule set declaring `teams` and a matchmaking configuration on it, with
/// `settings` merged into the create request, and answer the configuration's name.
async fn matchmaker_with(
    gamelift: &GameLift,
    name: &str,
    teams: Value,
    settings: Value,
) -> String {
    gamelift
        .ok(
            "CreateMatchmakingRuleSet",
            json!({"Name": format!("{name}-rules"), "RuleSetBody": rule_set_body(&teams)}),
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

/// Start a matchmaking request for `players` on `configuration` and answer the ticket it
/// reports.
async fn start(gamelift: &GameLift, configuration: &str, ticket_id: &str, players: Value) -> Value {
    let started = gamelift
        .ok(
            "StartMatchmaking",
            json!({
                "TicketId": ticket_id,
                "ConfigurationName": configuration,
                "Players": players,
            }),
        )
        .await;
    started["MatchmakingTicket"].clone()
}

/// The ticket `DescribeMatchmaking` reports for `ticket_id`.
async fn describe(gamelift: &GameLift, ticket_id: &str) -> Value {
    let described = gamelift
        .ok("DescribeMatchmaking", json!({"TicketIds": [ticket_id]}))
        .await;
    described["TicketList"][0].clone()
}

/// Look again until the ticket `ticket_id` names reads one of `wanted`, and answer it.
///
/// Every step of a match is owed by the clock at an INSTANT, so the CONDITION is what this
/// waits for rather than a span it times; it fails once a deadline far longer than any step
/// of the progression has passed.
async fn wait_for_status(gamelift: &GameLift, ticket_id: &str, wanted: &[&str]) -> Value {
    let deadline = Instant::now() + TICKET_DEADLINE;
    loop {
        let ticket = describe(gamelift, ticket_id).await;
        let status = ticket["Status"].as_str().unwrap_or_default().to_string();
        if wanted.contains(&status.as_str()) {
            return ticket;
        }
        assert!(
            Instant::now() < deadline,
            "ticket {ticket_id:?} must reach one of {wanted:?} before the deadline, got {ticket}"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

/// The team each player of `ticket` was assigned to, by player id.
fn teams_of(ticket: &Value) -> BTreeMap<String, String> {
    ticket["Players"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|player| {
            (
                player["PlayerId"].as_str().unwrap_or_default().to_string(),
                player["Team"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// One matchmaker's rule set, and the requests submitted to it.
struct Formation {
    label: &'static str,
    /// The teams the rule set declares, which decide when a match can be built.
    teams: Value,
    /// The requests, each a list of player ids: the players of ONE request go on the same
    /// team.
    requests: Vec<Vec<&'static str>>,
    /// How many players each declared team must end up holding at least — the `minPlayers`
    /// the rows below give their teams.
    minimums: Vec<usize>,
}

/// A match is formed as soon as the requests a matchmaker is searching fill every team its
/// rule set declares, and each matched player then carries the team it was assigned to.
///
/// The rows differ along what the rule generalises over: how many teams the rule set
/// declares, how many players each needs, how many requests the players arrive in, and how
/// many players one request carries.
#[tokio::test]
async fn a_match_is_formed_once_the_declared_teams_can_be_filled() {
    let gamelift = GameLift::new();
    let cases = [
        Formation {
            label: "one team needing one player, filled by one request",
            teams: json!([{"name": "solo", "minPlayers": 1, "maxPlayers": 2}]),
            requests: vec![vec!["solo-1"]],
            minimums: vec![1],
        },
        Formation {
            label: "one team needing two players, filled by two requests",
            teams: json!([{"name": "crew", "minPlayers": 2, "maxPlayers": 4}]),
            requests: vec![vec!["crew-1"], vec!["crew-2"]],
            minimums: vec![2],
        },
        Formation {
            label: "two teams needing one player each",
            teams: json!([
                {"name": "red", "minPlayers": 1, "maxPlayers": 1},
                {"name": "blue", "minPlayers": 1, "maxPlayers": 1},
            ]),
            requests: vec![vec!["duel-1"], vec!["duel-2"]],
            minimums: vec![1, 1],
        },
        Formation {
            label: "one request of three players, placed on the same team",
            teams: json!([{"name": "squad", "minPlayers": 3, "maxPlayers": 5}]),
            requests: vec![vec!["squad-1", "squad-2", "squad-3"]],
            minimums: vec![3],
        },
        Formation {
            label: "a team the rule set gave no minimum, which one player fills",
            teams: json!([{"name": "open", "maxPlayers": 4}]),
            requests: vec![vec!["open-1"]],
            minimums: vec![1],
        },
    ];

    for (index, case) in cases.iter().enumerate() {
        let configuration =
            matchmaker_with(&gamelift, &format!("formed-{index}"), case.teams.clone(), json!({}))
                .await;
        let declared: Vec<String> = case
            .teams
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|team| team["name"].as_str().unwrap_or_default().to_string())
            .collect();

        let mut ticket_ids: Vec<String> = Vec::new();
        for (slot, players) in case.requests.iter().enumerate() {
            let ticket_id = format!("formed-{index}-{slot}");
            let ticket = start(
                &gamelift,
                &configuration,
                &ticket_id,
                json!(players
                    .iter()
                    .map(|player_id| json!({"PlayerId": player_id}))
                    .collect::<Vec<_>>()),
            )
            .await;
            // "If successful, a matchmaking ticket is returned with status set to QUEUED":
            // the match is formed by the engine, never by the call that submits a request.
            assert_eq!(
                ticket["Status"],
                json!("QUEUED"),
                "case {:?}: a new ticket must be QUEUED, got {ticket}",
                case.label
            );
            ticket_ids.push(ticket_id);
        }

        // Every request of the match reaches COMPLETED: "players have been matched and a
        // game session is ready to host the players".
        let mut assignments: BTreeMap<String, String> = BTreeMap::new();
        for ticket_id in &ticket_ids {
            let ticket = wait_for_status(&gamelift, ticket_id, &["COMPLETED"]).await;
            let teams = teams_of(&ticket);
            for (player_id, team) in &teams {
                assert!(
                    declared.contains(team),
                    "case {:?}: player {player_id} must be assigned to a team the rule set \
                     declares ({declared:?}), got {ticket}",
                    case.label
                );
            }
            // "When a request is for multiple players, FlexMatch attempts to build a match
            // that includes all players in the request, placing them in the same team."
            let mut named: Vec<&String> = teams.values().collect();
            named.dedup();
            assert_eq!(
                named.len(),
                1,
                "case {:?}: the players of one request must share a team, got {ticket}",
                case.label
            );
            // "Time stamp indicating when the matchmaking request stopped being processed
            // due to successful completion."
            let end_time = ticket["EndTime"].as_f64().unwrap_or_else(|| {
                panic!(
                    "case {:?}: a completed ticket must carry an EndTime, got {ticket}",
                    case.label
                )
            });
            let start_time = ticket["StartTime"].as_f64().unwrap_or_default();
            assert!(
                end_time >= start_time,
                "case {:?}: the request stopped being processed no earlier than it started, \
                 got EndTime {end_time} and StartTime {start_time}",
                case.label
            );
            // This matchmaker's `FlexMatchMode` is STANDALONE: "FlexMatch forms matches and
            // returns match information" without starting a game session for them.
            assert!(
                ticket["GameSessionConnectionInfo"].is_null(),
                "case {:?}: a STANDALONE match starts no game session, got {ticket}",
                case.label
            );
            assignments.extend(teams);
        }

        // Every team the rule set declares holds at least the players it declared it needs.
        for (team, minimum) in declared.iter().zip(&case.minimums) {
            let held = assignments.values().filter(|held| *held == team).count();
            assert!(
                held >= *minimum,
                "case {:?}: team {team} must hold at least {minimum} players, got \
                 {assignments:?}",
                case.label
            );
        }
    }
}

/// A request whose matchmaker cannot yet fill its teams keeps being searched for, and is
/// matched once the players those teams need arrive.
#[tokio::test]
async fn a_request_is_searched_for_until_the_players_its_teams_need_arrive() {
    let gamelift = GameLift::new();
    let configuration = matchmaker_with(
        &gamelift,
        "waiting-matchmaker",
        json!([{"name": "duo", "minPlayers": 2, "maxPlayers": 2}]),
        json!({}),
    )
    .await;

    start(&gamelift, &configuration, "waiting-first", json!([{"PlayerId": "wait-1"}])).await;
    // "SEARCHING -- the matchmaking request is currently being processed": the one player
    // submitted cannot fill a team that needs two, so no match is proposed for it.
    let searching = wait_for_status(&gamelift, "waiting-first", &["SEARCHING"]).await;
    assert!(
        searching["Players"][0]["Team"].is_null(),
        "a request no match was built from carries no team assignment, got {searching}"
    );

    // The second request brings the player the team was short of, and both are matched.
    start(&gamelift, &configuration, "waiting-second", json!([{"PlayerId": "wait-2"}])).await;
    for ticket_id in ["waiting-first", "waiting-second"] {
        let ticket = wait_for_status(&gamelift, ticket_id, &["COMPLETED"]).await;
        assert_eq!(
            ticket["Players"][0]["Team"],
            json!("duo"),
            "ticket {ticket_id:?} must be matched into the team the rule set declares, got \
             {ticket}"
        );
    }
}

/// A proposed match a matchmaker requires acceptance for waits for every player of every
/// ticket to accept it, and only then is placed and completed.
#[tokio::test]
async fn a_proposed_match_is_placed_once_every_player_accepts_it() {
    let gamelift = GameLift::new();
    let configuration = matchmaker_with(
        &gamelift,
        "accept-matchmaker",
        json!([{"name": "crew", "minPlayers": 2, "maxPlayers": 2}]),
        // "The length of time (in seconds) to wait for players to accept a proposed match"
        // — the modelled `MatchmakingAcceptanceTimeoutInteger` has range 1..600, so this is
        // its maximum: the deadline cannot pass while the test accepts.
        json!({"AcceptanceRequired": true, "AcceptanceTimeoutSeconds": 600}),
    )
    .await;

    start(&gamelift, &configuration, "accept-a", json!([{"PlayerId": "accept-1"}])).await;
    start(&gamelift, &configuration, "accept-b", json!([{"PlayerId": "accept-2"}])).await;
    for ticket_id in ["accept-a", "accept-b"] {
        // "REQUIRES_ACCEPTANCE -- a match has been proposed and the players must accept the
        // match", and the proposal already names the team each player takes in it.
        let ticket = wait_for_status(&gamelift, ticket_id, &["REQUIRES_ACCEPTANCE"]).await;
        assert_eq!(
            ticket["Players"][0]["Team"],
            json!("crew"),
            "ticket {ticket_id:?} must carry the team the proposed match assigned, got {ticket}"
        );
    }

    // A response can only be registered for a ticket that exists, in that status, and for a
    // player the ticket was started for.
    let refusals: [(&str, Value, &str); 3] = [
        (
            "a ticket id no ticket carries",
            json!({"TicketId": "accept-absent", "PlayerIds": ["accept-1"], "AcceptanceType": "ACCEPT"}),
            "NotFoundException",
        ),
        (
            "a player the ticket was not started for",
            json!({"TicketId": "accept-a", "PlayerIds": ["accept-9"], "AcceptanceType": "ACCEPT"}),
            "InvalidRequestException",
        ),
        (
            "no player at all",
            json!({"TicketId": "accept-a", "PlayerIds": [], "AcceptanceType": "ACCEPT"}),
            "InvalidRequestException",
        ),
    ];
    for (label, request, expected) in &refusals {
        let (status, body) = gamelift.call("AcceptMatch", request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, *expected),
            "case {label:?}: AcceptMatch must refuse the request, got {status} {body}"
        );
        if *expected == "NotFoundException" {
            assert_eq!(
                error_message(&body),
                TICKET_NOT_FOUND,
                "case {label:?}: an absent ticket must answer the one fixed sentence, got {body}"
            );
        }
    }

    // One ticket's acceptance does not complete a match the OTHER ticket's player has not
    // accepted yet.
    let accepted = gamelift
        .ok(
            "AcceptMatch",
            json!({"TicketId": "accept-a", "PlayerIds": ["accept-1"], "AcceptanceType": "ACCEPT"}),
        )
        .await;
    assert_eq!(
        accepted,
        json!({}),
        "AcceptMatch reports no members, got {accepted}"
    );
    let waiting = describe(&gamelift, "accept-b").await;
    assert_eq!(
        waiting["Status"],
        json!("REQUIRES_ACCEPTANCE"),
        "a proposed match waits for every player to accept it, got {waiting}"
    );

    // "When all players have accepted, Amazon GameLift Servers advances the matchmaking
    // tickets to status PLACING, and attempts to create a new game session for the match."
    gamelift
        .ok(
            "AcceptMatch",
            json!({"TicketId": "accept-b", "PlayerIds": ["accept-2"], "AcceptanceType": "ACCEPT"}),
        )
        .await;
    for ticket_id in ["accept-a", "accept-b"] {
        let ticket = wait_for_status(&gamelift, ticket_id, &["COMPLETED"]).await;
        assert!(
            ticket["EndTime"].is_number(),
            "ticket {ticket_id:?} must carry the instant it stopped being processed, got {ticket}"
        );
    }

    // A ticket that is not holding a proposed match has no response to register.
    let (status, body) = gamelift
        .call(
            "AcceptMatch",
            &json!({"TicketId": "accept-a", "PlayerIds": ["accept-1"], "AcceptanceType": "ACCEPT"}),
        )
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "InvalidRequestException"),
        "a ticket in COMPLETED status must refuse an acceptance, got {status} {body}"
    );
    assert!(
        error_message(&body).contains("REQUIRES_ACCEPTANCE")
            && error_message(&body).contains("status=COMPLETED"),
        "the refusal must state the status an acceptance can be registered in and the one the \
         ticket is in, got {body}"
    );
}

/// A proposed match one player rejects is dropped: that player's ticket is cancelled and
/// every other ticket of the match is searched for a new one.
#[tokio::test]
async fn a_rejected_proposal_cancels_its_own_ticket_and_frees_the_others() {
    let gamelift = GameLift::new();
    let configuration = matchmaker_with(
        &gamelift,
        "reject-matchmaker",
        json!([{"name": "crew", "minPlayers": 2, "maxPlayers": 2}]),
        json!({"AcceptanceRequired": true, "AcceptanceTimeoutSeconds": 600}),
    )
    .await;

    start(&gamelift, &configuration, "reject-a", json!([{"PlayerId": "reject-1"}])).await;
    start(&gamelift, &configuration, "reject-b", json!([{"PlayerId": "reject-2"}])).await;
    for ticket_id in ["reject-a", "reject-b"] {
        wait_for_status(&gamelift, ticket_id, &["REQUIRES_ACCEPTANCE"]).await;
    }

    gamelift
        .ok(
            "AcceptMatch",
            json!({"TicketId": "reject-a", "PlayerIds": ["reject-1"], "AcceptanceType": "ACCEPT"}),
        )
        .await;
    gamelift
        .ok(
            "AcceptMatch",
            json!({"TicketId": "reject-b", "PlayerIds": ["reject-2"], "AcceptanceType": "REJECT"}),
        )
        .await;

    // "If the ticket has one or more players who rejected the match or failed to respond,
    // the ticket status is set to CANCELLED and processing is terminated."
    let rejected = wait_for_status(&gamelift, "reject-b", &["CANCELLED"]).await;
    assert!(
        rejected["StatusReason"].as_str().is_some_and(|reason| !reason.is_empty())
            && rejected["StatusMessage"]
                .as_str()
                .is_some_and(|message| !message.is_empty()),
        "a ticket cancelled by a rejection must say why, got {rejected}"
    );
    assert!(
        rejected["EndTime"].is_number(),
        "a cancelled ticket must carry the instant it stopped being processed, got {rejected}"
    );

    // "If all players in the ticket accepted the match, the ticket status is returned to
    // SEARCHING to find a new match."
    let searching = wait_for_status(&gamelift, "reject-a", &["SEARCHING"]).await;
    assert!(
        searching["StatusReason"].as_str().is_some_and(|reason| !reason.is_empty()),
        "a ticket whose proposed match was dropped must say why, got {searching}"
    );
    assert!(
        searching["Players"][0]["Team"].is_null(),
        "a request that is being searched for again is in no team, got {searching}"
    );
    assert!(
        searching["EndTime"].is_null(),
        "a request still being processed carries no EndTime, got {searching}"
    );
}

/// A match a matchmaker in queue mode forms runs in a game session its queue starts, and
/// the completed tickets report that session's connection information and the player slots
/// reserved in it — each of which the hosting operations serve from their own records.
#[tokio::test]
async fn a_match_in_queue_mode_runs_in_a_game_session_the_queue_started() {
    let gamelift = GameLift::new();
    let fleet_id = create_fleet(&gamelift, ec2_fleet("match-fleet")).await;
    let fleet_arn = gamelift_arn(&format!("fleet/{fleet_id}"));
    let queue = queue_with(&gamelift, "match-queue", &[fleet_arn]).await;
    // The fleet's own life cycle has to finish before any session can be placed on it.
    wait_for_due_transitions();

    let configuration = matchmaker_with(
        &gamelift,
        "queued-matchmaker",
        json!([{"name": "crew", "minPlayers": 2, "maxPlayers": 4}]),
        json!({
            "FlexMatchMode": "WITH_QUEUE",
            "GameSessionQueueArns": [gamelift_arn(&format!("gamesessionqueue/{queue}"))],
            // "The number of player slots in a match to keep open for future players."
            "AdditionalPlayerCount": 2,
            "GameProperties": [{"Key": "map", "Value": "arena"}],
            "GameSessionData": "matched-session-data",
        }),
    )
    .await;

    start(&gamelift, &configuration, "queued-a", json!([{"PlayerId": "queued-1"}])).await;
    start(&gamelift, &configuration, "queued-b", json!([{"PlayerId": "queued-2"}])).await;

    let mut sessions: Vec<String> = Vec::new();
    for (ticket_id, player_id) in [("queued-a", "queued-1"), ("queued-b", "queued-2")] {
        let ticket = wait_for_status(&gamelift, ticket_id, &["COMPLETED"]).await;
        let connection = ticket["GameSessionConnectionInfo"].clone();
        // "A ticket in this state contains the necessary connection information for
        // players": the game session endpoint and a player session for each player.
        let game_session_arn = connection["GameSessionArn"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("ticket {ticket_id:?} must name the game session of its match, got {ticket}")
            })
            .to_string();
        assert!(
            connection["IpAddress"].as_str().is_some_and(|ip| !ip.is_empty())
                && connection["DnsName"].as_str().is_some_and(|dns| !dns.is_empty())
                && connection["Port"].as_i64().is_some_and(|port| port > 0),
            "ticket {ticket_id:?} must report where the match is hosted, got {ticket}"
        );
        let matched = connection["MatchedPlayerSessions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            matched.len(),
            1,
            "ticket {ticket_id:?} must report one player session per player of the request, got \
             {ticket}"
        );
        assert_eq!(
            matched[0]["PlayerId"],
            json!(player_id),
            "ticket {ticket_id:?} must report the player session of its own player, got {ticket}"
        );
        let player_session_id = matched[0]["PlayerSessionId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        // `PlayerSessionId` is modelled `^psess-\S+$`.
        assert!(
            player_session_id.starts_with("psess-"),
            "ticket {ticket_id:?} must report a player session id of the modelled form, got \
             {ticket}"
        );
        sessions.push(game_session_arn);
    }
    assert_eq!(
        sessions[0], sessions[1],
        "every ticket of one match must name the same game session, got {sessions:?}"
    );

    // The game session the match runs in is one the game session operations serve, with the
    // settings the matchmaker carries and room for the matched players plus the slots it
    // keeps open.
    let described = gamelift
        .ok(
            "DescribeGameSessions",
            json!({"GameSessionId": &sessions[0]}),
        )
        .await;
    let session = described["GameSessions"][0].clone();
    assert_eq!(
        (
            session["Status"].clone(),
            session["MaximumPlayerSessionCount"].clone(),
            session["CurrentPlayerSessionCount"].clone(),
            session["GameSessionData"].clone(),
        ),
        (json!("ACTIVE"), json!(4), json!(2), json!("matched-session-data")),
        "the match's game session must be served from the hosting state, got {described}"
    );

    // The slots the match reserved are real capacity of that session: two of its four are
    // taken, so two more players can join it and the fifth is refused.
    for player_id in ["joiner-1", "joiner-2"] {
        gamelift
            .ok(
                "CreatePlayerSession",
                json!({"GameSessionId": &sessions[0], "PlayerId": player_id}),
            )
            .await;
    }
    let (status, code) = gamelift
        .err(
            "CreatePlayerSession",
            json!({"GameSessionId": &sessions[0], "PlayerId": "joiner-3"}),
        )
        .await;
    assert_eq!(
        (status, code.as_str()),
        (400, "GameSessionFullException"),
        "the slots the match reserved must leave the session full, got {status} {code}"
    );
}

/// `StopMatchmaking` stops the request a ticket names and says it was asked to: the ticket
/// reads `CANCELLED` with the stop's own status message, and asking again is answered the
/// same way instead of refused.
///
/// The rows differ along what the ticket was doing when the stop arrived: waiting to be
/// picked up, already cancelled by an earlier stop, and already retired by its own request
/// timeout.
#[tokio::test]
async fn a_stop_cancels_the_request_and_is_answered_the_same_way_however_often_it_is_asked() {
    let gamelift = GameLift::new();
    let patient = matchmaker_with(
        &gamelift,
        "stop-matchmaker",
        json!([{"name": "duo", "minPlayers": 2, "maxPlayers": 2}]),
        json!({}),
    )
    .await;
    // The shortest request timeout the model allows (`MatchmakingRequestTimeoutInteger`,
    // range 1..43200), so the row below is retired by the clock rather than by a caller.
    let impatient = matchmaker_with(
        &gamelift,
        "stop-impatient-matchmaker",
        json!([{"name": "duo", "minPlayers": 2, "maxPlayers": 2}]),
        json!({"RequestTimeoutSeconds": 1}),
    )
    .await;

    let started = start(
        &gamelift,
        &patient,
        "stop-plain",
        json!([{"PlayerId": "stop-1"}]),
    )
    .await;
    // "A collection of key:value pairs containing player information": a request that
    // supplied no attributes is reported with the EMPTY map it submitted.
    assert_eq!(
        started["Players"][0]["PlayerAttributes"],
        json!({}),
        "a ticket must echo the attribute map its players were submitted with, got {started}"
    );

    let stopped = gamelift
        .ok("StopMatchmaking", json!({"TicketId": "stop-plain"}))
        .await;
    assert_eq!(
        stopped,
        json!({}),
        "a successful stop must answer an empty JSON struct, got {stopped}"
    );
    let cancelled = describe(&gamelift, "stop-plain").await;
    assert_eq!(
        (
            cancelled["Status"].clone(),
            cancelled["StatusMessage"].clone(),
            cancelled["Players"][0]["PlayerAttributes"].clone(),
        ),
        (
            json!("CANCELLED"),
            json!(CANCELLED_BY_REQUEST),
            json!({})
        ),
        "a stopped request must read cancelled by request, got {cancelled}"
    );
    assert!(
        cancelled["EndTime"].is_number() && cancelled["StatusReason"].is_null(),
        "a request the caller stopped carries the instant it stopped and no status reason, \
         got {cancelled}"
    );

    // Asking again changes nothing and is answered the same way: the cancellation this
    // operation performs has already happened.
    let again = gamelift
        .ok("StopMatchmaking", json!({"TicketId": "stop-plain"}))
        .await;
    assert_eq!(
        again,
        json!({}),
        "a repeated stop must answer an empty JSON struct, got {again}"
    );
    assert_eq!(
        describe(&gamelift, "stop-plain").await,
        cancelled,
        "a repeated stop must leave the cancelled ticket exactly as it was"
    );

    // A request the CLOCK retired keeps the status it ended in, and the stop is still
    // answered success.
    start(
        &gamelift,
        &impatient,
        "stop-timed-out",
        json!([{"PlayerId": "stop-2"}]),
    )
    .await;
    let timed_out = wait_for_status(&gamelift, "stop-timed-out", &["TIMED_OUT"]).await;
    let answered = gamelift
        .ok("StopMatchmaking", json!({"TicketId": "stop-timed-out"}))
        .await;
    assert_eq!(
        answered,
        json!({}),
        "a stop of a retired request must answer an empty JSON struct, got {answered}"
    );
    assert_eq!(
        describe(&gamelift, "stop-timed-out").await,
        timed_out,
        "a request the clock retired must keep the status and reason it ended with"
    );

    // A ticket id that resolves to nothing is the one refusal this operation answers.
    let (status, body) = gamelift
        .call("StopMatchmaking", &json!({"TicketId": "stop-absent"}))
        .await;
    assert_eq!(
        (status, error_code(&body).as_str(), error_message(&body).as_str()),
        (400, "NotFoundException", TICKET_NOT_FOUND),
        "an absent ticket must be refused with the one fixed sentence, got {status} {body}"
    );
}

/// A backfill request names the game session whose open slots it fills: the ticket reports
/// that session's connection information and the teams the request supplied, and a
/// matchmaker that places its matches in a game session cannot be backfilled without one.
#[tokio::test]
async fn a_backfill_request_names_the_game_session_it_fills() {
    let gamelift = GameLift::new();
    let fleet_id = create_fleet(&gamelift, ec2_fleet("backfill-fleet")).await;
    let fleet_arn = gamelift_arn(&format!("fleet/{fleet_id}"));
    let queue = queue_with(&gamelift, "backfill-queue", &[fleet_arn]).await;
    wait_for_due_transitions();

    let queued = matchmaker_with(
        &gamelift,
        "backfill-matchmaker",
        json!([{"name": "crew", "minPlayers": 4, "maxPlayers": 4}]),
        json!({
            "FlexMatchMode": "WITH_QUEUE",
            "GameSessionQueueArns": [gamelift_arn(&format!("gamesessionqueue/{queue}"))],
        }),
    )
    .await;
    let standalone = matchmaker_with(
        &gamelift,
        "backfill-standalone-matchmaker",
        json!([{"name": "crew", "minPlayers": 4, "maxPlayers": 4}]),
        json!({}),
    )
    .await;

    // The session being backfilled is one this account is hosting.
    let created = gamelift
        .ok(
            "CreateGameSession",
            json!({"FleetId": &fleet_id, "MaximumPlayerSessionCount": 4}),
        )
        .await;
    let game_session_arn = created["GameSession"]["GameSessionId"]
        .as_str()
        .expect("CreateGameSession must report a GameSessionId")
        .to_string();

    let players = json!([
        {"PlayerId": "backfill-1", "Team": "crew"},
        {"PlayerId": "backfill-2", "Team": "crew", "PlayerAttributes": {"skill": {"N": 9.0}}},
    ]);
    let refusals: [(&str, Value, &str); 3] = [
        (
            "a matchmaker in queue mode and no game session to fill",
            json!({
                "TicketId": "backfill-no-session",
                "ConfigurationName": &queued,
                "Players": players.clone(),
            }),
            "InvalidRequestException",
        ),
        (
            "a player with no team membership",
            json!({
                "TicketId": "backfill-no-team",
                "ConfigurationName": &queued,
                "GameSessionArn": &game_session_arn,
                "Players": [{"PlayerId": "backfill-3"}],
            }),
            "InvalidRequestException",
        ),
        (
            "a matchmaker that names nothing",
            json!({
                "TicketId": "backfill-absent-matchmaker",
                "ConfigurationName": "absent-matchmaker",
                "GameSessionArn": &game_session_arn,
                "Players": players.clone(),
            }),
            "NotFoundException",
        ),
    ];
    for (label, request, expected) in &refusals {
        let (status, body) = gamelift.call("StartMatchBackfill", request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, *expected),
            "case {label:?}: the backfill request must be refused, got {status} {body}"
        );
        // Nothing is persisted for a refused request: its ticket id resolves to nothing.
        let ticket_id = request["TicketId"].as_str().unwrap_or_default();
        let (status, code) = gamelift
            .err("DescribeMatchmaking", json!({"TicketIds": [ticket_id]}))
            .await;
        assert_eq!(
            (status, code.as_str()),
            (400, "InvalidRequestException"),
            "case {label:?}: a refused backfill must store no ticket, got {status} {code}"
        );
    }

    // The missing game session is worded as the value the request did not carry, in the one
    // fixed sentence that refusal takes.
    let (_, body) = gamelift
        .call("StartMatchBackfill", &refusals[0].1)
        .await;
    assert_eq!(
        error_message(&body),
        "GameSessionArn is not valid.",
        "a backfill with no game session to fill must answer that one sentence, got {body}"
    );

    // "When using FlexMatch as a standalone matchmaking solution, this parameter is not
    // needed."
    let without_session = gamelift
        .ok(
            "StartMatchBackfill",
            json!({
                "TicketId": "backfill-standalone",
                "ConfigurationName": &standalone,
                "Players": players.clone(),
            }),
        )
        .await["MatchmakingTicket"]
        .clone();
    assert!(
        without_session["GameSessionConnectionInfo"].is_null(),
        "a standalone backfill fills no game session of this service, got {without_session}"
    );

    // "If successful, a match backfill ticket is created and returned with status set to
    // QUEUED", reporting the players the request supplied and the session it fills. The
    // identifier of that session is taken as given: a backfill request only says WHICH
    // session is being filled, so one this service is not hosting is accepted too and the
    // ticket reports it.
    for (index, (label, selector)) in [
        ("the game session this account is hosting", game_session_arn.clone()),
        (
            "an identifier of the same form this service holds no session under",
            gamelift_arn(&format!("gamesession/{fleet_id}/not-a-session-here")),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let probe = gamelift
            .ok(
                "StartMatchBackfill",
                json!({
                    "TicketId": format!("backfill-probe-{index}"),
                    "ConfigurationName": &queued,
                    "GameSessionArn": &selector,
                    "Players": players.clone(),
                }),
            )
            .await["MatchmakingTicket"]
            .clone();
        assert_eq!(
            (
                probe["Status"].clone(),
                probe["GameSessionConnectionInfo"]["GameSessionArn"].clone(),
            ),
            (json!("QUEUED"), json!(&selector)),
            "case {label:?}: a backfill ticket must report the session the request named, got \
             {probe}"
        );
    }

    let ticket = gamelift
        .ok(
            "StartMatchBackfill",
            json!({
                "TicketId": "backfill-ticket",
                "ConfigurationName": &queued,
                "GameSessionArn": &game_session_arn,
                "Players": players.clone(),
            }),
        )
        .await["MatchmakingTicket"]
        .clone();
    assert_eq!(
        (
            ticket["Status"].clone(),
            ticket["ConfigurationName"].clone(),
            ticket["GameSessionConnectionInfo"]["GameSessionArn"].clone(),
        ),
        (json!("QUEUED"), json!(&queued), json!(&game_session_arn)),
        "a backfill ticket must name its matchmaker and the session it fills, got {ticket}"
    );
    assert_eq!(
        teams_of(&ticket),
        [
            ("backfill-1".to_string(), "crew".to_string()),
            ("backfill-2".to_string(), "crew".to_string()),
        ]
        .into_iter()
        .collect::<BTreeMap<String, String>>(),
        "a backfill ticket must report the team membership the request specified, got {ticket}"
    );
    assert_eq!(
        ticket["Players"][0]["PlayerAttributes"],
        json!({}),
        "a player submitted with no attributes must be echoed with the empty map, got {ticket}"
    );

    // "Each game session can have only one active backfill request at a time; a subsequent
    // request automatically replaces the earlier request."
    gamelift
        .ok(
            "StartMatchBackfill",
            json!({
                "TicketId": "backfill-replacement",
                "ConfigurationName": &queued,
                "GameSessionArn": &game_session_arn,
                "Players": players.clone(),
            }),
        )
        .await;
    let replaced = describe(&gamelift, "backfill-ticket").await;
    assert_eq!(
        replaced["Status"],
        json!("CANCELLED"),
        "the earlier backfill request of a session must be replaced by the later one, got \
         {replaced}"
    );
    assert!(
        replaced["StatusMessage"]
            .as_str()
            .is_some_and(|message| !message.is_empty()),
        "a replaced backfill request must say why it stopped, got {replaced}"
    );

    // A stopped backfill request keeps everything the request carried: the session it was
    // filling, and the team of each player in it.
    gamelift
        .ok(
            "StopMatchmaking",
            json!({"TicketId": "backfill-replacement"}),
        )
        .await;
    let stopped = describe(&gamelift, "backfill-replacement").await;
    assert_eq!(
        (
            stopped["Status"].clone(),
            stopped["StatusMessage"].clone(),
            stopped["GameSessionConnectionInfo"]["GameSessionArn"].clone(),
            stopped["Players"][1]["Team"].clone(),
        ),
        (
            json!("CANCELLED"),
            json!(CANCELLED_BY_REQUEST),
            json!(&game_session_arn),
            json!("crew"),
        ),
        "a stopped backfill request must still report the session it filled and the teams it \
         carried, got {stopped}"
    );
}
