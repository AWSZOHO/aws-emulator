// SPDX-License-Identifier: CC0-1.0

//! What a submission reports as its `Error` when it never ran: the CONNECTION's
//! own failure, and not a summary of statements that never reached the engine.
//!
//! The RULE under test: a submission is accepted and its connection made when it
//! RUNS, so a connection the backend would not open ends every statement of the
//! submission on that one fatal line — and the submission itself reports that
//! line, because none of its queries ran and there is nothing to summarise. A
//! batch that DID connect reports which of its queries the engine refused
//! (`Failed SubQueries: [<position>]`), since a batch is not itself a query and
//! has no engine message of its own; a single statement reports the engine's
//! words for itself either way.
//!
//! The rows span what the rule generalises over: the submit operation (the
//! single one and the batch), how many statements the submission carries,
//! whether the connection opened at all, and — where it did — which statements
//! of it the engine refused.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::emulator::{id_of, list, Warehouses, WAIT_SECONDS};

/// The cluster every submission of this suite names, and the database it was
/// created with.
const CLUSTER: &str = "connection-failures";
const DATABASE: &str = "dev";

/// A database the warehouse holds none of, so a submission naming it opens no
/// connection at all.
const ABSENT_DATABASE: &str = "nosuchdb";

/// A statement the engine refuses, and the words it refuses it with.
const REFUSED_SQL: &str = "SELECT * FROM absent_relation";
const REFUSED_MESSAGE: &str = "ERROR: relation \"absent_relation\" does not exist";

/// How long a poll for a submission's terminal status keeps looking, and how
/// often it looks. Generous: what ends it is the CONDITION, never the clock.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// The statuses a submission's lifecycle ends at.
const TERMINAL: [&str; 3] = ["FINISHED", "FAILED", "ABORTED"];

/// The line a backend ends a connection attempt on when the warehouse holds no
/// database of that name.
///
/// Written here rather than read from the service, so a wrong sentence in the
/// implementation cannot make this suite pass: the fixed text is PostgreSQL's
/// own for a database that is not there, which an Amazon Redshift endpoint
/// carries, and the only variable part is the database the submission named.
fn absent_database_line(database: &str) -> String {
    format!("FATAL: database \"{database}\" does not exist")
}

/// One row: the submission made, and the `Error` the submission's own record
/// must report for it.
struct Row {
    case: &'static str,
    /// `ExecuteStatement` or `BatchExecuteStatement`.
    operation: &'static str,
    /// The database the submission names.
    database: &'static str,
    /// The statements it submits.
    sqls: &'static [&'static str],
    /// What the submission's own `Error` must be.
    error: fn() -> String,
    /// What each of a batch's statements must report, in submission order;
    /// empty for a single submission, which reports only for itself.
    sub_errors: fn() -> Vec<Option<String>>,
}

/// Submit `row` and answer the record the service reports for it, once that
/// submission has reached a terminal status.
async fn submitted(warehouses: &Warehouses, row: &Row) -> Value {
    let mut request = json!({
        "ClusterIdentifier": CLUSTER,
        "Database": row.database,
        "DbUser": crate::emulator::ADMIN_USER,
        "WaitTimeSeconds": WAIT_SECONDS,
    });
    if row.operation == "BatchExecuteStatement" {
        request["Sqls"] = json!(row.sqls);
    } else {
        request["Sql"] = json!(row.sqls.first().copied().unwrap_or_default());
    }
    let response = warehouses.data_ok(row.operation, &request).await;
    let id = id_of(&response);
    let started = Instant::now();
    loop {
        let described = warehouses
            .data_ok("DescribeStatement", &json!({"Id": &id}))
            .await;
        let status = described["Status"].as_str().unwrap_or_default().to_string();
        if TERMINAL.contains(&status.as_str()) {
            return described;
        }
        assert!(
            started.elapsed() < TERMINAL_DEADLINE,
            "case {:?}: the submission never reached a terminal status, last read {described}",
            row.case
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the `Error` of a submission whose connection never opened is that
/// connection's own fatal line — for a batch as much as for a single statement —
/// while a batch that connected reports which of its queries failed.
#[tokio::test]
async fn a_submission_that_never_connected_reports_the_connections_own_failure() {
    let warehouses = Warehouses::new();
    warehouses
        .create_cluster_with_database(CLUSTER, Some(DATABASE))
        .await;

    let rows = [
        Row {
            case: "a single statement on a database the warehouse does not hold",
            operation: "ExecuteStatement",
            database: ABSENT_DATABASE,
            sqls: &["SELECT 1"],
            error: || absent_database_line(ABSENT_DATABASE),
            sub_errors: Vec::new,
        },
        Row {
            case: "a batch of two on a database the warehouse does not hold",
            operation: "BatchExecuteStatement",
            database: ABSENT_DATABASE,
            sqls: &["SELECT 41 + 1", "SELECT 7"],
            error: || absent_database_line(ABSENT_DATABASE),
            sub_errors: || {
                vec![
                    Some(absent_database_line(ABSENT_DATABASE)),
                    Some(absent_database_line(ABSENT_DATABASE)),
                ]
            },
        },
        Row {
            case: "a batch of three on a database the warehouse does not hold",
            operation: "BatchExecuteStatement",
            database: ABSENT_DATABASE,
            sqls: &["SELECT 1", "SELECT 2", "SELECT 3"],
            error: || absent_database_line(ABSENT_DATABASE),
            sub_errors: || {
                vec![
                    Some(absent_database_line(ABSENT_DATABASE)),
                    Some(absent_database_line(ABSENT_DATABASE)),
                    Some(absent_database_line(ABSENT_DATABASE)),
                ]
            },
        },
        Row {
            case: "a batch that connected, whose second query the engine refuses",
            operation: "BatchExecuteStatement",
            database: DATABASE,
            sqls: &["SELECT 1", REFUSED_SQL],
            error: || "Failed SubQueries: [2]".to_string(),
            sub_errors: || vec![None, Some(REFUSED_MESSAGE.to_string())],
        },
        Row {
            case: "a single statement that connected and the engine refuses",
            operation: "ExecuteStatement",
            database: DATABASE,
            sqls: &[REFUSED_SQL],
            error: || REFUSED_MESSAGE.to_string(),
            sub_errors: Vec::new,
        },
    ];

    for row in &rows {
        let described = submitted(&warehouses, row).await;
        assert_eq!(
            described["Status"], "FAILED",
            "case {:?}: the submission must fail, got {described}",
            row.case
        );
        let expected = (row.error)();
        assert_eq!(
            described["Error"].as_str(),
            Some(expected.as_str()),
            "case {:?}: expected the submission's Error to be {expected:?}, got {described}",
            row.case
        );
        let reported: Vec<Option<String>> = list(&described, "SubStatements")
            .iter()
            .map(|sub| sub["Error"].as_str().map(str::to_string))
            .collect();
        assert_eq!(
            reported,
            (row.sub_errors)(),
            "case {:?}: expected each statement of the submission to report its own Error, got \
             {described}",
            row.case
        );
    }
}
