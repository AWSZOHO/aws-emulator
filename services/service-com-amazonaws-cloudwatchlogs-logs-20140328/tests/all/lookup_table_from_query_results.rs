// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for building a lookup table FROM A QUERY's results, proved through the read
//! the table is observed with (`GetLookupTable`) and the enumeration that reports its shape
//! (`DescribeLookupTables`).
//!
//! The rule under test: `queryId` names "the ID of a completed or cancelled CloudWatch Logs
//! query whose results populate the lookup table", so the table's content IS that query's result
//! set — the rows the query computed over the events the account held when it ran — and
//! everything a read reports about the content (the body, its column names, its record count and
//! its size) is derived from them. An id naming no query of this account, or one that has
//! neither finished nor been stopped, populates nothing and is refused with the id it named; so
//! does a finished query that produced no rows, because a table's content cannot be empty
//! (`tableBody` is `@length(min: 1)`).
//!
//! The table spans what the rule generalises over rather than one request: the query's own state
//! (completed, still running, never started), the number and the width of the rows it produced,
//! and whether the write that fills the table is the create or the content-replacing update.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so content that
//! is not computed from the shared store cannot pass.

use serde_json::{json, Value};

use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::{
    mint_query_id, query_not_found_message, query_without_results_message, MILLIS_PER_SECOND,
    QUERY_STATUS_COMPLETE,
};

use crate::harness::{now_ms, Logs};

/// The operations this suite drives.
const CREATE: &str = "CreateLookupTable";
const GET: &str = "GetLookupTable";
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";

/// The code CloudWatch Logs answers for a parameter it will not accept.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// One log group with one stream, holding `events` lines stamped inside the ingestion window.
async fn group_with_events(logs: &Logs, group: &str, events: &[&str]) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": group, "logStreamName": "s1"}),
    )
    .await;
    let base = now_ms() - 60 * 60 * 1_000;
    let batch: Vec<Value> = events
        .iter()
        .enumerate()
        .map(|(position, message)| {
            json!({
                "timestamp": base + i64::try_from(position).expect("the offset fits") * 1_000,
                "message": message,
            })
        })
        .collect();
    logs.ok(
        "PutLogEvents",
        &json!({"logGroupName": group, "logStreamName": "s1", "logEvents": batch}),
    )
    .await;
}

/// Start `query_string` over `group`, answering the id the start minted.
async fn started_query(logs: &Logs, group: &str, query_string: &str) -> String {
    let now_secs = now_ms() / MILLIS_PER_SECOND;
    let answer = logs
        .ok(
            START,
            &json!({
                "logGroupName": group,
                "queryString": query_string,
                "startTime": now_secs - 7_200,
                "endTime": now_secs + 60,
            }),
        )
        .await;
    answer["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("a start answers a queryId, got {answer}"))
        .to_string()
}

/// The `results` of a query once the clock has completed it: polled for the CONDITION — the
/// query reporting the completed status — rather than waited out for a fixed time, under a
/// deadline generous enough that a loaded host cannot fail it.
async fn completed_results(logs: &Logs, query_id: &str) -> Vec<Value> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let answer = logs.ok(RESULTS, &json!({"queryId": query_id})).await;
        if answer["status"].as_str() == Some(QUERY_STATUS_COMPLETE) {
            return answer["results"]
                .as_array()
                .unwrap_or_else(|| panic!("a completed query answers rows, got {answer}"))
                .clone();
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the query {query_id} never completed, last answer {answer}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

/// The fields one result row carries, less the `@ptr` handle `GetQueryResults` adds: "the fields
/// you specify in your query are returned, along with a @ptr field, which is the identifier for
/// the log record".
fn projected_fields(row: &Value) -> Vec<String> {
    row.as_array()
        .unwrap_or_else(|| panic!("a result row is a list of fields, got {row}"))
        .iter()
        .filter_map(|field| field["field"].as_str())
        .filter(|field| *field != "@ptr")
        .map(str::to_string)
        .collect()
}

/// One query whose results a create is asked to build a table from: what it projects and how
/// many rows the group it reads makes it produce.
struct Row {
    /// What the row varies, named in every assertion.
    case: &'static str,
    /// The log group the query reads, and the events it holds.
    group: &'static str,
    events: &'static [&'static str],
    /// The query the table is built from.
    query_string: &'static str,
    /// The name the table is created under.
    table: &'static str,
}

/// The rows: queries differing in how many fields they project and how many rows they produce.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "two projected fields over two events",
            group: "/from-query/two",
            events: &["first", "second"],
            query_string: "fields @timestamp, @message",
            table: "from_query_two",
        },
        Row {
            case: "one projected field over one event",
            group: "/from-query/one",
            events: &["only"],
            query_string: "fields @message",
            table: "from_query_one",
        },
        Row {
            case: "three projected fields over five events",
            group: "/from-query/five",
            events: &["a", "b", "c", "d", "e"],
            query_string: "fields @timestamp, @message, @logStream",
            table: "from_query_five",
        },
    ]
}

/// A create that names a completed query's id builds the table from that query's result set, and
/// the content it stores is what the readers then report.
#[tokio::test]
async fn a_create_builds_the_table_from_the_querys_results() {
    let logs = Logs::new();

    for row in rows() {
        let case = row.case;
        group_with_events(&logs, row.group, row.events).await;
        let query_id = started_query(&logs, row.group, row.query_string).await;
        let results = completed_results(&logs, &query_id).await;
        assert_eq!(
            results.len(),
            row.events.len(),
            "case {case:?}: the query reads every event of its group, got {results:?}"
        );
        let projected = projected_fields(&results[0]);

        let created = logs
            .ok(
                CREATE,
                &json!({"lookupTableName": row.table, "queryId": &query_id}),
            )
            .await;
        let arn = created["lookupTableArn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a create answers the ARN, got {created}"))
            .to_string();

        let read = logs.ok(GET, &json!({"lookupTableArn": &arn})).await;
        let body = read["tableBody"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a table reports its content, got {read}"))
            .to_string();
        assert_eq!(
            body.lines().next(),
            Some(projected.join(",").as_str()),
            "case {case:?}: the header row names the fields the query projected, got {body:?}"
        );
        assert_eq!(
            body.lines().filter(|line| !line.is_empty()).count(),
            results.len() + 1,
            "case {case:?}: one line per result row plus the header row, got {body:?}"
        );
        for result in &results {
            let message = result
                .as_array()
                .and_then(|fields| {
                    fields
                        .iter()
                        .find(|field| field["field"].as_str() == Some("@message"))
                })
                .and_then(|field| field["value"].as_str())
                .unwrap_or_else(|| panic!("case {case:?}: every row carries @message, got {result}"));
            assert!(
                body.contains(message),
                "case {case:?}: the content carries the row the query computed ({message:?}), got \
                 {body:?}"
            );
        }
        assert_eq!(
            read["sizeBytes"].as_i64(),
            Some(i64::try_from(body.len()).expect("the size fits")),
            "case {case:?}: the size is the content's own, got {read}"
        );

        // `tableFields` and `recordsCount` belong to the model's `LookupTable` shape, which the
        // enumeration reports and `GetLookupTable` has no members for.
        let page = logs.ok("DescribeLookupTables", &json!({})).await;
        let reported = page["lookupTables"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: the enumeration lists tables, got {page}"))
            .iter()
            .find(|table| table["lookupTableName"].as_str() == Some(row.table))
            .unwrap_or_else(|| panic!("case {case:?}: the enumeration reports it, got {page}"))
            .clone();
        assert_eq!(
            reported["tableFields"].as_array().map(|fields| fields
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect::<Vec<String>>()),
            Some(projected.clone()),
            "case {case:?}: the table's columns are the fields the query projected, got {reported}"
        );
        assert_eq!(
            reported["recordsCount"].as_i64(),
            Some(i64::try_from(results.len()).expect("the row count fits")),
            "case {case:?}: the record count is the query's row count, got {reported}"
        );
    }
}

/// A create whose `queryId` names no result set populates no table: the query is not there, it
/// has not finished, or it produced no rows. Each is refused with the id it named, and no table
/// is created.
#[tokio::test]
async fn a_create_naming_no_result_set_creates_nothing() {
    let logs = Logs::new();
    group_with_events(&logs, "/from-query/refused", &["only"]).await;

    // A query that is still owed: its run is due only once the clock reaches the span the start
    // armed, so it has neither finished nor been stopped when the create below is made. Judged
    // FIRST, before anything else in this test waits on the clock.
    let running = started_query(&logs, "/from-query/refused", "fields @timestamp, @message").await;
    let (code, message) = logs
        .refusal(
            CREATE,
            &json!({"lookupTableName": "from_query_running", "queryId": &running}),
        )
        .await;
    assert_eq!(
        code, INVALID_PARAMETER,
        "case \"a query that has not finished\": expected {INVALID_PARAMETER}, got {code} \
         {message:?}"
    );
    let expected = query_not_found_message(&running);
    assert_eq!(
        message, expected,
        "case \"a query that has not finished\": expected {expected:?}, got {message:?}"
    );

    // A query NOTHING started, in the form this service mints ids in.
    let absent = mint_query_id(404);
    // A completed query that produced NO rows: its group holds no event in the window, so the
    // result set it fixed is empty.
    logs.ok("CreateLogGroup", &json!({"logGroupName": "/from-query/empty"}))
        .await;
    let empty = started_query(&logs, "/from-query/empty", "fields @timestamp, @message").await;
    let rows = completed_results(&logs, &empty).await;
    assert!(
        rows.is_empty(),
        "the query over an empty group produces no rows, got {rows:?}"
    );

    // (case, the table name, the id, the message the refusal states)
    let refusals: Vec<(&str, &str, String, String)> = vec![
        (
            "a query id naming no query of this account",
            "from_query_absent",
            absent.clone(),
            query_not_found_message(&absent),
        ),
        (
            "a completed query that produced no rows",
            "from_query_empty",
            empty.clone(),
            query_without_results_message(&empty),
        ),
    ];

    for (case, table, query_id, expected) in refusals {
        let (code, message) = logs
            .refusal(CREATE, &json!({"lookupTableName": table, "queryId": query_id}))
            .await;
        assert_eq!(
            code, INVALID_PARAMETER,
            "case {case:?}: expected {INVALID_PARAMETER}, got {code} {message:?}"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // None of the refused creates stored a table.
    let page = logs.ok("DescribeLookupTables", &json!({})).await;
    for table in ["from_query_running", "from_query_absent", "from_query_empty"] {
        let created = page["lookupTables"]
            .as_array()
            .unwrap_or_else(|| panic!("the enumeration lists tables, got {page}"))
            .iter()
            .any(|held| held["lookupTableName"].as_str() == Some(table));
        assert!(
            !created,
            "case {table:?}: a refused create stores no table, got {page}"
        );
    }
}
