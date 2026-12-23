// SPDX-License-Identifier: CC0-1.0

//! Cutting an ARRAY of time series in a metric-math expression: `SLICE` over what `SORT`,
//! `REMOVE_EMPTY` and `METRICS()` produce.
//!
//! The RULE asserted: **`SLICE` takes the array and the index to cut it at, and an OPTIONAL
//! second index to cut it off before — `SLICE(array, x)` is everything from `x` to the end of the
//! array, `SLICE(array, x, y)` is `x` up to but not including `y`** (CloudWatch's metric math
//! array functions). The array it cuts is whatever produced it, so the one-index form over
//! `SORT(REMOVE_EMPTY(METRICS()), SUM, DESC)` is the sorted array with its top series dropped.
//!
//! The rows differ along what the rule generalises over: how many indexes the call names, where
//! the cut falls (the front, the middle, past the end), and what the array being cut came from —
//! every series the request retrieves (`METRICS()`, the unpublished one among them), only those
//! with datapoints (`REMOVE_EMPTY`), and those ordered by their total (`SORT`).
//!
//! The suite drives the service over the wire it speaks (`awsJson1_0`, `POST /` with
//! `X-Amz-Target`), so every array cut here is cut over the series the shared store really holds.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::harness::{build_router, call, error_code, error_message, ok};

/// One minute, in the epoch seconds every published time stamp carries.
const MINUTE: f64 = 60.0;

/// How long the read window is, in minutes — and the minute offsets every published series
/// carries a datapoint at.
const WINDOW_MINUTES: f64 = 3.0;
const MINUTE_OFFSETS: [f64; 3] = [0.0, 1.0, 2.0];

/// The namespace this suite publishes into.
const NAMESPACE: &str = "MyApp/ArrayCuts";

/// The metric every series below is one dimension value of.
const METRIC: &str = "Requests";

/// The services the four queries read, with the value each publishes per minute — the fourth
/// publishes nothing at all, so its query retrieves a series with no datapoints.
const SERIES: [(&str, Option<f64>); 4] = [
    ("alpha", Some(10.0)),
    ("beta", Some(5.0)),
    ("gamma", Some(1.0)),
    ("delta", None),
];

/// The class every refusal of this read carries, as an awsJson body names its shape.
const VALIDATION: &str = "ValidationException";

/// A minute-aligned instant ten minutes in the past, so a read of the window below starts where
/// the request puts it.
fn base_time() -> f64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    (now / MINUTE).floor() * MINUTE - 10.0 * MINUTE
}

/// Publish a datapoint at every offset of [`MINUTE_OFFSETS`] for each series that has a value to
/// publish.
async fn publish(router: &smithy_server_runtime::MultiServiceRouter, base: f64) {
    let mut data: Vec<Value> = Vec::new();
    for (service, value) in SERIES {
        let Some(value) = value else {
            continue;
        };
        for minute in MINUTE_OFFSETS {
            data.push(json!({
                "MetricName": METRIC,
                "Dimensions": [{"Name": "Service", "Value": service}],
                "Value": value,
                "Unit": "Count",
                "Timestamp": base + minute * MINUTE,
            }));
        }
    }
    ok(
        router,
        "PutMetricData",
        &json!({"Namespace": NAMESPACE, "MetricData": data}),
    )
    .await;
}

/// The four retrieving queries, one per service, none of them returning data of its own — so
/// every result of a read below belongs to the expression under test.
fn retrieving_queries() -> Vec<Value> {
    SERIES
        .iter()
        .enumerate()
        .map(|(index, (service, _))| {
            json!({
                "Id": format!("m{index}"),
                "ReturnData": false,
                "MetricStat": {
                    "Metric": {
                        "Namespace": NAMESPACE,
                        "MetricName": METRIC,
                        "Dimensions": [{"Name": "Service", "Value": service}],
                    },
                    "Period": 60,
                    "Stat": "Sum",
                },
            })
        })
        .collect()
}

/// Read `expression` over those four queries, answering the HTTP status and the body.
async fn read(
    router: &smithy_server_runtime::MultiServiceRouter,
    base: f64,
    expression: &str,
) -> (u16, Value) {
    let mut queries = retrieving_queries();
    queries.push(json!({
        "Id": "cut",
        "Expression": expression,
        "Period": 60,
    }));
    call(
        router,
        "GetMetricData",
        &json!({
            "MetricDataQueries": queries,
            "StartTime": base,
            "EndTime": base + WINDOW_MINUTES * MINUTE,
            "ScanBy": "TimestampAscending",
        }),
    )
    .await
}

/// The total of each series the expression answered with, largest first, and the `StatusCode`
/// every one of those results carried.
fn totals(case: &str, body: &Value) -> (Vec<f64>, Vec<String>) {
    let results = body
        .get("MetricDataResults")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("case {case:?}: the answer carries no MetricDataResults: {body}"));
    let mut sums: Vec<f64> = results
        .iter()
        .map(|result| {
            result
                .get("Values")
                .and_then(Value::as_array)
                .map(|values| values.iter().filter_map(Value::as_f64).sum::<f64>())
                .unwrap_or_default()
        })
        .collect();
    sums.sort_by(|left, right| right.total_cmp(left));
    let statuses = results
        .iter()
        .map(|result| {
            result
                .get("StatusCode")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect();
    (sums, statuses)
}

/// RULE: `SLICE` cuts the array at the index it names, and at the second index where the call
/// names one.
#[tokio::test]
async fn slice_cuts_the_array_at_the_indexes_it_names() {
    let router = build_router();
    let base = base_time();
    publish(&router, base).await;

    // The totals of the published series over the window, largest first: 30, 15 and 3, with the
    // unpublished one contributing a series of no datapoints.
    let sorted = "SORT(REMOVE_EMPTY(METRICS()), SUM, DESC)";
    // (case, the expression, the totals of the series it must answer with, largest first)
    let rows: Vec<(&str, String, Vec<f64>)> = vec![
        (
            "every series the request retrieves",
            "METRICS()".to_string(),
            vec![30.0, 15.0, 3.0, 0.0],
        ),
        (
            "only the series with datapoints",
            "REMOVE_EMPTY(METRICS())".to_string(),
            vec![30.0, 15.0, 3.0],
        ),
        (
            "the sorted array with its top series dropped",
            format!("SLICE({sorted}, 1)"),
            vec![15.0, 3.0],
        ),
        (
            "the sorted array from its start, which drops nothing",
            format!("SLICE({sorted}, 0)"),
            vec![30.0, 15.0, 3.0],
        ),
        (
            "the top series alone",
            format!("SLICE({sorted}, 0, 1)"),
            vec![30.0],
        ),
        (
            "one series out of the middle",
            format!("SLICE({sorted}, 1, 2)"),
            vec![15.0],
        ),
        (
            "a cut that starts past the end of the array",
            format!("SLICE({sorted}, 7)"),
            vec![0.0],
        ),
        (
            "a second index past the end of the array",
            format!("SLICE({sorted}, 1, 9)"),
            vec![15.0, 3.0],
        ),
    ];

    for (case, expression, expected) in rows {
        let (status, body) = read(&router, base, &expression).await;
        assert_eq!(
            status, 200,
            "case {case:?} (expression {expression:?}): expected HTTP 200, got {status} with \
             {body}"
        );
        let (sums, statuses) = totals(case, &body);
        assert_eq!(
            sums, expected,
            "case {case:?} (expression {expression:?}): expected the series totals {expected:?}, \
             got {sums:?} in {body}"
        );
        // "Complete indicates that all data points in the requested time range were returned."
        // — the whole window was answered, so every result of it is complete.
        for stated in &statuses {
            assert_eq!(
                stated, "Complete",
                "case {case:?}: expected every result to be Complete, got {statuses:?} in {body}"
            );
        }
    }
}

/// RULE: a `SLICE` naming no index at all, or an index that is no index of an array, is refused —
/// and the refusal states the arguments the function takes.
#[tokio::test]
async fn a_slice_without_a_usable_index_is_refused() {
    let router = build_router();
    let base = base_time();
    publish(&router, base).await;

    let arity = "SLICE takes an array of time series, the index to cut it at and optionally the \
                 index to cut it off before";
    let order = "SLICE's first index is not negative and its second is not before its first";
    // (case, the expression, the sentence the refusal states after naming the query)
    let rows: [(&str, &str, &str); 4] = [
        ("no index at all", "SLICE(METRICS())", arity),
        (
            "a third index the function does not take",
            "SLICE(METRICS(), 0, 1, 2)",
            arity,
        ),
        ("a negative start", "SLICE(METRICS(), -1)", order),
        (
            "an end before the start",
            "SLICE(METRICS(), 2, 1)",
            order,
        ),
    ];

    for (case, expression, detail) in rows {
        let (status, body) = read(&router, base, expression).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, VALIDATION),
            "case {case:?} (expression {expression:?}): expected HTTP 400 {VALIDATION}, got \
             {status} with {body}"
        );
        let stated = error_message(&body);
        let expected = format!("Error in expression 'cut': {detail}");
        assert_eq!(
            stated, expected,
            "case {case:?} (expression {expression:?}): expected {expected:?}, got {stated:?}"
        );
    }
}
