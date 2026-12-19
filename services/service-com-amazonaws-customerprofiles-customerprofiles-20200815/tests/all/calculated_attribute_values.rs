// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `BatchGetCalculatedAttributeForProfile`.
//!
//! The rule under test: a calculated attribute is a DEFINITION, not a stored number, so the
//! value a profile has for one is the definition's `Statistic` aggregated over that
//! profile's OWN ingested objects of the object type its `AttributeDetails` names, narrowed
//! by what the definition includes (`UseHistoricalData`) and by the conditions it states
//! (`Range`, `ObjectCount`, `Threshold`), by the objects its `Filter` admits, and by the
//! `ConditionOverrides` the request carries. A requested id the domain holds no profile for
//! is a per-item entry in `Errors` rather than a failure of the whole batch.
//!
//! The rule is asserted over a SET of inputs — every modelled `Statistic`, each condition
//! and filter shape, both sides of the historical-data choice, and ids the domain does and
//! does not hold — rather than for one recorded request. Every case goes through the real
//! router, so what is asserted is the wire behaviour a client sees. The HTTP plumbing and
//! the create helpers are this crate's one test harness, in
//! `tests/all/domain_profile_lifecycle.rs`.

use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

use crate::calculated_attribute_definitions::poll_until_status;
use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};
use crate::profile_objects::{ingest, put_object_type};

/// The profile object type every case aggregates an attribute of.
pub(crate) const OBJECT_TYPE: &str = "Orders";

/// The account of the profile most cases read, carried by exactly one profile so the
/// objects quoting it are tied to that profile.
pub(crate) const ACCOUNT_ONE: &str = "ACC-1";

/// The account of the second profile, which has one order of its own.
pub(crate) const ACCOUNT_TWO: &str = "ACC-2";

/// Milliseconds in one day — the unit a relative period is stated in (`Unit`/`RangeUnit`
/// declare `DAYS`), as the epoch milliseconds the orders carry their instant in.
const DAY_MILLIS: i64 = 24 * 60 * 60 * 1000;

/// Milliseconds in one hour. The orders are placed at hour offsets rather than at whole-day
/// ones, so no case asks whether an order placed exactly at a period's endpoint is inside
/// it: every order is well inside or well outside every period under test.
pub(crate) const HOUR_MILLIS: i64 = 60 * 60 * 1000;

/// A profile id the modelled `uuid` pattern (`^[a-f0-9]{32}$`) admits and no domain holds.
pub(crate) fn absent_profile_id() -> String {
    "f".repeat(32)
}

/// The current instant in epoch milliseconds, truncated to a whole second so an order's
/// instant is reported back as a whole number of seconds.
pub(crate) fn now_millis() -> i64 {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("an instant after the epoch")
        .as_millis();
    i64::try_from(millis / 1000).expect("an instant within range") * 1000
}

/// Define [`OBJECT_TYPE`] in a domain: the amount every case aggregates, the instant an
/// order was placed, the channel a filter selects on, the key identifying one order, and
/// the account tying an order to its profile.
pub(crate) async fn define_orders(emulator: &Emulator, domain: &str) {
    put_object_type(
        emulator,
        domain,
        OBJECT_TYPE,
        json!({
            "Description": "the orders a profile placed",
            "Fields": {
                "amount": { "ContentType": "NUMBER", "Source": "_source.amount" },
                "placedAt": { "ContentType": "STRING", "Source": "_source.placedAt" },
                "channel": { "ContentType": "STRING", "Source": "_source.channel" },
                "orderId": { "ContentType": "STRING", "Source": "_source.orderId" },
                "accountNumber": { "ContentType": "STRING", "Source": "_source.accountNumber" },
            },
            "Keys": {
                "_orderId": [{ "StandardIdentifiers": ["UNIQUE"], "FieldNames": ["orderId"] }],
                "_account": [{ "StandardIdentifiers": ["PROFILE"], "FieldNames": ["accountNumber"] }],
            },
        }),
    )
    .await;
}

/// One order, as the ingest is handed it.
pub(crate) fn order(
    order_id: &str,
    account: &str,
    amount: Value,
    placed_at: i64,
    channel: &str,
) -> Value {
    json!({
        "orderId": order_id,
        "accountNumber": account,
        "amount": amount,
        "placedAt": placed_at.to_string(),
        "channel": channel,
    })
}

/// `CreateCalculatedAttributeDefinition` over the wire, asserting it succeeded: the
/// aggregation, and whatever conditions and filter the case states.
pub(crate) async fn define_attribute(emulator: &Emulator, domain: &str, name: &str, body: Value) {
    let (status, created) = emulator
        .post(
            &format!("/domains/{domain}/calculated-attributes/{name}"),
            body.clone(),
        )
        .await;
    assert_eq!(
        status, 200,
        "defining {name:?} with {body:?}: expected 200, got {status} {created:?}"
    );
}

/// A definition body: the attribute aggregated, in the `{ObjectTypeName.AttributeName}` form
/// the model documents, and the statistic that aggregates it.
pub(crate) fn definition(statistic: &str) -> Value {
    json!({
        "AttributeDetails": {
            "Attributes": [{ "Name": "amount" }],
            "Expression": format!("{{{OBJECT_TYPE}.amount}}"),
        },
        "Statistic": statistic,
    })
}

/// A `Range` reading each order's own instant out of the object, over a period of `days`
/// (or, for `None`, over no period at all).
pub(crate) fn timestamp_range(days: Option<i32>) -> Value {
    let mut range = json!({
        "TimestampSource": format!("{{{OBJECT_TYPE}.placedAt}}"),
        "TimestampFormat": "EPOCHMILLI",
    });
    if let Some(days) = days {
        range["Value"] = json!(days);
        range["Unit"] = json!("DAYS");
    }
    range
}

/// `BatchGetCalculatedAttributeForProfile` over the wire:
/// `POST /domains/{DomainName}/calculated-attributes/{CalculatedAttributeName}/batch-get-for-profiles`.
async fn batch_get(emulator: &Emulator, domain: &str, name: &str, body: Value) -> (u16, Value) {
    emulator
        .post(
            &format!("/domains/{domain}/calculated-attributes/{name}/batch-get-for-profiles"),
            body,
        )
        .await
}

/// The `CalculatedAttributeValues` entry reported for one profile, or `None` when the
/// answer carries none for it.
fn entry_for(body: &Value, profile_id: &str) -> Option<Value> {
    body.get("CalculatedAttributeValues")
        .and_then(Value::as_array)
        .and_then(|values| {
            values
                .iter()
                .find(|entry| entry.get("ProfileId").and_then(Value::as_str) == Some(profile_id))
                .cloned()
        })
}

/// The `Value` reported for one profile, as text, or `None` when the entry carries none.
fn value_for(body: &Value, profile_id: &str) -> Option<String> {
    entry_for(body, profile_id)?
        .get("Value")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The `Errors` entries an answer carries, as (`Code`, `Message`, `ProfileId`) triples.
fn error_entries(body: &Value) -> Vec<(String, String, String)> {
    body.get("Errors")
        .and_then(Value::as_array)
        .map(|errors| {
            errors
                .iter()
                .map(|entry| {
                    let member = |name: &str| {
                        entry
                            .get(name)
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    };
                    (member("Code"), member("Message"), member("ProfileId"))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A domain holding [`OBJECT_TYPE`] and two profiles, answering their ids.
pub(crate) async fn domain_with_two_profiles(emulator: &Emulator, domain: &str) -> (String, String) {
    emulator.create_domain(domain, 90).await;
    define_orders(emulator, domain).await;
    let first = emulator
        .create_profile(domain, json!({ "AccountNumber": ACCOUNT_ONE }))
        .await;
    let second = emulator
        .create_profile(domain, json!({ "AccountNumber": ACCOUNT_TWO }))
        .await;
    (first, second)
}

/// RULE: each requested profile is answered with the aggregate of ITS OWN objects, for every
/// modelled `Statistic` — asserted over a table whose rows are the nine statistics, against
/// one profile holding three orders and one holding a single order of its own.
#[tokio::test]
async fn each_profile_is_answered_with_the_aggregate_of_its_own_objects() {
    let emulator = Emulator::new();
    let domain = "statdom";
    let (first, second) = domain_with_two_profiles(&emulator, domain).await;

    // (case, Statistic, the value the three-order profile must report, the value the
    // single-order profile must report)
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        ("the objects covered are counted", "COUNT", "3", "1"),
        ("the attribute is totalled", "SUM", "90", "7.5"),
        ("the smallest value it takes", "MINIMUM", "10", "7.5"),
        ("the largest value it takes", "MAXIMUM", "40", "7.5"),
        ("the mean over the objects", "AVERAGE", "30", "7.5"),
        ("the attribute of the first object", "FIRST_OCCURRENCE", "10", "7.5"),
        ("the attribute of the most recent object", "LAST_OCCURRENCE", "40", "7.5"),
        ("the value it takes most often", "MAX_OCCURRENCE", "40", "7.5"),
        (
            "each of the most recent values, most recent first",
            "RECENT_OCCURRENCES",
            r#"["40","40","10"]"#,
            r#"["7.5"]"#,
        ),
    ];

    // Every definition is created BEFORE the orders are ingested, so no case depends on the
    // historical data a definition did not ask for.
    for (_, statistic, _, _) in &rows {
        let mut body = definition(statistic);
        body["Conditions"] = json!({ "Range": timestamp_range(None) });
        define_attribute(&emulator, domain, statistic, body).await;
    }

    // The three orders of the first profile, placed on three different days and ingested in
    // an order that is NOT their order in time, so what orders the aggregation is each
    // order's own instant rather than when the domain happened to see it. The second
    // profile's single order is placed between them.
    let base = now_millis();
    let newest = base - HOUR_MILLIS;
    for object in [
        order("o-2", ACCOUNT_ONE, json!(40), base - 25 * HOUR_MILLIS, "web"),
        order("o-3", ACCOUNT_ONE, json!(40), newest, "web"),
        order("o-1", ACCOUNT_ONE, json!(10), base - 49 * HOUR_MILLIS, "store"),
        order("p-1", ACCOUNT_TWO, json!(7.5), base - 25 * HOUR_MILLIS, "web"),
    ] {
        ingest(&emulator, domain, OBJECT_TYPE, &object).await;
    }

    for (case, statistic, expected_first, expected_second) in rows {
        let (status, body) = batch_get(
            &emulator,
            domain,
            statistic,
            json!({ "ProfileIds": [first.clone(), second.clone()] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {body:?}"
        );
        assert_eq!(
            value_for(&body, &first).as_deref(),
            Some(expected_first),
            "case {case:?}: expected {expected_first:?} for the three-order profile, got {body:?}"
        );
        assert_eq!(
            value_for(&body, &second).as_deref(),
            Some(expected_second),
            "case {case:?}: expected {expected_second:?} for the single-order profile, \
             got {body:?}"
        );

        // The entry identifies the definition it answers for and reports the instant of the
        // newest object it covered, which is the instant that profile's own newest order
        // carries.
        let entry = entry_for(&body, &first).unwrap_or_default();
        assert_eq!(
            (
                entry.get("CalculatedAttributeName").and_then(Value::as_str),
                entry.get("DisplayName").and_then(Value::as_str),
                entry.get("IsDataPartial").and_then(Value::as_str),
                entry.get("LastObjectTimestamp").and_then(Value::as_f64),
            ),
            (
                Some(statistic),
                Some(statistic),
                Some("false"),
                Some((newest / 1000) as f64)
            ),
            "case {case:?}: expected the definition's identity, a complete reading and the \
             newest covered order's instant, got {entry:?}"
        );
    }
}

/// One condition case: the definition it stores, the overrides the request carries, and the
/// value the three-order profile must then report.
struct ConditionRow {
    case: &'static str,
    name: &'static str,
    statistic: &'static str,
    conditions: Value,
    filter: Option<Value>,
    overrides: Option<Value>,
    expected: Option<&'static str>,
}

/// RULE: the conditions and the filter narrow the objects the aggregate covers, and a
/// `ConditionOverrides` on the request replaces the definition's own period for that read.
#[tokio::test]
async fn the_conditions_narrow_the_objects_the_aggregate_covers() {
    let emulator = Emulator::new();
    let domain = "conddom";
    let (first, _) = domain_with_two_profiles(&emulator, domain).await;

    // One group selecting the orders placed through the web channel, which `Include` then
    // either keeps or drops.
    let web_group = json!({
        "Type": "ALL",
        "Dimensions": [{
            "Attributes": { "channel": { "DimensionType": "INCLUSIVE", "Values": ["web"] } },
        }],
    });

    let rows: Vec<ConditionRow> = vec![
        ConditionRow {
            case: "no conditions at all: every object of the profile",
            name: "No_Conditions",
            statistic: "SUM",
            conditions: Value::Null,
            filter: None,
            overrides: None,
            expected: Some("95"),
        },
        ConditionRow {
            case: "a timestamp source and no period: every object of the profile",
            name: "No_Period",
            statistic: "SUM",
            conditions: json!({ "Range": timestamp_range(None) }),
            filter: None,
            overrides: None,
            expected: Some("95"),
        },
        ConditionRow {
            case: "a five-day period: the orders placed within it",
            name: "Five_Days",
            statistic: "SUM",
            conditions: json!({ "Range": timestamp_range(Some(5)) }),
            filter: None,
            overrides: None,
            expected: Some("90"),
        },
        ConditionRow {
            case: "a one-day period: the one order placed within it, counted",
            name: "One_Day_Count",
            statistic: "COUNT",
            conditions: json!({ "Range": timestamp_range(Some(1)) }),
            filter: None,
            overrides: None,
            expected: Some("1"),
        },
        ConditionRow {
            case: "an object count: the most recent that many orders",
            name: "Two_Objects",
            statistic: "SUM",
            conditions: json!({ "Range": timestamp_range(None), "ObjectCount": 2 }),
            filter: None,
            overrides: None,
            expected: Some("80"),
        },
        ConditionRow {
            case: "a period and an object count: the most recent order of the period",
            name: "Period_And_Count",
            statistic: "SUM",
            conditions: json!({ "Range": timestamp_range(Some(5)), "ObjectCount": 1 }),
            filter: None,
            overrides: None,
            expected: Some("40"),
        },
        ConditionRow {
            case: "a value range stated instead of a value",
            name: "Value_Range",
            statistic: "SUM",
            conditions: json!({
                "Range": {
                    "TimestampSource": format!("{{{OBJECT_TYPE}.placedAt}}"),
                    "TimestampFormat": "EPOCHMILLI",
                    "ValueRange": { "Start": 3, "End": 1 },
                },
            }),
            filter: None,
            overrides: None,
            expected: Some("50"),
        },
        ConditionRow {
            case: "an override widening the definition's period",
            name: "Widened",
            statistic: "SUM",
            conditions: json!({ "Range": timestamp_range(Some(2)) }),
            filter: None,
            overrides: Some(json!({ "Range": { "Start": 30, "End": 0, "Unit": "DAYS" } })),
            expected: Some("95"),
        },
        ConditionRow {
            case: "an override narrowing it to the two most recent days",
            name: "Narrowed",
            statistic: "SUM",
            conditions: json!({ "Range": timestamp_range(Some(30)) }),
            filter: None,
            overrides: Some(json!({ "Range": { "Start": 2, "End": 0, "Unit": "DAYS" } })),
            expected: Some("80"),
        },
        ConditionRow {
            case: "a threshold the aggregate is above",
            name: "Above_Threshold",
            statistic: "SUM",
            conditions: json!({
                "Range": timestamp_range(None),
                "Threshold": { "Value": "50", "Operator": "GREATER_THAN" },
            }),
            filter: None,
            overrides: None,
            expected: Some("true"),
        },
        ConditionRow {
            case: "a threshold the aggregate is not above",
            name: "Below_Threshold",
            statistic: "SUM",
            conditions: json!({
                "Range": timestamp_range(None),
                "Threshold": { "Value": "100", "Operator": "GREATER_THAN" },
            }),
            filter: None,
            overrides: None,
            expected: Some("false"),
        },
        ConditionRow {
            case: "a filter including the orders of one channel",
            name: "Only_Web",
            statistic: "SUM",
            conditions: json!({ "Range": timestamp_range(None) }),
            filter: Some(json!({ "Include": "ALL", "Groups": [web_group.clone()] })),
            overrides: None,
            expected: Some("80"),
        },
        ConditionRow {
            case: "a filter excluding them",
            name: "Not_Web",
            statistic: "SUM",
            conditions: json!({ "Range": timestamp_range(None) }),
            filter: Some(json!({ "Include": "NONE", "Groups": [web_group.clone()] })),
            overrides: None,
            expected: Some("15"),
        },
        ConditionRow {
            case: "a filter no order of the profile satisfies",
            name: "No_Order_Matches",
            statistic: "SUM",
            conditions: json!({ "Range": timestamp_range(None) }),
            filter: Some(json!({
                "Include": "ALL",
                "Groups": [{
                    "Type": "ALL",
                    "Dimensions": [{
                        "Attributes": {
                            "channel": { "DimensionType": "INCLUSIVE", "Values": ["kiosk"] },
                        },
                    }],
                }],
            })),
            overrides: None,
            expected: None,
        },
    ];

    for row in &rows {
        let mut body = definition(row.statistic);
        if !row.conditions.is_null() {
            body["Conditions"] = row.conditions.clone();
        }
        if let Some(filter) = &row.filter {
            body["Filter"] = filter.clone();
        }
        define_attribute(&emulator, domain, row.name, body).await;
    }

    // Four orders of the one profile: one placed well outside every period under test, and
    // three placed on the three days before this reading.
    let base = now_millis();
    for object in [
        order("c-0", ACCOUNT_ONE, json!(5), base - 20 * DAY_MILLIS, "store"),
        order("c-1", ACCOUNT_ONE, json!(10), base - 49 * HOUR_MILLIS, "store"),
        order("c-2", ACCOUNT_ONE, json!(40), base - 25 * HOUR_MILLIS, "web"),
        order("c-3", ACCOUNT_ONE, json!(40), base - HOUR_MILLIS, "web"),
    ] {
        ingest(&emulator, domain, OBJECT_TYPE, &object).await;
    }

    for row in &rows {
        let case = row.case;
        let mut request = json!({ "ProfileIds": [first.clone()] });
        if let Some(overrides) = &row.overrides {
            request["ConditionOverrides"] = overrides.clone();
        }
        let (status, body) = batch_get(&emulator, domain, row.name, request.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 for {request:?}, got {status} {body:?}"
        );
        assert_eq!(
            value_for(&body, &first).as_deref(),
            row.expected,
            "case {case:?}: expected {:?}, got {body:?}",
            row.expected
        );
        // The overrides the answer was computed under are reported back as they were given.
        assert_eq!(
            body.get("ConditionOverrides").cloned(),
            row.overrides.clone(),
            "case {case:?}: expected the overrides to be echoed, got {body:?}"
        );
    }
}

/// One historical-data case: the choice the definition states, and what a profile whose
/// orders predate it must then report.
struct HistoryRow {
    case: &'static str,
    name: &'static str,
    /// `UseHistoricalData`, or `None` for a definition that states nothing about it.
    use_historical_data: Option<bool>,
    /// The `Value` the profile must report.
    expected: Option<&'static str>,
    /// Whether an instant is reported, which is whether any object was covered at all.
    reports_instant: bool,
}

/// RULE: data ingested before a definition existed is historical data, covered only by a
/// definition that asked for it — asserted over both sides of that choice, against the same
/// orders.
#[tokio::test]
async fn historical_data_is_covered_only_when_the_definition_asked_for_it() {
    let emulator = Emulator::new();
    let domain = "histdom";
    let (first, _) = domain_with_two_profiles(&emulator, domain).await;

    // The orders are ingested FIRST, so every definition created below is created over data
    // that already existed.
    let base = now_millis();
    for object in [
        order("h-1", ACCOUNT_ONE, json!(10), base - 25 * HOUR_MILLIS, "web"),
        order("h-2", ACCOUNT_ONE, json!(40), base - HOUR_MILLIS, "web"),
    ] {
        ingest(&emulator, domain, OBJECT_TYPE, &object).await;
    }

    let rows: Vec<HistoryRow> = vec![
        HistoryRow {
            case: "a definition that asked for historical data",
            name: "With_History",
            use_historical_data: Some(true),
            expected: Some("50"),
            reports_instant: true,
        },
        HistoryRow {
            case: "a definition that did not",
            name: "Without_History",
            use_historical_data: Some(false),
            expected: None,
            reports_instant: false,
        },
        HistoryRow {
            case: "a definition that said nothing about it",
            name: "Unstated_History",
            use_historical_data: None,
            expected: None,
            reports_instant: false,
        },
    ];

    for row in &rows {
        let (case, name) = (row.case, row.name);
        let mut body = definition("SUM");
        body["Conditions"] = json!({ "Range": timestamp_range(None) });
        if let Some(choice) = row.use_historical_data {
            body["UseHistoricalData"] = json!(choice);
        }
        define_attribute(&emulator, domain, name, body).await;

        // A definition that asked for historical data has that data indexed before it is
        // complete, so the read waits for the CONDITION the definition itself reports rather
        // than for a span.
        poll_until_status(&emulator, domain, name, "COMPLETED").await;

        let (status, answer) = batch_get(
            &emulator,
            domain,
            name,
            json!({ "ProfileIds": [first.clone()] }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {answer:?}"
        );
        assert_eq!(
            value_for(&answer, &first).as_deref(),
            row.expected,
            "case {case:?}: expected {:?}, got {answer:?}",
            row.expected
        );
        let entry = entry_for(&answer, &first).unwrap_or_default();
        assert_eq!(
            entry.get("LastObjectTimestamp").is_some(),
            row.reports_instant,
            "case {case:?}: expected an instant to be reported: {}, got {entry:?}",
            row.reports_instant
        );
        // A reading rests on complete data only when some object is covered: the two
        // definitions that cover none of the profile's orders report the partial reading an
        // aggregate over no data is.
        let expected_partial = if row.reports_instant { "false" } else { "true" };
        assert_eq!(
            entry.get("IsDataPartial").and_then(Value::as_str),
            Some(expected_partial),
            "case {case:?}: expected IsDataPartial {expected_partial:?}, got {entry:?}"
        );
    }
}

/// RULE: a requested id the domain holds no profile for is a per-item entry in `Errors`, and
/// a domain or a definition that is not stored is `ResourceNotFoundException` (404) with the
/// service's sentence for it.
#[tokio::test]
async fn absent_profiles_definitions_and_domains_are_reported_as_such() {
    let emulator = Emulator::new();
    let domain = "absentdom";
    let (first, _) = domain_with_two_profiles(&emulator, domain).await;
    let mut body = definition("COUNT");
    body["Conditions"] = json!({ "Range": timestamp_range(None) });
    define_attribute(&emulator, domain, "Order_Count", body).await;
    let absent = absent_profile_id();

    // A batch naming a held id twice and an id no profile has: one answer per DISTINCT held
    // id, in request order, and one error entry for the id nothing holds.
    let (status, answer) = batch_get(
        &emulator,
        domain,
        "Order_Count",
        json!({ "ProfileIds": [first.clone(), absent.clone(), first.clone()] }),
    )
    .await;
    assert_eq!(status, 200, "expected 200, got {status} {answer:?}");
    assert_eq!(
        answer
            .get("CalculatedAttributeValues")
            .and_then(Value::as_array)
            .map(Vec::len),
        Some(1),
        "expected one answer per distinct held id, got {answer:?}"
    );
    assert_eq!(
        error_entries(&answer),
        vec![(
            "404".to_string(),
            "Profile was not found in domain".to_string(),
            absent.clone(),
        )],
        "expected one per-item error for the id nothing holds, got {answer:?}"
    );

    // (case, the domain addressed, the definition addressed, the sentence the refusal states)
    let rows: Vec<(&str, &str, &str, String)> = vec![
        (
            "a definition the domain does not hold",
            domain,
            "Never_Defined",
            "Calculated attribute definition with name Never_Defined not found".to_string(),
        ),
        (
            "a domain nothing created",
            "nosuchdom",
            "Order_Count",
            "Domain nosuchdom is not found".to_string(),
        ),
    ];
    for (case, addressed, name, expected) in rows {
        let (status, refusal) = batch_get(
            &emulator,
            addressed,
            name,
            json!({ "ProfileIds": [first.clone()] }),
        )
        .await;
        assert_eq!(
            (status, error_code(&refusal), error_message(&refusal)),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?}: expected the not-found refusal, got {status} {refusal:?}"
        );
    }
}
