// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the refusal `StartQuery` answers a CloudWatch Logs Insights QL call
//! written over a LIST of operands and given none of them.
//!
//! The rule, stated one level above the request that shows it: a call the compiler reads AS A
//! CALL — a function it resolves by name, and a function whose grammar form is written over a
//! list of operands, the list being part of that form — has its operand count judged, so a call
//! short of the operands its signature requires is refused with `MalformedQueryException`,
//! `Too Few Arguments` and the span, in the query the service compiled, of the clause whose
//! operands it counted: the offending command, or the offending call itself inside the one
//! command acting on a LIST of expressions each read on its own (`stats`), and starts nothing.
//! Only a function the grammar writes in a FIXED operand form (a
//! one-operand arithmetic operation, a selection a `stats` command computes over its group) is
//! no call at all when it is written with operands that form does not admit, and its query
//! carries the fixed sentence of a compile failure the service states no diagnosis for.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so an answer a
//! handler does not compute from the shared store cannot pass.
//!
//! The rows span what the rule generalises over rather than the one request an issue cites:
//! WHICH list-form function is called (the two arithmetic selections over a list of operands,
//! the general coalescing function, the string concatenation), which command writes the call
//! (`fields`, and the grouping clause of a `stats`), where in the pipeline the offending stage
//! stands, and how long the log group's name is — the clause the request's parameters stand for
//! opens the compiled query, so the same fault over two groups is reported at two places.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{batch, compiled_offset, now_ms, without_sdk_envelope, Logs};

/// The operations under test, and the read a refused start is proved to have started nothing
/// through.
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";
const DESCRIBE: &str = "DescribeQueries";

/// The status, and the modelled code, a query that does not compile is refused under
/// (`smithy_query(query="operation",operation="StartQuery")` -> `MalformedQueryException`,
/// errorKind client, httpError 400).
const REFUSAL_STATUS: u16 = 400;
/// See [`REFUSAL_STATUS`].
const MALFORMED: &str = "MalformedQueryException";

/// The fixed text a call short of the operands its signature requires is refused with, the span
/// of the offending command following it. Spelled out here rather than read from the crate, so
/// the wording itself is what the rows pin.
const TOO_FEW_ARGUMENTS: &str = "Too Few Arguments";

/// The whole sentence a compile failure CloudWatch Logs states no diagnosis of its own for is
/// refused with. Spelled out for the same reason.
const UNDIAGNOSED_COMPILE_FAILURE: &str = "Query cannot be compiled";

/// The two log groups the rows read, whose names differ in length.
const GROUP: &str = "/list-form-arity/g";
const LONGER_GROUP: &str = "/list-form-arity/a-considerably-longer-log-group-name";

/// How long a case waits, in all, for a started query to reach a terminal status: a deadline
/// generous enough for a loaded host, reached by POLLING the query rather than by sleeping for a
/// span the test guessed.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How far outside the events it holds a seeded window reaches, in the epoch SECONDS a query's
/// range is stated in.
const WINDOW_SLACK_SECONDS: i64 = 60;

/// Stand up each of `groups` with one stream holding `messages`, and answer the window a query
/// of them is started with, in the epoch SECONDS `StartQuery` documents for its range.
async fn seeded(logs: &Logs, groups: &[&str], messages: &[String]) -> (i64, i64) {
    // Aligned on a whole second, because a query's window is stated in whole SECONDS.
    let base = now_ms() / 1_000 * 1_000;
    for group in groups {
        logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
            .await;
        logs.ok(
            "CreateLogStream",
            &json!({"logGroupName": group, "logStreamName": "events"}),
        )
        .await;
        for (index, message) in messages.iter().enumerate() {
            logs.ok(
                "PutLogEvents",
                &json!({
                    "logGroupName": group,
                    "logStreamName": "events",
                    "logEvents": batch(&[(base + 1_000 * (index as i64 + 1), message.as_str())]),
                }),
            )
            .await;
        }
    }
    (
        base / 1_000 - WINDOW_SLACK_SECONDS,
        now_ms() / 1_000 + WINDOW_SLACK_SECONDS,
    )
}

/// One `StartQuery` call over `group`, answering its status and body.
async fn start(logs: &Logs, group: &str, window: (i64, i64), query_string: &str) -> (u16, Value) {
    logs.call(
        START,
        &json!({
            "logGroupName": group,
            "startTime": window.0,
            "endTime": window.1,
            "queryString": query_string,
        }),
    )
    .await
}

/// The sentence a refused start states, with the SDK envelope this service closes every refusal
/// with stripped off.
async fn refused(logs: &Logs, case: &str, group: &str, window: (i64, i64), query: &str) -> String {
    let (status, body) = start(logs, group, window, query).await;
    assert_eq!(
        status, REFUSAL_STATUS,
        "case {case:?}: expected HTTP {REFUSAL_STATUS}, got {status} with {body}"
    );
    let code = crate::harness::error_code(&body);
    assert_eq!(
        code, MALFORMED,
        "case {case:?}: expected {MALFORMED}, got {code} with {body}"
    );
    assert!(
        body["queryId"].as_str().is_none(),
        "case {case:?}: a refused start answers no queryId, got {body}"
    );
    let said = body["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a refusal carries a message, got {body}"))
        .to_string();
    without_sdk_envelope(case, &said, REFUSAL_STATUS, MALFORMED)
}

/// The place the refusal states for the `clause` of `query_string`: the offsets of its
/// first and its last character in the query the service COMPILED for the request.
fn clause_span(group: &str, window: (i64, i64), query_string: &str, clause: &str) -> (usize, usize) {
    let byte = query_string
        .rfind(clause)
        .unwrap_or_else(|| panic!("the row's query carries the clause {clause:?}"));
    let first = compiled_offset(&[group], window.0, window.1, query_string)
        + query_string[..byte].chars().count();
    (first, first + clause.chars().count() - 1)
}

/// RULE: a call the compiler reads as a call — including one whose grammar form is written over
/// a LIST of operands — and that is short of the operands its signature requires is refused with
/// `Too Few Arguments` and the span, in the compiled query, of the clause whose operands it
/// counted.
#[tokio::test]
async fn a_list_form_call_given_no_operand_is_refused_with_too_few_arguments_and_the_span() {
    let logs = Logs::new();
    let messages = vec![json!({"lbl": "row", "x": 4, "y": 9, "z": 2}).to_string()];
    let window = seeded(&logs, &[GROUP, LONGER_GROUP], &messages).await;

    // (case, the log group, the submitted query, the command the span covers)
    let cases: Vec<(&str, &str, &str, &str)> = vec![
        (
            "a row-wise greatest with no operand",
            GROUP,
            "fields greatest() as top",
            "fields greatest() as top",
        ),
        (
            // The same fault over a log group whose name is longer: the span moves by exactly
            // the extra length of the clause the request's parameters stand for.
            "the same call over a much longer log group name",
            LONGER_GROUP,
            "fields greatest() as top",
            "fields greatest() as top",
        ),
        (
            "the other arithmetic selection over a list, with no operand",
            GROUP,
            "fields least() as bottom",
            "fields least() as bottom",
        ),
        (
            // The offending stage stands after a stage that compiles, so the span is that
            // stage's own place rather than the start of the submitted text.
            "a list-form call in a later stage of the pipeline",
            GROUP,
            "fields lbl | fields greatest() as top",
            "fields greatest() as top",
        ),
        (
            "the general coalescing function with no operand",
            GROUP,
            "fields coalesce() as first",
            "fields coalesce() as first",
        ),
        (
            "the string concatenation with no operand",
            LONGER_GROUP,
            "fields concat() as joined",
            "fields concat() as joined",
        ),
        (
            // Inside the one command whose operand is a list of EXPRESSIONS the compiler reads
            // on their own, each is counted on its own, so the span is the offending CALL: the
            // aggregation standing before it is no part of the expression that could not be
            // built (recorded for a call in the grouping clause of a `stats`).
            "a list-form call in an aggregation's grouping clause",
            GROUP,
            "stats count(*) as n by greatest()",
            "greatest()",
        ),
    ];

    for (case, group, query_string, clause) in cases {
        let said = refused(&logs, case, group, window, query_string).await;
        let (first, last) = clause_span(group, window, query_string, clause);
        let expected = format!("{TOO_FEW_ARGUMENTS} ([{first},{last}])");
        assert_eq!(
            said, expected,
            "case {case:?}: expected {expected:?}, got {said:?}"
        );
    }

    // A refused start starts nothing: no query is reported for either group, or at all.
    for filter in [
        json!({}),
        json!({"logGroupName": GROUP}),
        json!({"logGroupName": LONGER_GROUP}),
    ] {
        let page = logs.ok(DESCRIBE, &filter).await;
        let reported = page["queries"]
            .as_array()
            .unwrap_or_else(|| panic!("DescribeQueries reports a queries list, got {page}"))
            .clone();
        assert!(
            reported.is_empty(),
            "case the filter {filter}: a refused start starts no query, got {reported:?}"
        );
    }
}

/// RULE, at its boundary: a function the grammar writes in a FIXED operand form of its own is no
/// call at all when it is written with operands that form does not admit, so its query carries
/// the fixed sentence of a compile failure the service states no diagnosis for — naming no rule
/// and no place.
#[tokio::test]
async fn a_fixed_operand_form_outside_its_form_keeps_the_undiagnosed_sentence() {
    let logs = Logs::new();
    let messages = vec![json!({"lbl": "row", "x": 4, "y": 9, "z": 2}).to_string()];
    let window = seeded(&logs, &[GROUP], &messages).await;

    // (case, the submitted query) — a one-operand arithmetic operation given none and given two,
    // and the selections a `stats` command computes over its group given no field.
    for (case, query_string) in [
        ("an absolute value with no operand", "fields abs() as v"),
        ("the same operation given two", "fields abs(x, y) as v"),
        ("a selection by event time with no field", "stats earliest() as e by lbl"),
        ("a selection by sort order with no field", "stats sortsFirst() as f"),
    ] {
        let said = refused(&logs, case, GROUP, window, query_string).await;
        assert_eq!(
            said, UNDIAGNOSED_COMPILE_FAILURE,
            "case {case:?}: expected {UNDIAGNOSED_COMPILE_FAILURE:?}, got {said:?}"
        );
    }
}

/// What the rule does NOT refuse: the same list-form functions written over the operands their
/// signatures take, which compile and compute the value each one selects.
#[tokio::test]
async fn a_list_form_call_over_its_operands_compiles_and_computes_its_value() {
    let logs = Logs::new();
    let messages = vec![json!({"lbl": "row", "x": 4, "y": 9, "z": 2}).to_string()];
    let window = seeded(&logs, &[GROUP], &messages).await;

    // (case, the submitted query, the field it computes, the value that field carries) — one
    // operand, three operands, and the other functions of the class.
    let cases: [(&str, &str, &str, &str); 4] = [
        (
            "a greatest over one operand",
            "filter lbl = \"row\" | fields greatest(x) as single",
            "single",
            "4",
        ),
        (
            "a greatest over three operands",
            "filter lbl = \"row\" | fields greatest(x, y, z) as top",
            "top",
            "9",
        ),
        (
            "a least over three operands",
            "filter lbl = \"row\" | fields least(x, y, z) as bottom",
            "bottom",
            "2",
        ),
        (
            "a coalescing of a missing field and a present one",
            "filter lbl = \"row\" | fields coalesce(absent, lbl) as first",
            "first",
            "row",
        ),
    ];

    for (case, query_string, field, value) in cases {
        let answer = completed(&logs, case, GROUP, window, query_string).await;
        let reported = rows(case, &answer);
        let found: Vec<Option<String>> = reported
            .iter()
            .map(|row| row.get(field).cloned())
            .collect();
        assert_eq!(
            found,
            vec![Some(value.to_string())],
            "case {case:?}: expected {field} = {value:?}, got {reported:?}"
        );
    }
}

/// Start `query_string` over `group`, poll it to `Complete` and answer the results it reports.
async fn completed(
    logs: &Logs,
    case: &str,
    group: &str,
    window: (i64, i64),
    query_string: &str,
) -> Value {
    let (status, answer) = start(logs, group, window, query_string).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the query to compile, got {status} with {answer}"
    );
    let id = answer["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a start answers a queryId, got {answer}"))
        .to_string();
    let deadline = std::time::Instant::now() + COMPLETION_DEADLINE;
    loop {
        let results = logs.ok(RESULTS, &json!({"queryId": id})).await;
        let reported = results["status"].as_str().unwrap_or_default().to_string();
        if reported == "Complete" {
            return results;
        }
        assert!(
            std::time::Instant::now() < deadline
                && reported != "Failed"
                && reported != "Cancelled",
            "case {case:?}: the query must complete, got status {reported:?} with {results}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The rows of a `GetQueryResults` answer, each as the field/value pairs it carries.
fn rows(case: &str, answer: &Value) -> Vec<BTreeMap<String, String>> {
    answer["results"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: results is a list, got {answer}"))
        .iter()
        .map(|row| {
            row.as_array()
                .unwrap_or_else(|| panic!("case {case:?}: a row is a list of fields, got {row}"))
                .iter()
                .filter_map(|field| {
                    let read = |member: &str| field[member].as_str().map(str::to_string);
                    Some((read("field")?, read("value")?))
                })
                .collect()
        })
        .collect()
}
