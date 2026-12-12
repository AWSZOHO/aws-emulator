// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `CancelStatement`: the operation that stops one statement of a Glue
//! interactive session.
//!
//! RULE: a cancel addressed at a statement of a session that still has a runtime ends exactly
//! that statement in the modelled cancelled state — whatever non-terminal state it was in,
//! with no output of its own and with its code owed no execution any more — leaves every other
//! statement of that session and of every other session where it was, and leaves a statement
//! that had already come to rest in the state its own execution decided; the address it names
//! is the Region the session was created through, the `SessionId` and an `Id` of that session's
//! own id space, so an address that resolves to no session, to an id outside that space or to a
//! session whose runtime has ENDED is refused and nothing is written.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour and not a direct call into a handler.
//!
//! The rows differ along what the rule generalises over: the state the statement was in when
//! the cancel landed, the status of the session it belongs to, how many statements the session
//! holds, and which part of the address resolves to nothing.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    messages, ComAmazonawsGlueAwsglueState, StatementEntry,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::job_runs::far_future;
use crate::statements::{
    force_session_status, get, make_owed_statement_states_due, ready_session, run,
    statement_at_rest, stored_statement_count,
};
use crate::wire::{call, call_in_region, emulator_on, error_code, error_message, ok, REGION};

/// The `StatementState` values this suite observes, of the modelled enum (`WAITING`,
/// `RUNNING`, `AVAILABLE`, `CANCELLING`, `CANCELLED`, `ERROR`, from
/// `smithy_query shape=StatementState`).
const STATE_WAITING: &str = "WAITING";
const STATE_RUNNING: &str = "RUNNING";
const STATE_AVAILABLE: &str = "AVAILABLE";
const STATE_CANCELLED: &str = "CANCELLED";

/// The `SessionStatus` values this suite drives a cancel in, of the modelled enum
/// (`PROVISIONING`, `READY`, `FAILED`, `TIMEOUT`, `STOPPING`, `STOPPED`, from
/// `smithy_query shape=SessionStatus`).
const STATUS_PROVISIONING: &str = "PROVISIONING";
const STATUS_READY: &str = "READY";
const STATUS_FAILED: &str = "FAILED";
const STATUS_TIMEOUT: &str = "TIMEOUT";
const STATUS_STOPPING: &str = "STOPPING";
const STATUS_STOPPED: &str = "STOPPED";

/// An emulator with this service mounted on an engine the caller holds, so a suite can position
/// the instants the clock owes instead of waiting for them.
fn harness() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(Arc::clone(&engine));
    (router, engine)
}

/// Cancel the statement `statement` of the session `id`, asserting the call succeeds, and
/// answer the body it reported.
async fn cancel(router: &MultiServiceRouter, id: &str, statement: i64) -> Value {
    ok(
        router,
        "CancelStatement",
        &json!({ "SessionId": id, "Id": statement }),
    )
    .await
}

/// Hold the statement `statement` of the session `id` in `state`, with every state the clock
/// still owes it ahead of the clock — so a cancel lands on a statement in that state however
/// fast the host runs.
fn hold_statement_in(
    engine: &Arc<engine::InMemoryEngine>,
    id: &str,
    statement: i64,
    state: &str,
) {
    let store = engine.state::<ComAmazonawsGlueAwsglueState>();
    let mut store = store.lock();
    let entry = store
        .session_mut(REGION, id)
        .unwrap_or_else(|| panic!("{id} was created"));
    let held = entry
        .statements
        .iter_mut()
        .find(|held| i64::from(held.id) == statement)
        .unwrap_or_else(|| panic!("session {id:?} must hold statement {statement}"));
    held.state = state.to_string();
    held.settles_at = Some(far_future());
    held.rests_at = Some(far_future());
}

/// Record one statement on the session `id` that is still QUEUED: the session has taken it and
/// nothing has run its code yet, which is the one way a suite can observe whether a cancel
/// leaves the code owed an execution.
fn queue_statement(engine: &Arc<engine::InMemoryEngine>, id: &str, code: &str) -> i64 {
    let store = engine.state::<ComAmazonawsGlueAwsglueState>();
    let mut store = store.lock();
    let entry = store
        .session_mut(REGION, id)
        .unwrap_or_else(|| panic!("{id} was created"));
    let queued = StatementEntry::run(entry.next_statement_id, code, SystemTime::now());
    let statement = queued.id;
    entry.next_statement_id = statement.saturating_add(1);
    entry.statements.push(queued);
    i64::from(statement)
}

/// The stored record of the statement `statement` of the session `id`, for the parts of it no
/// response reports — whether its code is still owed an execution, and what its own execution
/// answered.
fn stored_statement(
    engine: &Arc<engine::InMemoryEngine>,
    id: &str,
    statement: i64,
) -> StatementEntry {
    let store = engine.state::<ComAmazonawsGlueAwsglueState>();
    let store = store.lock();
    store
        .session(REGION, id)
        .and_then(|session| {
            session
                .statements
                .iter()
                .find(|held| i64::from(held.id) == statement)
                .cloned()
        })
        .unwrap_or_else(|| panic!("session {id:?} must hold statement {statement}"))
}

/// The `State` every statement the session `id` lists reports, keyed by its `Id`.
async fn listed_statement_states(router: &MultiServiceRouter, id: &str) -> Vec<(i64, String)> {
    let page = ok(router, "ListStatements", &json!({ "SessionId": id })).await;
    page["Statements"]
        .as_array()
        .unwrap_or_else(|| panic!("ListStatements must report a Statements list, got {page}"))
        .iter()
        .map(|statement| {
            (
                statement["Id"].as_i64().unwrap_or_default(),
                statement["State"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// Assert that the statement `read` reports is a CANCELLED one: the state the model names for a
/// statement a cancel stopped, the instant it ended, and the output of a statement whose code
/// produced nothing a caller can read.
fn assert_cancelled(case: &str, read: &Value) {
    assert_eq!(
        read["State"].as_str(),
        Some(STATE_CANCELLED),
        "case {case}: expected {STATE_CANCELLED}, got {read}"
    );
    assert!(
        read["CompletedOn"].as_i64().is_some_and(|at| at > 0),
        "case {case}: a cancelled statement must carry the instant it ended, got {read}"
    );
    // "The status of the code execution output" is the state the statement ended in.
    assert_eq!(
        read.pointer("/Output/Status").and_then(Value::as_str),
        Some(STATE_CANCELLED),
        "case {case}: the output of a cancelled statement must report the state it ended in, \
         got {read}"
    );
    // A statement a cancel stopped produced nothing a caller can read, and nothing is
    // invented for it: no data, and no error of code that never answered.
    for member in ["/Output/Data", "/Output/ErrorName", "/Output/ErrorValue"] {
        assert!(
            read.pointer(member).is_none_or(Value::is_null),
            "case {case}: a cancelled statement reports no {member}, got {read}"
        );
    }
}

// ---------------------------------------------------------------------------
// What a cancel ends
// ---------------------------------------------------------------------------

/// A cancel ends the statement it names in the modelled cancelled state, whatever non-terminal
/// state that statement was in, and every later read of it reports the same record.
///
/// The rows differ along the state the cancel lands on and the status of the session it lands
/// in — including the two statuses in which the service is itself still moving the session's
/// runtime, which is a runtime the cancel can still reach.
#[tokio::test]
async fn a_cancel_ends_the_statement_it_names() {
    // (case, the session, the state the statement is held in, the status the session is in)
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "a statement the session has taken and not actioned",
            "taken",
            STATE_WAITING,
            STATUS_READY,
        ),
        (
            "a statement the runtime is actioning",
            "actioning",
            STATE_RUNNING,
            STATUS_READY,
        ),
        (
            "a statement of a session whose runtime is still coming up",
            "provisioning",
            STATE_WAITING,
            STATUS_PROVISIONING,
        ),
        (
            "a statement of a session whose runtime is being taken down",
            "stopping",
            STATE_RUNNING,
            STATUS_STOPPING,
        ),
    ];

    for (case, session, state, status) in &rows {
        let (router, engine) = harness();
        ready_session(&router, &engine, session).await;
        let statement = run(&router, session, "print('cancel me')").await;
        hold_statement_in(&engine, session, statement, state);
        if *status != STATUS_READY {
            force_session_status(&engine, session, status);
        }
        assert_eq!(
            get(&router, session, statement).await["State"].as_str(),
            Some(*state),
            "case {case}: the row's statement must be in {state} when the cancel lands"
        );

        let answer = cancel(&router, session, statement).await;
        // `CancelStatementResponse` carries no member: the record the call wrote is the whole
        // of what it asserts.
        assert!(
            answer
                .as_object()
                .is_none_or(serde_json::Map::is_empty),
            "case {case}: CancelStatement reports no member, got {answer}"
        );

        // Read back through the statement's own readers, and twice, so what the cancel wrote is
        // a record and not a one-off answer.
        for read_number in 1..=2 {
            let read = get(&router, session, statement).await;
            assert_cancelled(&format!("{case} (read {read_number})"), &read);
        }
        assert_eq!(
            listed_statement_states(&router, session).await,
            vec![(statement, STATE_CANCELLED.to_string())],
            "case {case}: the listing must report the statement the cancel ended"
        );
        // Nothing is owed to it any more: its code is owed no execution, and the clock owes it
        // no further state.
        let stored = stored_statement(&engine, session, statement);
        assert!(
            !stored.awaiting_execution,
            "case {case}: a cancelled statement owes its code no execution, got {stored:?}"
        );
        assert!(
            stored.settles_at.is_none() && stored.rests_at.is_none(),
            "case {case}: the clock owes a cancelled statement nothing further, got {stored:?}"
        );
    }
}

/// A cancel of a statement whose code never ran leaves it unexecuted: the execution it was owed
/// is owed no longer, so the calls that perform what a session still owes run nothing for it and
/// the record reports no output.
#[tokio::test]
async fn a_cancelled_statement_is_never_executed() {
    let (router, engine) = harness();
    let session = "queued";
    ready_session(&router, &engine, session).await;

    // Two statements the session has taken and nothing has run: the first is cancelled, the
    // second is left to be performed, so the cancel is told apart from a session that runs
    // nothing at all.
    let cancelled = queue_statement(&engine, session, "print('never runs')");
    let kept = queue_statement(&engine, session, "print('runs')");

    cancel(&router, session, cancelled).await;

    // The reads of a session's statements perform the executions it still owes, so this is
    // where a statement still owed one would be run.
    let settled = statement_at_rest(&router, &engine, session, kept).await;
    assert_eq!(
        settled["State"].as_str(),
        Some(STATE_AVAILABLE),
        "the statement the cancel did not name must still run to its end, got {settled}"
    );
    assert_eq!(
        settled
            .pointer("/Output/Data/TextPlain")
            .and_then(Value::as_str),
        Some("runs\n"),
        "the statement the cancel did not name must report what its code wrote, got {settled}"
    );

    let read = get(&router, session, cancelled).await;
    assert_cancelled("a cancelled statement", &read);
    let stored = stored_statement(&engine, session, cancelled);
    assert!(
        stored.outcome.is_none(),
        "a cancelled statement reports no execution of its own, got {stored:?}"
    );
}

/// A cancel ends exactly the statement it names: every other statement of the same session, and
/// every statement of every other session, is left in the state it was in.
///
/// The rows differ along which of the session's statements is cancelled, including the first and
/// the last of them.
#[tokio::test]
async fn a_cancel_leaves_every_other_statement_alone() {
    const STATEMENTS: i64 = 4;

    for target in 1..=STATEMENTS {
        let case = format!("cancelling statement {target} of {STATEMENTS}");
        let (router, engine) = harness();
        let session = "many";
        // A second session nothing in this row addresses: the cancel must leave it alone.
        let bystander = "bystander";
        ready_session(&router, &engine, session).await;
        ready_session(&router, &engine, bystander).await;

        for index in 0..STATEMENTS {
            run(&router, session, &format!("print({index})")).await;
        }
        let bystanding = run(&router, bystander, "print('bystander')").await;
        // Every statement of both sessions is held where its run put it, so the only change
        // either session reports is the one the cancel makes.
        make_owed_statement_states_due(&engine, session, far_future());
        make_owed_statement_states_due(&engine, bystander, far_future());

        cancel(&router, session, target).await;

        let expected: Vec<(i64, String)> = (1..=STATEMENTS)
            .map(|id| {
                let state = if id == target {
                    STATE_CANCELLED
                } else {
                    STATE_WAITING
                };
                (id, state.to_string())
            })
            .collect();
        assert_eq!(
            listed_statement_states(&router, session).await,
            expected,
            "case {case}: a cancel must end exactly the statement it names"
        );
        assert_eq!(
            listed_statement_states(&router, bystander).await,
            vec![(bystanding, STATE_WAITING.to_string())],
            "case {case}: a cancel must leave another session's statements alone"
        );
    }
}

/// A cancel of a statement that has already come to REST changes nothing: the state its own
/// execution decided stands, with the output that execution produced, and the call is reported
/// as the success it is however often it is repeated.
#[tokio::test]
async fn a_cancel_of_a_finished_statement_changes_nothing() {
    let (router, engine) = harness();
    let session = "finished";
    ready_session(&router, &engine, session).await;
    let statement = run(&router, session, "print('finished')").await;
    let settled = statement_at_rest(&router, &engine, session, statement).await;
    assert_eq!(
        settled["State"].as_str(),
        Some(STATE_AVAILABLE),
        "the row's statement must have come to rest before the cancel, got {settled}"
    );

    for attempt in 1..=2 {
        cancel(&router, session, statement).await;
        let read = get(&router, session, statement).await;
        assert_eq!(
            read["State"].as_str(),
            Some(STATE_AVAILABLE),
            "attempt {attempt}: a statement that came to rest keeps the state its execution \
             decided, got {read}"
        );
        assert_eq!(
            read.pointer("/Output/Data/TextPlain").and_then(Value::as_str),
            Some("finished\n"),
            "attempt {attempt}: a statement that came to rest keeps its output, got {read}"
        );
        assert_eq!(
            read["CompletedOn"], settled["CompletedOn"],
            "attempt {attempt}: a statement that came to rest keeps the instant it ended, got \
             {read}"
        );
    }
}

/// A second cancel of a statement the first one ended changes nothing either: the record the
/// first cancel wrote is what every later read reports.
#[tokio::test]
async fn a_repeated_cancel_keeps_the_record_the_first_one_wrote() {
    let (router, engine) = harness();
    let session = "repeated";
    ready_session(&router, &engine, session).await;
    let statement = run(&router, session, "print('repeat')").await;
    make_owed_statement_states_due(&engine, session, far_future());

    cancel(&router, session, statement).await;
    let first = get(&router, session, statement).await;
    assert_cancelled("the first cancel", &first);

    for attempt in 2..=3 {
        cancel(&router, session, statement).await;
        let read = get(&router, session, statement).await;
        assert_eq!(
            read, first,
            "attempt {attempt}: a repeated cancel must report the record the first one wrote, \
             got {read}"
        );
    }
}

// ---------------------------------------------------------------------------
// The addresses a cancel refuses
// ---------------------------------------------------------------------------

/// An address a cancel cannot resolve is refused, and nothing is written: a `SessionId` this
/// endpoint holds no session under is a miss worded by the statement surface, an `Id` outside the
/// id space of the session it was asked for is a statement miss, and an `Id` INSIDE that space
/// the session does not hold is refused as a state of the session.
#[tokio::test]
async fn a_cancel_of_an_address_nothing_holds_is_refused() {
    let (router, engine) = harness();
    let session = "held";
    ready_session(&router, &engine, session).await;
    let held = run(&router, session, "print('held')").await;
    make_owed_statement_states_due(&engine, session, far_future());

    // A session this endpoint never created, in every form that resolves to nothing.
    for (case, id) in [
        ("an id nothing created", "absent"),
        ("a prefix of a stored id", "hel"),
        ("a stored id in another case", "HELD"),
    ] {
        let (status, body) = call(
            &router,
            "CancelStatement",
            &json!({ "SessionId": id, "Id": held }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: a cancel on an unknown session must be refused, got {status} with \
             {body}"
        );
        assert!(
            error_code(&body).ends_with("EntityNotFoundException"),
            "case {case}: expected EntityNotFoundException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            messages::session_id_not_found(id),
            "case {case}: the refusal must name the member that resolved to nothing, got {body}"
        );
    }

    // The same session through another Region's endpoint: a session is served only by the
    // endpoint that created it.
    for region in ["eu-west-1", "us-west-2"] {
        let (status, body) = call_in_region(
            &router,
            region,
            "CancelStatement",
            &json!({ "SessionId": session, "Id": held }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {region}: a session is reachable only through its own endpoint, got {status} \
             with {body}"
        );
        assert_eq!(
            error_message(&body),
            messages::session_id_not_found(session),
            "case {region}: expected the statement surface's session miss, got {body}"
        );
    }

    // An id the session does not hold, on either side of its own id space: the ids a session
    // mints count up from the first, so the ones it has minted and the one it would mint next
    // name statement slots of this session's runtime, and every other id names no statement of
    // any session.
    //
    // (case, the id asked for, the modelled error, the sentence it carries)
    let misses: Vec<(&str, i64, &str, String)> = vec![
        (
            "the id the session would mint next",
            held + 1,
            "IllegalSessionStateException",
            messages::STATEMENT_ILLEGAL_SESSION_STATUS.to_string(),
        ),
        (
            "one past the id space",
            held + 2,
            "EntityNotFoundException",
            messages::statement_not_found((held + 2) as i32),
        ),
        (
            "far above the id space",
            held + 987_654,
            "EntityNotFoundException",
            messages::statement_not_found((held + 987_654) as i32),
        ),
        (
            // "default 0" (`IntegerValue`): the id a request that named none carries, which is
            // below the first id a session mints.
            "the modelled default id",
            0,
            "EntityNotFoundException",
            messages::statement_not_found(0),
        ),
        (
            "an id below the id space",
            -1,
            "EntityNotFoundException",
            messages::statement_not_found(-1),
        ),
    ];

    for (case, id, expected_code, expected_message) in &misses {
        let (status, body) = call(
            &router,
            "CancelStatement",
            &json!({ "SessionId": session, "Id": id }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: a cancel of a statement nothing recorded must be refused, got \
             {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with(expected_code),
            "case {case}: expected {expected_code} for id {id}, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            &error_message(&body),
            expected_message,
            "case {case}: unexpected wording for id {id}, got {body}"
        );
    }

    // Every refusal above left the session's one statement exactly where it was.
    assert_eq!(
        stored_statement_count(&engine, session),
        1,
        "a refused cancel must record nothing"
    );
    let read = get(&router, session, held).await;
    assert_eq!(
        read["State"].as_str(),
        Some(STATE_WAITING),
        "a refused cancel must leave the session's statement where it was, got {read}"
    );
}

/// A cancel addressed at a session whose runtime has ENDED is refused as invalid input: the
/// statements of a session are held by the runtime it is, and a session whose environment never
/// came up, whose own timeout ended it or that a stop took down has none a statement could be
/// stopped on.
///
/// The rows are the three statuses in which a session has ended, of the modelled
/// `SessionStatus` enum.
#[tokio::test]
async fn a_cancel_on_a_session_that_has_ended_is_refused() {
    for (case, session, status) in [
        (
            "a session whose runtime never came up",
            "ended-failed",
            STATUS_FAILED,
        ),
        (
            "a session its own timeout ended",
            "ended-timeout",
            STATUS_TIMEOUT,
        ),
        (
            "a session a stop took down",
            "ended-stopped",
            STATUS_STOPPED,
        ),
    ] {
        let (router, engine) = harness();
        ready_session(&router, &engine, session).await;
        let statement = run(&router, session, "print('ended')").await;
        make_owed_statement_states_due(&engine, session, far_future());
        force_session_status(&engine, session, status);

        let (http, body) = call(
            &router,
            "CancelStatement",
            &json!({ "SessionId": session, "Id": statement }),
        )
        .await;
        assert_eq!(
            http, 400,
            "case {case}: a cancel on a session with no runtime must be refused, got {http} \
             with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {} in {body}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            messages::session_not_ready(session, status),
            "case {case}: the refusal must name the session and the status it is in, got {body}"
        );

        // The refused cancel wrote nothing: the record is read off the store, because a session
        // that has ended refuses the reads of its own statement surface too.
        let stored = stored_statement(&engine, session, statement);
        assert_eq!(
            stored.state, STATE_WAITING,
            "case {case}: a refused cancel must leave the statement where it was, got {stored:?}"
        );
        assert!(
            stored.completed_on.is_none(),
            "case {case}: a refused cancel must not end the statement, got {stored:?}"
        );
    }
}
