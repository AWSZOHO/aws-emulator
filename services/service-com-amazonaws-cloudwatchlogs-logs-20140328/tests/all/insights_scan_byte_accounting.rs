// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a Logs Insights run ACCOUNTS for the log events it read —
//! `GetQueryResults`' `statistics.bytesScanned`, "the total number of bytes in the log events
//! scanned during the query".
//!
//! RULE: a scan accounts for each log event it READ at the event's message in UTF-8 plus the
//! per-event metadata the scan reads with it, and the statistic is the total over the events the
//! run scanned — so it is larger than the sum of the message lengths by one such overhead per
//! scanned event, it counts the bytes of the events the run read rather than of the rows it
//! matched, and it counts an event's BYTES rather than its characters.
//!
//! The table spans what the rule generalises over: how many events the run scanned (one, a few,
//! and more than one stream's worth), how long each message is (from a single character to a
//! long line), whether the messages carry characters that are more than one byte in UTF-8, how
//! many of the scanned events the query MATCHED (all of them, some, none), and whether the
//! window selects every stored event or a subset — so a scan that counted rows, characters or
//! messages alone cannot pass.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it.

use std::time::Duration;

use serde_json::{json, Value};

use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::{
    QUERY_STATUS_COMPLETE, SCANNED_EVENT_OVERHEAD_BYTES,
};

use crate::harness::{base_ms, batch, now_ms, Logs};

/// The operations under test.
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";

/// The log group and stream every case writes its events into.
const GROUP: &str = "/insights/scan-accounting";
const STREAM: &str = "scanned";

/// How often, and for how long, a case looks again for the status the clock carries a started
/// query to. The product is far longer than the spans a start arms, so a loaded host settles
/// well inside it and no case is bounded by how fast the host runs.
const POLL_INTERVAL: Duration = Duration::from_millis(25);
const POLL_ATTEMPTS: usize = 400;

/// One row of the table: the case, the messages the run's events carry, and the query string it
/// is read with.
struct Row {
    case: &'static str,
    messages: Vec<&'static str>,
    query_string: &'static str,
    /// How many of the scanned events the query matches, so a row states what the statistic is
    /// NOT a count of.
    matched: f64,
}

/// A message whose characters are more than one byte in UTF-8, so a scan that counted
/// characters would report less than one that counts bytes.
const MULTI_BYTE_MESSAGE: &str = "niño café — ☕ 日本語";

/// The messages and queries the rule is read over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one event of one character",
            messages: vec!["x"],
            query_string: "fields @message",
            matched: 1.0,
        },
        Row {
            case: "a few events of differing lengths",
            messages: vec!["short", "a somewhat longer line of log text", "mid length"],
            query_string: "fields @message",
            matched: 3.0,
        },
        Row {
            case: "messages carrying characters wider than one byte",
            messages: vec![MULTI_BYTE_MESSAGE, "plain", MULTI_BYTE_MESSAGE],
            query_string: "fields @message",
            matched: 3.0,
        },
        Row {
            case: "a query matching some of the events it scanned",
            messages: vec!["ERROR one", "INFO two", "ERROR three", "INFO four"],
            query_string: "fields @message | filter @message like /ERROR/",
            matched: 2.0,
        },
        Row {
            case: "a query matching none of the events it scanned",
            messages: vec!["INFO one", "INFO two"],
            query_string: "fields @message | filter @message like /NOTHING/",
            matched: 0.0,
        },
        Row {
            case: "a query that aggregates rather than lists",
            messages: vec!["one", "two", "three", "four", "five"],
            query_string: "stats count(*) as events",
            matched: 5.0,
        },
    ]
}

/// Start `query_string` over the group holding `messages`, wait for the run to finish and
/// answer its statistics.
///
/// A fresh service per row, so the only events in the store are the row's own and what the run
/// scanned is exactly what the row wrote.
async fn statistics_of(case: &str, messages: &[&str], query_string: &str) -> Value {
    let logs = Logs::new();
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": GROUP, "logStreamName": STREAM}),
    )
    .await;
    // Aligned on a whole second, because a query's window is stated in whole SECONDS.
    let base = base_ms() / 1_000 * 1_000;
    let events: Vec<(i64, &str)> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| (base + 1_000 * i64::try_from(index).unwrap_or(0), *message))
        .collect();
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": GROUP,
            "logStreamName": STREAM,
            "logEvents": batch(&events),
        }),
    )
    .await;

    let started = logs
        .ok(
            START,
            &json!({
                "logGroupName": GROUP,
                "startTime": base / 1_000 - 60,
                "endTime": now_ms() / 1_000 + 60,
                "queryString": query_string,
            }),
        )
        .await;
    let query_id = started["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: StartQuery answers a queryId, got {started}"))
        .to_string();

    // Wait for the CONDITION the clock makes true — the run having finished — rather than for a
    // fixed span, looking again until it holds.
    for _ in 0..POLL_ATTEMPTS {
        let answer = logs.ok(RESULTS, &json!({"queryId": &query_id})).await;
        if answer["status"].as_str() == Some(QUERY_STATUS_COMPLETE) {
            return answer["statistics"].clone();
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case}: the query must reach {QUERY_STATUS_COMPLETE}")
}

/// RULE: `bytesScanned` is the message bytes of every event the run SCANNED plus the per-event
/// overhead a scan accounts for each of them.
#[tokio::test]
async fn the_bytes_scanned_are_the_message_bytes_of_every_scanned_event_plus_its_overhead() {
    // The per-event figure itself, stated here rather than only read from the crate, so a
    // change to what a scan accounts for one event is caught by this suite and not only by a
    // replay of the recorded run.
    assert_eq!(
        SCANNED_EVENT_OVERHEAD_BYTES, 31,
        "the scan accounts for 31 bytes beside each event's message, got \
         {SCANNED_EVENT_OVERHEAD_BYTES}"
    );
    for row in rows() {
        let case = row.case;
        let statistics = statistics_of(case, &row.messages, row.query_string).await;
        let scanned = row.messages.len() as f64;
        let message_bytes: f64 = row
            .messages
            .iter()
            .map(|message| message.len() as f64)
            .sum();
        let overhead = SCANNED_EVENT_OVERHEAD_BYTES as f64;
        let expected = message_bytes + overhead * scanned;
        assert_eq!(
            statistics["bytesScanned"].as_f64(),
            Some(expected),
            "case {case}: expected {message_bytes} message bytes plus {overhead} for each of \
             {scanned} scanned events ({expected}), got {statistics}"
        );
        assert_eq!(
            statistics["recordsScanned"].as_f64(),
            Some(scanned),
            "case {case}: expected {scanned} records scanned, got {statistics}"
        );
        assert_eq!(
            statistics["recordsMatched"].as_f64(),
            Some(row.matched),
            "case {case}: expected {} records matched, got {statistics}",
            row.matched
        );
        // A message carrying characters wider than one byte is accounted at its BYTES: the row
        // states what a character count would have reported instead.
        let characters: f64 = row
            .messages
            .iter()
            .map(|message| message.chars().count() as f64)
            .sum();
        if (characters - message_bytes).abs() > f64::EPSILON {
            assert_ne!(
                statistics["bytesScanned"].as_f64(),
                Some(characters + overhead * scanned),
                "case {case}: expected the messages accounted in bytes rather than characters, \
                 got {statistics}"
            );
        }
    }
}

/// RULE: it is the events the run READ that are accounted for, so a window that selects a
/// subset of the stored events accounts for that subset alone.
#[tokio::test]
async fn a_window_selecting_some_events_accounts_for_those_events_alone() {
    let logs = Logs::new();
    logs.ok("CreateLogGroup", &json!({"logGroupName": GROUP}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": GROUP, "logStreamName": STREAM}),
    )
    .await;
    let base = base_ms() / 1_000 * 1_000;
    // Four events, one per second, so a window stated in whole seconds selects a known subset.
    let messages = ["first event", "second event", "third event", "fourth event"];
    let events: Vec<(i64, &str)> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| (base + 1_000 * i64::try_from(index).unwrap_or(0), *message))
        .collect();
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": GROUP,
            "logStreamName": STREAM,
            "logEvents": batch(&events),
        }),
    )
    .await;

    // (case, the window's opening second, the events it selects) — the window CLOSES past the
    // present in every row, because a range must reach the instant the log group was created;
    // what varies is where it opens.
    let end_time = now_ms() / 1_000 + 60;
    let windows: [(&str, i64, usize); 3] = [
        ("every event", base / 1_000 - 60, 4),
        ("the last three events", base / 1_000 + 1, 3),
        ("the last event", base / 1_000 + 3, 1),
    ];
    for (case, start_time, selected) in windows {
        let started = logs
            .ok(
                START,
                &json!({
                    "logGroupName": GROUP,
                    "startTime": start_time,
                    "endTime": end_time,
                    "queryString": "fields @message",
                }),
            )
            .await;
        let query_id = started["queryId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: StartQuery answers a queryId, got {started}"))
            .to_string();
        let mut statistics = Value::Null;
        for _ in 0..POLL_ATTEMPTS {
            let answer = logs.ok(RESULTS, &json!({"queryId": &query_id})).await;
            if answer["status"].as_str() == Some(QUERY_STATUS_COMPLETE) {
                statistics = answer["statistics"].clone();
                break;
            }
            tokio::time::sleep(POLL_INTERVAL).await;
        }
        assert!(
            !statistics.is_null(),
            "case {case}: the query must reach {QUERY_STATUS_COMPLETE}"
        );
        // The window selects the LAST `selected` events, which are the longest-lived rows of
        // the table above.
        let read: f64 = messages[messages.len() - selected..]
            .iter()
            .map(|message| message.len() as f64)
            .sum();
        let expected = read + SCANNED_EVENT_OVERHEAD_BYTES as f64 * selected as f64;
        assert_eq!(
            statistics["bytesScanned"].as_f64(),
            Some(expected),
            "case {case}: expected the {selected} selected events accounted for ({expected}), \
             got {statistics}"
        );
    }
}
