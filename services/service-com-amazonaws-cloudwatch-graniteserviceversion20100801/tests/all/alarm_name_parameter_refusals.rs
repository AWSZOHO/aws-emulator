// SPDX-License-Identifier: CC0-1.0

//! How this service refuses what a request's ALARM-NAME parameter broke, and what a request that
//! names ONE SOURCE ACCOUNT breaks.
//!
//! Two rules, each pinned by its own test below.
//!
//! 1. **CloudWatch judges the names a call names the alarms it acts on by itself, and states what
//!    is wrong with them in fixed sentences of its own — one for a name longer than an alarm's
//!    name may be, and one for a request naming more alarms than a call may act on — carrying the
//!    bound and nothing of the request.** Neither echoes a name, so a client that classifies a bad
//!    alarm name by the message matches it, and a batch one entry over the cap does not come back
//!    with the whole request list inside the message. The CLASS stays the request-validation
//!    layer's, which is what `request_refusal_classes` pins beside the collections this service
//!    does not word itself.
//!
//!    The bounds are the model's: an alarm name is `AlarmName`, `@length 1..255`, and the list an
//!    operation names its alarms by is `AlarmNames`, `@length 0..100`, whose elements target that
//!    same shape (`smithy_query(query="shape",shape="AlarmNames,AlarmName")`). The rows span what
//!    the rule generalises over: which operation carried the parameter, whether the name arrived
//!    as a member of its own or as an element of the list, how far past the bound the request went,
//!    and — for the cap — a list of names that exist beside one of names that do not.
//!
//!    An alarm name inside a request STRUCTURE is NOT one of those names: the alarms a mute rule
//!    targets are part of the rule it configures and are typed by a shape of their own
//!    (`MuteTargetAlarmNameList`, whose member targets `Name`,
//!    `smithy_query(query="shape",shape="MuteTargets,MuteTargetAlarmNameList")`), so such a value
//!    keeps the constraint clause the request-validation layer writes — stated at the COLLECTION
//!    member with the element shape's whole requirement set, which is the second test here.
//!
//! 2. **A request naming one SOURCE ACCOUNT to read metrics from is refused when the account id
//!    it names is longer than an account id may be, as the parameter VALUE it is.** An AWS account
//!    id is twelve digits and CloudWatch accepts up to twenty characters for one, whatever the
//!    shape the member targets admits (`AccountId`, `@length 1..255`,
//!    `smithy_query(query="shape",shape="AccountId")`) — so a value of twenty characters is served
//!    and the first one past that is refused, with the parameter-value fault the listing models
//!    (`InvalidParameterValueException`, its only client error,
//!    `smithy_query(query="operation",operation="ListMetrics")`) naming the parameter and the
//!    length it has to stay under.

use serde_json::{json, Value};

use crate::harness::{
    build_router, call, call_in_query_mode, error_message, error_type, metric_alarm_request, ok,
};

/// The header a query-compatible client reads the legacy error code and the fault side in.
const QUERY_ERROR_HEADER: &str = "x-amzn-query-error";

/// The shape id the body names the request-validation class under, and that class's legacy query
/// report.
const VALIDATION_SHAPE_ID: &str = "com.amazon.coral.validate#ValidationException";
const VALIDATION_REPORT: &str = "ValidationError;Sender";

/// The same two for this service's parameter-VALUE fault, which the metric listing's model
/// declares.
const PARAMETER_VALUE_SHAPE_ID: &str = "com.amazon.coral.service#InvalidParameterValueException";
const PARAMETER_VALUE_REPORT: &str = "InvalidParameterValue;Sender";

/// The longest alarm name there is: `AlarmName`'s modelled maximum.
const ALARM_NAME_MAX: usize = 255;

/// How many alarms one call may name: `AlarmNames`' modelled maximum.
const ALARM_NAMES_MAX: usize = 100;

/// The longest account id a request may name an account by — twenty characters, with the first
/// length refused one past it.
const ACCOUNT_ID_MAX: usize = 20;

/// The namespace the account-scoped rows publish into, so a listing narrowed to it reports the
/// metric those rows published and nothing else this emulator holds.
const METRIC_NAMESPACE: &str = "Custom/Accounts";

/// The sentence CloudWatch refuses an over-long alarm name with.
fn alarm_name_too_long() -> String {
    format!("Each alarm name must be at most {ALARM_NAME_MAX} characters long")
}

/// The sentence it refuses a request naming too many alarms with.
fn too_many_alarms() -> String {
    format!("The number of alarms must be smaller or equal to {ALARM_NAMES_MAX}")
}

/// `count` alarm names, as a caller acting on that many sends them.
fn alarm_names(count: usize) -> Vec<String> {
    (0..count).map(|index| format!("alarm-{index}")).collect()
}

/// A name of `length` characters that reads as one a caller would send.
fn name_of(prefix: &str, length: usize) -> String {
    let mut name = prefix.to_string();
    name.truncate(length);
    while name.chars().count() < length {
        name.push('n');
    }
    name
}

/// One refused call: what it varies, the call, and the sentence the answer owes.
struct Row {
    /// What this row varies, named in every assertion it makes.
    case: String,
    operation: &'static str,
    request: Value,
    expected: String,
}

/// Every row: each operation that names alarms by that parameter, over each of the two bounds.
fn rows() -> Vec<Row> {
    let mut rows = Vec::new();

    // A name past the one length an alarm's name may carry, as a member of its own and as an
    // element of the list, at one character past the bound and far past it.
    for past in [1, 300] {
        let length = ALARM_NAME_MAX + past;
        let scalar: Vec<(&str, Value)> = vec![
            (
                "DescribeAlarmContributors",
                json!({"AlarmName": name_of("contributors-of-", length)}),
            ),
            (
                "DescribeAlarmHistory",
                json!({"AlarmName": name_of("history-of-", length)}),
            ),
            (
                "DescribeAlarms",
                json!({"ChildrenOfAlarmName": name_of("children-of-", length)}),
            ),
        ];
        for (operation, request) in scalar {
            rows.push(Row {
                case: format!("{operation}, one name {past} past the maximum"),
                operation,
                request,
                expected: alarm_name_too_long(),
            });
        }
        for operation in ["DeleteAlarms", "DisableAlarmActions", "EnableAlarmActions"] {
            rows.push(Row {
                case: format!("{operation}, a listed name {past} past the maximum"),
                operation,
                request: json!({
                    "AlarmNames": ["a-name-that-fits", name_of("listed-", length)],
                }),
                expected: alarm_name_too_long(),
            });
        }
    }

    // More alarms than one call may act on, at one past the cap and well past it, on each
    // operation that names its alarms that way.
    for past in [1, 50] {
        for operation in [
            "DeleteAlarms",
            "DisableAlarmActions",
            "EnableAlarmActions",
            "DescribeAlarms",
        ] {
            rows.push(Row {
                case: format!("{operation}, {past} alarm(s) past the cap"),
                operation,
                request: json!({"AlarmNames": alarm_names(ALARM_NAMES_MAX + past)}),
                expected: too_many_alarms(),
            });
        }
    }
    rows
}

#[tokio::test]
async fn what_an_alarm_name_parameter_broke_is_refused_with_cloudwatch_s_own_sentence() {
    let router = build_router();

    // The names the over-cap rows list are names that do not exist. One row names a batch whose
    // first names DO: a batch over the cap is refused for its SIZE, so what the names resolve to
    // cannot matter.
    const STORED: usize = 5;
    let mut rows = rows();
    for index in 0..STORED {
        ok(
            &router,
            "PutMetricAlarm",
            &metric_alarm_request(&format!("alarm-{index}")),
        )
        .await;
    }
    rows.push(Row {
        case: "a delete over the cap whose first names name stored alarms".to_string(),
        operation: "DeleteAlarms",
        request: json!({"AlarmNames": alarm_names(ALARM_NAMES_MAX + 1)}),
        expected: too_many_alarms(),
    });

    for Row {
        case,
        operation,
        request,
        expected,
    } in rows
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
        assert!(
            !stated.contains("alarm-0") && !stated.contains("listed-"),
            "case {case:?}: the refusal must echo nothing of the request, got {stated:?}"
        );
    }

    // The other side of both bounds: a name OF the maximum, in a list OF the cap, is read rather
    // than refused — the stored alarms among those names come back.
    let longest = name_of("at-the-maximum-", ALARM_NAME_MAX);
    let mut named = alarm_names(ALARM_NAMES_MAX - 1);
    named.push(longest);
    let listed = ok(&router, "DescribeAlarms", &json!({"AlarmNames": named})).await;
    let reported = listed
        .get("MetricAlarms")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or_default();
    assert_eq!(
        reported, STORED,
        "case \"a read at both maxima\": expected the stored alarms among those names, got {listed}"
    );
}

#[tokio::test]
async fn an_alarm_name_inside_a_structure_keeps_the_constraint_clause() {
    let router = build_router();

    // A mute rule's targets are not the names a call acts on: a value past the element shape's
    // maximum is stated at the COLLECTION member, quoting the collection the request carried and
    // naming every requirement that position has to satisfy.
    let long_target = name_of("mute-target-", ALARM_NAME_MAX + 1);
    let rows: [(&str, Vec<String>); 2] = [
        ("one over-long target", vec![long_target.clone()]),
        (
            "an over-long target beside one that fits",
            vec!["a-name-that-fits".to_string(), long_target.clone()],
        ),
    ];
    for (case, targets) in rows {
        let (status, body) = call(
            &router,
            "PutAlarmMuteRule",
            &json!({
                "Name": "targets-a-long-name",
                "Rule": {"Schedule": {"Expression": "cron(0 2 * * *)", "Duration": "PT1H"}},
                "MuteTargets": {"AlarmNames": targets},
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {body}"
        );
        let expected = format!(
            "1 validation error detected: Value '[{}]' at 'muteTargets.alarmNames' failed to \
             satisfy constraint: Member must satisfy constraint: [Member must have length less \
             than or equal to {ALARM_NAME_MAX}, Member must have length greater than or equal to \
             1, Member must not be null]",
            targets.join(", ")
        );
        let stated = error_message(&body);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn a_source_account_longer_than_an_account_id_is_refused_as_a_parameter_value() {
    let router = build_router();
    let expected = format!(
        "The parameter OwningAccount must be shorter than {} characters.",
        ACCOUNT_ID_MAX + 1
    );

    // The rows differ along how far past the bound the value goes and what it is made of: the
    // length is what the parameter is judged on, not the characters.
    let rows: [(&str, String); 3] = [
        (
            "one character past the bound",
            "0".repeat(ACCOUNT_ID_MAX + 1),
        ),
        (
            "far past the bound",
            "0".repeat(ACCOUNT_ID_MAX * 4),
        ),
        (
            "an account id with text appended",
            format!("000000000000{}", "-linked".repeat(2)),
        ),
    ];
    for (case, account) in rows {
        let (status, headers, body) = call_in_query_mode(
            &router,
            "ListMetrics",
            &json!({"IncludeLinkedAccounts": true, "OwningAccount": account}),
        )
        .await;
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
        let stated = error_message(&body);
        assert_eq!(
            stated, expected,
            "case {case:?}: expected {expected:?}, got {stated:?}"
        );
    }
}

#[tokio::test]
async fn a_source_account_at_the_bound_is_served_and_reports_the_owner_of_each_metric() {
    let router = build_router();
    let account = ::engine::emulator_account_id().to_string();

    ok(
        &router,
        "PutMetricData",
        &json!({
            "Namespace": METRIC_NAMESPACE,
            "MetricData": [{"MetricName": "Served", "Value": 1.0}],
        }),
    )
    .await;

    // A value OF the maximum is served, which is what makes the refusals above about the
    // character past it: it names no account this endpoint holds metrics for, so the listing is
    // empty, and the owners it reports are one per metric returned — none.
    let listed = ok(
        &router,
        "ListMetrics",
        &json!({
            "Namespace": METRIC_NAMESPACE,
            "IncludeLinkedAccounts": true,
            "OwningAccount": "0".repeat(ACCOUNT_ID_MAX),
        }),
    )
    .await;
    assert_eq!(
        listed.get("Metrics").and_then(Value::as_array).map(Vec::len),
        Some(0),
        "case \"an account id at the bound\": a source account this endpoint holds no metrics for \
         must match nothing, got {listed}"
    );
    assert_eq!(
        listed
            .get("OwningAccounts")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(0),
        "case \"an account id at the bound\": the owners reported are one per metric returned, \
         got {listed}"
    );

    // The caller's OWN account is a source account this endpoint does hold metrics for, and each
    // metric it reports is reported with the account that owns it.
    let listed = ok(
        &router,
        "ListMetrics",
        &json!({
            "Namespace": METRIC_NAMESPACE,
            "IncludeLinkedAccounts": true,
            "OwningAccount": account,
        }),
    )
    .await;
    let metrics = listed
        .get("Metrics")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        metrics.len(),
        1,
        "case \"the caller's own account\": expected the published metric, got {listed}"
    );
    let owners: Vec<&str> = listed
        .get("OwningAccounts")
        .and_then(Value::as_array)
        .map(|owners| owners.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    assert_eq!(
        owners,
        vec![account.as_str(); metrics.len()],
        "case \"the caller's own account\": expected one owner per metric, got {listed}"
    );

    // A caller that did not ask for linked accounts is answered without the member at all.
    let listed = ok(
        &router,
        "ListMetrics",
        &json!({"Namespace": METRIC_NAMESPACE}),
    )
    .await;
    assert!(
        listed.get("OwningAccounts").is_none(),
        "case \"a listing that did not ask for linked accounts\": expected no OwningAccounts \
         member, got {listed}"
    );
}
