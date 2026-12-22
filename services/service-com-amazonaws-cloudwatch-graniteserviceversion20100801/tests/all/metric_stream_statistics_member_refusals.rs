// SPDX-License-Identifier: CC0-1.0

//! Which fault a member of a metric stream's STATISTICS CONFIGURATION earns when the request
//! carries a value the model does not admit.
//!
//! THE RULE: which class a refusal carries is a property of the OPERATION, and the metric-stream
//! WRITE's refusals of a value it CARRIED are the request-validation layer's in front of the
//! service — the same layer that answers a member it was given no value for at all (`Value null at
//! '<member>' ... Member must not be null`, `crate::metric_stream_omitted_member_class`) and a
//! metric name of one of its filters (`crate::refusal_class_follows_the_operation`). So a member
//! this write carried with no characters is stated in THAT layer's constraint clause — HTTP 400,
//! `com.amazon.coral.validate#ValidationException` in the body, `ValidationError;Sender` in the
//! legacy report, and the clause quoting the value, the member path in lower camel case and the
//! requirement the value broke — rather than in the missing-parameter sentence this service states
//! for the operations recorded naming that fault (the metric PUBLISH and the metric-stream READ,
//! `crate::present_but_empty_member_class`). Presence is not the question: the bound a value broke
//! is.
//!
//! The rows span what the rule generalises over: WHICH bound the value broke (the floor of one
//! character and the ceiling of 255, `MetricStreamStatisticsMetric$MetricName` targeting
//! `MetricName`, `@length 1..255`,
//! `smithy_query(query="shape",shape="MetricStreamStatisticsMetric,MetricName")`), WHICH position
//! of the configuration array and of the include-metric array carried it (the path's indexes are
//! the request's), and how many configurations the request holds — beside the values the member
//! ADMITS, at the ceiling and at the floor, which are accepted and read back through
//! `GetMetricStream`.

use serde_json::{json, Value};

use crate::harness::{build_router, call, call_in_query_mode, error_code, error_message, error_type, ok};
use crate::metric_streams::put_request;

/// The qualified shape id the body names the request-validation class under, and the legacy report
/// a query-compatible client branches on for it.
const VALIDATION_SHAPE_ID: &str = "com.amazon.coral.validate#ValidationException";
const VALIDATION_REPORT: &str = "ValidationError;Sender";

/// The header a query-compatible client reads that legacy report from.
const QUERY_ERROR_HEADER: &str = "x-amzn-query-error";

/// The bounds the metric name of an include-metric pair carries (`MetricName`, `@length 1..255`,
/// the `smithy_query` call in the module docs).
const METRIC_NAME_MIN: usize = 1;
const METRIC_NAME_MAX: usize = 255;

/// The stream every row writes, and the namespace its configurations select.
const STREAM: &str = "statistics-member-stream";
const NAMESPACE: &str = "Custom/StatisticsMembers";

/// The format every row streams in: the percentile statistics below are the values that format
/// admits ("If the OutputFormat for the stream is opentelemetry1.0 or opentelemetry0.7, the only
/// valid values are p?? percentile statistics",
/// `MetricStreamStatisticsConfiguration$AdditionalStatistics`).
const OUTPUT_FORMAT: &str = "opentelemetry1.0";

/// A metric name of `length` characters, so a row at or past a bound is at THAT bound.
fn name_of(length: usize) -> String {
    "m".repeat(length)
}

/// One statistics configuration selecting `metric_names`, each in [`NAMESPACE`].
fn configuration(metric_names: &[String]) -> Value {
    let include: Vec<Value> = metric_names
        .iter()
        .map(|name| json!({"Namespace": NAMESPACE, "MetricName": name}))
        .collect();
    json!({"IncludeMetrics": include, "AdditionalStatistics": ["p99"]})
}

/// A `PutMetricStream` request carrying `configurations`.
fn stream_with(configurations: Vec<Value>) -> Value {
    let mut request = put_request(STREAM, OUTPUT_FORMAT);
    request["StatisticsConfigurations"] = Value::Array(configurations);
    request
}

/// The clause such a refusal states: the value the request carried, the member path the walk
/// reports it at, and the requirement it did not satisfy.
fn clause(value: &str, path: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// The requirement clause for the member's floor, and for its ceiling, as the framework words one.
fn floor_requirement(bound: usize) -> String {
    format!("Member must have length greater than or equal to {bound}")
}
fn ceiling_requirement(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// The member path the validating walk reports the metric name of the `metric`th include-metric
/// pair of the `configuration`th statistics configuration at, both 1-based as the walk counts.
fn metric_name_path(configuration: usize, metric: usize) -> String {
    format!(
        "statisticsConfigurations.{configuration}.member.includeMetrics.{metric}.member.metricName"
    )
}

#[tokio::test]
async fn a_statistics_member_outside_its_bounds_is_the_request_validation_clause() {
    let over_long = name_of(METRIC_NAME_MAX + 1);
    // (case, the configurations the request carries, the clause it owes)
    let rows: Vec<(&str, Vec<Value>, String)> = vec![
        (
            // The recorded case: the pair's metric name supplied EMPTY, which breaks the member's
            // floor and is NOT the parameter-it-was-given-no-value-for fault.
            "the first pair's metric name, supplied empty",
            vec![configuration(&[String::new()])],
            clause(
                "",
                &metric_name_path(1, 1),
                &floor_requirement(METRIC_NAME_MIN),
            ),
        ),
        (
            "the SECOND pair's metric name, supplied empty",
            vec![configuration(&["Latency".to_string(), String::new()])],
            clause(
                "",
                &metric_name_path(1, 2),
                &floor_requirement(METRIC_NAME_MIN),
            ),
        ),
        (
            "a pair of the SECOND configuration, supplied empty",
            vec![
                configuration(&["Latency".to_string()]),
                configuration(&[String::new()]),
            ],
            clause(
                "",
                &metric_name_path(2, 1),
                &floor_requirement(METRIC_NAME_MIN),
            ),
        ),
        (
            // The other bound of the same member: one character past its ceiling.
            "the first pair's metric name, one character past its ceiling",
            vec![configuration(std::slice::from_ref(&over_long))],
            clause(
                &over_long,
                &metric_name_path(1, 1),
                &ceiling_requirement(METRIC_NAME_MAX),
            ),
        ),
    ];

    for (case, configurations, message) in rows {
        let router = build_router();
        let (status, headers, body) =
            call_in_query_mode(&router, "PutMetricStream", &stream_with(configurations)).await;
        assert_eq!(
            (status, error_type(&body).as_str()),
            (400, VALIDATION_SHAPE_ID),
            "case {case:?}: expected HTTP 400 {VALIDATION_SHAPE_ID}, got {status} with {body}"
        );
        let stated = error_message(&body);
        assert_eq!(
            stated, message,
            "case {case:?}: expected {message:?}, got {stated:?}"
        );
        let reported = headers
            .get(QUERY_ERROR_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(
            reported, VALIDATION_REPORT,
            "case {case:?}: expected the legacy validation report, got {reported:?}"
        );

        // A refused write stores nothing, so the refusal is the whole answer.
        let (read_status, read_body) = call(&router, "GetMetricStream", &json!({"Name": STREAM})).await;
        assert_eq!(
            (read_status, error_code(&read_body).as_str()),
            (404, "ResourceNotFoundException"),
            "case {case:?}: a refused write must store nothing, got {read_status} with {read_body}"
        );
    }
}

#[tokio::test]
async fn a_statistics_member_inside_its_bounds_is_held_as_it_was_written() {
    // The other side of both bounds: names AT the ceiling and AT the floor are accepted and read
    // back, so the refusals above are about the value and not about the member being submitted.
    let longest = name_of(METRIC_NAME_MAX);
    let shortest = name_of(METRIC_NAME_MIN);
    let configurations = vec![configuration(&[longest.clone(), shortest.clone()])];

    let router = build_router();
    ok(
        &router,
        "PutMetricStream",
        &stream_with(configurations.clone()),
    )
    .await;
    let read = ok(&router, "GetMetricStream", &json!({"Name": STREAM})).await;
    assert_eq!(
        read.get("StatisticsConfigurations"),
        Some(&Value::Array(configurations)),
        "case \"names at each bound\": expected the configuration held as it was written, got \
         {read}"
    );
}
