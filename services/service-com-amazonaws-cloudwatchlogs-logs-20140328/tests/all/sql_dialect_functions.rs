// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SCALAR FUNCTIONS a statement of the SQL query language calls, and
//! for what a REGULAR EXPRESSION one of them is given decides about the query.
//!
//! RULES, each judged through `StartQuery` and the rows `GetQueryResults` reports:
//!
//! * a call to a scalar function the dialect defines is COMPUTED over each row — the string,
//!   pattern-matching, conditional and mathematical functions alike — so the column it projects
//!   carries the value that function is defined to compute; a name the dialect defines no
//!   function for computes nothing, so the statement calling one is the execution that produced
//!   nothing;
//! * a pattern operand of a `regexp_…` call, and of a match operator, is a regular expression:
//!   a statement whose pattern is well-formed RUNS, and a statement carrying one that is no
//!   regular expression cannot run and reaches the `Failed` status instead.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response a
//! handler does not compute from the shared store cannot pass.
//!
//! The tables span what the rules generalise over rather than one statement: which GROUP of
//! functions the call belongs to, how many arguments it is given, whether its operand is text or
//! a number, whether a pattern matches at the start, in the middle or nowhere, and whether the
//! pattern is written as a literal or read out of the row.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{base_ms, batch, now_ms, Logs};

/// The operations under test.
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";

/// The query language these statements are written in, as the model's `QueryLanguage` enum
/// spells it.
const SQL: &str = "SQL";

/// How long a case waits, in all, for a started query to reach a terminal status: a deadline
/// generous enough for a loaded host, reached by POLLING the query rather than by sleeping for a
/// span the test guessed.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The log group every statement reads.
const GROUP: &str = "/insights/sql/functions";

/// The ONE event every statement computes over: a row whose fields give each function group
/// something to compute on.
const EVENT: &str = r#"{"svc":"Orders-API","path":"/orders/42/items","ms":"125.46","pattern":"[0-9]+"}"#;

/// Stand up the log group with its one event, and answer the window a query of it is started
/// with, in the epoch SECONDS `StartQuery` documents for its range.
async fn seeded(logs: &Logs) -> (i64, i64) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": GROUP, "logStreamName": "events"}),
    )
    .await;
    // Aligned on a whole second, because a query's window is stated in whole SECONDS.
    let base = base_ms() / 1_000 * 1_000;
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": GROUP,
            "logStreamName": "events",
            "logEvents": batch(&[(base + 1_000, EVENT)]),
        }),
    )
    .await;
    (base / 1_000 - 60, now_ms() / 1_000 + 60)
}

/// Start `query_string` over the standing group and window and answer what `GetQueryResults`
/// reports once the query has reached a terminal status.
async fn finished(logs: &Logs, case: &str, window: (i64, i64), query_string: &str) -> Value {
    let answer = logs
        .ok(
            START,
            &json!({
                "queryLanguage": SQL,
                "startTime": window.0,
                "endTime": window.1,
                "queryString": query_string,
            }),
        )
        .await;
    let id = answer["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a start answers a queryId, got {answer}"))
        .to_string();
    let deadline = std::time::Instant::now() + COMPLETION_DEADLINE;
    loop {
        let results = logs.ok(RESULTS, &json!({"queryId": id})).await;
        let status = results["status"].as_str().unwrap_or_default().to_string();
        if status == "Complete" || status == "Failed" || status == "Cancelled" {
            return results;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the query to finish, it reports {status:?} with {results}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The one row a statement over the standing event answers, as the field/value pairs it carries.
fn only_row(case: &str, answer: &Value) -> BTreeMap<String, String> {
    let rows = answer["results"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: results is a list, got {answer}"));
    assert_eq!(
        rows.len(),
        1,
        "case {case:?}: expected the one row the statement computes, got {answer}"
    );
    rows[0]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: a row is a list of fields, got {answer}"))
        .iter()
        .map(|field| {
            let read = |member: &str| {
                field[member]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a result field's {member} is a string, got {field}")
                    })
                    .to_string()
            };
            (read("field"), read("value"))
        })
        .collect()
}

/// RULE: a call to a scalar function the dialect defines computes that function's value over the
/// row.
#[tokio::test]
async fn a_scalar_function_is_computed_over_each_row() {
    let logs = Logs::new();
    let window = seeded(&logs).await;

    // (case, the projection, the column, the value expected) — one row per group of the
    // dialect's function list.
    let cases: Vec<(&str, String, &str, &str)> = vec![
        (
            "the length of a string in characters",
            "length(`svc`) AS v".to_string(),
            "v",
            "10",
        ),
        (
            "a string lowercased",
            "lower(`svc`) AS v".to_string(),
            "v",
            "orders-api",
        ),
        (
            "a string uppercased",
            "upper(`svc`) AS v".to_string(),
            "v",
            "ORDERS-API",
        ),
        (
            "a substring from a position, to the end of the string",
            "substring(`svc`, 8) AS v".to_string(),
            "v",
            "API",
        ),
        (
            "a substring of a given length",
            "substring(`svc`, 1, 6) AS v".to_string(),
            "v",
            "Orders",
        ),
        (
            "two operands joined",
            "concat(`svc`, '!') AS v".to_string(),
            "v",
            "Orders-API!",
        ),
        (
            "every occurrence of a literal replaced",
            "replace(`svc`, '-', '_') AS v".to_string(),
            "v",
            "Orders_API",
        ),
        (
            "the position of a substring, counted from one",
            "strpos(`svc`, 'API') AS v".to_string(),
            "v",
            "8",
        ),
        (
            "a part of a string split on a delimiter",
            "split_part(`path`, '/', 3) AS v".to_string(),
            "v",
            "42",
        ),
        (
            "a position before the first part, which names no part",
            "split_part(`path`, '/', 0) AS v".to_string(),
            "v",
            "",
        ),
        (
            "a position past the last part, which names no part either",
            "split_part(`path`, '/', 99) AS v".to_string(),
            "v",
            "",
        ),
        (
            // A position that is no number at all — the arithmetic of the dialect can compute
            // one — names no part rather than breaking the row's evaluation.
            "a position computed from a division by zero",
            "split_part(`path`, '/', 0 / 0) AS v".to_string(),
            "v",
            "",
        ),
        (
            "the characters at the end of a string",
            "right(`svc`, 3) AS v".to_string(),
            "v",
            "API",
        ),
        (
            "white space removed from both ends",
            "trim(concat('  ', `svc`)) AS v".to_string(),
            "v",
            "Orders-API",
        ),
        (
            "the first operand that is not null",
            "coalesce(`absent`, `svc`) AS v".to_string(),
            "v",
            "Orders-API",
        ),
        (
            "a number's magnitude",
            "abs(0 - `ms`) AS v".to_string(),
            "v",
            "125.46",
        ),
        (
            "a number rounded to two decimal places",
            "round(`ms`, 1) AS v".to_string(),
            "v",
            "125.5",
        ),
        (
            "a number rounded down",
            "floor(`ms`) AS v".to_string(),
            "v",
            "125",
        ),
        (
            "a number rounded up",
            "ceil(`ms`) AS v".to_string(),
            "v",
            "126",
        ),
        (
            "whether a pattern matches the string at all",
            "regexp_like(`path`, '/[0-9]+/') AS v".to_string(),
            "v",
            "1",
        ),
        (
            "a pattern that matches nowhere in the string",
            "regexp_like(`svc`, '^[0-9]+$') AS v".to_string(),
            "v",
            "0",
        ),
        (
            "how many times a pattern occurs",
            "regexp_count(`path`, '[a-z]+') AS v".to_string(),
            "v",
            "2",
        ),
        (
            "where a pattern first occurs, counted from one",
            "regexp_instr(`path`, '[0-9]+') AS v".to_string(),
            "v",
            "9",
        ),
        (
            "a pattern that occurs nowhere, whose position is zero",
            "regexp_instr(`path`, '[A-Z]+') AS v".to_string(),
            "v",
            "0",
        ),
        (
            "the text a pattern first matches",
            "regexp_substr(`path`, '[0-9]+') AS v".to_string(),
            "v",
            "42",
        ),
        (
            "every match of a pattern replaced",
            "regexp_replace(`path`, '[0-9]+', 'N') AS v".to_string(),
            "v",
            "/orders/N/items",
        ),
        (
            "a pattern read out of the row rather than written as a literal",
            "regexp_substr(`path`, `pattern`) AS v".to_string(),
            "v",
            "42",
        ),
        (
            "a call whose argument is another call",
            "upper(substring(`svc`, 1, 6)) AS v".to_string(),
            "v",
            "ORDERS",
        ),
    ];

    for (case, projection, column, expected) in cases {
        let statement = format!("SELECT {projection} FROM `{GROUP}`");
        let answered = finished(&logs, case, window, &statement).await;
        assert_eq!(
            answered["status"].as_str(),
            Some("Complete"),
            "case {case:?}: expected {statement:?} to complete, got {answered}"
        );
        let row = only_row(case, &answered);
        let value = row.get(column).cloned().unwrap_or_default();
        assert_eq!(
            value, expected,
            "case {case:?}: expected the column {column} to carry {expected:?}, got {value:?} in \
             {row:?}"
        );
    }
}

/// RULE: a statement whose condition matches text against a pattern selects the rows the pattern
/// matches, through a `regexp_…` call and through a match operator alike.
#[tokio::test]
async fn a_pattern_condition_selects_the_rows_it_matches() {
    let logs = Logs::new();
    let window = seeded(&logs).await;

    // (case, the condition, whether the one row is selected)
    let cases: Vec<(&str, &str, bool)> = vec![
        ("a call the pattern matches", "regexp_like(`svc`, 'Orders')", true),
        (
            "a call the pattern does not match",
            "regexp_like(`svc`, 'Carts')",
            false,
        ),
        ("the match operator", "`svc` ~ '^Orders'", true),
        ("the negated match operator", "`svc` !~ '^Orders'", false),
        (
            "the match operator asked without regard to case",
            "`svc` ~* '^orders'",
            true,
        ),
        (
            "a call inside a conjunction",
            "regexp_like(`path`, '^/orders') AND length(`svc`) = 10",
            true,
        ),
    ];
    for (case, condition, selected) in cases {
        let statement = format!("SELECT `svc` FROM `{GROUP}` WHERE {condition}");
        let answered = finished(&logs, case, window, &statement).await;
        assert_eq!(
            answered["status"].as_str(),
            Some("Complete"),
            "case {case:?}: expected {statement:?} to complete, got {answered}"
        );
        let rows = answered["results"]
            .as_array()
            .map(Vec::len)
            .unwrap_or_default();
        assert_eq!(
            rows,
            usize::from(selected),
            "case {case:?}: expected {} row(s) from {statement:?}, got {answered}",
            usize::from(selected)
        );
    }
}

/// RULE: a pattern that is no regular expression cannot be matched with, so the statement
/// carrying it produces nothing — while its well-formed twin runs.
#[tokio::test]
async fn a_pattern_that_is_no_regular_expression_produces_nothing() {
    let logs = Logs::new();
    let window = seeded(&logs).await;

    // (case, the condition, the status the query reaches)
    let cases: Vec<(&str, &str, &str)> = vec![
        (
            "a well-formed pattern in a call",
            "regexp_like(`path`, '[0-9]+')",
            "Complete",
        ),
        (
            "a bracket expression nothing closes",
            "regexp_like(`path`, '[0-9')",
            "Failed",
        ),
        (
            "a repetition with nothing to repeat",
            "regexp_like(`path`, '*orders')",
            "Failed",
        ),
        (
            "a group nothing closes",
            "regexp_count(`path`, '(orders') > 0",
            "Failed",
        ),
        (
            "an invalid pattern given to the match operator",
            "`path` ~ '(?'",
            "Failed",
        ),
        (
            "a well-formed pattern given to the match operator",
            "`path` ~ '(orders)'",
            "Complete",
        ),
    ];
    for (case, condition, expected) in cases {
        let statement = format!("SELECT `svc` FROM `{GROUP}` WHERE {condition}");
        let answered = finished(&logs, case, window, &statement).await;
        let status = answered["status"].as_str().unwrap_or_default();
        assert_eq!(
            status, expected,
            "case {case:?}: expected {statement:?} to reach {expected}, got {answered}"
        );
        if expected == "Failed" {
            assert_eq!(
                answered["results"].as_array().map(Vec::len),
                Some(0),
                "case {case:?}: a failed query answers no rows, got {answered}"
            );
        }
    }
}
