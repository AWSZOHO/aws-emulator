// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `GetCalculatedAttributeForProfile`.
//!
//! The rule under test: a calculated attribute is a DEFINITION, not a stored number, so the
//! value one profile has for one is the definition's `Statistic` aggregated over THAT
//! profile's own ingested objects of the object type its `AttributeDetails` names, narrowed
//! by the conditions the definition states (`Range`, `ObjectCount`, `Threshold`) as they
//! stand at the moment of the read. A domain, a definition or a profile the service does not
//! hold is refused with `ResourceNotFoundException` (404).
//!
//! The rule is asserted over a SET of inputs — every modelled `Statistic`, every modelled
//! threshold `Operator`, a definition whose conditions were edited between two reads, and ids
//! the domain does and does not hold — rather than for one recorded request. Every case goes
//! through the real router, so what is asserted is the wire behaviour a client sees. The HTTP
//! plumbing is this crate's one test harness, in `tests/all/domain_profile_lifecycle.rs`, and
//! the orders, profiles and definitions every calculated attribute VALUE is read from are the
//! one fixture the batch suite (`tests/all/calculated_attribute_values.rs`) already states, so
//! the single-profile and the batch readings cannot drift apart.

use serde_json::{json, Value};

use crate::calculated_attribute_definitions::poll_until_status;
use crate::calculated_attribute_values::{
    absent_profile_id, define_attribute, definition, domain_with_two_profiles, now_millis, order,
    timestamp_range, ACCOUNT_ONE, ACCOUNT_TWO, HOUR_MILLIS, OBJECT_TYPE,
};
use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};
use crate::profile_objects::ingest;

/// A definition reading each order's own instant out of the object over no bounded period, so
/// what orders the aggregation is the instant an order was placed rather than when the domain
/// happened to see it.
fn timestamped_definition(statistic: &str) -> Value {
    let mut body = definition(statistic);
    body["Conditions"] = json!({ "Range": timestamp_range(None) });
    body
}

/// `UpdateCalculatedAttributeDefinition` over the wire, asserting it succeeded:
/// `PUT /domains/{DomainName}/calculated-attributes/{CalculatedAttributeName}`.
async fn edit_attribute(emulator: &Emulator, domain: &str, name: &str, body: Value) {
    let (status, edited) = emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/calculated-attributes/{name}"),
            Some(body.clone()),
        )
        .await;
    assert_eq!(
        status, 200,
        "editing {name:?} with {body:?}: expected 200, got {status} {edited:?}"
    );
}

/// `DeleteCalculatedAttributeDefinition` over the wire, asserting it succeeded.
async fn delete_attribute(emulator: &Emulator, domain: &str, name: &str) {
    let (status, deleted) = emulator
        .send(
            "DELETE",
            &format!("/domains/{domain}/calculated-attributes/{name}"),
            None,
        )
        .await;
    assert_eq!(
        status, 200,
        "deleting {name:?}: expected 200, got {status} {deleted:?}"
    );
}

/// `GetCalculatedAttributeForProfile` over the wire:
/// `GET /domains/{DomainName}/profile/{ProfileId}/calculated-attributes/{CalculatedAttributeName}`.
async fn get_for_profile(
    emulator: &Emulator,
    domain: &str,
    profile_id: &str,
    name: &str,
) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/profile/{profile_id}/calculated-attributes/{name}"),
            None,
        )
        .await
}

/// The `Value` an answer reports, as text, or `None` when it carries none.
fn reported_value(body: &Value) -> Option<String> {
    body.get("Value").and_then(Value::as_str).map(str::to_string)
}

/// Ingest the orders every value case reads: three for the first profile, placed on three
/// different days and ingested in an order that is NOT their order in time, and one of the
/// second profile's own, placed between them. Answers the instant of the first profile's
/// newest order.
async fn ingest_orders(emulator: &Emulator, domain: &str) -> i64 {
    let base = now_millis();
    let newest = base - HOUR_MILLIS;
    for object in [
        order("o-2", ACCOUNT_ONE, json!(40), base - 25 * HOUR_MILLIS, "web"),
        order("o-3", ACCOUNT_ONE, json!(40), newest, "web"),
        order("o-1", ACCOUNT_ONE, json!(10), base - 49 * HOUR_MILLIS, "store"),
        order("p-1", ACCOUNT_TWO, json!(7.5), base - 25 * HOUR_MILLIS, "web"),
    ] {
        ingest(emulator, domain, OBJECT_TYPE, &object).await;
    }
    newest
}

/// RULE: one profile is answered with the aggregate of ITS OWN objects, for every modelled
/// `Statistic` — asserted over a table whose rows are the nine statistics, against one profile
/// holding three orders and one holding a single order of its own.
#[tokio::test]
async fn one_profile_is_answered_with_the_aggregate_of_its_own_objects() {
    let emulator = Emulator::new();
    let domain = "getstatdom";
    let (first, second) = domain_with_two_profiles(&emulator, domain).await;

    // (case, Statistic, the value the three-order profile must report, the value the
    // single-order profile must report). The statistics are `Statistic`'s own value set, which
    // `smithy_query(query="shape", shape="Statistic")` lists.
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        ("the objects covered are counted", "COUNT", "3", "1"),
        ("the attribute is totalled", "SUM", "90", "7.5"),
        ("the smallest value it takes", "MINIMUM", "10", "7.5"),
        ("the largest value it takes", "MAXIMUM", "40", "7.5"),
        ("the mean over the objects", "AVERAGE", "30", "7.5"),
        (
            "the attribute of the first object",
            "FIRST_OCCURRENCE",
            "10",
            "7.5",
        ),
        (
            "the attribute of the most recent object",
            "LAST_OCCURRENCE",
            "40",
            "7.5",
        ),
        (
            "the value it takes most often",
            "MAX_OCCURRENCE",
            "40",
            "7.5",
        ),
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
        define_attribute(&emulator, domain, statistic, timestamped_definition(statistic)).await;
    }
    let newest = ingest_orders(&emulator, domain).await;

    for (case, statistic, expected_first, expected_second) in rows {
        let (status, body) = get_for_profile(&emulator, domain, &first, statistic).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {body:?}"
        );
        assert_eq!(
            reported_value(&body).as_deref(),
            Some(expected_first),
            "case {case:?}: expected {expected_first:?} for the three-order profile, got {body:?}"
        );

        // The answer identifies the definition it was computed from and reports the instant of
        // the newest object it covered, which is the instant that profile's own newest order
        // carries.
        assert_eq!(
            (
                body.get("CalculatedAttributeName").and_then(Value::as_str),
                body.get("DisplayName").and_then(Value::as_str),
                body.get("IsDataPartial").and_then(Value::as_str),
                body.get("LastObjectTimestamp").and_then(Value::as_f64),
            ),
            (
                Some(statistic),
                Some(statistic),
                Some("false"),
                Some((newest / 1000) as f64)
            ),
            "case {case:?}: expected the definition's identity, a complete reading and the \
             newest covered order's instant, got {body:?}"
        );

        let (status, body) = get_for_profile(&emulator, domain, &second, statistic).await;
        assert_eq!(
            (status, reported_value(&body).as_deref()),
            (200, Some(expected_second)),
            "case {case:?}: expected {expected_second:?} for the single-order profile, \
             got {status} {body:?}"
        );
    }
}

/// RULE: the conditions a definition states narrow the objects one profile's aggregate covers,
/// and a `Threshold` reports whether that aggregate stands in the stated relation to its value
/// — read from the definition AS IT STANDS, so editing the conditions changes the next read.
#[tokio::test]
async fn the_conditions_in_force_at_the_read_decide_the_value() {
    let emulator = Emulator::new();
    let domain = "getconddom";
    let (first, _) = domain_with_two_profiles(&emulator, domain).await;

    // Every definition is created before the orders are ingested, so each covers all three
    // orders of the first profile unless its own conditions narrow them.
    let narrowing = "Narrowed";
    let mut body = timestamped_definition("SUM");
    body["Conditions"]["ObjectCount"] = json!(2);
    define_attribute(&emulator, domain, narrowing, body).await;

    // (case, Operator, the threshold value, the standing a total of 90 then has). The
    // operators are `Operator`'s own value set, which
    // `smithy_query(query="shape", shape="Operator")` lists.
    let thresholds: Vec<(&str, &str, &str, &str)> = vec![
        ("the total is above the bound", "GREATER_THAN", "50", "true"),
        ("the total is not above it", "GREATER_THAN", "90", "false"),
        ("the total is below the bound", "LESS_THAN", "100", "true"),
        ("the total is not below it", "LESS_THAN", "90", "false"),
        ("the total equals the bound", "EQUAL_TO", "90", "true"),
        (
            "the total differs from the bound",
            "NOT_EQUAL_TO",
            "50",
            "true",
        ),
        (
            "the total does not differ from it",
            "NOT_EQUAL_TO",
            "90",
            "false",
        ),
    ];
    for (_, operator, value, _) in &thresholds {
        let mut body = timestamped_definition("SUM");
        body["Conditions"]["Threshold"] = json!({ "Operator": operator, "Value": value });
        define_attribute(&emulator, domain, &threshold_name(operator, value), body).await;
    }

    ingest_orders(&emulator, domain).await;

    // `ObjectCount` keeps the most recent that many objects, so the total covers the two
    // newest orders rather than all three.
    let (status, body) = get_for_profile(&emulator, domain, &first, narrowing).await;
    assert_eq!(
        (status, reported_value(&body).as_deref()),
        (200, Some("80")),
        "expected the total of the two most recent orders, got {status} {body:?}"
    );

    for (case, operator, value, expected) in &thresholds {
        let name = threshold_name(operator, value);
        let (status, body) = get_for_profile(&emulator, domain, &first, &name).await;
        assert_eq!(
            (status, reported_value(&body).as_deref()),
            (200, Some(*expected)),
            "case {case:?}: expected the standing {expected:?}, got {status} {body:?}"
        );
    }

    // The same definition, edited: the threshold the read applies is the one stored NOW, so a
    // bound a profile's total no longer clears flips the standing the next read reports.
    let flipped = threshold_name("GREATER_THAN", "50");
    edit_attribute(
        &emulator,
        domain,
        &flipped,
        json!({
            "Conditions": {
                "Range": timestamp_range(None),
                "Threshold": { "Operator": "GREATER_THAN", "Value": "200" },
            },
        }),
    )
    .await;
    let (status, body) = get_for_profile(&emulator, domain, &first, &flipped).await;
    assert_eq!(
        (status, reported_value(&body).as_deref()),
        (200, Some("false")),
        "expected the edited threshold to flip the standing, got {status} {body:?}"
    );
}

/// The definition name one threshold case stores its definition under: a name the modelled
/// `^[a-zA-Z_][a-zA-Z_0-9-]*$` pattern admits.
fn threshold_name(operator: &str, value: &str) -> String {
    format!("{operator}_{value}")
}

/// RULE: a profile whose covered objects the aggregation says nothing about is answered with
/// no `Value` and no `LastObjectTimestamp` at all, rather than with a fabricated one — and a
/// definition that asked for historical data covers the objects ingested before it, once its
/// indexing is done.
#[tokio::test]
async fn a_profile_with_no_covered_object_is_answered_without_a_value() {
    let emulator = Emulator::new();
    let domain = "getemptydom";
    let (first, second) = domain_with_two_profiles(&emulator, domain).await;

    // The orders are ingested FIRST, so a definition created after them covers them only when
    // it asked for historical data.
    ingest_orders(&emulator, domain).await;
    for (name, use_historical) in [("Fresh", false), ("Historical", true)] {
        let mut body = timestamped_definition("SUM");
        body["UseHistoricalData"] = json!(use_historical);
        define_attribute(&emulator, domain, name, body).await;
    }

    // A definition that covers none of the profile's objects: the total of nothing is nothing,
    // so no value and no covered instant are reported.
    let (status, body) = get_for_profile(&emulator, domain, &first, "Fresh").await;
    assert_eq!(
        (
            status,
            reported_value(&body),
            body.get("LastObjectTimestamp").cloned(),
        ),
        (200, None, None),
        "expected no value for a definition covering none of the profile's objects, \
         got {status} {body:?}"
    );

    // The definition that asked for historical data covers them, once the indexing the create
    // owes has run; the read waits for the CONDITION the definition itself reports.
    poll_until_status(&emulator, domain, "Historical", "COMPLETED").await;
    for (case, profile_id, expected) in [
        ("the three-order profile", &first, "90"),
        ("the single-order profile", &second, "7.5"),
    ] {
        let (status, body) = get_for_profile(&emulator, domain, profile_id, "Historical").await;
        assert_eq!(
            (
                status,
                reported_value(&body).as_deref(),
                body.get("IsDataPartial").and_then(Value::as_str),
            ),
            (200, Some(expected), Some("false")),
            "case {case:?}: expected the historical total and a complete reading, \
             got {status} {body:?}"
        );
    }
}

/// RULE: a domain, a calculated attribute definition or a profile the service does not hold is
/// refused with `ResourceNotFoundException` (404) and the service's sentence for it — a
/// definition that was deleted is one it does not hold.
#[tokio::test]
async fn absent_domains_definitions_and_profiles_are_refused_as_not_found() {
    let emulator = Emulator::new();
    let domain = "getabsentdom";
    let (first, _) = domain_with_two_profiles(&emulator, domain).await;
    define_attribute(
        &emulator,
        domain,
        "Order_Count",
        timestamped_definition("COUNT"),
    )
    .await;
    define_attribute(
        &emulator,
        domain,
        "Deleted_Count",
        timestamped_definition("COUNT"),
    )
    .await;
    delete_attribute(&emulator, domain, "Deleted_Count").await;
    let absent = absent_profile_id();

    // (case, the domain addressed, the profile addressed, the definition addressed, the
    // sentence the refusal states)
    let rows: Vec<(&str, &str, &str, &str, String)> = vec![
        (
            "a domain nothing created",
            "nosuchdom",
            first.as_str(),
            "Order_Count",
            "Domain nosuchdom is not found".to_string(),
        ),
        (
            "a definition the domain never held",
            domain,
            first.as_str(),
            "Never_Defined",
            "Calculated attribute definition with name Never_Defined not found".to_string(),
        ),
        (
            "a definition the domain no longer holds",
            domain,
            first.as_str(),
            "Deleted_Count",
            "Calculated attribute definition with name Deleted_Count not found".to_string(),
        ),
        (
            "an id the domain holds no profile for",
            domain,
            absent.as_str(),
            "Order_Count",
            format!("Profile with profileId {absent} is not found in the domain"),
        ),
    ];
    for (case, addressed, profile_id, name, expected) in rows {
        let (status, refusal) = get_for_profile(&emulator, addressed, profile_id, name).await;
        assert_eq!(
            (status, error_code(&refusal), error_message(&refusal)),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?}: expected the not-found refusal, got {status} {refusal:?}"
        );
    }

    // The held definition and the held profile still answer, so the refusals above are about
    // what the request addressed rather than about the operation failing wholesale.
    let (status, body) = get_for_profile(&emulator, domain, &first, "Order_Count").await;
    assert_eq!(
        (status, reported_value(&body).as_deref()),
        (200, Some("0")),
        "expected the held definition to answer, got {status} {body:?}"
    );
}
