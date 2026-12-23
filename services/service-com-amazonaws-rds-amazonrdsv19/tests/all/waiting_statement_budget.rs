// SPDX-License-Identifier: CC0-1.0

//! What bounds a statement that WAITS inside the engine, end to end over a PostgreSQL
//! session on the endpoint a DB instance publishes.
//!
//! RULE: a statement runs to COMPLETION, however long it takes, unless the session's own
//! `statement_timeout` cancels it — the parameter whose own default is 0, "which disables
//! the timeout", and which a managed server's default parameter group leaves there. A
//! statement that IS cancelled is answered with PostgreSQL's own cancellation: SQLSTATE
//! `57014` (`query_canceled`) and the sentence that engine words a `statement_timeout` with.
//! The rule holds whatever the statement is: the engine's progress handler cannot interrupt
//! a function that is waiting, so the session's deadline is the only thing that can, and
//! every path that reaches the engine carries it — a plain query, and a statement whose own
//! predicate is run first to identify the rows it would lock. (The endpoint keeps a
//! last-resort ceiling far above any of the waits below, so a statement that does not
//! terminate on its own stays interruptible; nothing here reaches it.)
//!
//! The rows below differ along what the rule generalises over: which statement form reaches
//! the engine (a query, an update, a delete — the last two being the ones whose predicate is
//! run on their behalf before they are), and whether the session put a timeout in force. The
//! waits the served rows ask for are longer than the span this endpoint used to cut a
//! statement off at, so a row that comes back served can only have come back from a statement
//! that was allowed to finish; the cancelled rows ask for a wait far longer than the timeout
//! they run under, so what is observed there is the timeout and never the argument.

use std::time::{Duration, Instant};

use service_com_amazonaws_rds_amazonrdsv19::state::data_plane::sql_engine::STATEMENT_TIMEOUT_CANCELLATION;

use crate::db_instance_engine_endpoint::{
    available_instance, postgres_login, PostgresSession, Transport, DATABASE, MASTER_PASSWORD,
    MASTER_USER,
};
use crate::db_instances::emulator;

/// The SQLSTATE PostgreSQL reports a cancelled statement with (`query_canceled`).
const QUERY_CANCELED: &str = "57014";

/// How long a statement that must be SERVED asks the engine to wait, in seconds.
///
/// Longer than the span this endpoint used to stop a statement at, so a served row is
/// evidence the statement ran to its own end, and short enough that the suite stays quick.
const SERVED_WAIT_SECONDS: u64 = 7;

/// How long a statement that must be CANCELLED asks the engine to wait: far past the
/// timeout below, so a statement that served the wait cannot be mistaken for one the
/// timeout cancelled.
const CANCELLED_WAIT_SECONDS: u64 = 60;

/// The session's own `statement_timeout`, in milliseconds, for the rows that put one in
/// force.
const SESSION_TIMEOUT_MS: u64 = 300;

/// The longest a statement cancelled on its session's timeout may take to come back: far
/// over [`SESSION_TIMEOUT_MS`], far under [`CANCELLED_WAIT_SECONDS`].
const CANCELLED_WITHIN: Duration = Duration::from_secs(20);

/// What a row expects of its statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expectation {
    /// The session set no `statement_timeout`, so the statement runs to completion.
    Served,
    /// The session's `statement_timeout` cancels it.
    Cancelled,
}

/// One row: a statement that waits, and what the session it runs under does to it.
struct Row {
    case: &'static str,
    /// The statement, carrying a wait the engine really performs.
    sql: String,
    /// `statement_timeout` as the session sets it: `0` disables it.
    timeout_ms: u64,
    expectation: Expectation,
}

fn rows() -> Vec<Row> {
    let served = SERVED_WAIT_SECONDS;
    let cancelled = CANCELLED_WAIT_SECONDS;
    vec![
        Row {
            case: "a query that waits, with no statement_timeout in force",
            sql: format!("SELECT pg_sleep({served})"),
            timeout_ms: 0,
            expectation: Expectation::Served,
        },
        Row {
            case: "an update whose own predicate waits, with no statement_timeout in force",
            sql: format!(
                "UPDATE emu_waits SET note = 'changed' WHERE id = 1 AND pg_sleep({served}) \
                 IS NULL"
            ),
            timeout_ms: 0,
            expectation: Expectation::Served,
        },
        Row {
            case: "a query that waits, with the session's statement_timeout in force",
            sql: format!("SELECT pg_sleep({cancelled})"),
            timeout_ms: SESSION_TIMEOUT_MS,
            expectation: Expectation::Cancelled,
        },
        Row {
            case: "an update whose own predicate waits, with the timeout in force",
            sql: format!(
                "UPDATE emu_waits SET note = 'never' WHERE id = 1 AND pg_sleep({cancelled}) \
                 IS NULL"
            ),
            timeout_ms: SESSION_TIMEOUT_MS,
            expectation: Expectation::Cancelled,
        },
        Row {
            case: "a delete whose own predicate waits, with the timeout in force",
            sql: format!("DELETE FROM emu_waits WHERE pg_sleep({cancelled}) IS NULL"),
            timeout_ms: SESSION_TIMEOUT_MS,
            expectation: Expectation::Cancelled,
        },
    ]
}

/// Open a session as the master user on a PostgreSQL instance's published endpoint.
async fn session(address: &str, port: u16) -> PostgresSession {
    postgres_login(
        address,
        port,
        Transport::Tls,
        MASTER_USER,
        MASTER_PASSWORD,
        Some(DATABASE),
    )
    .await
    .expect("the master user must be admitted")
}

/// Run `sql`, which must succeed: the table and the row the predicates above are written
/// against.
async fn run(session: &mut PostgresSession, sql: &str) {
    if let Err(refusal) = session.query(sql).await {
        panic!("{sql:?} must run, got {refusal:?}");
    }
}

#[tokio::test]
async fn a_waiting_statement_runs_to_completion_unless_its_session_cancels_it() {
    let router = emulator();
    let (address, port) = available_instance(
        &router,
        "emu-waiting-postgres",
        "postgres",
        &[("EngineVersion", "16.4".to_string())],
    )
    .await;
    let mut session = session(&address, port).await;
    run(
        &mut session,
        "CREATE TABLE emu_waits (id INT PRIMARY KEY, note TEXT)",
    )
    .await;
    run(
        &mut session,
        "INSERT INTO emu_waits (id, note) VALUES (1, 'before')",
    )
    .await;

    for row in rows() {
        let case = row.case;
        run(
            &mut session,
            &format!("SET statement_timeout = {}", row.timeout_ms),
        )
        .await;
        let started = Instant::now();
        let answer = session.query(&row.sql).await;
        let elapsed = started.elapsed();
        match (row.expectation, answer) {
            (Expectation::Served, Ok(_)) => {}
            (Expectation::Cancelled, Err(refusal)) => {
                assert_eq!(
                    (refusal.code.as_str(), refusal.message.as_str()),
                    (QUERY_CANCELED, STATEMENT_TIMEOUT_CANCELLATION),
                    "case {case:?}: the cancellation must be PostgreSQL's own, got {refusal:?}"
                );
                assert!(
                    elapsed < CANCELLED_WITHIN,
                    "case {case:?}: the statement must stop at its session's timeout rather \
                     than after the {CANCELLED_WAIT_SECONDS}s its predicate asked for, got \
                     {elapsed:?}"
                );
            }
            (expectation, got) => panic!(
                "case {case:?}: expected {expectation:?} for {:?}, got {got:?} after \
                 {elapsed:?}",
                row.sql
            ),
        }
    }

    // What each kind of statement left behind: the update that was SERVED wrote its row, and
    // every statement a timeout cancelled changed nothing — the row is neither the value a
    // cancelled update named nor deleted.
    let answer = session
        .query("SELECT note FROM emu_waits WHERE id = 1")
        .await;
    let rows = answer.unwrap_or_else(|refusal| panic!("the row must be readable, got {refusal:?}"));
    assert_eq!(
        rows.only(),
        Some("changed"),
        "expected the served update's own value and nothing a cancelled statement did, got \
         {rows:?}"
    );
}
