// SPDX-License-Identifier: CC0-1.0

//! What a `MetricDataQuery$Label` may SPELL: the dynamic-label template itself, as opposed to
//! the values the service fills into it (`dynamic_label_tokens` covers the filling).
//!
//! The RULE asserted: **a label carries at most six dynamic-value expressions and names
//! `${LABEL}` at most once; a label past either is refused for the query it labels, with the
//! refusal naming that query's `Id`, and no series is returned at all.** A label expression is
//! any `${…}` the label spells — the count is of the expressions written, not of the ones this
//! service happens to resolve — and a `${` the label never closes opens no expression.
//!
//! The rows differ along what the rule generalises over: how many expressions the label spells
//! (none, one, exactly the limit, one past it, well past it), which token family they come from,
//! whether they are tokens the service resolves at all, where in the label `${LABEL}` stands and
//! how often, and whether an unclosed `${` is counted.
//!
//! The suite drives the service over the wire it speaks (`awsJson1_0`, `POST /` with
//! `X-Amz-Target`), so every row is answered — or refused — exactly as a client sees it.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::harness::{build_router, call, error_code, error_message, ok};

/// One minute, in the epoch seconds every published time stamp carries.
const MINUTE: f64 = 60.0;

/// The namespace this suite publishes into.
const NAMESPACE: &str = "MyApp/LabelExpressions";

/// The metric the one published series carries, which is also the label a result would carry had
/// the request named none — what `${LABEL}` stands for.
const METRIC: &str = "Latency";

/// The `Id` of the query every row reads under, which a refusal names.
const QUERY_ID: &str = "gauge";

/// The class every refusal of this read carries, as an awsJson body names its shape.
const VALIDATION: &str = "ValidationException";

/// How many dynamic-value expressions one label may carry, as the refusal states the limit.
const LABEL_EXPRESSION_LIMIT: usize = 6;

/// A minute-aligned instant ten minutes in the past, so a read of the window below starts where
/// the request puts it.
fn base_time() -> f64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    (now / MINUTE).floor() * MINUTE - 10.0 * MINUTE
}

/// Publish the four datapoints every row is labelled from: 4, 1, 14 then 9, one per minute — so
/// the first is 4, the last 9, the smallest 1, the largest 14, the sum 28 and the average 7.
async fn publish(router: &smithy_server_runtime::MultiServiceRouter, base: f64) {
    let data: Vec<Value> = [(0.0, 4.0), (1.0, 1.0), (2.0, 14.0), (3.0, 9.0)]
        .iter()
        .map(|(minute, value)| {
            json!({
                "MetricName": METRIC,
                "Value": value,
                "Unit": "Count",
                "Timestamp": base + minute * MINUTE,
            })
        })
        .collect();
    ok(
        router,
        "PutMetricData",
        &json!({"Namespace": NAMESPACE, "MetricData": data}),
    )
    .await;
}

/// Read the one series under `label`, answering the HTTP status and the body.
async fn read_with(
    router: &smithy_server_runtime::MultiServiceRouter,
    base: f64,
    label: &str,
) -> (u16, Value) {
    call(
        router,
        "GetMetricData",
        &json!({
            "MetricDataQueries": [{
                "Id": QUERY_ID,
                "Label": label,
                "MetricStat": {
                    "Metric": {"Namespace": NAMESPACE, "MetricName": METRIC},
                    "Period": 60,
                    "Stat": "Sum",
                },
            }],
            "StartTime": base,
            "EndTime": base + 4.0 * MINUTE,
            "ScanBy": "TimestampAscending",
        }),
    )
    .await
}

/// The label of the first result of a 200 answer.
fn first_label(body: &Value) -> String {
    body.get("MetricDataResults")
        .and_then(Value::as_array)
        .and_then(|results| results.first())
        .and_then(|result| result.get("Label"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// RULE: a label spelling at most six expressions, with `${LABEL}` named at most once, is filled
/// in and answered.
#[tokio::test]
async fn a_label_within_the_expression_limit_is_filled_in() {
    let router = build_router();
    let base = base_time();
    publish(&router, base).await;

    // (case, the label, the label the answer must carry)
    let rows: [(&str, &str, &str); 7] = [
        ("no expression at all", "plain latency", "plain latency"),
        ("one expression", "sum=${SUM}", "sum=28"),
        (
            "exactly the six the cap allows",
            "avg=${AVG} first=${FIRST} last=${LAST} min=${MIN} max=${MAX} sum=${SUM}",
            "avg=7 first=4 last=9 min=1 max=14 sum=28",
        ),
        (
            "six expressions of other token families",
            "${LABEL} ${DATAPOINT_COUNT} ${MIN_MAX_RANGE} ${FIRST_LAST_RANGE} \
             ${PROP('MetricName')} ${PROP('Stat')}",
            "Latency 4 13 5 Latency Sum",
        ),
        (
            "the original label named once, in the middle",
            "p99 of ${LABEL} today",
            "p99 of Latency today",
        ),
        (
            "six expressions beside a ${ the label never closes",
            "a=${AVG} b=${FIRST} c=${LAST} d=${MIN} e=${MAX} f=${SUM} g=${DATAPOINT_COUNT",
            "a=7 b=4 c=9 d=1 e=14 f=28 g=${DATAPOINT_COUNT",
        ),
        (
            "six expressions none of which this service resolves",
            "${A} ${B} ${C} ${D} ${E} ${F}",
            "${A} ${B} ${C} ${D} ${E} ${F}",
        ),
    ];

    for (case, label, expected) in rows {
        let (status, body) = read_with(&router, base, label).await;
        assert_eq!(
            status, 200,
            "case {case:?} (label {label:?}): expected HTTP 200, got {status} with {body}"
        );
        let answered = first_label(&body);
        assert_eq!(
            answered, expected,
            "case {case:?} (label {label:?}): expected the label {expected:?}, got {answered:?}"
        );
    }
}

/// RULE: a label spelling more expressions than the cap, or naming `${LABEL}` twice, is refused
/// for the query it labels and returns no series.
#[tokio::test]
async fn a_label_past_the_expression_limit_is_refused() {
    let router = build_router();
    let base = base_time();
    publish(&router, base).await;

    let over_the_cap = format!("Limit of {LABEL_EXPRESSION_LIMIT} label expressions exceeded.");
    let twice = "Limit of 1 LABEL expression per label exceeded.".to_string();
    // (case, the label, the sentence the refusal states after naming the query)
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "one expression past the cap",
            "avg=${AVG} first=${FIRST} last=${LAST} min=${MIN} max=${MAX} sum=${SUM} \
             n=${DATAPOINT_COUNT}"
                .to_string(),
            over_the_cap.as_str(),
        ),
        (
            "well past the cap",
            (0..12)
                .map(|index| format!("${{SUM}}{index}"))
                .collect::<Vec<String>>()
                .join(" "),
            over_the_cap.as_str(),
        ),
        (
            "seven expressions this service resolves none of",
            "${A} ${B} ${C} ${D} ${E} ${F} ${G}".to_string(),
            over_the_cap.as_str(),
        ),
        (
            "the original label named twice, side by side",
            "${LABEL} ${LABEL}".to_string(),
            twice.as_str(),
        ),
        (
            "the original label named twice, with text between",
            "${LABEL} vs ${LABEL} (yesterday)".to_string(),
            twice.as_str(),
        ),
        (
            "the original label named twice among other expressions",
            "${LABEL} ${SUM} ${LABEL}".to_string(),
            twice.as_str(),
        ),
    ];

    for (case, label, detail) in rows {
        let (status, body) = read_with(&router, base, &label).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, VALIDATION),
            "case {case:?} (label {label:?}): expected HTTP 400 {VALIDATION}, got {status} with \
             {body}"
        );
        let stated = error_message(&body);
        let expected = format!("Error in label '{QUERY_ID}': {detail}");
        assert_eq!(
            stated, expected,
            "case {case:?} (label {label:?}): expected {expected:?}, got {stated:?}"
        );
        assert!(
            body.get("MetricDataResults").is_none(),
            "case {case:?}: a refused request returns no series at all, got {body}"
        );
    }
}
