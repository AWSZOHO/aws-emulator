// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the FIELDS a `lookup` command matches on: which name of the command
//! stands for a column of the lookup table and which for a field of the log event.
//!
//! RULE: in a `lookup` command every name the caller writes is a COLUMN OF THE LOOKUP TABLE and
//! the name after its `AS` is the field of the log event that column stands for — in the match
//! clause (`lookup <table> <tableField> AS <recordField>`) exactly as in the `OUTPUT` list
//! (`OUTPUT <tableField> AS <newField>`) — so a matched row's output columns are SET on the
//! record, overwriting a field of that name the record already carries, while a record whose
//! key matches no row of the table, and one that does not carry a field the match clause names,
//! keeps what it had.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response
//! a handler does not compute from the shared store cannot pass.
//!
//! The table spans what the rule generalises over rather than one query string: whether the
//! match clause renames the column, how many columns it matches on, whether an output column is
//! renamed, whether the record carries the matched field at all, whether its value joins a row
//! of the table, whether the output column overwrites a field the event already had, and how
//! the clause is cased and quoted.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{base_ms, batch, now_ms, Logs};

/// The operations under test.
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";

/// The field every row of log records carries beside the pipeline's own columns.
const POINTER: &str = "@ptr";

/// How long a case waits, in all, for a started query to reach a terminal status: a deadline
/// generous enough for a loaded host, reached by POLLING the query rather than by sleeping for a
/// span the test guessed.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The log group every case queries.
const GROUP: &str = "/insights/lookup-keys";

/// The lookup table the cases join: a key column (`code`), and two columns to output.
const CODES: (&str, &str) = (
    "lookup_keys_codes",
    "code,label,team\nE1,missing field,platform\nE2,bad request,west\n",
);

/// A second table, whose key is TWO columns: what a match clause naming two of them joins on.
const TIERS: (&str, &str) = (
    "lookup_keys_tiers",
    "svc,tier,owner\napi,gold,ops\napi,silver,dev\n",
);

/// The events every case reads, as the JSON each one's message carries. Each carries its own
/// `seq`, so a case can state the rows it expects in one order.
const EVENTS: [&str; 5] = [
    // The field the match clause renames the table's key to, and a `team` the output overwrites.
    r#"{"seq":"1","errcode":"E1","team":"stale"}"#,
    r#"{"seq":"2","errcode":"E2"}"#,
    // The field named exactly as the table's key column, for the clause that writes no `AS`.
    r#"{"seq":"3","code":"E1"}"#,
    // A value no row of the table carries.
    r#"{"seq":"4","errcode":"E9"}"#,
    // The pair of fields the two-column match joins on.
    r#"{"seq":"5","svc":"api","tier":"silver"}"#,
];

/// Stand up the log group, the lookup tables and the events, and answer the window a query of
/// the group is started with, in the epoch SECONDS `StartQuery` documents for its range.
async fn account(logs: &Logs) -> (i64, i64) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": GROUP, "logStreamName": "events"}),
    )
    .await;
    for (name, body) in [CODES, TIERS] {
        logs.ok(
            "CreateLookupTable",
            &json!({"lookupTableName": name, "tableBody": body}),
        )
        .await;
    }
    // Aligned on a whole second, because a query's window is stated in whole SECONDS.
    let base = base_ms() / 1_000 * 1_000;
    let stamped: Vec<(i64, &str)> = EVENTS
        .iter()
        .enumerate()
        .map(|(index, message)| (base + 1_000 * (index as i64 + 1), *message))
        .collect();
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": GROUP,
            "logStreamName": "events",
            "logEvents": batch(&stamped),
        }),
    )
    .await;
    (base / 1_000 - 60, now_ms() / 1_000 + 60)
}

/// Start `query_string` over the standing group and window, poll it to `Complete` and answer the
/// rows it reports, each as the field/value pairs it carries with the pointer dropped.
async fn rows(logs: &Logs, case: &str, window: (i64, i64), query_string: &str) -> Vec<BTreeMap<String, String>> {
    let answer = logs
        .ok(
            START,
            &json!({
                "queryLanguage": "CWLI",
                "logGroupName": GROUP,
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
    let results = loop {
        let results = logs.ok(RESULTS, &json!({"queryId": id})).await;
        let status = results["status"].as_str().unwrap_or_default().to_string();
        if status == "Complete" {
            break results;
        }
        assert!(
            std::time::Instant::now() < deadline && status != "Failed" && status != "Cancelled",
            "case {case:?}: the query must complete, got status {status:?} with {results}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    results["results"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: results is a list, got {results}"))
        .iter()
        .map(|row| {
            row.as_array()
                .unwrap_or_else(|| panic!("case {case:?}: a row is a list of fields, got {row}"))
                .iter()
                .filter_map(|field| {
                    let read = |member: &str| {
                        field[member]
                            .as_str()
                            .unwrap_or_else(|| {
                                panic!(
                                    "case {case:?}: a result field's {member} is a string, got \
                                     {field}"
                                )
                            })
                            .to_string()
                    };
                    let name = read("field");
                    (name != POINTER).then(|| (name, read("value")))
                })
                .collect()
        })
        .collect()
}

/// One expected row, as the (field, value) pairs it carries.
type Row<'a> = Vec<(&'a str, &'a str)>;

/// RULE: a `lookup` command's names are the TABLE's columns, each matched against the log-event
/// field its `AS` names, and the output columns are set on the record.
#[tokio::test]
async fn a_lookup_matches_a_table_column_against_the_field_its_as_clause_names() {
    let logs = Logs::new();
    let window = account(&logs).await;
    let (codes, tiers) = (CODES.0, TIERS.0);

    // (case, the query string, the rows expected in order)
    let cases: Vec<(&str, String, Vec<Row<'_>>)> = vec![
        (
            "the table's key renamed to the event's own field, two columns output",
            format!(
                "fields seq, errcode | lookup {codes} code as errcode OUTPUT label, team \
                 | sort seq asc"
            ),
            vec![
                // The joined `team` OVERWRITES the value the event carried.
                vec![
                    ("seq", "1"),
                    ("errcode", "E1"),
                    ("label", "missing field"),
                    ("team", "platform"),
                ],
                vec![
                    ("seq", "2"),
                    ("errcode", "E2"),
                    ("label", "bad request"),
                    ("team", "west"),
                ],
                // No `errcode` at all: nothing to match on, so nothing is joined.
                vec![("seq", "3")],
                // An `errcode` no row of the table carries.
                vec![("seq", "4"), ("errcode", "E9")],
                vec![("seq", "5")],
            ],
        ),
        (
            "no AS clause, so the table's column is matched against the field of that name",
            format!("fields seq | lookup {codes} code OUTPUT label | sort seq asc"),
            vec![
                vec![("seq", "1")],
                vec![("seq", "2")],
                vec![("seq", "3"), ("label", "missing field")],
                vec![("seq", "4")],
                vec![("seq", "5")],
            ],
        ),
        (
            "an output column renamed, which is the name the row carries it under",
            format!(
                "fields seq | lookup {codes} code as errcode OUTPUT label as description \
                 | sort seq asc"
            ),
            vec![
                vec![("seq", "1"), ("description", "missing field")],
                vec![("seq", "2"), ("description", "bad request")],
                vec![("seq", "3")],
                vec![("seq", "4")],
                vec![("seq", "5")],
            ],
        ),
        (
            "no OUTPUT clause, so every column but the matched one is joined",
            format!("fields seq | lookup {codes} code as errcode | sort seq asc"),
            vec![
                vec![("seq", "1"), ("label", "missing field"), ("team", "platform")],
                vec![("seq", "2"), ("label", "bad request"), ("team", "west")],
                vec![("seq", "3")],
                vec![("seq", "4")],
                vec![("seq", "5")],
            ],
        ),
        (
            "two columns matched, so only the record matching both joins a row",
            format!("fields seq | lookup {tiers} svc, tier OUTPUT owner | sort seq asc"),
            vec![
                vec![("seq", "1")],
                vec![("seq", "2")],
                vec![("seq", "3")],
                vec![("seq", "4")],
                // `api` with `silver` is the SECOND row of the table, not the first.
                vec![("seq", "5"), ("owner", "dev")],
            ],
        ),
        (
            "the command and its keywords in upper case, the table's name quoted",
            format!(
                "fields seq | LOOKUP \"{codes}\" code AS errcode OUTPUT label AS description \
                 | sort seq asc"
            ),
            vec![
                vec![("seq", "1"), ("description", "missing field")],
                vec![("seq", "2"), ("description", "bad request")],
                vec![("seq", "3")],
                vec![("seq", "4")],
                vec![("seq", "5")],
            ],
        ),
        (
            "two lookup stages, the second matching on a column the first joined",
            format!(
                "fields seq | lookup {codes} code as errcode OUTPUT team \
                 | lookup {tiers} owner as team OUTPUT tier | sort seq asc"
            ),
            vec![
                // No row of the second table carries `platform` or `west` as its owner, so the
                // second stage joins nothing while the first one's column stands — and the
                // column it declared states the value the event itself carried for it.
                vec![("seq", "1"), ("team", "platform")],
                vec![("seq", "2"), ("team", "west")],
                vec![("seq", "3")],
                vec![("seq", "4")],
                vec![("seq", "5"), ("tier", "silver")],
            ],
        ),
    ];

    for (case, query_string, expected) in cases {
        let answered = rows(&logs, case, window, &query_string).await;
        let wanted: Vec<BTreeMap<String, String>> = expected
            .iter()
            .map(|row| {
                row.iter()
                    .map(|(field, value)| ((*field).to_string(), (*value).to_string()))
                    .collect()
            })
            .collect();
        assert_eq!(
            answered, wanted,
            "case {case:?}: expected the rows {wanted:?}, got {answered:?}"
        );
    }
}

/// A `lookup` whose match clause names a column the table does not have joins nothing it could
/// not read: the query is the execution that produced nothing rather than one answered with
/// un-enriched rows.
#[tokio::test]
async fn a_lookup_on_a_column_the_table_does_not_have_produces_nothing() {
    let logs = Logs::new();
    let window = account(&logs).await;
    let query_string = format!(
        "fields seq | lookup {} errcode as errcode OUTPUT label | sort seq asc",
        CODES.0
    );
    let answer = logs
        .ok(
            START,
            &json!({
                "queryLanguage": "CWLI",
                "logGroupName": GROUP,
                "startTime": window.0,
                "endTime": window.1,
                "queryString": query_string,
            }),
        )
        .await;
    let id = answer["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("a start answers a queryId, got {answer}"))
        .to_string();
    let deadline = std::time::Instant::now() + COMPLETION_DEADLINE;
    loop {
        let results: Value = logs.ok(RESULTS, &json!({"queryId": id})).await;
        let status = results["status"].as_str().unwrap_or_default().to_string();
        if status == "Failed" {
            assert_eq!(
                results["results"].as_array().map(Vec::len),
                Some(0),
                "case a match clause naming no column of the table: a failed query answers no \
                 rows, got {results}"
            );
            return;
        }
        assert!(
            std::time::Instant::now() < deadline && status != "Complete",
            "case a match clause naming no column of the table: expected the query to fail, got \
             status {status:?} with {results}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
