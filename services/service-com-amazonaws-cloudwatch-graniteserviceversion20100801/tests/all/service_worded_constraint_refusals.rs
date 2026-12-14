// SPDX-License-Identifier: CC0-1.0

//! The refusals this service words ITSELF where the request-validation layer in front of it
//! would have worded one, and the order it states a member's clauses in.
//!
//! Five rules, each pinned by its own test below:
//!
//! 1. **An alarm NAME longer than the one length an alarm's name may carry is refused with
//!    CloudWatch's own sentence — wholly fixed text naming that bound, echoing nothing of the
//!    name — in the request-validation class.** The bound belongs to the `AlarmName` shape
//!    (`@length 1..255`, `smithy_query(query="shape",shape="AlarmName")`), so the sentence holds
//!    for every member an operation names the alarms it acts on by, whichever operation carried
//!    the name and whether it arrived as a member of its own or as an element of the list of
//!    them. A name inside a request STRUCTURE is not one of those members — the alarms a mute rule
//!    targets are elements of `MuteTargetAlarmNameList`, typed by a shape of their own
//!    (`smithy_query(query="shape",shape="MuteTargets,MuteTargetAlarmNameList")`) — and keeps the
//!    constraint clause the layer in front of the service writes
//!    (`refusal_quotes_the_submitted_value`).
//! 2. **A collection over its modelled maximum is refused in the request-validation class,
//!    quoting the collection the request carried**, on an operation whose own refusals are not
//!    recorded naming one of this service's parameter faults — which the anomaly-detector
//!    LISTING is one of, although its model declares those faults
//!    (`smithy_query(query="operation",operation="DescribeAnomalyDetectors")`).
//! 3. **A member that broke its modelled `@pattern` AND another of its own requirements is
//!    refused with the EXPRESSION first**, then that member's other clauses, in one envelope
//!    counting them all: the expression is the shape of the value and every other requirement
//!    is a bound on it.
//! 4. **A Contributor Insights rule NAME outside the grammar CloudWatch holds a rule under is
//!    refused as a parameter VALUE, naming that grammar** — whichever way the value misses it,
//!    a value longer than the grammar's own bound included — rather than as whichever modelled
//!    constraint of `InsightRuleName` the value happened to break
//!    (`@length 1..128 @pattern ^[\x20-\x7E]+$`,
//!    `smithy_query(query="operation",operation="PutInsightRule")`), and the same for the rule
//!    STATE, whose two-value set that write judges as a value too.
//! 5. **A constraint clause quotes the value the request carried in FULL**, however long it
//!    was: the framework's walk elides a long value into the clause at a ceiling of its own,
//!    which is wire text AWS never emits.
//!
//! Each table's rows differ along what its rule generalises over: the operation, the member and
//! the depth the value sat at, the length and the content of the value, which constraints it
//! broke and which bound of the member it broke them against — and each table is closed by the
//! other side of the same bound, a value the service ACCEPTS, so a refusal is about the value
//! and not about the member being submitted at all.

use serde_json::{json, Value};

use crate::harness::{
    build_router, call, call_in_query_mode, error_code, error_message, error_type,
    log_alarm_request, metric_alarm_request, ok,
};

/// The header a query-compatible client reads the legacy error code and the fault side in.
const QUERY_ERROR_HEADER: &str = "x-amzn-query-error";

/// The shape id the body names the request-validation class under, and that class's legacy
/// query report: the class belongs to the validation layer in front of the service, which is
/// the package the id names.
const VALIDATION_SHAPE_ID: &str = "com.amazon.coral.validate#ValidationException";
const VALIDATION_REPORT: &str = "ValidationError;Sender";

/// The same two for this service's parameter-VALUE fault, which its own model declares
/// (`InvalidParameterValueException`, `awsQueryError` code `InvalidParameterValue`).
const PARAMETER_VALUE_SHAPE_ID: &str = "com.amazon.coral.service#InvalidParameterValueException";
const PARAMETER_VALUE_REPORT: &str = "InvalidParameterValue;Sender";

/// The longest alarm name there is: the modelled maximum of `AlarmName`.
const ALARM_NAME_MAX: usize = 255;

/// The sentence CloudWatch refuses an over-long alarm name with: fixed text naming that bound.
fn alarm_name_too_long() -> String {
    format!("Each alarm name must be at most {ALARM_NAME_MAX} characters long")
}

/// A name of `length` characters that READS as a name a caller would send: a prefix naming the
/// case, padded to the length asked for, so no two rows quote the same value.
fn name_of(prefix: &str, length: usize) -> String {
    let mut name = prefix.to_string();
    name.truncate(length);
    while name.chars().count() < length {
        name.push('n');
    }
    name
}

/// One refused call: what it varies, the call itself.
struct Refused {
    /// What this row varies, named in every assertion it makes.
    case: String,
    operation: &'static str,
    request: Value,
}

/// Every operation that carries an alarm NAME, at each length past the maximum the rows span.
///
/// The members are the ones an operation names the alarms it acts on by: the single name a state
/// switch, a history read, a contributor read and the three writers take, the elements of the
/// alarm-name lists a read, a delete and the two action switches take, and the two members a
/// read names the alarm whose children or parents it asks for.
fn over_long_alarm_name_rows() -> Vec<Refused> {
    let mut rows = Vec::new();
    for past in [1, 45, 769] {
        let length = ALARM_NAME_MAX + past;
        let named = |prefix: &str| name_of(prefix, length);
        let one_name: Vec<(&str, Value)> = vec![
            (
                "SetAlarmState",
                json!({
                    "AlarmName": named("state-switch-"),
                    "StateValue": "ALARM",
                    "StateReason": "testing the refusal",
                }),
            ),
            (
                "DescribeAlarmHistory",
                json!({"AlarmName": named("history-read-")}),
            ),
            (
                "DescribeAlarmContributors",
                json!({"AlarmName": named("contributor-read-")}),
            ),
            (
                "PutMetricAlarm",
                metric_alarm_request(&named("metric-write-")),
            ),
            (
                "PutCompositeAlarm",
                json!({
                    "AlarmName": named("composite-write-"),
                    "AlarmRule": "ALARM(\"child\")",
                }),
            ),
            ("PutLogAlarm", log_alarm_request(&named("log-write-"))),
            (
                "DescribeAlarms",
                json!({"ChildrenOfAlarmName": named("children-of-")}),
            ),
            (
                "DescribeAlarms",
                json!({"ParentsOfAlarmName": named("parents-of-")}),
            ),
            (
                "DeleteAlarms",
                json!({"AlarmNames": ["a-name-that-fits", named("delete-")]}),
            ),
            (
                "DescribeAlarms",
                json!({"AlarmNames": [named("read-"), "a-name-that-fits"]}),
            ),
            (
                "EnableAlarmActions",
                json!({"AlarmNames": [named("enable-")]}),
            ),
            (
                "DisableAlarmActions",
                json!({"AlarmNames": [named("disable-")]}),
            ),
        ];
        for (operation, request) in one_name {
            rows.push(Refused {
                case: format!("{operation}, a name {past} past the maximum"),
                operation,
                request,
            });
        }
    }
    rows
}

#[tokio::test]
async fn an_over_long_alarm_name_is_refused_with_cloudwatch_s_own_sentence() {
    let router = build_router();
    let expected = alarm_name_too_long();
    for Refused {
        case,
        operation,
        request,
    } in over_long_alarm_name_rows()
    {
        let (status, headers, body) = call_in_query_mode(&router, operation, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        let reported_type = error_type(&body);
        assert_eq!(
            reported_type, VALIDATION_SHAPE_ID,
            "case {case:?}: expected the body to name {VALIDATION_SHAPE_ID}, got \
             {reported_type:?} in {body}"
        );
        let reported = headers
            .get(QUERY_ERROR_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(
            reported, VALIDATION_REPORT,
            "case {case:?}: expected the legacy report {VALIDATION_REPORT:?}, got {reported:?}"
        );
        let stated = error_message(&body);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the refusal to read {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn a_name_at_the_maximum_is_read_rather_than_refused() {
    // The other side of the same bound: a name OF the maximum is a name the service takes, so
    // the refusals above are about the character past it. The state switch then answers the
    // alarm that is not there (HTTP 404) — it read the name — and the read answers an empty
    // listing.
    let router = build_router();
    let longest = name_of("at-the-maximum-", ALARM_NAME_MAX);
    let (status, body) = call(
        &router,
        "SetAlarmState",
        &json!({
            "AlarmName": longest.clone(),
            "StateValue": "ALARM",
            "StateReason": "testing the bound",
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (404, "ResourceNotFound"),
        "a name of the maximum must be read and the alarm reported absent, got {status} {body}"
    );
    let answered = ok(&router, "DescribeAlarms", &json!({"AlarmNames": [longest]})).await;
    assert_eq!(
        answered["MetricAlarms"],
        json!([]),
        "a name of the maximum must be read and nothing found, got {answered}"
    );
}

/// The maximum the anomaly-detector listing's id list may carry, and the maximum its list of
/// detector KINDS may (`smithy_query(query="operation",operation="DescribeAnomalyDetectors")`:
/// `AnomalyDetectorIds @length 0..50`, `AnomalyDetectorTypes @length 0..2`).
const DETECTOR_IDS_MAX: usize = 50;
const DETECTOR_TYPES_MAX: usize = 2;

/// `count` detector ids of the form the service mints one in, each distinct so the quoted
/// collection is not one repeated string.
fn detector_ids(count: usize) -> Vec<String> {
    (0..count)
        .map(|index| format!("5efb4b89-0d0f-4a3e-93c5-{index:012}"))
        .collect()
}

/// The clause AWS states for a collection longer than its modelled maximum: the collection the
/// request carried, quoted in request order, at the member path, and that maximum.
fn over_the_maximum(submitted: &[String], member: &str, maximum: usize) -> String {
    format!(
        "1 validation error detected: Value '[{}]' at '{member}' failed to satisfy constraint: \
         Member must have length less than or equal to {maximum}",
        submitted.join(", ")
    )
}

#[tokio::test]
async fn an_over_long_listing_collection_is_the_request_validation_class_quoting_it() {
    let router = build_router();
    // The rows differ along which collection the request fills, how far past its maximum, and
    // the form of its entries: ids the service mints, and the detector KINDS its model
    // enumerates (`AnomalyDetectorType`), repeated to pass the maximum of that list.
    let kinds: Vec<String> = ["SINGLE_METRIC", "METRIC_MATH", "SINGLE_METRIC"]
        .iter()
        .map(|kind| (*kind).to_string())
        .collect();
    let mut rows: Vec<(String, Value, &str, Vec<String>, usize)> = Vec::new();
    for past in [1, 7] {
        let ids = detector_ids(DETECTOR_IDS_MAX + past);
        rows.push((
            format!("the id list, {past} past the {DETECTOR_IDS_MAX} it may carry"),
            json!({"AnomalyDetectorIds": ids.clone()}),
            "anomalyDetectorIds",
            ids,
            DETECTOR_IDS_MAX,
        ));
    }
    rows.push((
        format!("the detector kinds, one past the {DETECTOR_TYPES_MAX} they may carry"),
        json!({"AnomalyDetectorTypes": kinds.clone()}),
        "anomalyDetectorTypes",
        kinds,
        DETECTOR_TYPES_MAX,
    ));

    for (case, request, member, submitted, maximum) in rows {
        let (status, headers, body) =
            call_in_query_mode(&router, "DescribeAnomalyDetectors", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        let reported_type = error_type(&body);
        assert_eq!(
            reported_type, VALIDATION_SHAPE_ID,
            "case {case:?}: expected the body to name {VALIDATION_SHAPE_ID}, got \
             {reported_type:?} in {body}"
        );
        let reported = headers
            .get(QUERY_ERROR_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(
            reported, VALIDATION_REPORT,
            "case {case:?}: expected the legacy report {VALIDATION_REPORT:?}, got {reported:?}"
        );
        let stated = error_message(&body);
        let expected = over_the_maximum(&submitted, member, maximum);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the refusal to read {expected:?}, got {stated:?}"
        );
    }

    // The other side of the same bound: a list AT its maximum is read, and the listing answers
    // the detectors it holds for those ids — none.
    let answered = ok(
        &router,
        "DescribeAnomalyDetectors",
        &json!({"AnomalyDetectorIds": detector_ids(DETECTOR_IDS_MAX)}),
    )
    .await;
    assert_eq!(
        answered["AnomalyDetectors"],
        json!([]),
        "a list at its maximum must be read and nothing found, got {answered}"
    );
}

/// The `@pattern` of the dataset identifier the dataset operations take and of the KMS key ARN
/// they take beside it, as the model declares them
/// (`smithy_query(query="operation",operation="GetDataset,AssociateDatasetKmsKey")`).
const DATASET_IDENTIFIER_PATTERN: &str =
    r"(default|arn:[a-zA-Z0-9-]+:cloudwatch:[a-zA-Z0-9-]*:\d{12}:dataset/default)";
const KMS_KEY_ARN_PATTERN: &str = r"arn:[a-zA-Z0-9-]+:kms:[a-zA-Z0-9-]+:\d{12}:key/[a-f0-9-]+";

/// The maximum and the minimum those two members declare (the same `smithy_query` call):
/// `DatasetIdentifier @length 1..2048`, `KmsKeyArn @length 20..2048`.
const DATASET_IDENTIFIER_MAX: usize = 2048;
const KMS_KEY_ARN_MIN: usize = 20;

/// What a clause opens with, for the value `value` at `member`: the clause quotes the value in
/// FULL, which is what the halves below are read against without putting a 2049-character value
/// into an assertion message.
fn clause_opening(value: &str, member: &str) -> String {
    format!("Value '{value}' at '{member}' failed to satisfy constraint: ")
}

/// The requirement clause for a member's declared `@pattern`, as the framework words one and
/// this service quotes an expression.
fn pattern_requirement(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The clauses an envelope states, in the order it states them, each reduced to its
/// REQUIREMENT, and the count the envelope declares.
///
/// The whole message is read here rather than compared as one string so an assertion can name
/// the order and the count without quoting a value thousands of characters long.
fn stated_requirements(message: &str) -> (String, Vec<String>) {
    let (count, clauses) = match message.split_once(": ") {
        Some((envelope, clauses)) => (envelope.to_string(), clauses),
        None => (message.to_string(), ""),
    };
    let requirements = clauses
        .split("; ")
        .map(|clause| {
            clause
                .split_once("failed to satisfy constraint: ")
                .map_or_else(|| clause.to_string(), |(_, stated)| stated.to_string())
        })
        .collect();
    (count, requirements)
}

/// One value refused for its expression AND one of its own length bounds: the call that
/// carries it, the member it sat at, and the requirements the refusal owes, in order.
struct TwoRequirements {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    operation: &'static str,
    request: Value,
    /// The member path the clauses name, as the validating walk spells one.
    member: &'static str,
    /// The value the request carried, which every clause quotes in full.
    value: String,
    /// The requirements the two clauses state, in the order the refusal states them.
    requirements: Vec<String>,
}

#[tokio::test]
async fn a_members_expression_is_stated_before_its_other_requirements() {
    let router = build_router();
    // A value breaking the member's expression AND one of its length bounds, across what the
    // rule generalises over: which operation carried it, which member, and WHICH bound the
    // value broke (a maximum, by being one character too long, and a minimum, by being far
    // too short).
    let too_long = "d".repeat(DATASET_IDENTIFIER_MAX + 1);
    let too_short = "arn:aws:kms:k";
    let over_the_maximum =
        format!("Member must have length less than or equal to {DATASET_IDENTIFIER_MAX}");
    let under_the_minimum =
        format!("Member must have length greater than or equal to {KMS_KEY_ARN_MIN}");
    let rows: Vec<TwoRequirements> = vec![
        TwoRequirements {
            case: "the identifier a dataset READ names, one past its maximum",
            operation: "GetDataset",
            request: json!({"DatasetIdentifier": too_long.clone()}),
            member: "datasetIdentifier",
            value: too_long.clone(),
            requirements: vec![
                pattern_requirement(DATASET_IDENTIFIER_PATTERN),
                over_the_maximum.clone(),
            ],
        },
        TwoRequirements {
            case: "the identifier a key DISASSOCIATION names, one past its maximum",
            operation: "DisassociateDatasetKmsKey",
            request: json!({"DatasetIdentifier": too_long.clone()}),
            member: "datasetIdentifier",
            value: too_long.clone(),
            requirements: vec![
                pattern_requirement(DATASET_IDENTIFIER_PATTERN),
                over_the_maximum.clone(),
            ],
        },
        TwoRequirements {
            case: "the KEY that association names, under its minimum",
            operation: "AssociateDatasetKmsKey",
            request: json!({"DatasetIdentifier": "default", "KmsKeyArn": too_short}),
            member: "kmsKeyArn",
            value: too_short.to_string(),
            requirements: vec![
                pattern_requirement(KMS_KEY_ARN_PATTERN),
                under_the_minimum.clone(),
            ],
        },
    ];

    for TwoRequirements {
        case,
        operation,
        request,
        member,
        value,
        requirements,
    } in rows
    {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException, got {status}"
        );
        let stated = error_message(&body);
        let (count, order) = stated_requirements(&stated);
        assert_eq!(
            (count.as_str(), order.clone()),
            ("2 validation errors detected", requirements.clone()),
            "case {case:?}: expected both requirements, the expression first, got {count:?} and \
             {order:?}"
        );
        // Each of the two clauses is about the same member and quotes the value the request
        // carried IN FULL, which is the other half of the clause.
        let opening = clause_opening(&value, member);
        for requirement in &requirements {
            let expected = format!("{opening}{requirement}");
            assert!(
                stated.contains(&expected),
                "case {case:?}: expected the clause for {requirement:?} to quote the whole \
                 {len}-character value at {member:?}, got a {stated_len}-character message",
                len = value.chars().count(),
                stated_len = stated.chars().count(),
            );
        }
    }

    // A value breaking the expression ALONE is one validation error, which is what makes the
    // count above the number of requirements the value broke rather than a constant.
    let at_the_maximum = "d".repeat(DATASET_IDENTIFIER_MAX);
    let (status, body) = call(
        &router,
        "GetDataset",
        &json!({"DatasetIdentifier": at_the_maximum.clone()}),
    )
    .await;
    let stated = error_message(&body);
    let (count, order) = stated_requirements(&stated);
    assert_eq!(
        (status, count.as_str(), order.clone()),
        (
            400,
            "1 validation error detected",
            vec![pattern_requirement(DATASET_IDENTIFIER_PATTERN)],
        ),
        "a value breaking the expression alone states one clause, got {status}, {count:?} and \
         {order:?}"
    );
}

/// The grammar a Contributor Insights rule name is built from, as a refusal quotes it: the
/// expression the whole value must match, without the anchors Smithy wraps one in.
const RULE_NAME_GRAMMAR: &str = r"[A-Za-z0-9][A-Za-z0-9\-\_\.]{0,126}[A-Za-z0-9]";

/// A rule definition in the Contributor Insights rule syntax, as `PutInsightRule` takes it.
fn rule_definition() -> String {
    json!({
        "Schema": {"Name": "CloudWatchLogRule", "Version": 1},
        "LogGroupNames": ["API-Gateway-Access-Logs"],
        "LogFormat": "JSON",
        "Contribution": {"Keys": ["$.ip"]},
    })
    .to_string()
}

#[tokio::test]
async fn a_rule_name_outside_the_grammar_is_refused_as_a_parameter_value() {
    let router = build_router();
    // The rows span every way a value misses the grammar, including the ways the model's own
    // constraints do not admit either — more characters than the grammar's middle bounds it by,
    // and bytes outside printable ASCII — because the refusal names the grammar whichever way
    // the value misses it.
    let rows: Vec<(&str, String)> = vec![
        ("one character more than the maximum", "n".repeat(129)),
        // Far past the maximum, and still inside the ceiling the framework's own walk elides a
        // clause's value at: a value past THAT is quoted elided whatever refused it, which is
        // its own recorded defect and not this rule's.
        ("far more characters than the maximum", "n".repeat(200)),
        (
            "the maximum in characters the grammar admits",
            format!("rule-{}", "9".repeat(124)),
        ),
        ("a space inside the name", "bad rule name".to_string()),
        ("a tab inside the name", "bad\trule".to_string()),
        ("a control byte below printable ASCII", "\u{1}bad".to_string()),
        ("a character above ASCII", "règle".to_string()),
        ("a dash opening the name", "-bad-rule".to_string()),
        ("a dot closing the name", "bad-rule.".to_string()),
        ("one character only", "r".to_string()),
    ];

    for (case, rule_name) in rows {
        let request = json!({"RuleName": rule_name, "RuleDefinition": rule_definition()});
        let (status, headers, body) =
            call_in_query_mode(&router, "PutInsightRule", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        let reported_type = error_type(&body);
        assert_eq!(
            reported_type, PARAMETER_VALUE_SHAPE_ID,
            "case {case:?}: expected the body to name {PARAMETER_VALUE_SHAPE_ID}, got \
             {reported_type:?} in {body}"
        );
        let reported = headers
            .get(QUERY_ERROR_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(
            reported, PARAMETER_VALUE_REPORT,
            "case {case:?}: expected the legacy report {PARAMETER_VALUE_REPORT:?}, got \
             {reported:?}"
        );
        let expected = format!(
            "INVALID_RULE_NAME: RuleName \"{rule_name}\" does not match the pattern: \
             {RULE_NAME_GRAMMAR}"
        );
        let stated = error_message(&body);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected the refusal to read {expected:?}, got {stated:?}"
        );
        // A refused write holds no rule under the name it was refused for.
        let held = ok(&router, "DescribeInsightRules", &json!({})).await;
        assert_eq!(
            held["InsightRules"],
            json!([]),
            "case {case:?}: a refused write stores no rule, got {held}"
        );
    }
}

/// The sentence CloudWatch refuses a rule STATE outside the two a rule may be in with: the
/// condition's code and the set, with nothing of the value interpolated.
const RULE_STATE_SET: &str = "INVALID_STATE: RuleState must be one of (ENABLED|DISABLED).";

#[tokio::test]
async fn a_rule_state_outside_its_set_is_refused_as_a_parameter_value() {
    let router = build_router();
    // The rows span how a value misses the set: a near miss of a value in it, a mis-cased one,
    // one the model's own length does not admit either, and one carrying a character the
    // model's pattern does not admit — each refused with the set rather than with the bound the
    // value happened to break.
    let rows: Vec<(&str, String)> = vec![
        ("a near miss of a value in the set", "ENABLE".to_string()),
        ("a mis-cased value in the set", "enabled".to_string()),
        ("one character more than the maximum", "D".repeat(33)),
        // The same reasoning as the rule-name table's: past the framework's own echo ceiling a
        // clause quotes an elided value, which is another issue's defect, so the row stays
        // inside it.
        ("far more characters than the maximum", "D".repeat(200)),
        ("a tab inside the value", "ENAB\tLED".to_string()),
        ("a value of one character", "E".to_string()),
    ];
    for (case, rule_state) in rows {
        let request = json!({
            "RuleName": "state-rule",
            "RuleDefinition": rule_definition(),
            "RuleState": rule_state,
        });
        let (status, headers, body) =
            call_in_query_mode(&router, "PutInsightRule", &request).await;
        assert_eq!(
            (status, error_type(&body).as_str()),
            (400, PARAMETER_VALUE_SHAPE_ID),
            "case {case:?}: expected HTTP 400 naming the parameter fault, got {status} {body}"
        );
        let reported = headers
            .get(QUERY_ERROR_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(
            reported, PARAMETER_VALUE_REPORT,
            "case {case:?}: expected the legacy report {PARAMETER_VALUE_REPORT:?}, got \
             {reported:?}"
        );
        let stated = error_message(&body);
        assert_eq!(
            stated, RULE_STATE_SET,
            "case {case:?}: expected the refusal to read {RULE_STATE_SET:?}, got {stated:?}"
        );
        let held = ok(&router, "DescribeInsightRules", &json!({})).await;
        assert_eq!(
            held["InsightRules"],
            json!([]),
            "case {case:?}: a refused write stores no rule, got {held}"
        );
    }

    // The other side of the same set: each value IN it is written and read back under it.
    for state in ["ENABLED", "DISABLED"] {
        ok(
            &router,
            "PutInsightRule",
            &json!({
                "RuleName": "state-rule",
                "RuleDefinition": rule_definition(),
                "RuleState": state,
            }),
        )
        .await;
        let described = ok(&router, "DescribeInsightRules", &json!({})).await;
        let held = described["InsightRules"]
            .as_array()
            .and_then(|rules| rules.first())
            .and_then(|rule| rule.get("State"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            held, state,
            "case {state:?}: expected the rule held in that state, got {described}"
        );
    }
}

/// One long value a clause quotes: the call carrying it, the member it sat at and the bound it
/// broke.
struct WholeValue {
    /// What this row varies, named in every assertion it makes.
    case: &'static str,
    operation: &'static str,
    request: Value,
    /// The member path the clause names, as the validating walk spells one.
    member: &'static str,
    /// The value the request carried, which the clause quotes in full.
    value: String,
    /// The modelled maximum that value broke.
    maximum: usize,
}

/// Every row: a value past its member's modelled maximum, on each of the operations and members
/// this service's own recordings carry one for — each value longer than the ceiling the
/// framework's own walk elides a value at, which is the whole point of the rule. The rows differ
/// along the operation, the member, the bound and the DEPTH of the clause: a reason a write
/// states, a description an alarm carries, and the alarm-rule expression that write is built on.
fn whole_value_rows() -> Vec<WholeValue> {
    let state_reason = "r".repeat(1_024);
    let description = "d".repeat(1_025);
    let rule = format!("ALARM(\"{}\")", "c".repeat(10_240));
    vec![
        WholeValue {
            case: "the reason a state switch states, one past its maximum",
            operation: "SetAlarmState",
            request: json!({
                "AlarmName": "an-alarm",
                "StateValue": "OK",
                "StateReason": state_reason.clone(),
            }),
            member: "stateReason",
            value: state_reason,
            maximum: 1_023,
        },
        WholeValue {
            case: "the description a composite alarm carries, one past its maximum",
            operation: "PutCompositeAlarm",
            request: json!({
                "AlarmName": "composite",
                "AlarmRule": "ALARM(\"child\")",
                "AlarmDescription": description.clone(),
            }),
            member: "alarmDescription",
            value: description,
            maximum: 1_024,
        },
        WholeValue {
            case: "the rule a composite alarm is evaluated by, past its maximum",
            operation: "PutCompositeAlarm",
            request: json!({"AlarmName": "composite", "AlarmRule": rule.clone()}),
            member: "alarmRule",
            value: rule,
            maximum: 10_240,
        },
    ]
}

#[tokio::test]
async fn a_clause_quotes_the_value_the_request_carried_in_full() {
    let router = build_router();
    for WholeValue {
        case,
        operation,
        request,
        member,
        value,
        maximum,
    } in whole_value_rows()
    {
        let (status, body) = call(&router, operation, &request).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected HTTP 400 ValidationException, got {status}"
        );
        let expected = format!(
            "1 validation error detected: {}Member must have length less than or equal to \
             {maximum}",
            clause_opening(&value, member)
        );
        let stated = error_message(&body);
        assert!(
            stated == expected,
            "case {case:?}: expected the whole {len}-character value quoted at {member:?} in a \
             {expected_len}-character message, got a {stated_len}-character one ending {tail:?}",
            len = value.chars().count(),
            expected_len = expected.chars().count(),
            stated_len = stated.chars().count(),
            tail = stated.chars().rev().take(90).collect::<String>(),
        );
    }
}

#[tokio::test]
async fn a_rule_name_inside_the_grammar_is_held_and_read_back() {
    // The other side of the same bound: the longest name the grammar admits, the shortest, and
    // one carrying each character its middle admits — each written and then read back through
    // `DescribeInsightRules`, so the refusals above are about the value and not about the write.
    let router = build_router();
    let longest = format!("rule-{}", "9".repeat(123));
    let legal: Vec<(&str, &str)> = vec![
        ("the longest name the grammar admits", longest.as_str()),
        ("the shortest name there is", "r1"),
        ("every character the middle admits", "a-b_c.d9Z"),
    ];
    for (case, name) in legal {
        ok(
            &router,
            "PutInsightRule",
            &json!({"RuleName": name, "RuleDefinition": rule_definition()}),
        )
        .await;
        let described = ok(&router, "DescribeInsightRules", &json!({})).await;
        let held: Vec<&str> = described["InsightRules"]
            .as_array()
            .map(|rules| {
                rules
                    .iter()
                    .filter_map(|rule| rule.get("Name").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        assert!(
            held.contains(&name),
            "case {case:?}: expected the rule held under {name:?}, got {described}"
        );
    }
}
