// SPDX-License-Identifier: CC0-1.0

//! The whole interactive-session flow a notebook client drives, ON THE SERVICE'S OWN CLOCK and
//! as a role this account's IAM holds: a session created, polled to `READY`, a cell run on it,
//! polled to its terminal state, every statement ADDRESS that session answers, and the delete
//! that takes the record away.
//!
//! RULE: a session mints the `Id` of each statement run on it, counting up from the id the
//! model documents as that member's default, so for `GetStatement(SessionId, Id)`
//!
//! * an `Id` the session MINTED reads back 200 with that statement — its code, its terminal
//!   state and the output its code itself wrote;
//! * an `Id` INSIDE the session's own space that the session does not hold — the one it would
//!   mint next — names a statement slot of this session's runtime, so the read is refused 400
//!   `IllegalSessionStateException` with the service's fixed sentence, which has no variable
//!   part at all;
//! * an `Id` OUTSIDE that space names no statement of any session, so the read is refused 400
//!   `EntityNotFoundException` naming the id the request asked for and nothing else;
//! * and once the session is deleted, its id and every statement of it are misses.
//!
//! The rows span what the rule generalises over: where the id sits relative to the session's
//! space (minted, the one it would mint next, one past it, far past it, and ids below the
//! space) and HOW MANY statements the session has minted — the table is driven twice, once
//! after one statement and once after a second, because the space MOVES when the session mints
//! another id, and a row that is the session-state refusal in the first pass is a 200 in the
//! second.
//!
//! NOTHING here is made due through the store: the sibling statement suites move the due
//! instants a session and its statements owe so a case does not wait for them, which cannot
//! show that a client polling the live service ever leaves the initial states. So this suite
//! polls for the CONDITION — the session reporting `READY`, the statement reporting a state it
//! never leaves — against a deadline far longer than the spans involved, and asserts nothing
//! about how long anything took.
//!
//! IAM is mounted beside Glue on the one engine because a session is stood up as the role its
//! create names and this service resolves that role against the account's own IAM: the record
//! the role is read from is the one `CreateRole` writes ([`seed_role`]).

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::messages;
use smithy_server_runtime::MultiServiceRouter;

use crate::crawler_role_trust::{emulator_with_iam, glue_trust, seed_role};
use crate::wire::{call, error_code, error_message, ok};

/// The role the session of this suite runs as, held by the account's own IAM with a trust
/// policy that admits the Glue service principal.
const SESSION_ROLE_NAME: &str = "GlueSessionFlowRole";

/// The session this flow drives.
const SESSION_ID: &str = "polled-statement-id-space";

/// The `SessionStatus` values this suite observes, of the modelled enum (`PROVISIONING`,
/// `READY`, `FAILED`, `TIMEOUT`, `STOPPING`, `STOPPED`, from
/// `smithy_query(query="shape",shape="SessionStatus")`).
const STATUS_PROVISIONING: &str = "PROVISIONING";
const STATUS_READY: &str = "READY";

/// The `StatementState` values a statement never leaves again, of the modelled enum
/// (`WAITING`, `RUNNING`, `AVAILABLE`, `CANCELLING`, `CANCELLED`, `ERROR`, from
/// `smithy_query(query="shape",shape="StatementState")`).
const TERMINAL_STATES: [&str; 3] = ["AVAILABLE", "CANCELLED", "ERROR"];

/// The state a cell that ran to its end comes to rest in.
const STATE_AVAILABLE: &str = "AVAILABLE";

/// How long a poll here waits for the condition it waits on.
///
/// DELIBERATELY generous, and nothing is asserted about elapsed time: what the poll waits for
/// is the service's own owed spans plus one real run of a cell's code, so a window far longer
/// than both is what separates "not yet" from "never", on a host of any speed.
const CONDITION_DEADLINE: Duration = Duration::from_secs(180);

/// The gap between two reads of a client that polls — not a span anything is expected to
/// finish inside.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// What a `GetStatement` address must be answered with.
#[derive(Debug)]
enum Answered {
    /// The session holds that statement: 200, carrying the code submitted under that id.
    Held { code: &'static str },
    /// The id is inside the session's own space but the session holds no statement under it:
    /// the session-state refusal, whose sentence has no variable part.
    IllegalSessionStatus,
    /// The id is outside the session's space: the statement miss, naming the id asked for.
    Miss,
}

/// Read the statement `id` of the session and assert it is answered as `expected`.
async fn assert_statement_address(
    router: &MultiServiceRouter,
    case: &str,
    id: i64,
    expected: &Answered,
) {
    let (status, body) = call(
        router,
        "GetStatement",
        &json!({ "SessionId": SESSION_ID, "Id": id }),
    )
    .await;
    match expected {
        Answered::Held { code } => {
            assert_eq!(
                status, 200,
                "case {case}: an id the session minted must read back, got {status} with {body}"
            );
            assert_eq!(
                body.pointer("/Statement/Id").and_then(Value::as_i64),
                Some(id),
                "case {case}: the read must echo the id it was asked for, got {body}"
            );
            assert_eq!(
                body.pointer("/Statement/Code").and_then(Value::as_str),
                Some(*code),
                "case {case}: the statement must carry the code submitted under that id, got \
                 {body}"
            );
        }
        Answered::IllegalSessionStatus => {
            assert_eq!(
                status, 400,
                "case {case}: an id inside the session's space that it does not hold must be \
                 refused, got {status} with {body}"
            );
            assert!(
                error_code(&body).ends_with("IllegalSessionStateException"),
                "case {case}: expected IllegalSessionStateException, got {} in {body}",
                error_code(&body)
            );
            assert_eq!(
                error_message(&body),
                messages::STATEMENT_ILLEGAL_SESSION_STATUS,
                "case {case}: unexpected wording, got {body}"
            );
        }
        Answered::Miss => {
            assert_eq!(
                status, 400,
                "case {case}: an id outside the session's space must be refused, got {status} \
                 with {body}"
            );
            assert!(
                error_code(&body).ends_with("EntityNotFoundException"),
                "case {case}: expected EntityNotFoundException, got {} in {body}",
                error_code(&body)
            );
            assert_eq!(
                error_message(&body),
                messages::statement_not_found(id as i32),
                "case {case}: the miss must name the id asked for and nothing else, got {body}"
            );
        }
    }
}

/// Poll `GetSession` until it reports `READY`, and answer the `Session` it then reports.
async fn session_at_ready(router: &MultiServiceRouter) -> Value {
    let deadline = SystemTime::now() + CONDITION_DEADLINE;
    loop {
        let read = ok(router, "GetSession", &json!({ "Id": SESSION_ID })).await;
        if read.pointer("/Session/Status").and_then(Value::as_str) == Some(STATUS_READY) {
            return read["Session"].clone();
        }
        assert!(
            SystemTime::now() < deadline,
            "the session must reach {STATUS_READY} on the service's own clock, and it reports \
             {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Run `code` on the session and answer the `Id` the session minted for it.
async fn run_cell(router: &MultiServiceRouter, code: &str) -> i64 {
    let answer = ok(
        router,
        "RunStatement",
        &json!({ "SessionId": SESSION_ID, "Code": code }),
    )
    .await;
    answer["Id"]
        .as_i64()
        .unwrap_or_else(|| panic!("RunStatement must answer the Id it minted, got {answer}"))
}

/// Poll the statement `id` until it reports a state it never leaves, and answer the
/// `Statement` it then reports.
async fn statement_at_rest(router: &MultiServiceRouter, id: i64) -> Value {
    let deadline = SystemTime::now() + CONDITION_DEADLINE;
    loop {
        let read = ok(
            router,
            "GetStatement",
            &json!({ "SessionId": SESSION_ID, "Id": id }),
        )
        .await;
        let state = read
            .pointer("/Statement/State")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if TERMINAL_STATES.contains(&state) {
            return read["Statement"].clone();
        }
        assert!(
            SystemTime::now() < deadline,
            "statement {id} must come to rest on the service's own clock, and it reports {read}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The text one statement's output carries, with the surrounding whitespace trimmed: what is
/// pinned is what the cell WROTE, not the line break a write ends with.
fn output_text(statement: &Value) -> Option<String> {
    statement
        .pointer("/Output/Data/TextPlain")
        .and_then(Value::as_str)
        .map(|text| text.trim().to_string())
}

/// The whole flow a notebook client drives, with nothing made due through the store: the
/// session reaches `READY`, each cell reaches its terminal state carrying what its own code
/// computed, each statement address is answered by the session's id space as that space moves,
/// and the delete makes every one of them a miss.
#[tokio::test(flavor = "multi_thread")]
async fn a_polled_session_answers_each_statement_address_by_its_own_id_space() {
    let (router, engine) = emulator_with_iam();
    let role_arn = seed_role(&engine, SESSION_ROLE_NAME, Some(glue_trust()));

    // The create answers with the record it wrote, and that record is NOT ready yet: the
    // remote Spark runtime is still being provisioned.
    let created = ok(
        &router,
        "CreateSession",
        &json!({
            "Id": SESSION_ID,
            "Role": role_arn,
            "Command": { "Name": "glueetl", "PythonVersion": "3" },
            "GlueVersion": "5.0",
            "Timeout": 15,
            "IdleTimeout": 15,
        }),
    )
    .await;
    assert_eq!(
        created.pointer("/Session/Status").and_then(Value::as_str),
        Some(STATUS_PROVISIONING),
        "a session is still being provisioned when its create returns, got {created}"
    );

    // And the session then leaves PROVISIONING for READY on the service's own clock, running
    // as the role the account's IAM holds.
    let ready = session_at_ready(&router).await;
    assert_eq!(
        ready.get("Role").and_then(Value::as_str),
        Some(role_arn.as_str()),
        "the ready session must report the role it runs as, got {ready}"
    );

    // A cell whose answer cannot be echoed from the request: what the statement reports is
    // what the code COMPUTED on the session's runtime.
    let first_code = "1 + 1";
    let first = run_cell(&router, first_code).await;
    let settled = statement_at_rest(&router, first).await;
    assert_eq!(
        settled["State"].as_str(),
        Some(STATE_AVAILABLE),
        "a cell that ran to its end must come to rest in {STATE_AVAILABLE}, got {settled}"
    );
    assert_eq!(
        output_text(&settled).as_deref(),
        Some("2"),
        "the statement must report the value its own code computed, got {settled}"
    );

    // The id space of a session that has minted exactly one statement.
    //
    // (case, the id asked for, how it must be answered)
    let after_one: Vec<(String, i64, Answered)> = vec![
        (
            "the id the session minted".to_string(),
            first,
            Answered::Held { code: first_code },
        ),
        (
            "the id the session would mint next".to_string(),
            first + 1,
            Answered::IllegalSessionStatus,
        ),
        (
            "one past the id space".to_string(),
            first + 2,
            Answered::Miss,
        ),
        (
            "far above the id space".to_string(),
            first + 987_654,
            Answered::Miss,
        ),
        (
            "an id below the id space".to_string(),
            -1,
            Answered::Miss,
        ),
        (
            "far below the id space".to_string(),
            -987_654,
            Answered::Miss,
        ),
    ];
    for (case, id, expected) in &after_one {
        assert_statement_address(&router, case, *id, expected).await;
    }

    // A second cell MOVES the space: the session mints the next id, so the address that was
    // the session-state refusal is now a statement of its own and the refusal moves up with
    // the session's own counter.
    let second_code = "print(6 * 7)";
    let second = run_cell(&router, second_code).await;
    assert_eq!(
        second,
        first + 1,
        "a session mints its statement ids counting up, got {second} after {first}"
    );
    let settled = statement_at_rest(&router, second).await;
    assert_eq!(
        settled["State"].as_str(),
        Some(STATE_AVAILABLE),
        "the second cell must run to its end too, got {settled}"
    );
    assert_eq!(
        output_text(&settled).as_deref(),
        Some("42"),
        "the second statement must report what its own code wrote, got {settled}"
    );

    let after_two: Vec<(String, i64, Answered)> = vec![
        (
            "the first id, still held".to_string(),
            first,
            Answered::Held { code: first_code },
        ),
        (
            "the id the second run minted".to_string(),
            second,
            Answered::Held { code: second_code },
        ),
        (
            "the id the session would mint next".to_string(),
            second + 1,
            Answered::IllegalSessionStatus,
        ),
        (
            "one past the moved id space".to_string(),
            second + 2,
            Answered::Miss,
        ),
        (
            "far above the moved id space".to_string(),
            second + 987_654,
            Answered::Miss,
        ),
    ];
    for (case, id, expected) in &after_two {
        assert_statement_address(&router, case, *id, expected).await;
    }

    // The delete takes the whole record, statements and all: the session id and every
    // statement address of it are then misses.
    let deleted = ok(&router, "DeleteSession", &json!({ "Id": SESSION_ID })).await;
    assert_eq!(
        deleted.get("Id").and_then(Value::as_str),
        Some(SESSION_ID),
        "DeleteSession must report the id it deleted, got {deleted}"
    );
    for (operation, request, expected_message) in [
        (
            "GetSession",
            json!({ "Id": SESSION_ID }),
            messages::session_not_found(SESSION_ID),
        ),
        (
            "GetStatement",
            json!({ "SessionId": SESSION_ID, "Id": first }),
            messages::session_id_not_found(SESSION_ID),
        ),
    ] {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            status, 400,
            "{operation} on a deleted session must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("EntityNotFoundException"),
            "{operation} on a deleted session must answer EntityNotFoundException, got {} in \
             {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            expected_message,
            "{operation} must answer its own session miss, got {body}"
        );
    }
}
