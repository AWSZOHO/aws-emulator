// SPDX-License-Identifier: CC0-1.0

//! How a `SEARCH` expression NAMES the part of a series' identity a term matches against: the key
//! of a `Key=Value` term, quoted or not.
//!
//! The RULE asserted: **a double-quoted name in a search designates the same part of a series'
//! identity as the unquoted form** — `"Environment"="local"` names the same dimension as
//! `Environment="local"`, and the same holds for the metric name, the namespace and the names
//! inside a `{…}` schema. Quoting changes how a VALUE is matched (a quoted value is the value
//! itself rather than tokens of it), never which name is being matched.
//!
//! The rows differ along what the rule generalises over: which part of the identity the term
//! names (a dimension, the metric name, the namespace), whether the key is quoted, whether the
//! value is quoted, and whether the query also fixes a `{…}` schema whose own names are quoted.
//!
//! The suite drives the service over the wire it speaks (`awsJson1_0`, `POST /` with
//! `X-Amz-Target`), so only the series the shared store really holds can be selected.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::harness::{build_router, ok};

/// One minute, in the epoch seconds every published time stamp carries.
const MINUTE: f64 = 60.0;

/// The namespace every series below is published under.
const NAMESPACE: &str = "MyApp/QuotedSearch";

/// The metric the target series and its decoys carry.
const METRIC: &str = "Throughput";

/// The value the ONE series a row must select carries.
const TARGET_VALUE: f64 = 42.0;

/// The series published: the target, then the decoys a row must exclude — another environment of
/// the same metric, and another metric of the same environment.
const PUBLISHED: [(&str, &str, &str, f64); 3] = [
    (METRIC, "local", "checkout", TARGET_VALUE),
    (METRIC, "prod", "checkout", 7.0),
    ("Latency", "local", "checkout", 13.0),
];

/// A minute-aligned instant ten minutes in the past, so a read of the window below starts where
/// the request puts it.
fn base_time() -> f64 {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock is after the epoch")
        .as_secs_f64();
    (now / MINUTE).floor() * MINUTE - 10.0 * MINUTE
}

/// Publish one datapoint of each series of [`PUBLISHED`], at `base`.
async fn publish(router: &smithy_server_runtime::MultiServiceRouter, base: f64) {
    let data: Vec<Value> = PUBLISHED
        .iter()
        .map(|(metric, environment, service, value)| {
            json!({
                "MetricName": metric,
                "Dimensions": [
                    {"Name": "Environment", "Value": environment},
                    {"Name": "Service", "Value": service},
                ],
                "Value": value,
                "Unit": "Count",
                "Timestamp": base,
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

/// The `(label, value)` of every series `query` selected that carries a datapoint, in a stable
/// order. A result with no value at all is a series the query did NOT select.
async fn selected(
    router: &smithy_server_runtime::MultiServiceRouter,
    base: f64,
    query: &str,
) -> Vec<(String, f64)> {
    let body = ok(
        router,
        "GetMetricData",
        &json!({
            "MetricDataQueries": [{
                "Id": "s1",
                "Expression": format!("SEARCH('{query}', 'Sum', 60)"),
                "Period": 60,
            }],
            "StartTime": base,
            "EndTime": base + MINUTE,
            "ScanBy": "TimestampAscending",
        }),
    )
    .await;
    let mut found: Vec<(String, f64)> = body
        .get("MetricDataResults")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("GetMetricData returns MetricDataResults, got {body}"))
        .iter()
        .filter_map(|result| {
            let value = result
                .get("Values")
                .and_then(Value::as_array)
                .and_then(|values| values.first())
                .and_then(Value::as_f64)?;
            Some((
                result
                    .get("Label")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                value,
            ))
        })
        .collect();
    found.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.total_cmp(&right.1)));
    found
}

/// RULE: a quoted key designates the same name as the unquoted one, so every spelling of one
/// search selects the same single series — and the same label for it.
#[tokio::test]
async fn a_quoted_key_designates_the_same_name_as_an_unquoted_one() {
    let router = build_router();
    let base = base_time();
    publish(&router, base).await;

    let schema = format!("{{{NAMESPACE},Environment,Service}}");
    let quoted_schema = format!("{{\"{NAMESPACE}\",\"Environment\",\"Service\"}}");
    // (case, the search query — every row selects the one 'local' Throughput series)
    let rows: Vec<(&str, String)> = vec![
        (
            "unquoted keys",
            format!("Namespace=\"{NAMESPACE}\" MetricName=\"{METRIC}\" Environment=\"local\""),
        ),
        (
            "a quoted dimension key",
            format!("Namespace=\"{NAMESPACE}\" MetricName=\"{METRIC}\" \"Environment\"=\"local\""),
        ),
        (
            "quoted keys throughout",
            format!(
                "\"Namespace\"=\"{NAMESPACE}\" \"MetricName\"=\"{METRIC}\" \
                 \"Environment\"=\"local\""
            ),
        ),
        (
            "a quoted dimension key beside a schema",
            format!("{schema} MetricName=\"{METRIC}\" \"Environment\"=\"local\""),
        ),
        (
            "a quoted dimension key beside a quoted schema",
            format!("{quoted_schema} MetricName=\"{METRIC}\" \"Environment\"=\"local\""),
        ),
        (
            "a quoted key with an unquoted value",
            format!("MetricName=\"{METRIC}\" \"Environment\"=local"),
        ),
    ];

    for (case, query) in rows {
        let found = selected(&router, base, &query).await;
        let values: Vec<f64> = found.iter().map(|(_, value)| *value).collect();
        assert_eq!(
            values,
            vec![TARGET_VALUE],
            "case {case:?} (query {query:?}): expected exactly the one series published at \
             {TARGET_VALUE}, got {found:?}"
        );
        // Every spelling names the same series, so every one of them labels it identically.
        let label = found
            .first()
            .map(|(label, _)| label.clone())
            .unwrap_or_default();
        assert!(
            label.contains(METRIC) && label.contains("local"),
            "case {case:?}: expected the label to name the selected series, got {label:?}"
        );
    }
}

/// RULE: quoting the key changes nothing about which series are EXCLUDED either — a term over a
/// key no series carries selects none of them, quoted or not.
#[tokio::test]
async fn a_quoted_key_no_series_carries_selects_nothing() {
    let router = build_router();
    let base = base_time();
    publish(&router, base).await;

    for (case, query) in [
        (
            "an unquoted key no series carries",
            format!("MetricName=\"{METRIC}\" Region=\"local\""),
        ),
        (
            "the same key quoted",
            format!("MetricName=\"{METRIC}\" \"Region\"=\"local\""),
        ),
    ] {
        let found = selected(&router, base, &query).await;
        assert!(
            found.is_empty(),
            "case {case:?} (query {query:?}): expected no series at all, got {found:?}"
        );
    }
}
