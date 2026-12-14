// SPDX-License-Identifier: CC0-1.0

//! Which fault a required member the request SUPPLIED EMPTY earns.
//!
//! The rule under test: **a member the request carried with no characters is a value the
//! service READ, so where that member's model states the FORM its values take (`@pattern`) the
//! empty value is refused by the request-validation layer enumerating every requirement it
//! broke — the expression first, then the bound — and not by the missing-parameter fault,
//! which stays the answer for a parameter the request supplied no value for and whose member
//! says nothing more about it.** Presence is not the question: the same member refuses a
//! NON-empty value of the wrong form with the same class and the same clause, so what decides
//! is the constraints the value broke rather than whether it had any characters.
//!
//! The rows differ along what the rule generalises over: WHICH member carried the value (two
//! members of the dataset operations, each with its own bound, and the members of the metric
//! operations that declare no expression at all), which operation carried it, which bound it
//! broke (a minimum of one character and a minimum of twenty), and whether the value was empty
//! or merely of the wrong form.

use serde_json::{json, Value};

use crate::harness::{build_router, call_in_query_mode, error_message, error_type};

/// The qualified shape id a refusal of the request-validation layer in front of the service
/// names, and the legacy query code a query-compatible client branches on for it.
const VALIDATION_SHAPE_ID: &str = "com.amazon.coral.validate#ValidationException";
const VALIDATION_REPORT: &str = "ValidationError;Sender";

/// The same pair for the fault a parameter the request supplied no value for earns.
const MISSING_PARAMETER_SHAPE_ID: &str = "com.amazon.coral.service#MissingRequiredParameterException";
const MISSING_PARAMETER_REPORT: &str = "MissingParameter;Sender";

/// The header a query-compatible client reads the legacy code off.
const QUERY_ERROR_HEADER: &str = "x-amzn-query-error";

/// The expressions the two dataset members declare, as a clause quotes one: the text between
/// the anchors of each member's `@pattern`
/// (`smithy_query(query="shape",shape="DatasetIdentifier,KmsKeyArn")`).
const DATASET_IDENTIFIER_PATTERN: &str =
    r"(default|arn:[a-zA-Z0-9-]+:cloudwatch:[a-zA-Z0-9-]*:\d{12}:dataset/default)";
const KMS_KEY_ARN_PATTERN: &str = r"arn:[a-zA-Z0-9-]+:kms:[a-zA-Z0-9-]+:\d{12}:key/[a-f0-9-]+";

/// The length FLOOR each of those members declares (the same `smithy_query` call):
/// `DatasetIdentifier @length 1..2048`, `KmsKeyArn @length 20..2048`.
const DATASET_IDENTIFIER_MIN: usize = 1;
const KMS_KEY_ARN_MIN: usize = 20;

/// A key ARN of the form `AssociateDatasetKmsKeyInput$KmsKeyArn` requires, for the rows whose
/// empty value sits at the OTHER member.
const KEY_ARN: &str = "arn:aws:kms:us-east-1:000000000000:key/1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d";

/// One clause of the envelope: the value the request carried, the member it sat at, and the
/// requirement it did not satisfy.
fn clause(value: &str, member: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: {requirement}")
}

/// The requirement clause for a member's declared `@pattern`, as the framework words one and
/// this service quotes an expression.
fn pattern_requirement(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The requirement clause for a member's length FLOOR.
fn floor_requirement(floor: usize) -> String {
    format!("Member must have length greater than or equal to {floor}")
}

/// The whole message an envelope of `clauses` states: the count, then the clauses in order.
fn envelope(clauses: &[String]) -> String {
    let word = if clauses.len() == 1 { "error" } else { "errors" };
    format!(
        "{} validation {word} detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

/// One refused request: what it varies, the call it makes, and the fault it owes.
struct Row {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    operation: &'static str,
    request: Value,
    /// The qualified shape id the body must name.
    shape_id: &'static str,
    /// The legacy code the query-error header must report.
    report: &'static str,
    /// The message the refusal must state.
    message: String,
}

#[tokio::test]
async fn an_empty_value_is_judged_against_its_members_constraints() {
    let identifier_empty = envelope(&[
        clause(
            "",
            "datasetIdentifier",
            &pattern_requirement(DATASET_IDENTIFIER_PATTERN),
        ),
        clause(
            "",
            "datasetIdentifier",
            &floor_requirement(DATASET_IDENTIFIER_MIN),
        ),
    ]);
    let rows: Vec<Row> = vec![
        Row {
            case: "the identifier a key ASSOCIATION names, supplied empty",
            operation: "AssociateDatasetKmsKey",
            request: json!({"DatasetIdentifier": "", "KmsKeyArn": KEY_ARN}),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: identifier_empty.clone(),
        },
        Row {
            case: "the identifier a key DISASSOCIATION names, supplied empty",
            operation: "DisassociateDatasetKmsKey",
            request: json!({"DatasetIdentifier": ""}),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: identifier_empty.clone(),
        },
        Row {
            case: "the identifier a dataset READ names, supplied empty",
            operation: "GetDataset",
            request: json!({"DatasetIdentifier": ""}),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: identifier_empty.clone(),
        },
        Row {
            // Another member of the same call, with a floor of its own: the clause states that
            // member's bound rather than a number this rule carries.
            case: "the KEY an association names, supplied empty",
            operation: "AssociateDatasetKmsKey",
            request: json!({"DatasetIdentifier": "default", "KmsKeyArn": ""}),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: envelope(&[
                clause("", "kmsKeyArn", &pattern_requirement(KMS_KEY_ARN_PATTERN)),
                clause("", "kmsKeyArn", &floor_requirement(KMS_KEY_ARN_MIN)),
            ]),
        },
        Row {
            // Presence is not what decides: a value the request DID fill in, of a form the
            // member does not admit, is the same class and the same clause.
            case: "the identifier a dataset read names, of a form no dataset has",
            operation: "GetDataset",
            request: json!({"DatasetIdentifier": "my-dataset"}),
            shape_id: VALIDATION_SHAPE_ID,
            report: VALIDATION_REPORT,
            message: envelope(&[clause(
                "my-dataset",
                "datasetIdentifier",
                &pattern_requirement(DATASET_IDENTIFIER_PATTERN),
            )]),
        },
        Row {
            // A member whose model states no expression at all keeps the fault this service
            // answers a parameter it was given no value for with.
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
                "Namespace": "Custom/Empty",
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

    let router = build_router();
    for Row {
        case,
        operation,
        request,
        shape_id,
        report,
        message,
    } in rows
    {
        let (status, headers, body) = call_in_query_mode(&router, operation, &request).await;
        assert_eq!(
            (status, error_type(&body).as_str()),
            (400, shape_id),
            "case {case:?}: expected HTTP 400 {shape_id}, got {status} with {body}"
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
            reported, report,
            "case {case:?}: expected the legacy code {report:?}, got {reported:?}"
        );
    }
}

#[tokio::test]
async fn a_member_the_request_left_out_is_still_the_parameter_it_supplied_no_value_for() {
    // The other side of the rule: an OMITTED required member is not a value the service read,
    // so it keeps the class a request's SHAPE is refused under — the rows span the two dataset
    // operations whose empty identifier the table above re-classifies, so the change is about
    // the value and not about the member.
    let rows: [(&str, &str, Value); 2] = [
        (
            "the identifier an association does not name",
            "AssociateDatasetKmsKey",
            json!({"KmsKeyArn": KEY_ARN}),
        ),
        (
            "the identifier a dataset read does not name",
            "GetDataset",
            json!({}),
        ),
    ];

    let router = build_router();
    for (case, operation, request) in rows {
        let (status, _headers, body) = call_in_query_mode(&router, operation, &request).await;
        assert_eq!(
            (status, error_type(&body).as_str()),
            (400, VALIDATION_SHAPE_ID),
            "case {case:?}: expected HTTP 400 {VALIDATION_SHAPE_ID}, got {status} with {body}"
        );
        let stated = error_message(&body);
        assert!(
            stated.contains("datasetIdentifier"),
            "case {case:?}: expected the refusal to name the member it was not given, got \
             {stated:?}"
        );
    }
}
