// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the VALUE half of a boundary-refusal clause: what the message quotes
//! back to the caller.
//!
//! RULE under test: **a constraint-violation message quotes the value the request carried — the
//! WHOLE value, however long it was — and a constraint broken by a scalar ELEMENT of a
//! collection is reported at the COLLECTION member, quoting that collection and naming every
//! requirement the element shape declares.** Neither half is the framework's own rendering: its
//! constraint walk elides a long value into a prefix plus a byte-count marker, and reports an
//! element at `<collection>.<position>.member` with the single constraint that failed, so a
//! caller that logs the message or re-parses it to repair the request is handed text no AWS
//! client ever sees.
//!
//! The rows span what the rule generalises over: the member and its modelled maximum, how far
//! past that maximum the value goes, which operation carried it, whether the collection sits at
//! the top of the input or inside a list element, and which constraint class the element broke
//! (its maximum, its minimum, its pattern).

use serde_json::{json, Value};

use crate::harness::{build_router, call, error_code, error_message};

/// The class a request whose values the model does not admit is refused in.
const VALIDATION: &str = "ValidationException";

/// The marker the framework's own walk writes in place of a long value
/// (`vendor/smithy-schema-server/src/constraints.rs`), which is wire text AWS never emits.
const ELISION: &str = " bytes]";

/// The requirement sentence a `@length` maximum states, as the framework words one.
fn at_most(max: usize) -> String {
    format!("Member must have length less than or equal to {max}")
}

/// The requirement sentence a `@length` minimum states, as the framework words one.
fn at_least(min: usize) -> String {
    format!("Member must have length greater than or equal to {min}")
}

/// The requirement sentence a `@pattern` states, with the expression quoted as this service
/// quotes one — the expression the WHOLE value must satisfy, so a pair of anchors that wraps the
/// model's expression is carried away with it.
fn must_match(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// The whole message a refusal naming one violated requirement at `member` states, with `value`
/// quoted as the request carried it.
fn one_error(value: &str, member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// The whole message a refusal states at the COLLECTION member `member` for a constraint one of
/// its elements broke: the collection as the request carried it, and the element shape's whole
/// declared requirement set.
fn one_collection_error(collection: &str, member: &str, requirements: &[String]) -> String {
    one_error(
        collection,
        member,
        &format!("Member must satisfy constraint: [{}]", requirements.join(", ")),
    )
}

/// An ARN of the form `ResourceArn` declares
/// (`^arn:[a-zA-Z0-9-]+:[a-zA-Z0-9-]+:[a-zA-Z0-9-]*:\d{12}:.+$`), `length` characters long, so a
/// value past that member's maximum breaks the maximum alone.
fn resource_arn(length: usize) -> String {
    let prefix = "arn:aws:ec2::000000000000:instance/";
    let padding = length.saturating_sub(prefix.len());
    format!("{prefix}{}", "i".repeat(padding))
}

/// A tagging ARN (`AmazonResourceName`, which declares a length and no pattern), `length`
/// characters long.
fn tagging_arn(length: usize) -> String {
    let prefix = "arn:aws:cloudwatch:us-east-1:000000000000:alarm/";
    let padding = length.saturating_sub(prefix.len());
    format!("{prefix}{}", "a".repeat(padding))
}

/// RULE: a SCALAR past its member's modelled maximum is quoted in full, whatever its length and
/// whichever operation carried it.
///
/// The rows differ along the member and its modelled maximum
/// (`smithy_query(query="operation",operation="TagResource,UntagResource,ListTagsForResource,PutCompositeAlarm,PutMetricAlarm,SetAlarmState,GetResourceMetricsConfiguration,DeleteResourceMetricsConfiguration,UpdateResourceMetricsConfiguration")`),
/// how far past that maximum the value goes — one character, and many times the framework's own
/// echo ceiling — and the operation it arrived on.
#[tokio::test]
async fn a_length_refusal_quotes_the_whole_submitted_value() {
    // (case, operation, request, the member the clause names, the modelled maximum, the value
    // the clause must quote)
    let over_the_tagging_bound = tagging_arn(1025);
    let far_over_the_tagging_bound = tagging_arn(4096);
    let over_the_resource_bound = resource_arn(2049);
    let description = "d".repeat(1025);
    let long_description = "D".repeat(8192);
    let reason = "r".repeat(1024);
    let rows: [(&str, &str, Value, &str, usize, &str); 10] = [
        (
            "a tagging ARN one character past its maximum",
            "TagResource",
            json!({
                "ResourceARN": over_the_tagging_bound,
                "Tags": [{"Key": "Env", "Value": "prod"}],
            }),
            "resourceARN",
            1024,
            &over_the_tagging_bound,
        ),
        (
            "a tagging ARN four times past its maximum",
            "TagResource",
            json!({
                "ResourceARN": far_over_the_tagging_bound,
                "Tags": [{"Key": "Env", "Value": "prod"}],
            }),
            "resourceARN",
            1024,
            &far_over_the_tagging_bound,
        ),
        (
            "the same member on the untag path",
            "UntagResource",
            json!({"ResourceARN": over_the_tagging_bound, "TagKeys": ["Env"]}),
            "resourceARN",
            1024,
            &over_the_tagging_bound,
        ),
        (
            "the same member on the tag read",
            "ListTagsForResource",
            json!({"ResourceARN": over_the_tagging_bound}),
            "resourceARN",
            1024,
            &over_the_tagging_bound,
        ),
        (
            "a composite alarm's description one character past its maximum",
            "PutCompositeAlarm",
            json!({
                "AlarmName": "quoted-composite",
                "AlarmRule": "TRUE",
                "AlarmDescription": description,
            }),
            "alarmDescription",
            1024,
            &description,
        ),
        (
            "a metric alarm's description eight times past its maximum",
            "PutMetricAlarm",
            json!({"AlarmName": "quoted-metric", "AlarmDescription": long_description}),
            "alarmDescription",
            1024,
            &long_description,
        ),
        (
            "an alarm state reason one character past its maximum",
            "SetAlarmState",
            json!({
                "AlarmName": "quoted-state",
                "StateValue": "OK",
                "StateReason": reason,
            }),
            "stateReason",
            1023,
            &reason,
        ),
        (
            "a resource ARN one character past its maximum on the read path",
            "GetResourceMetricsConfiguration",
            json!({"ResourceArn": over_the_resource_bound}),
            "resourceArn",
            2048,
            &over_the_resource_bound,
        ),
        (
            "the same member on the delete path",
            "DeleteResourceMetricsConfiguration",
            json!({"ResourceArn": over_the_resource_bound}),
            "resourceArn",
            2048,
            &over_the_resource_bound,
        ),
        (
            "the same member on the update path",
            "UpdateResourceMetricsConfiguration",
            json!({
                "ResourceArn": over_the_resource_bound,
                "MetricSelections": [{"IncludeMetrics": ["CPUUtilization"]}],
            }),
            "resourceArn",
            2048,
            &over_the_resource_bound,
        ),
    ];

    let router = build_router();
    for (case, operation, request, member, max, value) in rows {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, VALIDATION),
            "case {case:?} ({operation}): expected HTTP 400 {VALIDATION}, got {status} with {body}"
        );
        let stated = error_message(&body);
        let expected = one_error(value, member, &at_most(max));
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected {expected:?}, got {stated:?}"
        );
        assert!(
            !stated.contains(ELISION),
            "case {case:?} ({operation}): the clause must not carry the framework's elision \
             marker, got {stated:?}"
        );
    }
}

/// The expression a refusal quotes for `DatasetIdentifier`'s modelled `@pattern`: the text the
/// model anchors at both ends, which is the expression the whole value must satisfy.
const DATASET_IDENTIFIER_EXPRESSION: &str =
    r"(default|arn:[a-zA-Z0-9-]+:cloudwatch:[a-zA-Z0-9-]*:\d{12}:dataset/default)";

/// RULE at a member the model constrains TWICE: EVERY clause of the refusal quotes the whole
/// value, so a caller reads its own bytes back whichever requirement it broke.
///
/// The rows are the three operations that name a dataset by `DatasetIdentifier`
/// (`smithy_query(query="shape",shape="DatasetIdentifier")`: `@length 1..2048` and
/// `@pattern ^(default|arn:[a-zA-Z0-9-]+:cloudwatch:[a-zA-Z0-9-]*:\d{12}:dataset/default)$`), so
/// a value past the maximum breaks the pattern as well and the refusal carries two clauses.
#[tokio::test]
async fn every_clause_of_one_refusal_quotes_the_whole_submitted_value() {
    /// The member the clause names, as the validating walk spells it.
    const MEMBER: &str = "datasetIdentifier";
    /// A KMS key ARN the association's other member admits
    /// (`^arn:[a-zA-Z0-9-]+:kms:[a-zA-Z0-9-]+:\d{12}:key/[a-f0-9-]+$`).
    const KEY_ARN: &str =
        "arn:aws:kms:us-east-1:000000000000:key/00000000-0000-0000-0000-000000000000";

    // One character past the maximum, opening like the ARN form the pattern admits only for the
    // default dataset — so one value breaks the maximum and the pattern together.
    let identifier = format!("arn:{}", "a".repeat(2045));
    let rows: [(&str, &str, Value); 3] = [
        (
            "the association path",
            "AssociateDatasetKmsKey",
            json!({"DatasetIdentifier": identifier, "KmsKeyArn": KEY_ARN}),
        ),
        (
            "the disassociation path",
            "DisassociateDatasetKmsKey",
            json!({"DatasetIdentifier": identifier}),
        ),
        (
            "the dataset read",
            "GetDataset",
            json!({"DatasetIdentifier": identifier}),
        ),
    ];

    let router = build_router();
    for (case, operation, request) in rows {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, VALIDATION),
            "case {case:?} ({operation}): expected HTTP 400 {VALIDATION}, got {status} with {body}"
        );
        let stated = error_message(&body);
        assert!(
            !stated.contains(ELISION),
            "case {case:?} ({operation}): the clause must not carry the framework's elision \
             marker, got {stated:?}"
        );
        let quoted = stated.matches(identifier.as_str()).count();
        assert_eq!(
            quoted, 2,
            "case {case:?} ({operation}): the whole identifier must be quoted once per clause, \
             got it {quoted} time(s) in {stated:?}"
        );
        for requirement in [at_most(2048), must_match(DATASET_IDENTIFIER_EXPRESSION)] {
            assert!(
                stated.contains(&requirement),
                "case {case:?} ({operation}): expected a clause stating {requirement:?}, got \
                 {stated:?}"
            );
        }
        assert!(
            stated.contains(&format!("at '{MEMBER}'")),
            "case {case:?} ({operation}): every clause names the member {MEMBER:?}, got {stated:?}"
        );
    }
}

/// An action an alarm admits: an SNS topic ARN well inside `ResourceName`'s own maximum, so a
/// row that pairs it with an over-long action has exactly one offending element.
const SETTLED_ACTION: &str = "arn:aws:sns:us-east-1:000000000000:alarm-actions";

/// One row of the collection-element table: the request, and what the clause it earns states.
struct ElementRow {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    /// The operation the request is sent to.
    operation: &'static str,
    /// The request body.
    request: Value,
    /// The collection member the clause is stated at, as the validating walk spells it.
    member: &'static str,
    /// The collection as the clause quotes it.
    collection: String,
    /// The element shape's whole requirement set, in the order a clause states it.
    requirements: Vec<String>,
}

/// RULE: a constraint broken by a scalar ELEMENT of a collection is stated at the COLLECTION
/// member, quoting the collection the request carried and naming every requirement the element
/// shape declares — so two offending elements, and two constraints of one element, are ONE
/// validation error about one member.
///
/// The rows differ along which constraint class the element broke, how many elements the
/// collection held and how many of them were offending, whether the collection sits at the top
/// of the input or inside a list ELEMENT, and the element shape's own declared set
/// (`smithy_query(query="shape",shape="AnomalyDetectorIds,TagKeyList,MetricNameList,ResourceList")`:
/// `AnomalyDetectorId` `@length 1..128` `@pattern ^[A-Za-z0-9_./:%()+-]+$`, `TagKey`
/// `@length 1..128`, `MetricName` `@length 1..255`, `ResourceName` `@length 1..1024`).
#[tokio::test]
async fn an_element_constraint_is_stated_at_the_collection_with_the_whole_element_set() {
    // The set `AnomalyDetectorId` declares, in the order a clause states it: the maximum, the
    // minimum, then the pattern.
    let detector_id_set = vec![
        at_most(128),
        at_least(1),
        must_match("[A-Za-z0-9_./:%()+-]+"),
    ];
    // The sets the plain length-bounded element shapes declare.
    let name_set = vec![at_most(255), at_least(1)];
    let tag_key_set = vec![at_most(128), at_least(1)];
    let action_set = vec![at_most(1024), at_least(1)];

    let long_id = "a".repeat(129);
    let settled_id = "49266557-0c34-403a-8089-abdeea10b348";
    let spaced_id = "has a space";
    let long_action = format!("arn:aws:sns:us-east-1:000000000000:{}", "t".repeat(993));
    let long_metric = "M".repeat(256);
    let long_tag_key = "k".repeat(129);
    let valid_arn = resource_arn(64);

    let rows: [ElementRow; 7] = [
        ElementRow {
            case: "one id one character past the element maximum",
            operation: "DescribeAnomalyDetectors",
            request: json!({"AnomalyDetectorIds": [long_id]}),
            member: "anomalyDetectorIds",
            collection: format!("[{long_id}]"),
            requirements: detector_id_set.clone(),
        },
        ElementRow {
            case: "a settled id beside an over-long one",
            operation: "DescribeAnomalyDetectors",
            request: json!({"AnomalyDetectorIds": [settled_id, long_id]}),
            member: "anomalyDetectorIds",
            collection: format!("[{settled_id}, {long_id}]"),
            requirements: detector_id_set.clone(),
        },
        ElementRow {
            case: "two offending ids in one list",
            operation: "DescribeAnomalyDetectors",
            request: json!({"AnomalyDetectorIds": [long_id, spaced_id]}),
            member: "anomalyDetectorIds",
            collection: format!("[{long_id}, {spaced_id}]"),
            requirements: detector_id_set.clone(),
        },
        ElementRow {
            case: "an id whose characters the pattern does not admit",
            operation: "DescribeAnomalyDetectors",
            request: json!({"AnomalyDetectorIds": [settled_id, spaced_id]}),
            member: "anomalyDetectorIds",
            collection: format!("[{settled_id}, {spaced_id}]"),
            requirements: detector_id_set,
        },
        ElementRow {
            case: "an alarm action past the element maximum",
            operation: "PutCompositeAlarm",
            request: json!({
                "AlarmName": "grouped-actions",
                "AlarmRule": "TRUE",
                "AlarmActions": [SETTLED_ACTION, long_action],
            }),
            member: "alarmActions",
            collection: format!("[{SETTLED_ACTION}, {long_action}]"),
            requirements: action_set,
        },
        ElementRow {
            case: "a tag key past the element maximum",
            operation: "UntagResource",
            request: json!({"ResourceARN": tagging_arn(64), "TagKeys": ["Env", long_tag_key]}),
            member: "tagKeys",
            collection: format!("[Env, {long_tag_key}]"),
            requirements: tag_key_set,
        },
        ElementRow {
            case: "a metric name inside a list ELEMENT's own collection",
            operation: "CreateResourceMetricsConfiguration",
            request: json!({
                "ResourceArn": valid_arn,
                "MetricSelections": [{"IncludeMetrics": ["CPUUtilization", long_metric]}],
            }),
            member: "metricSelections.1.member.includeMetrics",
            collection: format!("[CPUUtilization, {long_metric}]"),
            requirements: name_set,
        },
    ];

    let router = build_router();
    for row in rows {
        let ElementRow {
            case,
            operation,
            request,
            member,
            collection,
            requirements,
        } = row;
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, VALIDATION),
            "case {case:?} ({operation}): expected HTTP 400 {VALIDATION}, got {status} with {body}"
        );
        let stated = error_message(&body);
        let expected = one_collection_error(&collection, member, &requirements);
        assert_eq!(
            stated, expected,
            "case {case:?} ({operation}): expected {expected:?}, got {stated:?}"
        );
    }
}
