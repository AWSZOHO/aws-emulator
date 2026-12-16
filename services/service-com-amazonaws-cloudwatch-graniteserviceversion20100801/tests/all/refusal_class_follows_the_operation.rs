// SPDX-License-Identifier: CC0-1.0

//! WHICH fault class and WHICH sentence a boundary refusal of this service carries, and what
//! decides them.
//!
//! Three rules, each pinned by its own test below.
//!
//! 1. **An operation whose model declares none of CloudWatch's parameter faults states every
//!    requirement the submitted value broke in the constraint clause of the request-validation
//!    layer in front of the service — the value the request carried, the member path it sat at
//!    and the requirement — whichever constraint the value broke, where an operation whose model
//!    DOES declare those faults states the parameter sentence its recordings name.** The class is
//!    a property of the OPERATION, not of the class of violation: the same empty value earns the
//!    constraint clause on an alarm write and the missing-parameter sentence on a metric-stream
//!    read. The declared error lists are the model's
//!    (`smithy_query(query="operation",operation="PutMetricAlarm,ListAlarmMuteRules")` declare
//!    `LimitExceededFault` and `InvalidNextToken`/`ResourceNotFoundException` respectively, and
//!    neither declares `MissingRequiredParameterException` or `InvalidParameterValueException`;
//!    `smithy_query(query="operation",operation="GetMetricStream,PutMetricData")` declare both).
//!
//! 2. **A metric DIMENSION whose name or value is longer than its member admits is refused as the
//!    parameter VALUE it is, naming the request member path it arrived on and the first length the
//!    parameter does not accept — one past the member's own maximum — and echoing nothing of the
//!    value.** The bounds are the model's: `DimensionValue` is `@length 1..1024` and
//!    `DimensionName` `@length 1..255`
//!    (`smithy_query(query="shape",shape="DimensionName,DimensionValue")`).
//!
//! 3. **A metric name of a metric-stream FILTER that is outside the bounds its element shape
//!    declares is stated at the COLLECTION member — quoting the collection the request carried and
//!    naming the element shape's whole set — rather than at the element the walk found it on.**
//!    The set is the model's: `MetricStreamFilterMetricNames`' member targets `MetricName`,
//!    `@length 1..255`
//!    (`smithy_query(query="shape",shape="MetricStreamFilter,MetricStreamFilterMetricNames")`).
//!
//! Each table's rows differ along what its rule generalises over — which operation carried the
//! value, which member and which depth it sat at, which bound it broke and by how much, and which
//! position of a collection it arrived at — and each table is closed by the other side of the same
//! bound, a value the service ACCEPTS, so a refusal is about the value and not about the member
//! being submitted at all.

use serde_json::{json, Value};

use crate::harness::{build_router, call_in_query_mode, error_message, error_type, ok};

/// The header a query-compatible client reads the legacy error code and the fault side in.
const QUERY_ERROR_HEADER: &str = "x-amzn-query-error";

/// The qualified shape id and the legacy query report of the request-validation class.
const VALIDATION_SHAPE_ID: &str = "com.amazon.coral.validate#ValidationException";
const VALIDATION_REPORT: &str = "ValidationError;Sender";

/// The same two for the fault a parameter the request supplied no value for earns.
const MISSING_PARAMETER_SHAPE_ID: &str = "com.amazon.coral.service#MissingRequiredParameterException";
const MISSING_PARAMETER_REPORT: &str = "MissingParameter;Sender";

/// The same two for this service's parameter-VALUE fault.
const PARAMETER_VALUE_SHAPE_ID: &str = "com.amazon.coral.service#InvalidParameterValueException";
const PARAMETER_VALUE_REPORT: &str = "InvalidParameterValue;Sender";

/// The modelled bounds the rows below are built from, read off the shapes the members target:
/// `MetricExpression @length 1..2048`, `MetricId`/`Name` `@length 1..255`,
/// `DimensionValue @length 1..1024`, `DimensionName @length 1..255`, `MetricName @length 1..255`
/// (`smithy_query(query="shape",shape="MetricExpression,MetricId,Name,DimensionValue,DimensionName,MetricName")`).
const EXPRESSION_MAX: usize = 2_048;
const MUTE_RULE_FILTER_NAME_MAX: usize = 255;
const DIMENSION_VALUE_MAX: usize = 1_024;
const DIMENSION_NAME_MAX: usize = 255;
const STREAM_METRIC_NAME_MAX: usize = 255;

/// The namespace the publishes and reads below use, so nothing of another suite's state is read.
const NAMESPACE: &str = "Custom/RefusalClass";

/// A value of `length` characters that reads as one a caller would send: a prefix naming the
/// case, padded to the length asked for.
fn text_of(prefix: &str, length: usize) -> String {
    let mut value = prefix.to_string();
    value.truncate(length);
    while value.chars().count() < length {
        value.push('x');
    }
    value
}

/// One clause of a constraint refusal: the value the request carried, the member it sat at, and
/// the requirement it did not satisfy.
fn clause(value: &str, member: &str, requirement: &str) -> String {
    format!("1 validation error detected: Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The requirement clause for a member's length FLOOR, and for its CEILING.
fn floor(bound: usize) -> String {
    format!("Member must have length greater than or equal to {bound}")
}
fn ceiling(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// A metric-math alarm write carrying `metrics` as its `Metrics` array.
fn alarm_with_metrics(metrics: Vec<Value>) -> Value {
    json!({
        "AlarmName": "refusal-class-alarm",
        "EvaluationPeriods": 1,
        "Threshold": 10.0,
        "ComparisonOperator": "GreaterThanThreshold",
        "Metrics": metrics,
    })
}

/// One `Metrics` entry that RETRIEVES a metric.
fn retrieving_query(id: &str) -> Value {
    json!({
        "Id": id,
        "MetricStat": {
            "Metric": {"Namespace": NAMESPACE, "MetricName": "Latency"},
            "Period": 60,
            "Stat": "Average",
        },
        "ReturnData": false,
    })
}

/// One `Metrics` entry that carries a math EXPRESSION — the alternative to a retrieval, which is
/// why a refusal naming it "required" would be doubly wrong.
fn expression_query(id: &str, expression: &str) -> Value {
    json!({"Id": id, "Expression": expression, "ReturnData": true})
}

/// One refused call: what it varies, the call it makes, and the answer it owes.
struct Row {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    operation: &'static str,
    request: Value,
    /// The qualified shape id the body must name, and the legacy code the header must report.
    shape_id: &'static str,
    report: &'static str,
    /// The whole message the refusal must state.
    message: String,
}

/// Drive every row and assert the class, the legacy report and the message of each.
async fn each_row_is_refused_as_it_owes(rows: Vec<Row>) {
    for Row {
        case,
        operation,
        request,
        shape_id,
        report,
        message,
    } in rows
    {
        // A fresh emulator per row: a refusal is about the request, not about what another row
        // left behind.
        let router = build_router();
        let (status, headers, body) = call_in_query_mode(&router, operation, &request).await;
        assert_eq!(
            (status, error_type(&body).as_str()),
            (400, shape_id),
            "case {case:?} ({operation}): expected HTTP 400 {shape_id}, got {status} with {body}"
        );
        let stated = error_message(&body);
        assert_eq!(
            stated, message,
            "case {case:?} ({operation}): expected {message:?}, got {stated:?}"
        );
        let reported = headers
            .get(QUERY_ERROR_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(
            reported, report,
            "case {case:?} ({operation}): expected the legacy code {report:?}, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn which_class_a_refused_value_earns_is_a_property_of_the_operation() {
    let over_long_expression = text_of("expression-", EXPRESSION_MAX + 1);
    let over_long_filter = text_of("mute-filter-", MUTE_RULE_FILTER_NAME_MAX + 1);
    let far_over_long_filter = text_of("mute-filter-", MUTE_RULE_FILTER_NAME_MAX + 300);
    let rows: Vec<Row> = vec![
        Row {
            // The recorded case: the math expression of the SECOND query, supplied empty. The
            // member is the alternative to a retrieval and the model does not require it, so the
            // refusal states the bound it broke rather than calling it a missing parameter.
            case: "the expression of an alarm's second query, supplied empty",
            operation: "PutMetricAlarm",
            request: alarm_with_metrics(vec![
                retrieving_query("m1"),
                expression_query("e1", ""),
            ]),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: clause("", "metrics.2.member.expression", &floor(1)),
        },
        Row {
            // The same member at another POSITION of the same array: the path is the request's.
            case: "the expression of an alarm's first query, supplied empty",
            operation: "PutMetricAlarm",
            request: alarm_with_metrics(vec![
                expression_query("e1", ""),
                retrieving_query("m1"),
            ]),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: clause("", "metrics.1.member.expression", &floor(1)),
        },
        Row {
            // The same member past its CEILING: the class is the operation's whichever bound the
            // value broke, and the clause quotes the whole value the request carried.
            case: "an alarm's expression one character past its maximum",
            operation: "PutMetricAlarm",
            request: alarm_with_metrics(vec![expression_query("e1", &over_long_expression)]),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: clause(
                &over_long_expression,
                "metrics.1.member.expression",
                &ceiling(EXPRESSION_MAX),
            ),
        },
        Row {
            // A member of the same array the model DOES require, supplied empty: the class still
            // follows the operation, so the clause states the bound rather than the absence.
            case: "the id of an alarm's query, supplied empty",
            operation: "PutMetricAlarm",
            request: alarm_with_metrics(vec![expression_query("", "m1 + 1")]),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: clause("", "metrics.1.member.id", &floor(1)),
        },
        Row {
            // The alarm name a mute-rule LISTING filters by is typed by a shape of its own and
            // names no alarm the call acts on, so it keeps the constraint clause too.
            case: "the alarm name a mute-rule listing filters by, supplied empty",
            operation: "ListAlarmMuteRules",
            request: json!({"AlarmName": ""}),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: clause("", "alarmName", &floor(1)),
        },
        Row {
            case: "that filter one character past its maximum",
            operation: "ListAlarmMuteRules",
            request: json!({"AlarmName": over_long_filter.clone()}),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: clause(
                &over_long_filter,
                "alarmName",
                &ceiling(MUTE_RULE_FILTER_NAME_MAX),
            ),
        },
        Row {
            // Far past the maximum, so the clause has to quote more of the value than the
            // framework's own walk stores on a violation.
            case: "that filter far past its maximum",
            operation: "ListAlarmMuteRules",
            request: json!({"AlarmName": far_over_long_filter.clone()}),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: clause(
                &far_over_long_filter,
                "alarmName",
                &ceiling(MUTE_RULE_FILTER_NAME_MAX),
            ),
        },
        Row {
            // The other side of the rule: the SAME class of violation on an operation whose model
            // declares the missing-parameter fault keeps that fault and its sentence.
            case: "the name of a metric-stream read, supplied empty",
            operation: "GetMetricStream",
            request: json!({"Name": ""}),
            shape_id: MISSING_PARAMETER_SHAPE_ID,
            report: MISSING_PARAMETER_REPORT,
            message: "The parameter Name is required.".to_string(),
        },
        Row {
            case: "a dimension's value inside a publish, supplied empty",
            operation: "PutMetricData",
            request: json!({
                "Namespace": NAMESPACE,
                "MetricData": [{
                    "MetricName": "Latency",
                    "Value": 1.0,
                    "Dimensions": [{"Name": "Probe", "Value": ""}],
                }],
            }),
            shape_id: MISSING_PARAMETER_SHAPE_ID,
            report: MISSING_PARAMETER_REPORT,
            message: "The parameter MetricData.member.1.Dimensions.member.1.Value is required."
                .to_string(),
        },
    ];
    each_row_is_refused_as_it_owes(rows).await;

    // And the other side of the bounds the rows above broke: an expression and a filter INSIDE
    // them are read rather than refused — the alarm is written, and the listing answers the rules
    // it holds for a name nothing was created under.
    //
    // The expression is of the maximum LENGTH and is one the alarm can evaluate: the retrieval's
    // id plus as many `+0` terms as fit, so what is tested is the bound and not the syntax.
    let longest_expression = format!("m1{}", "+0".repeat((EXPRESSION_MAX - 2) / 2));
    assert_eq!(
        longest_expression.chars().count(),
        EXPRESSION_MAX,
        "case \"an expression of the maximum\": the row must carry a value OF the bound"
    );
    let router = build_router();
    ok(
        &router,
        "PutMetricAlarm",
        &alarm_with_metrics(vec![
            retrieving_query("m1"),
            expression_query("e1", &longest_expression),
        ]),
    )
    .await;
    let (status, _headers, body) = call_in_query_mode(
        &router,
        "ListAlarmMuteRules",
        &json!({"AlarmName": text_of("mute-filter-", MUTE_RULE_FILTER_NAME_MAX)}),
    )
    .await;
    assert_eq!(
        status, 404,
        "case \"a filter name of the maximum\": expected the name to be READ and the alarm \
         reported absent, got {status} with {body}"
    );
}

/// A publish of one datum carrying `dimensions`, at the top of the request.
fn publish_with_dimensions(dimensions: Value) -> Value {
    json!({
        "Namespace": NAMESPACE,
        "MetricData": [{"MetricName": "Latency", "Value": 1.0, "Dimensions": dimensions}],
    })
}

/// A statistics read of the series carrying `dimensions`.
fn read_with_dimensions(dimensions: Value) -> Value {
    json!({
        "Namespace": NAMESPACE,
        "MetricName": "Latency",
        "StartTime": 1_700_000_000.0,
        "EndTime": 1_700_003_600.0,
        "Period": 60,
        "Statistics": ["Average"],
        "Dimensions": dimensions,
    })
}

/// The sentence a parameter past the number of characters it accepts is refused with.
fn shorter_than(parameter: &str, shorter_than: usize) -> String {
    format!("The parameter {parameter} must be shorter than {shorter_than} characters.")
}

#[tokio::test]
async fn a_dimension_past_its_length_is_refused_as_the_parameter_value_it_is() {
    let over_long_value = text_of("dimension-value-", DIMENSION_VALUE_MAX + 1);
    let far_over_long_value = text_of("dimension-value-", DIMENSION_VALUE_MAX * 2);
    let over_long_name = text_of("dimension-name-", DIMENSION_NAME_MAX + 1);
    let rows: Vec<Row> = vec![
        Row {
            case: "a published dimension's value one character past its maximum",
            operation: "PutMetricData",
            request: publish_with_dimensions(
                json!([{"Name": "Probe", "Value": over_long_value.clone()}]),
            ),
            shape_id: PARAMETER_VALUE_SHAPE_ID,
            report: PARAMETER_VALUE_REPORT,
            message: shorter_than(
                "MetricData.member.1.Dimensions.member.1.Value",
                DIMENSION_VALUE_MAX + 1,
            ),
        },
        Row {
            // The SECOND dimension of the datum: the path's indices are the request's.
            case: "the second published dimension's value, past its maximum",
            operation: "PutMetricData",
            request: publish_with_dimensions(json!([
                {"Name": "Probe", "Value": "ok"},
                {"Name": "Zone", "Value": far_over_long_value.clone()},
            ])),
            shape_id: PARAMETER_VALUE_SHAPE_ID,
            report: PARAMETER_VALUE_REPORT,
            message: shorter_than(
                "MetricData.member.1.Dimensions.member.2.Value",
                DIMENSION_VALUE_MAX + 1,
            ),
        },
        Row {
            // The NAME of a dimension, whose member declares a bound of its own: the sentence
            // states that member's bound rather than a number this rule carries.
            case: "a published dimension's name past its maximum",
            operation: "PutMetricData",
            request: publish_with_dimensions(
                json!([{"Name": over_long_name.clone(), "Value": "ok"}]),
            ),
            shape_id: PARAMETER_VALUE_SHAPE_ID,
            report: PARAMETER_VALUE_REPORT,
            message: shorter_than(
                "MetricData.member.1.Dimensions.member.1.Name",
                DIMENSION_NAME_MAX + 1,
            ),
        },
        Row {
            // The recorded case: the same dimension published under an ENTITY, which is one level
            // deeper — the path is the one the request carried it on.
            case: "a dimension published under an entity, past its maximum",
            operation: "PutMetricData",
            request: json!({
                "Namespace": NAMESPACE,
                "EntityMetricData": [{
                    "Entity": {"KeyAttributes": {"Type": "Service", "Name": "checkout"}},
                    "MetricData": [{
                        "MetricName": "Latency",
                        "Value": 1.0,
                        "Dimensions": [{"Name": "Probe", "Value": over_long_value.clone()}],
                    }],
                }],
            }),
            shape_id: PARAMETER_VALUE_SHAPE_ID,
            report: PARAMETER_VALUE_REPORT,
            message: shorter_than(
                "EntityMetricData.member.1.MetricData.member.1.Dimensions.member.1.Value",
                DIMENSION_VALUE_MAX + 1,
            ),
        },
        Row {
            // The READ path, whose dimension sits at the top of its own input: the same sentence
            // over the path that request carries.
            case: "a dimension a statistics read names, past its maximum",
            operation: "GetMetricStatistics",
            request: read_with_dimensions(
                json!([{"Name": "Probe", "Value": over_long_value.clone()}]),
            ),
            shape_id: PARAMETER_VALUE_SHAPE_ID,
            report: PARAMETER_VALUE_REPORT,
            message: shorter_than("Dimensions.member.1.Value", DIMENSION_VALUE_MAX + 1),
        },
        Row {
            case: "a dimension name a statistics read names, past its maximum",
            operation: "GetMetricStatistics",
            request: read_with_dimensions(
                json!([{"Name": over_long_name.clone(), "Value": "ok"}]),
            ),
            shape_id: PARAMETER_VALUE_SHAPE_ID,
            report: PARAMETER_VALUE_REPORT,
            message: shorter_than("Dimensions.member.1.Name", DIMENSION_NAME_MAX + 1),
        },
    ];

    // The message names the parameter and the length, and nothing of the value: the whole point
    // of the sentence is that a kilobyte of caller data does not travel back in the refusal.
    for row in &rows {
        assert!(
            !row.message.contains("dimension-value-") && !row.message.contains("dimension-name-"),
            "case {:?}: the sentence must echo nothing of the value, got {:?}",
            row.case,
            row.message
        );
    }
    each_row_is_refused_as_it_owes(rows).await;

    // The other side of both bounds: a dimension AT each maximum is published and read back, so
    // the refusals above are about the character past it.
    let router = build_router();
    let longest_value = text_of("at-the-maximum-", DIMENSION_VALUE_MAX);
    let longest_name = text_of("at-the-maximum-", DIMENSION_NAME_MAX);
    ok(
        &router,
        "PutMetricData",
        &publish_with_dimensions(json!([
            {"Name": "Probe", "Value": longest_value.clone()},
            {"Name": longest_name.clone(), "Value": "ok"},
        ])),
    )
    .await;
    let listed = ok(&router, "ListMetrics", &json!({"Namespace": NAMESPACE})).await;
    assert_eq!(
        listed["Metrics"][0].get("Dimensions"),
        Some(&json!([
            {"Name": "Probe", "Value": longest_value},
            {"Name": longest_name, "Value": "ok"},
        ])),
        "case \"a dimension at each maximum\": expected the published dimensions in the \
         catalogue, got {listed}"
    );
}

/// A `PutMetricStream` request carrying `filters` under `member`.
fn stream_with_filters(member: &str, filters: Value) -> Value {
    let mut request = crate::metric_streams::put_request("refusal-class-stream", "json");
    request
        .as_object_mut()
        .expect("the stream request is a JSON object")
        .insert(member.to_string(), filters);
    request
}

/// The clause a metric-name collection of a stream filter earns, stated at the collection member
/// with the element shape's whole declared set.
fn filter_metric_names_clause(collection: &str, names: &[&str]) -> String {
    format!(
        "1 validation error detected: Value '[{}]' at '{collection}' failed to satisfy \
         constraint: Member must satisfy constraint: [Member must have length less than or equal \
         to {STREAM_METRIC_NAME_MAX}, Member must have length greater than or equal to 1]",
        names.join(", ")
    )
}

#[tokio::test]
async fn a_stream_filters_metric_name_is_stated_at_the_collection_member() {
    let over_long = text_of("stream-metric-", STREAM_METRIC_NAME_MAX + 1);
    let rows: Vec<Row> = vec![
        Row {
            // The recorded case: one metric name supplied EMPTY, stated at the collection the
            // request carried it in.
            case: "an include filter's metric name, supplied empty",
            operation: "PutMetricStream",
            request: stream_with_filters(
                "IncludeFilters",
                json!([{"Namespace": NAMESPACE, "MetricNames": [""]}]),
            ),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: filter_metric_names_clause("includeFilters.1.member.metricNames", &[""]),
        },
        Row {
            case: "an include filter's metric name, one character past its maximum",
            operation: "PutMetricStream",
            request: stream_with_filters(
                "IncludeFilters",
                json!([{"Namespace": NAMESPACE, "MetricNames": [over_long.clone()]}]),
            ),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: filter_metric_names_clause(
                "includeFilters.1.member.metricNames",
                &[over_long.as_str()],
            ),
        },
        Row {
            // Two offending names beside a sound one are ONE validation error about one member,
            // and the clause quotes the collection as the request carried it.
            case: "two offending names beside a sound one, in one filter",
            operation: "PutMetricStream",
            request: stream_with_filters(
                "IncludeFilters",
                json!([{"Namespace": NAMESPACE, "MetricNames": ["Latency", "", over_long.clone()]}]),
            ),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: filter_metric_names_clause(
                "includeFilters.1.member.metricNames",
                &["Latency", "", over_long.as_str()],
            ),
        },
        Row {
            // The SECOND filter of the list: the path's index is the request's.
            case: "the second include filter's metric name, supplied empty",
            operation: "PutMetricStream",
            request: stream_with_filters(
                "IncludeFilters",
                json!([
                    {"Namespace": NAMESPACE, "MetricNames": ["Latency"]},
                    {"Namespace": "Custom/Other", "MetricNames": [""]},
                ]),
            ),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: filter_metric_names_clause("includeFilters.2.member.metricNames", &[""]),
        },
        Row {
            // The EXCLUDE list is the same shape, so the same clause at its own member.
            case: "an exclude filter's metric name, past its maximum",
            operation: "PutMetricStream",
            request: stream_with_filters(
                "ExcludeFilters",
                json!([{"Namespace": NAMESPACE, "MetricNames": [over_long.clone()]}]),
            ),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: filter_metric_names_clause(
                "excludeFilters.1.member.metricNames",
                &[over_long.as_str()],
            ),
        },
    ];
    each_row_is_refused_as_it_owes(rows).await;

    // The other side of the same bound: names INSIDE it are held and read back through
    // `GetMetricStream`, so the refusals above are about the name and not about the filter.
    let router = build_router();
    let longest = text_of("at-the-maximum-", STREAM_METRIC_NAME_MAX);
    ok(
        &router,
        "PutMetricStream",
        &stream_with_filters(
            "IncludeFilters",
            json!([{"Namespace": NAMESPACE, "MetricNames": [longest.clone(), "L"]}]),
        ),
    )
    .await;
    let read = ok(
        &router,
        "GetMetricStream",
        &json!({"Name": "refusal-class-stream"}),
    )
    .await;
    assert_eq!(
        read["IncludeFilters"],
        json!([{"Namespace": NAMESPACE, "MetricNames": [longest, "L"]}]),
        "case \"names at the maximum\": expected the filter held as it was written, got {read}"
    );
}
