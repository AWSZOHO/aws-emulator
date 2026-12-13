// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for two rules about a field a log event does NOT carry, and about a key
//! whose name opens with the sigil of a generated field.
//!
//! RULES, each judged through `StartQuery` and the rows `GetQueryResults` reports:
//!
//! * `dedup <field>[, …]` keeps the FIRST record carrying each distinct combination of the named
//!   fields AND keeps every record that does not carry one of them: deduplicating by a field
//!   removes the repeats of its values, never the records the field says nothing about;
//! * a key of the event's own JSON whose name opens with `@` — the sigil of the fields
//!   CloudWatch Logs generates — is DISCOVERED with a further `@` in front of it, so it is
//!   addressable under a name of its own and the keys beside it are discovered as they are.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response a
//! handler does not compute from the shared store cannot pass.
//!
//! The tables span what the rules generalise over rather than one query string: how many fields
//! the deduplication names, whether a record carries all of them, one of them or none, where in
//! the sequence the records missing a field stand, and — for the discovery — what the key spells
//! after its sigil, how many sigils it carries, whether the sigil stands inside the key instead
//! and whether the key carries a nested object.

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

/// Stand up `group` holding `messages`, one event per message a second apart, and answer the
/// window a query of it is started with, in the epoch SECONDS `StartQuery` documents for its
/// range.
async fn seeded(logs: &Logs, group: &str, messages: &[&str]) -> (i64, i64) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": group, "logStreamName": "events"}),
    )
    .await;
    // Aligned on a whole second, because a query's window is stated in whole SECONDS.
    let base = base_ms() / 1_000 * 1_000;
    let stamped: Vec<(i64, &str)> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| (base + 1_000 * (index as i64 + 1), *message))
        .collect();
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": group,
            "logStreamName": "events",
            "logEvents": batch(&stamped),
        }),
    )
    .await;
    (base / 1_000 - 60, now_ms() / 1_000 + 60)
}

/// Start `query_string` over `group` and `window`, poll it to `Complete` and answer the rows it
/// reports, each as the field/value pairs it carries with the pointer dropped.
async fn rows(
    logs: &Logs,
    case: &str,
    group: &str,
    window: (i64, i64),
    query_string: &str,
) -> Vec<BTreeMap<String, String>> {
    let answer = logs
        .ok(
            START,
            &json!({
                "queryLanguage": "CWLI",
                "logGroupName": group,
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
    let results: Value = loop {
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

/// The expected rows as the maps a result's rows are read back as.
fn wanted(expected: &[Row<'_>]) -> Vec<BTreeMap<String, String>> {
    expected
        .iter()
        .map(|row| {
            row.iter()
                .map(|(field, value)| ((*field).to_string(), (*value).to_string()))
                .collect()
        })
        .collect()
}

/// RULE: `dedup` drops the repeats of a value and keeps every record the named fields say
/// nothing about.
#[tokio::test]
async fn a_deduplication_keeps_every_record_missing_one_of_its_fields() {
    let logs = Logs::new();
    let group = "/insights/dedup/missing-key";
    // Five events: a value, its repeat, a record with no `svc` at all, a second value, and a
    // further record with no `svc` — so a record missing the field stands both between two
    // values and at the end of the sequence.
    let messages = [
        r#"{"seq":"1","svc":"web","zone":"a"}"#,
        r#"{"seq":"2","svc":"web","zone":"b"}"#,
        r#"{"seq":"3","zone":"a"}"#,
        r#"{"seq":"4","svc":"db","zone":"a"}"#,
        r#"{"seq":"5"}"#,
    ];
    let window = seeded(&logs, group, &messages).await;

    // (case, the query string, the rows expected in order)
    let cases: Vec<(&str, &str, Vec<Row<'_>>)> = vec![
        (
            "one field named, two records not carrying it",
            "fields seq, svc | sort seq asc | dedup svc",
            vec![
                vec![("seq", "1"), ("svc", "web")],
                vec![("seq", "3")],
                vec![("seq", "4"), ("svc", "db")],
                vec![("seq", "5")],
            ],
        ),
        (
            "two fields named, so the pair is what repeats",
            "fields seq, svc, zone | sort seq asc | dedup svc, zone",
            vec![
                vec![("seq", "1"), ("svc", "web"), ("zone", "a")],
                vec![("seq", "2"), ("svc", "web"), ("zone", "b")],
                // Carries `zone` and no `svc`: one of the named fields is missing, so it stands.
                vec![("seq", "3"), ("zone", "a")],
                vec![("seq", "4"), ("svc", "db"), ("zone", "a")],
                vec![("seq", "5")],
            ],
        ),
        (
            "a field no record carries, so nothing is a repeat of anything",
            "fields seq | sort seq asc | dedup tenant",
            vec![
                vec![("seq", "1")],
                vec![("seq", "2")],
                vec![("seq", "3")],
                vec![("seq", "4")],
                vec![("seq", "5")],
            ],
        ),
        (
            "a field every record carries, which is deduplicated to its distinct values",
            "fields seq, zone | sort seq asc | dedup zone",
            vec![
                vec![("seq", "1"), ("zone", "a")],
                vec![("seq", "2"), ("zone", "b")],
                // `seq` 5 carries no `zone` either, so it is kept beside the two values.
                vec![("seq", "5")],
            ],
        ),
    ];
    for (case, query_string, expected) in cases {
        let answered = rows(&logs, case, group, window, query_string).await;
        let wanted = wanted(&expected);
        assert_eq!(
            answered, wanted,
            "case {case:?}: expected the rows {wanted:?}, got {answered:?}"
        );
    }
}

/// RULE: a JSON key opening with the sigil of a generated field is discovered with a further
/// one, and is addressable under that name.
#[tokio::test]
async fn an_at_prefixed_json_key_is_discovered_with_a_further_at() {
    let logs = Logs::new();
    let group = "/insights/discovery/at-prefixed";
    let messages = [
        r#"{"@example.com":"v1","k":"1"}"#,
        r#"{"@@twice":"v2","plain@middle":"v3"}"#,
        r#"{"@ctx":{"id":"7"},"level":"INFO"}"#,
    ];
    let window = seeded(&logs, group, &messages).await;

    // (case, the query string, the rows expected in order)
    let cases: Vec<(&str, &str, Vec<Row<'_>>)> = vec![
        (
            "an @-prefixed key beside a plain one",
            "fields @@example.com as e, k | filter ispresent(@@example.com) | sort k asc",
            vec![vec![("e", "v1"), ("k", "1")]],
        ),
        (
            "a key already carrying two sigils, and a sigil inside a key",
            "fields @@@twice as t, plain@middle as m | filter ispresent(@@@twice) \
             | sort @timestamp asc",
            vec![vec![("t", "v2"), ("m", "v3")]],
        ),
        (
            "an @-prefixed key carrying an object, whose member hangs off that name",
            "fields @@ctx.id as id, level | filter ispresent(@@ctx.id) | sort @timestamp asc",
            vec![vec![("id", "7"), ("level", "INFO")]],
        ),
    ];
    for (case, query_string, expected) in cases {
        let answered = rows(&logs, case, group, window, query_string).await;
        let wanted = wanted(&expected);
        assert_eq!(
            answered, wanted,
            "case {case:?}: expected the rows {wanted:?}, got {answered:?}"
        );
    }
}
