// SPDX-License-Identifier: CC0-1.0

//! The ROWS of an inline table, written as one expression each.
//!
//! The rule under test: a row of an inline table may be written as a single expression rather
//! than as a parenthesised list (`VALUES 1, 2, 3`), which is a relation of one column holding
//! one row per expression — so a statement carrying one is ACCEPTED at submission (Athena
//! parses a submitted statement, and this is a statement of its language), runs, and reports
//! exactly the rows those expressions name. The parenthesised form of the same rows reports
//! the same relation.
//!
//! The rows of the table below differ along what the rule generalises over: how many rows the
//! inline table holds, what each row is written as (a literal, an arithmetic expression, a
//! call, text), where the inline table stands in the statement, the clauses written after its
//! rows, and whether the statement aggregates, orders or joins over them.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_athena_amazonathena::state::QUERY_STATE_SUCCEEDED;

use crate::harness::{call, router, settled, start};

/// The results location every statement here writes to: one of the harness's own buckets, so
/// nothing of this suite's has to be created first.
const OUTPUT_LOCATION: &str = "s3://athena-results/inline-table-row-forms/";

/// The database these statements run in, so they see each other's writes and another suite's
/// do not.
const DATABASE: &str = "inline_table_row_forms";

/// One row of the table below.
struct Case {
    /// What this row is about.
    case: &'static str,
    /// The statement submitted.
    sql: &'static str,
    /// The names its result columns must carry, in projection order.
    names: &'static [&'static str],
    /// The data rows it must produce, in order, each cell as the text a datum carries.
    rows: &'static [&'static [&'static str]],
}

/// RULE: a statement whose inline table writes each row as one expression is accepted, runs,
/// and reports the rows those expressions name.
#[tokio::test]
async fn an_inline_table_of_bare_rows_is_accepted_and_run() {
    let router = router();

    let cases: Vec<Case> = vec![
        Case {
            case: "three bare rows, projected through an expression over the column",
            sql: "SELECT n, n * 2 AS doubled FROM (VALUES 1, 2, 3) AS t(n)",
            names: &["n", "doubled"],
            rows: &[&["1", "2"], &["2", "4"], &["3", "6"]],
        },
        Case {
            case: "one bare row",
            sql: "SELECT x FROM (VALUES 7) AS t(x)",
            names: &["x"],
            rows: &[&["7"]],
        },
        Case {
            case: "rows written as expressions rather than literals, ordered",
            sql: "SELECT x FROM (VALUES 1 + 1, 2 * 3, length('abcd')) AS t(x) ORDER BY x",
            names: &["x"],
            rows: &[&["2"], &["4"], &["6"]],
        },
        Case {
            case: "rows of text",
            sql: "SELECT s FROM (VALUES 'gamma', 'alpha', 'beta') AS t(s) ORDER BY s",
            names: &["s"],
            rows: &[&["alpha"], &["beta"], &["gamma"]],
        },
        Case {
            case: "an aggregate over four bare rows",
            sql: "SELECT count(*) AS c, sum(x) AS total FROM (VALUES 1, 2, 3, 4) AS t(x)",
            names: &["c", "total"],
            rows: &[&["4", "10"]],
        },
        Case {
            case: "bare rows narrowed by a clause written after the relation",
            sql: "SELECT x FROM (VALUES 3, 1, 2) AS t(x) ORDER BY x LIMIT 2",
            names: &["x"],
            rows: &[&["1"], &["2"]],
        },
        Case {
            case: "a bare inline table joined to a parenthesised one",
            sql: "SELECT t.x AS x, u.y AS y FROM (VALUES 7) AS t(x) \
                  CROSS JOIN (VALUES (9)) AS u(y)",
            names: &["x", "y"],
            rows: &[&["7", "9"]],
        },
        Case {
            case: "the same rows written as parenthesised lists report the same relation",
            sql: "SELECT n, n * 2 AS doubled FROM (VALUES (1), (2), (3)) AS t(n)",
            names: &["n", "doubled"],
            rows: &[&["1", "2"], &["2", "4"], &["3", "6"]],
        },
    ];

    // Started first, all of them, so the span a completion is owed after the submit is waited
    // out once rather than once per row.
    let mut started: Vec<(&Case, String)> = Vec::new();
    for case in &cases {
        started.push((case, start(&router, &request(case.sql)).await));
    }

    for (case, id) in &started {
        let found = settled(&router, id).await;
        assert_eq!(
            found["Status"]["State"].as_str(),
            Some(QUERY_STATE_SUCCEEDED),
            "case {:?}: {} must succeed, got {:?}",
            case.case,
            case.sql,
            found["Status"]
        );
        let (names, rows) = results(&router, case.case, id).await;
        assert_eq!(
            names,
            case.names
                .iter()
                .map(|name| (*name).to_string())
                .collect::<Vec<String>>(),
            "case {:?}: expected the columns {:?}, got {names:?}",
            case.case,
            case.names
        );
        let expected: Vec<Vec<String>> = case
            .rows
            .iter()
            .map(|row| row.iter().map(|cell| (*cell).to_string()).collect())
            .collect();
        assert_eq!(
            rows, expected,
            "case {:?}: expected the rows {expected:?}, got {rows:?}",
            case.case
        );
    }
}

/// The `StartQueryExecution` request for `sql`.
fn request(sql: &str) -> Value {
    json!({
        "QueryString": sql,
        "QueryExecutionContext": { "Database": DATABASE },
        "ResultConfiguration": { "OutputLocation": OUTPUT_LOCATION },
    })
}

/// What `GetQueryResults` reports for the execution `id`: the column names, and the data rows
/// under the label row every such result set opens with.
async fn results(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
) -> (Vec<String>, Vec<Vec<String>>) {
    let (status, body) = call(
        router,
        "GetQueryResults",
        &json!({ "QueryExecutionId": id, "MaxResults": 100 }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetQueryResults must answer 200, got {status} with {body:?}"
    );
    let names = body["ResultSet"]["ResultSetMetadata"]["ColumnInfo"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        .map(|column| column["Name"].as_str().unwrap_or_default().to_string())
        .collect();
    let rows = body["ResultSet"]["Rows"]
        .as_array()
        .unwrap_or(&Vec::new())
        .iter()
        // The first row of a DML result set's first page is the column labels.
        .skip(1)
        .map(|row| {
            row["Data"]
                .as_array()
                .unwrap_or(&Vec::new())
                .iter()
                .map(|datum| datum["VarCharValue"].as_str().unwrap_or_default().to_string())
                .collect()
        })
        .collect();
    (names, rows)
}
