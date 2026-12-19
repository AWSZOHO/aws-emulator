// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHERE `StartQuery` places the `[first,last]` span of a CloudWatch Logs
//! Insights refusal about the OPERANDS a call was given.
//!
//! The rule, stated one level above the request that shows it: when a call is handed operands
//! its function's signature does not admit — too few, too many, or a period that names no span
//! of time — the `Too Few Arguments` / `Too Many Arguments` refusal points at the clause whose
//! operands the compiler counted, as the first and last character of that clause in the query
//! the service COMPILED (the clause the request's parameters stand for, then the submitted
//! text). A command acts on ONE operand clause, so that clause is the whole command — except in
//! the one command whose operand is a LIST of expressions the compiler reads as expressions of
//! its own (the aggregations a `stats` folds and the keys it groups by), where each expression
//! is counted on its own, so the clause runs from the offending CALL's own name through the last
//! character of the EXPRESSION it stands in, its `as <alias>` clause included, and not from the
//! aggregation written before it.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so an answer a
//! handler does not compute from the shared store cannot pass.
//!
//! The rows span what the rule generalises over rather than the one request a report cites:
//! which command writes the offending call (a projection, a filter, and the aggregation), which
//! way the operands are wrong (a bucket's period with no unit, a period separated from its unit,
//! a call given none and a call given one too many), where the call stands inside a `stats`
//! (the aggregation list, the grouping clause, aliased, and nested inside another call), where
//! the offending stage stands in the pipeline, and how long the log group's name is — the clause
//! the request's parameters stand for opens the compiled query, so the same fault over two groups
//! is reported at two places.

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

/// The two labels a call handed operands its signature does not admit is refused with. Spelled
/// out here rather than read from the crate, so the wording itself is what the rows pin.
const TOO_FEW_ARGUMENTS: &str = "Too Few Arguments";
const TOO_MANY_ARGUMENTS: &str = "Too Many Arguments";

/// The two log groups the rows read, whose names differ in length.
const GROUP: &str = "/call-arity-span/g";
const LONGER_GROUP: &str = "/call-arity-span/a-considerably-longer-log-group-name";

/// How long a case waits, in all, for a started query to reach a terminal status: a deadline
/// generous enough for a loaded host, reached by POLLING the query rather than by sleeping for a
/// span the test guessed.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How far outside the events it holds a seeded window reaches, in the epoch SECONDS a query's
/// range is stated in.
const WINDOW_SLACK_SECONDS: i64 = 60;

/// One row of the table: the query that does not compile, and the clause its refusal points at.
struct SpanCase {
    /// What the row is about, named in every assertion it makes.
    case: &'static str,
    /// The log group the query is started over.
    group: &'static str,
    /// The submitted query string.
    query_string: &'static str,
    /// Which way the refusal says the operands are wrong.
    label: &'static str,
    /// The text whose FIRST character the span opens at, as the submitted string writes it.
    clause: &'static str,
    /// The text whose LAST character the span closes on, as the submitted string writes it —
    /// the same text as `clause` wherever the clause counted is one the span covers whole.
    expression: &'static str,
}

/// Stand up each of `groups` with one stream holding one event, and answer the window a query of
/// them is started with, in the epoch SECONDS `StartQuery` documents for its range.
async fn seeded(logs: &Logs, groups: &[&str]) -> (i64, i64) {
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
        logs.ok(
            "PutLogEvents",
            &json!({
                "logGroupName": group,
                "logStreamName": "events",
                "logEvents": batch(&[(base + 1_000, json!({"v": 1, "note": "a"}).to_string().as_str())]),
            }),
        )
        .await;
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

/// RULE: the span such a refusal states covers the clause whose operands the compiler counted —
/// the whole command, and the offending CALL alone inside the command whose operand is a list of
/// expressions read on their own.
#[tokio::test]
async fn an_operand_count_refusal_spans_the_clause_whose_operands_were_counted() {
    let logs = Logs::new();
    let window = seeded(&logs, &[GROUP, LONGER_GROUP]).await;

    let cases: Vec<SpanCase> = vec![
        SpanCase {
            // The report's own form: the bucket's period names no unit, so the bucketing call
            // is short of the operand it is defined over.
            case: "a bucket whose period names no unit",
            group: GROUP,
            query_string: "stats count(*) as n by bin(5)",
            label: TOO_FEW_ARGUMENTS,
            clause: "bin(5)",
            expression: "bin(5)",
        },
        SpanCase {
            // The same fault over a log group whose name is longer: both offsets move by
            // exactly the extra length of the clause the request's parameters stand for.
            case: "the same bucket over a much longer log group name",
            group: LONGER_GROUP,
            query_string: "stats count(*) as n by bin(5)",
            label: TOO_FEW_ARGUMENTS,
            clause: "bin(5)",
            expression: "bin(5)",
        },
        SpanCase {
            // The bucket is ALIASED, so its own closing bracket is not the last character of
            // the expression it heads: the span closes on the alias instead.
            case: "an aliased bucket whose period names no unit",
            group: GROUP,
            query_string: "stats count(*) as n by bin(5) as slot",
            label: TOO_FEW_ARGUMENTS,
            clause: "bin(5)",
            expression: "bin(5) as slot",
        },
        SpanCase {
            case: "a bucket whose period is separated from its unit",
            group: GROUP,
            query_string: "stats count(*) as n by bin(5 m)",
            label: TOO_FEW_ARGUMENTS,
            clause: "bin(5 m)",
            expression: "bin(5 m)",
        },
        SpanCase {
            // The offending call is the AGGREGATION itself rather than a key it groups by, so
            // the expression it heads is the aliased aggregate and the grouping clause after it
            // is a clause of its own.
            case: "an aggregation given no field",
            group: GROUP,
            query_string: "stats sum() as total by bin(1m)",
            label: TOO_FEW_ARGUMENTS,
            clause: "sum()",
            expression: "sum() as total",
        },
        SpanCase {
            // The same aggregation beside one the signature admits: the span closes where the
            // offending ITEM of the list ends and not at the end of the whole clause.
            case: "an aggregation given no field beside one that compiles",
            group: GROUP,
            query_string: "stats sum() as total, count(*) as n",
            label: TOO_FEW_ARGUMENTS,
            clause: "sum()",
            expression: "sum() as total",
        },
        SpanCase {
            // The other direction of the count, and a call standing INSIDE another call: the
            // span opens at the call whose own operands the signature does not admit and closes
            // on the expression that carries it.
            case: "a nested call given one argument too many",
            group: LONGER_GROUP,
            query_string: "stats sum(ispresent(v, note)) as n by bin(1m)",
            label: TOO_MANY_ARGUMENTS,
            clause: "ispresent(v, note)",
            expression: "sum(ispresent(v, note)) as n",
        },
        SpanCase {
            // The offending stage stands after a stage that compiles, so the span is that
            // stage's own place rather than the start of the submitted text.
            case: "the same aggregation further along the pipeline",
            group: GROUP,
            query_string: "fields v | stats sum() as total",
            label: TOO_FEW_ARGUMENTS,
            clause: "sum()",
            expression: "sum() as total",
        },
        SpanCase {
            // Every OTHER command acts on one operand clause, so the span is the whole command,
            // the command word before the call included.
            case: "a truncation in a projection, whose period is no span of time",
            group: GROUP,
            query_string: "fields datefloor(@timestamp, 1x) as floored",
            label: TOO_FEW_ARGUMENTS,
            clause: "fields datefloor(@timestamp, 1x) as floored",
            expression: "fields datefloor(@timestamp, 1x) as floored",
        },
        SpanCase {
            case: "the same truncation over a much longer log group name",
            group: LONGER_GROUP,
            query_string: "fields datefloor(@timestamp, 1x) as floored",
            label: TOO_FEW_ARGUMENTS,
            clause: "fields datefloor(@timestamp, 1x) as floored",
            expression: "fields datefloor(@timestamp, 1x) as floored",
        },
        SpanCase {
            case: "a call in a projection given one argument too many",
            group: GROUP,
            query_string: "fields ispresent(v, note) as p",
            label: TOO_MANY_ARGUMENTS,
            clause: "fields ispresent(v, note) as p",
            expression: "fields ispresent(v, note) as p",
        },
        SpanCase {
            case: "a call in a filter given no argument",
            group: GROUP,
            query_string: "filter ispresent() and v > 0",
            label: TOO_FEW_ARGUMENTS,
            clause: "filter ispresent() and v > 0",
            expression: "filter ispresent() and v > 0",
        },
    ];

    for SpanCase {
        case,
        group,
        query_string,
        label,
        clause,
        expression,
    } in cases
    {
        let said = refused(&logs, case, group, window, query_string).await;
        let byte = query_string
            .find(clause)
            .unwrap_or_else(|| panic!("case {case:?}: the row's query carries {clause:?}"));
        let opens = compiled_offset(&[group], window.0, window.1, query_string);
        let first = opens + query_string[..byte].chars().count();
        let closes = query_string
            .find(expression)
            .unwrap_or_else(|| panic!("case {case:?}: the row's query carries {expression:?}"));
        let last = opens + query_string[..closes].chars().count() + expression.chars().count() - 1;
        let expected = format!("{label} ([{first},{last}])");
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

/// What the rule does NOT refuse: the same bucketing call whose period IS a span of time, which
/// compiles and runs to a result — so the refusals above turn on the operands the call was given
/// and not on the shape of the query around them.
#[tokio::test]
async fn a_bucket_whose_period_names_a_unit_compiles_and_runs() {
    let logs = Logs::new();
    let window = seeded(&logs, &[GROUP]).await;

    // (case, the submitted query) — the unit spelled short and spelled out, aliased and not.
    for (case, query_string) in [
        ("a bucket of whole minutes", "stats count(*) as n by bin(5m)"),
        (
            "the same period spelled out and aliased",
            "stats count(*) as n by bin(5mins) as slot | sort slot asc",
        ),
    ] {
        let (status, answer) = start(&logs, GROUP, window, query_string).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the query to compile, got {status} with {answer}"
        );
        let id = answer["queryId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a start answers a queryId, got {answer}"))
            .to_string();
        let deadline = std::time::Instant::now() + COMPLETION_DEADLINE;
        let results = loop {
            let results = logs.ok(RESULTS, &json!({"queryId": id})).await;
            let reported = results["status"].as_str().unwrap_or_default().to_string();
            if reported == "Complete" {
                break results;
            }
            assert!(
                std::time::Instant::now() < deadline
                    && reported != "Failed"
                    && reported != "Cancelled",
                "case {case:?}: the query must complete, got status {reported:?} with {results}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        };
        let rows = results["results"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: results is a list, got {results}"))
            .len();
        assert_eq!(
            rows, 1,
            "case {case:?}: the one seeded event buckets into one row, got {results}"
        );
    }
}
