// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for how a session on a DB instance's engine endpoint ENDS.
//!
//! The rule under test: a client that closes its session says so in its engine's own protocol
//! — PostgreSQL's `Terminate`, MySQL's `COM_QUIT` — and the server ANSWERS it by ending the
//! connection in an orderly way: the stream is shut down and closed, so the client reading it
//! sees end-of-file. On a session the wire upgraded to TLS that orderly end is the TLS one, a
//! `close_notify` before the close; a TLS stream that stops without it is not an end a client
//! stack can tell from a truncation, and a client that waits for its peer's notify as it closes
//! waits for a notify that never comes.
//!
//! That is the LAST exchange of every session a driver opens, so nothing a client does after
//! its work is done — closing the connection and tearing its estate down — can return until the
//! server has made it.
//!
//! The rows span what the rule generalises over: both wires this emulator speaks, a session in
//! the clear and one the wire upgraded to TLS in band, the engine release (the PostgreSQL line
//! whose `rds.force_ssl` default admits a plaintext login and the current line, whose default
//! does not), and what the client left behind — a transaction it ended itself and one it did
//! not, which the server's own teardown rolls back.
//!
//! Every client here is the wire client the endpoint suites share
//! (`crate::db_instance_engine_endpoint`), so what drives the server is the protocol a stock
//! driver speaks; every wait is bounded by a deadline far longer than anything this emulator
//! does on that path, and nothing asserts how long a close took.

use crate::db_instance_engine_endpoint::{
    available_instance, mysql_login, postgres_login, SessionEnd, Transport, MASTER_PASSWORD,
    MASTER_USER,
};
use crate::db_instances::emulator;

/// `[(name, value.to_string()), ..]` — the query parameters of one call.
macro_rules! params {
    ($($name:expr => $value:expr),* $(,)?) => {
        [$(($name, $value.to_string())),*]
    };
}

/// One session, and how it was ended.
struct Case {
    /// What this row varies, named in every assertion.
    case: &'static str,
    identifier: &'static str,
    engine: &'static str,
    version: &'static str,
    transport: Transport,
    /// Whether the client ends the transaction it opened before it closes, as a driver whose
    /// `close()` rolls back does — the other row leaves it open, and the server's own teardown
    /// is what ends it.
    ends_the_transaction: bool,
}

/// The engine releases the rows run on: the PostgreSQL line whose `rds.force_ssl` default is 0,
/// so a plaintext session is admitted, the current line, whose default is 1, and the MySQL
/// release the sibling endpoint suites use.
const POSTGRES_PLAINTEXT_LINE: &str = "14.13";
const POSTGRES_CURRENT_LINE: &str = "17.2";
const MYSQL_LINE: &str = "8.0.39";

const CASES: &[Case] = &[
    Case {
        case: "a plaintext postgres session that ended its transaction",
        identifier: "emu-close-pg-plain",
        engine: "postgres",
        version: POSTGRES_PLAINTEXT_LINE,
        transport: Transport::Plaintext,
        ends_the_transaction: true,
    },
    Case {
        case: "a TLS postgres session that ended its transaction",
        identifier: "emu-close-pg-tls",
        engine: "postgres",
        version: POSTGRES_PLAINTEXT_LINE,
        transport: Transport::Tls,
        ends_the_transaction: true,
    },
    Case {
        case: "a TLS postgres session of the current line that left its transaction open",
        identifier: "emu-close-pg-current",
        engine: "postgres",
        version: POSTGRES_CURRENT_LINE,
        transport: Transport::Tls,
        ends_the_transaction: false,
    },
    Case {
        case: "a plaintext mysql session that ended its transaction",
        identifier: "emu-close-my-plain",
        engine: "mysql",
        version: MYSQL_LINE,
        transport: Transport::Plaintext,
        ends_the_transaction: true,
    },
    Case {
        case: "a TLS mysql session that left its transaction open",
        identifier: "emu-close-my-tls",
        engine: "mysql",
        version: MYSQL_LINE,
        transport: Transport::Tls,
        ends_the_transaction: false,
    },
];

/// The statements a client runs before it closes: it opens a transaction, reads inside it, and
/// — where the row says so — ends it, which is the round trip a driver that rolls back as it
/// closes makes.
fn statements(row: &Case) -> Vec<&'static str> {
    let mut statements = match row.engine {
        "postgres" => vec!["BEGIN", "SELECT 1"],
        _ => vec!["START TRANSACTION", "SELECT 1"],
    };
    if row.ends_the_transaction {
        statements.push("ROLLBACK");
    }
    statements
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_closing_client_is_answered_with_the_orderly_end_of_its_connection() {
    let router = emulator();
    for row in CASES {
        let (address, port) = available_instance(
            &router,
            row.identifier,
            row.engine,
            &params!["EngineVersion" => row.version],
        )
        .await;

        let ended = match row.engine {
            "postgres" => {
                let mut session = postgres_login(
                    &address,
                    port,
                    row.transport,
                    MASTER_USER,
                    MASTER_PASSWORD,
                    None,
                )
                .await
                .unwrap_or_else(|refusal| {
                    panic!(
                        "case {:?}: the master user must be admitted, got {refusal:?}",
                        row.case
                    )
                });
                for statement in statements(row) {
                    session.query(statement).await.unwrap_or_else(|refusal| {
                        panic!(
                            "case {:?}: the server answers {statement:?}, got {refusal:?}",
                            row.case
                        )
                    });
                }
                session.terminate().await
            }
            _ => {
                let mut session = mysql_login(
                    &address,
                    port,
                    row.transport,
                    MASTER_USER,
                    MASTER_PASSWORD,
                    None,
                )
                .await
                .unwrap_or_else(|refusal| {
                    panic!(
                        "case {:?}: the master user must be admitted, got {refusal:?}",
                        row.case
                    )
                });
                for statement in statements(row) {
                    session.query(statement).await.unwrap_or_else(|refusal| {
                        panic!(
                            "case {:?}: the server answers {statement:?}, got {refusal:?}",
                            row.case
                        )
                    });
                }
                session.quit().await
            }
        };
        assert_eq!(
            ended,
            SessionEnd::Closed,
            "case {:?}: expected the server to end the closed connection in an orderly way, \
             got {ended:?}",
            row.case
        );

        // And the endpoint goes on serving: the session that closed took nothing with it, so
        // the next client is admitted and its statements are answered.
        match row.engine {
            "postgres" => {
                let mut next = postgres_login(
                    &address,
                    port,
                    row.transport,
                    MASTER_USER,
                    MASTER_PASSWORD,
                    None,
                )
                .await
                .unwrap_or_else(|refusal| {
                    panic!(
                        "case {:?}: a client after the closed one must be admitted, got \
                         {refusal:?}",
                        row.case
                    )
                });
                let answered = next.query("SELECT 1").await;
                assert!(
                    answered.is_ok(),
                    "case {:?}: the endpoint serves the next session, got {answered:?}",
                    row.case
                );
                assert_eq!(
                    next.terminate().await,
                    SessionEnd::Closed,
                    "case {:?}: the next session closes the same way",
                    row.case
                );
            }
            _ => {
                let mut next = mysql_login(
                    &address,
                    port,
                    row.transport,
                    MASTER_USER,
                    MASTER_PASSWORD,
                    None,
                )
                .await
                .unwrap_or_else(|refusal| {
                    panic!(
                        "case {:?}: a client after the closed one must be admitted, got \
                         {refusal:?}",
                        row.case
                    )
                });
                let answered = next.query("SELECT 1").await;
                assert!(
                    answered.is_ok(),
                    "case {:?}: the endpoint serves the next session, got {answered:?}",
                    row.case
                );
                assert_eq!(
                    next.quit().await,
                    SessionEnd::Closed,
                    "case {:?}: the next session closes the same way",
                    row.case
                );
            }
        }
    }
}
