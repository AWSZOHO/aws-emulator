// SPDX-License-Identifier: CC0-1.0

//! What an interactive session and its statements report of the CODE they run: the progress of
//! that code, the status of the execution that produced one statement's output, the text that
//! output carries, and the `Id` space the statements of a session are addressed by.
//!
//! RULE: a session and a statement each report their code execution as a SHARE of what there is
//! to run — all of it once there is none left to wait for, none while there still is — but a
//! LISTING of sessions publishes no such share: it serves `Session$Progress` as that member's
//! own modelled default for every session it pages over. The `Status` of a statement's output is
//! the status of the EXECUTION that produced it rather than the state the statement itself rests
//! in, that output's text is what the code WROTE with the terminator of its last line dropped,
//! and the `Id` a session mints for its first statement is the one the model documents as that
//! member's default, the sequence counting up from there.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is HTTP behaviour over state the service really holds.
//!
//! The rows differ along what the rule generalises over: the status the session is in, how many
//! of its statements have finished and how far along they are, what a cell's execution came to,
//! and what shape the text a cell wrote has. The spans a statement's lifecycle takes are made
//! due THROUGH THE STORE rather than slept for, so nothing here depends on how fast the host
//! runs.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::{
    ComAmazonawsGlueAwsglueState, StatementEntry, FIRST_STATEMENT_ID, SESSION_PROGRESS,
    STATEMENT_OUTPUT_STATUS_ERROR, STATEMENT_OUTPUT_STATUS_OK,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::job_runs::{emulator_with_engine, far_future};
use crate::statements::{
    create_session, force_session_status, get, make_owed_statement_states_due, ready_session, run,
    statement_at_rest,
};
use crate::wire::{ok, REGION};

/// The `SessionStatus` values this suite holds a session in, of the modelled enum
/// (`PROVISIONING`, `READY`, `FAILED`, `TIMEOUT`, `STOPPING`, `STOPPED`, from
/// `smithy_query shape=SessionStatus`).
const STATUS_PROVISIONING: &str = "PROVISIONING";
const STATUS_READY: &str = "READY";
const STATUS_FAILED: &str = "FAILED";
const STATUS_STOPPED: &str = "STOPPED";
const STATUS_STOPPING: &str = "STOPPING";
const STATUS_TIMEOUT: &str = "TIMEOUT";

/// The `StatementState` a cell that ran to its end comes to rest in, of the modelled enum
/// (`WAITING`, `RUNNING`, `AVAILABLE`, `CANCELLING`, `CANCELLED`, `ERROR`, from
/// `smithy_query shape=StatementState`).
const STATE_AVAILABLE: &str = "AVAILABLE";

/// The `StatementState` a statement whose code failed comes to rest in. See
/// [`STATE_AVAILABLE`].
const STATE_ERROR: &str = "ERROR";

/// A code execution that has nothing left to run, and one that has all of it left: the two
/// ends of `Session$Progress` and `Statement$Progress`, both `DoubleValue` members whose
/// documented `default` is 0 (`smithy_query shape=Session`, `shape=Statement`).
const ALL_OF_IT: f64 = 1.0;
const NONE_OF_IT: f64 = 0.0;

/// How far apart two progress figures may be and still count as the same share.
const PROGRESS_TOLERANCE: f64 = 1e-9;

/// How a seeded statement of a row is HELD.
#[derive(Clone, Copy, Debug)]
enum Held {
    /// Submitted, and still owed the state its own execution decided: there is code of it
    /// left to run.
    InFlight,
    /// Come to rest in the state a cell that ran to its end reaches: there is none left.
    Finished,
}

/// Give the session `session` one statement per entry of `held`, in the state that entry
/// names — written through the store, so a row fixes how far along its statements are rather
/// than racing the clock to get them there. No seeded statement is owed an execution: this
/// suite is about what a session REPORTS of the code it holds.
fn seed_statements(engine: &Arc<engine::InMemoryEngine>, session: &str, held: &[Held]) {
    let state = engine.state::<ComAmazonawsGlueAwsglueState>();
    let mut store = state.lock();
    let entry = store
        .session_mut(REGION, session)
        .unwrap_or_else(|| panic!("the store must hold session {session:?}"));
    let now = SystemTime::now();
    entry.statements = held
        .iter()
        .enumerate()
        .map(|(index, held)| {
            let id = FIRST_STATEMENT_ID + i32::try_from(index).expect("a row holds few");
            let mut statement = StatementEntry::run(id, &format!("print({id})"), now);
            statement.awaiting_execution = false;
            match held {
                Held::InFlight => statement.settles_at = Some(far_future()),
                Held::Finished => {
                    statement.settles_at = None;
                    statement.state = STATE_AVAILABLE.to_string();
                    statement.completed_on = Some(now);
                }
            }
            statement
        })
        .collect();
    entry.next_statement_id = FIRST_STATEMENT_ID + i32::try_from(held.len()).expect("few");
}

/// The `Session` the `GetSession` answer for `id` reports.
async fn read_session(router: &MultiServiceRouter, id: &str) -> Value {
    let read = ok(router, "GetSession", &json!({ "Id": id })).await;
    read.get("Session")
        .cloned()
        .unwrap_or_else(|| panic!("GetSession must answer a Session, got {read}"))
}

/// The `Session` the `ListSessions` listing reports for `id`: the other reader of the same
/// record, so a member the two disagree on is a member one of them invented.
async fn listed_session(router: &MultiServiceRouter, id: &str) -> Value {
    let listed = ok(router, "ListSessions", &json!({})).await;
    listed["Sessions"]
        .as_array()
        .unwrap_or_else(|| panic!("ListSessions must answer a Sessions list, got {listed}"))
        .iter()
        .find(|session| session["Id"].as_str() == Some(id))
        .cloned()
        .unwrap_or_else(|| panic!("ListSessions must list the session {id:?}, got {listed}"))
}

/// The `Progress` a read reports, which every reader of a session or a statement reports as a
/// figure rather than leaving absent: both members carry a documented `default`, so a client
/// reads the share off the answer instead of inferring it from a missing member.
fn progress_of(case: &str, read: &Value) -> f64 {
    read["Progress"].as_f64().unwrap_or_else(|| {
        panic!("case {case}: the read must report a Progress figure, got {read}")
    })
}

/// Assert that `read` reports the share `expected` of its code execution.
fn assert_progress(case: &str, read: &Value, expected: f64) {
    let actual = progress_of(case, read);
    assert!(
        (actual - expected).abs() < PROGRESS_TOLERANCE,
        "case {case}: expected a code execution progress of {expected}, got {actual} in {read}"
    );
}

/// The progress the READ of a session reports is the share of the code it has taken that it
/// has nothing left to run of, and none of it at all while its runtime has not come up —
/// while the LISTING beside it publishes no share at all: every listed session carries the
/// modelled default of `Session$Progress`, whatever that session has taken or finished.
///
/// The rows span the two things that share turns on: whether the session's own runtime has come
/// up, and how many of the statements it has taken have finished. Each row is asserted through
/// BOTH readers, so the listing cannot pick the read's figure up and the read cannot lose it.
#[tokio::test]
async fn a_session_reports_the_share_of_its_code_it_has_nothing_left_to_run() {
    // (case, the session, the status it is held in, how its statements are held, the share)
    let rows: Vec<(&str, &str, &str, Vec<Held>, f64)> = vec![
        (
            "a session whose runtime is still being provisioned",
            "provisioning",
            STATUS_PROVISIONING,
            Vec::new(),
            NONE_OF_IT,
        ),
        (
            "a session whose runtime never came up",
            "never-up",
            STATUS_FAILED,
            Vec::new(),
            NONE_OF_IT,
        ),
        (
            "a ready session that has taken no statement",
            "nothing-taken",
            STATUS_READY,
            Vec::new(),
            ALL_OF_IT,
        ),
        (
            "a ready session whose only statement is still in flight",
            "one-in-flight",
            STATUS_READY,
            vec![Held::InFlight],
            NONE_OF_IT,
        ),
        (
            "a ready session whose only statement has finished",
            "one-finished",
            STATUS_READY,
            vec![Held::Finished],
            ALL_OF_IT,
        ),
        (
            "a ready session with one of two statements finished",
            "half-finished",
            STATUS_READY,
            vec![Held::Finished, Held::InFlight],
            0.5,
        ),
        (
            "a ready session with one of four statements finished",
            "quarter-finished",
            STATUS_READY,
            vec![
                Held::Finished,
                Held::InFlight,
                Held::InFlight,
                Held::InFlight,
            ],
            0.25,
        ),
        (
            "a ready session whose statements have every one finished",
            "all-finished",
            STATUS_READY,
            vec![Held::Finished, Held::Finished, Held::Finished],
            ALL_OF_IT,
        ),
        (
            "a session a stop took down, which has nothing left to run",
            "taken-down",
            STATUS_STOPPED,
            Vec::new(),
            ALL_OF_IT,
        ),
        (
            "a session a stop took down after its statement had finished",
            "taken-down-after-finishing",
            STATUS_STOPPED,
            vec![Held::Finished],
            ALL_OF_IT,
        ),
        (
            "a session its own timeout ended",
            "timed-out",
            STATUS_TIMEOUT,
            Vec::new(),
            ALL_OF_IT,
        ),
        (
            "a session whose runtime is being taken down",
            "being-taken-down",
            STATUS_STOPPING,
            Vec::new(),
            ALL_OF_IT,
        ),
    ];

    let (router, engine) = emulator_with_engine();
    for (case, session, status, held, expected) in &rows {
        create_session(&router, session, json!({})).await;
        force_session_status(&engine, session, status);
        seed_statements(&engine, session, held);

        let read = read_session(&router, session).await;
        assert_eq!(
            read["Status"].as_str(),
            Some(*status),
            "case {case}: the row's session must be held in {status}, got {read}"
        );
        assert_progress(case, &read, *expected);

        // The listing of the same record publishes the member's modelled default instead of
        // that share, and everything else it reports is what the read reports.
        let listed = listed_session(&router, session).await;
        assert_progress(case, &listed, SESSION_PROGRESS);
        assert_eq!(
            listed["Status"].as_str(),
            read["Status"].as_str(),
            "case {case}: the listing must report the status the read does, got {listed}"
        );
        assert_eq!(
            listed["Role"].as_str(),
            read["Role"].as_str(),
            "case {case}: the listing must report the role the read does, got {listed}"
        );
    }
}

/// A statement reports all of its code execution once it has come to rest and none of it
/// before, its output names the status of the EXECUTION that produced it, the READ of the
/// session it runs on reports the same share the statement does, and the LISTING of that
/// session reports the modelled default throughout.
///
/// The rows differ along what the cell's own execution came to.
#[tokio::test]
async fn a_statement_reports_its_execution_and_the_status_that_execution_came_to() {
    // (case, the session, the cell, the state it rests in, the status its output names)
    let rows: Vec<(&str, &str, &str, &str, &str)> = vec![
        (
            "a cell that ran to its end",
            "ran-to-its-end",
            "print(27 * 5)",
            STATE_AVAILABLE,
            STATEMENT_OUTPUT_STATUS_OK,
        ),
        (
            "a cell that raised",
            "raised",
            "raise ValueError('the partition is malformed')",
            STATE_ERROR,
            STATEMENT_OUTPUT_STATUS_ERROR,
        ),
    ];

    for (case, session, code, state, status) in &rows {
        let (router, engine) = emulator_with_engine();
        ready_session(&router, &engine, session).await;

        let id = run(&router, session, code).await;
        // Before anything has finished: the statement has all of its execution left, and so
        // has the session that is running it. Every state the clock still owes the statement
        // is held open through the store, so what is read is a statement that has not
        // finished rather than one that has not finished YET on this host.
        make_owed_statement_states_due(&engine, session, far_future());
        let submitted = get(&router, session, id).await;
        assert_progress(case, &submitted, NONE_OF_IT);
        assert_progress(case, &read_session(&router, session).await, NONE_OF_IT);
        // The listing publishes no share of a session's code execution, before the code has
        // run as much as after it.
        assert_progress(
            case,
            &listed_session(&router, session).await,
            SESSION_PROGRESS,
        );

        let settled = statement_at_rest(&router, &engine, session, id).await;
        assert_eq!(
            settled["State"].as_str(),
            Some(*state),
            "case {case}: expected the statement to come to rest in {state}, got {settled}"
        );
        assert_progress(case, &settled, ALL_OF_IT);
        assert_eq!(
            settled.pointer("/Output/Status").and_then(Value::as_str),
            Some(*status),
            "case {case}: the output must name the status of the execution that produced it, \
             got {settled}"
        );
        // The listing of the session's statements projects the same record the single read
        // does, so it reports that same share and that same status.
        let listed = ok(
            &router,
            "ListStatements",
            &json!({ "SessionId": session }),
        )
        .await;
        let first = listed
            .pointer("/Statements/0")
            .cloned()
            .unwrap_or_else(|| panic!("case {case}: expected a listed statement, got {listed}"));
        assert_progress(case, &first, ALL_OF_IT);
        assert_eq!(
            first.pointer("/Output/Status").and_then(Value::as_str),
            Some(*status),
            "case {case}: the listing must report the status the read does, got {first}"
        );
        // A session with nothing left to run reports all of its code execution to the read of
        // it, and the listing beside that read still reports the member's modelled default.
        assert_progress(case, &read_session(&router, session).await, ALL_OF_IT);
        assert_progress(
            case,
            &listed_session(&router, session).await,
            SESSION_PROGRESS,
        );
    }
}

/// The text a statement's output carries is what the cell WROTE, with the terminator of its
/// last line dropped and nothing else touched.
///
/// The rows differ along the shape of what the code wrote: one line, several, a line that
/// ends in no terminator of its own, an output whose last line is blank, and nothing at all.
#[tokio::test]
async fn the_output_text_is_what_the_cell_wrote_without_its_last_line_terminator() {
    // (case, the session, the cell, the text its output must carry)
    let rows: Vec<(&str, &str, &str, Option<&str>)> = vec![
        (
            "one line of output",
            "one-line",
            "print(27 * 5)",
            Some("135"),
        ),
        (
            "several lines of output",
            "several-lines",
            "for row in range(3):\n    print(row)",
            Some("0\n1\n2"),
        ),
        (
            "output the code ended with no terminator of its own",
            "no-terminator",
            "print('tail', end='')",
            Some("tail"),
        ),
        (
            "output whose last line is blank",
            "blank-last-line",
            "print('row')\nprint()",
            Some("row\n"),
        ),
        (
            "a cell that wrote nothing",
            "wrote-nothing",
            "rows = 1 + 1",
            None,
        ),
    ];

    for (case, session, code, expected) in &rows {
        let (router, engine) = emulator_with_engine();
        ready_session(&router, &engine, session).await;

        let id = run(&router, session, code).await;
        let settled = statement_at_rest(&router, &engine, session, id).await;
        assert_eq!(
            settled["State"].as_str(),
            Some(STATE_AVAILABLE),
            "case {case}: the row's cell must run to its end, got {settled}"
        );
        assert_eq!(
            settled
                .pointer("/Output/Data/TextPlain")
                .and_then(Value::as_str),
            *expected,
            "case {case}: expected the output text {expected:?}, got {settled}"
        );
    }
}

/// The `Id` a session mints for its first statement is the one the model documents as that
/// member's default, the sequence counts up from there, and every id it minted reads back.
///
/// The rows are the successive statements of one session: the id the run answered is the id
/// the read reports, for the FIRST one as much as for the ones behind it.
#[tokio::test]
async fn a_sessions_statement_ids_count_up_from_the_documented_default() {
    let (router, engine) = emulator_with_engine();
    let session = "id-space";
    ready_session(&router, &engine, session).await;

    // `Statement$Id` is an `IntegerValue` whose documented `default` is 0
    // (`smithy_query shape=Statement`), so that is the id of a session's first statement.
    let mut minted = Vec::new();
    for index in 0..4_i64 {
        let id = run(&router, session, &format!("print({index})")).await;
        assert_eq!(
            id,
            i64::from(FIRST_STATEMENT_ID) + index,
            "statement {index} of a session must be minted the id its sequence counts to, got \
             {id}"
        );
        minted.push(id);
    }
    assert_eq!(
        minted.first().copied(),
        Some(0),
        "the first statement of a session must carry the id the model defaults to, got \
         {minted:?}"
    );

    // Every id the session minted — the first one included — reads back as the statement the
    // run recorded under it, rather than being refused.
    for id in &minted {
        let read = get(&router, session, *id).await;
        assert_eq!(
            read["Id"].as_i64(),
            Some(*id),
            "the read of statement {id} must report the id it was asked for, got {read}"
        );
        assert_eq!(
            read["Code"].as_str(),
            Some(format!("print({id})").as_str()),
            "the read of statement {id} must report the code the run submitted, got {read}"
        );
    }
}
