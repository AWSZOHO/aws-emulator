// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the STATUS a query whose run produced nothing is reported under.
//!
//! RULE: a started query whose string this service cannot execute reaches `Failed` — "the query
//! stopped due to an error" (`QueryStatus`) — and that is the query's own status, so every
//! surface reports the status its RUN reached rather than the completion it was armed for: the
//! status a caller polls (`GetQueryResults$status`), the status a listing states
//! (`QueryInfo$status`) and the status a listing SELECTS on (`DescribeQueries$status`, "limits
//! the returned queries to only those that have the specified status") all agree.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response a
//! handler does not compute from the shared store cannot pass.
//!
//! The rows span what the rule generalises over rather than one query: which language the query
//! is written in, what about it could not be executed, and — as the control — a query of the
//! same group that runs to the end.

use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{base_ms, batch, now_ms, Logs};

/// The operations under test.
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";
const DESCRIBE: &str = "DescribeQueries";

/// The statuses of `QueryStatus` these cases name.
const COMPLETE: &str = "Complete";
const FAILED: &str = "Failed";

/// How long a case waits, in all, for a started query to reach a terminal status: a deadline
/// generous enough for a loaded host, reached by POLLING the query rather than by sleeping for a
/// span the test guessed.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The log group every query reads.
const GROUP: &str = "/insights/failed-status";

/// Stand up the log group with one event, and answer the window a query of it is started with,
/// in the epoch SECONDS `StartQuery` documents for its range.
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
            "logEvents": batch(&[(base + 1_000, r#"{"svc":"orders"}"#)]),
        }),
    )
    .await;
    (base / 1_000 - 60, now_ms() / 1_000 + 60)
}

/// Start `query_string` in `language` over the standing group and window, and answer its id and
/// the status it reports once it has reached a terminal one.
async fn ran(
    logs: &Logs,
    case: &str,
    window: (i64, i64),
    language: &str,
    query_string: &str,
) -> (String, String) {
    let mut request = json!({
        "queryLanguage": language,
        "startTime": window.0,
        "endTime": window.1,
        "queryString": query_string,
    });
    // "you specify the log group names inside the querystring instead of here": a SQL statement
    // names the log groups it reads in its own `FROM` clause, and naming them as a parameter
    // beside it is refused.
    if language != "SQL" {
        request["logGroupName"] = json!(GROUP);
    }
    let answer = logs.ok(START, &request).await;
    let id = answer["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a start answers a queryId, got {answer}"))
        .to_string();
    let deadline = std::time::Instant::now() + COMPLETION_DEADLINE;
    loop {
        let results = logs.ok(RESULTS, &json!({"queryId": id})).await;
        let status = results["status"].as_str().unwrap_or_default().to_string();
        if status == COMPLETE || status == FAILED || status == "Cancelled" {
            return (id, status);
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the query to finish, it reports {status:?} with {results}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The ids `DescribeQueries` lists for the standing group under `status`, and the status it
/// reports for each.
async fn listed(logs: &Logs, case: &str, status: &str) -> BTreeSet<String> {
    let page: Value = logs
        .ok(
            DESCRIBE,
            &json!({"logGroupName": GROUP, "status": status}),
        )
        .await;
    page["queries"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: DescribeQueries reports queries, got {page}"))
        .iter()
        .map(|query| {
            let reported = query["status"].as_str().unwrap_or_default();
            assert_eq!(
                reported, status,
                "case {case:?}: a listing selected on {status:?} reports only that status, got \
                 {query}"
            );
            query["queryId"].as_str().unwrap_or_default().to_string()
        })
        .collect()
}

/// RULE: a query whose run produced nothing is `Failed` wherever its status is reported, and a
/// query that ran to the end is `Complete` — each listed by the selection on its own status and
/// by no other.
#[tokio::test]
async fn a_run_that_produced_nothing_leaves_the_query_failed_everywhere() {
    let logs = Logs::new();
    let window = seeded(&logs).await;

    // (case, the language, the query string, the status the run reaches)
    let cases: Vec<(&str, &str, String, &str)> = vec![
        (
            "a SQL statement whose pattern is no regular expression",
            "SQL",
            format!("SELECT `svc` FROM `{GROUP}` WHERE regexp_like(`svc`, '[0-9')"),
            FAILED,
        ),
        (
            "the same statement with a well-formed pattern",
            "SQL",
            format!("SELECT `svc` FROM `{GROUP}` WHERE regexp_like(`svc`, '[0-9]+')"),
            COMPLETE,
        ),
        (
            "a pipeline comparing periods with no clustering before it",
            "CWLI",
            "fields @message | diff".to_string(),
            FAILED,
        ),
        (
            "a pipeline whose aggregation names more keys than the service groups by",
            "CWLI",
            format!(
                "stats count(*) as n by {}",
                (0..200)
                    .map(|index| format!("k{index}"))
                    .collect::<Vec<String>>()
                    .join(", ")
            ),
            FAILED,
        ),
        (
            "a pipeline that runs to the end",
            "CWLI",
            "fields @message | limit 1".to_string(),
            COMPLETE,
        ),
    ];

    let mut expected: Vec<(String, String, &str)> = Vec::new();
    for (case, language, query_string, status) in cases {
        let (id, reached) = ran(&logs, case, window, language, &query_string).await;
        assert_eq!(
            reached, status,
            "case {case:?}: expected the query to reach {status}, got {reached:?}"
        );
        expected.push((case.to_string(), id, status));
    }

    // The listing selects on the status each run reached: every failed query is among the failed
    // ones and among no others, and so is every completed one.
    let failed = listed(&logs, "the failed selection", FAILED).await;
    let complete = listed(&logs, "the completed selection", COMPLETE).await;
    for (case, id, status) in &expected {
        let (wanted, other) = match *status {
            FAILED => (&failed, &complete),
            _ => (&complete, &failed),
        };
        assert!(
            wanted.contains(id),
            "case {case:?}: the query {id} reached {status} and has to be listed under it, got \
             failed={failed:?} complete={complete:?}"
        );
        assert!(
            !other.contains(id),
            "case {case:?}: the query {id} reached {status} and is listed under no other status, \
             got failed={failed:?} complete={complete:?}"
        );
    }
}
