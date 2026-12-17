// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the THREE members `StartQuery` names the log groups to query by, and
//! the one thing they have in common.
//!
//! RULE: a started query reads exactly the log groups the request names, WHICHEVER of the three
//! members names them — "either exactly one of the following parameters: logGroupName,
//! logGroupNames, or logGroupIdentifiers" — so the single-group `logGroupName` form selects the
//! same group as the one-element `logGroupNames` and `logGroupIdentifiers` forms, every one of
//! them runs to `Complete`, and all of them answer the same rows, each carrying the `@ptr` of the
//! event it came from. The one-group form is not a lesser form of the list: the same resolution,
//! the same run and the same results stand behind it.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response a
//! handler does not compute from the shared store cannot pass.
//!
//! The table spans what the rule generalises over: which member names the groups, how many
//! groups it names, and which identifier FORM each is named in (a bare name and the log-group
//! ARN).

use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{batch, now_ms, Logs};

/// The operations under test.
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";

/// The status a finished query reports (`QueryStatus`).
const COMPLETE: &str = "Complete";

/// How long a case waits, in all, for a started query to reach [`COMPLETE`]: a deadline generous
/// enough for a loaded host, reached by looking at the query again until the status holds rather
/// than by sleeping for a span the test guessed.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before looking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The query every case runs: it projects the record pointer and the message of each event it
/// reads, which is what a client asks for before resolving one of those pointers.
const QUERY: &str = "fields @ptr, @message | limit 5";

/// The log groups the cases read, and the message each one's single event carries.
const FIRST_GROUP: &str = "/selector/first";
const SECOND_GROUP: &str = "/selector/second";
const FIRST_MESSAGE: &str = "first group event";
const SECOND_MESSAGE: &str = "second group event";

/// Stand up both log groups, each with one stream holding one event, and answer the window to
/// query them over in the epoch SECONDS `StartQuery` states its range in.
async fn seeded(logs: &Logs) -> (i64, i64) {
    let now_secs = now_ms() / 1_000;
    for (group, message) in [(FIRST_GROUP, FIRST_MESSAGE), (SECOND_GROUP, SECOND_MESSAGE)] {
        logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
            .await;
        logs.ok(
            "CreateLogStream",
            &json!({"logGroupName": group, "logStreamName": "events"}),
        )
        .await;
        logs.ok(
            "PutLogEvents",
            &json!({
                "logGroupName": group,
                "logStreamName": "events",
                "logEvents": batch(&[((now_secs - 30) * 1_000, message)]),
            }),
        )
        .await;
    }
    (now_secs - 300, now_secs + 300)
}

/// Start `selector`'s query over `window` and answer the rows it produced once it has reached
/// [`COMPLETE`], as `(message, @ptr)` per row.
async fn completed(logs: &Logs, case: &str, selector: &Value, window: (i64, i64)) -> Vec<(String, String)> {
    let mut request = json!({
        "startTime": window.0,
        "endTime": window.1,
        "queryString": QUERY,
    });
    for (member, value) in selector
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: a selector names members, got {selector}"))
    {
        request[member] = value.clone();
    }
    let (status, answer) = logs.call(START, &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: the query is served, got {status} with {answer}"
    );
    let query_id = answer["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a served start answers a queryId, got {answer}"))
        .to_string();

    let deadline = std::time::Instant::now() + COMPLETION_DEADLINE;
    loop {
        let reported = logs.ok(RESULTS, &json!({"queryId": query_id})).await;
        if reported["status"].as_str() == Some(COMPLETE) {
            return rows_of(case, &reported);
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the query to reach {COMPLETE}, it reports {reported}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `(message, @ptr)` of every row one answer carries, in the order it reports them.
fn rows_of(case: &str, answer: &Value) -> Vec<(String, String)> {
    answer["results"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: results is a list, got {answer}"))
        .iter()
        .map(|row| {
            let read = |wanted: &str| {
                row.as_array()
                    .unwrap_or_else(|| panic!("case {case:?}: a row is a list, got {row}"))
                    .iter()
                    .find(|field| field["field"].as_str() == Some(wanted))
                    .and_then(|field| field["value"].as_str())
                    .unwrap_or_else(|| panic!("case {case:?}: a row carries {wanted}, got {row}"))
                    .to_string()
            };
            (read("@message"), read("@ptr"))
        })
        .collect()
}

/// RULE: every member that names the log groups selects the same groups, and the query each one
/// starts completes with the same rows.
#[tokio::test]
async fn every_log_group_selector_runs_the_same_query() {
    let logs = Logs::new();
    let window = seeded(&logs).await;
    // The ARN form a `logGroupIdentifiers` member may name the first group in: `logGroupArn`,
    // the one without the trailing `:*` — the wildcard form the service publishes as `arn`
    // carries a character `LogGroupIdentifier`'s own pattern does not admit.
    let (_wildcard_arn, plain_arn) = logs.group_arns(FIRST_GROUP).await;

    // (case, the members naming the log groups, the messages the query must answer)
    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "the single-group logGroupName",
            json!({"logGroupName": FIRST_GROUP}),
            vec![FIRST_MESSAGE],
        ),
        (
            "a one-element logGroupNames",
            json!({"logGroupNames": [FIRST_GROUP]}),
            vec![FIRST_MESSAGE],
        ),
        (
            "a one-element logGroupIdentifiers naming the group",
            json!({"logGroupIdentifiers": [FIRST_GROUP]}),
            vec![FIRST_MESSAGE],
        ),
        (
            "a one-element logGroupIdentifiers naming the log-group ARN",
            json!({"logGroupIdentifiers": [plain_arn.clone()]}),
            vec![FIRST_MESSAGE],
        ),
        (
            "the other group alone, by name",
            json!({"logGroupName": SECOND_GROUP}),
            vec![SECOND_MESSAGE],
        ),
        (
            "both groups, by logGroupNames",
            json!({"logGroupNames": [FIRST_GROUP, SECOND_GROUP]}),
            vec![FIRST_MESSAGE, SECOND_MESSAGE],
        ),
        (
            "both groups, one by ARN and one by name",
            json!({"logGroupIdentifiers": [plain_arn, SECOND_GROUP]}),
            vec![FIRST_MESSAGE, SECOND_MESSAGE],
        ),
    ];

    for (case, selector, wanted) in rows {
        let produced = completed(&logs, case, &selector, window).await;
        let mut messages: Vec<String> = produced
            .iter()
            .map(|(message, _)| message.clone())
            .collect();
        messages.sort();
        let mut expected: Vec<String> = wanted.iter().map(|message| (*message).to_string()).collect();
        expected.sort();
        assert_eq!(
            messages, expected,
            "case {case:?}: expected the events of the named groups, got {produced:?}"
        );
        for (message, pointer) in &produced {
            assert!(
                !pointer.is_empty(),
                "case {case:?}: the row for {message:?} carries a record pointer, got {produced:?}"
            );
            // The pointer a row of the one-group form carries is a record pointer like any
            // other: `GetLogRecord` resolves the whole event behind it.
            let record = logs
                .ok("GetLogRecord", &json!({"logRecordPointer": pointer}))
                .await;
            assert_eq!(
                record["logRecord"]["@message"].as_str(),
                Some(message.as_str()),
                "case {case:?}: the pointer resolves to its own event, got {record}"
            );
        }
    }
}
