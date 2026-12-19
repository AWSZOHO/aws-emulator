// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the completeness flag a calculated attribute reading reports.
//!
//! The rule under test: `IsDataPartial` says whether a reading rests on COMPLETE data, so it
//! is `"true"` whenever the aggregate is not backed by the whole of the data the definition
//! configures — the definition's historical data is still being indexed, or no object of the
//! profile is covered at all — and `"false"` only when the reading is indexed AND some object
//! of the profile underpins it. An empty aggregate (a count of none, or no value at all) is
//! therefore reported as the partial reading it is, never as an authoritative answer.
//!
//! The rule is asserted over a SET of inputs rather than for one request: the rows differ in
//! WHY no object is covered (none ingested at all, every object outside the definition's
//! period, every object predating a definition that did not ask for historical data, the
//! objects belonging to another profile) and in which `Statistic` aggregates them, and both
//! projections of a value — the single-profile read and the batch read — are asserted to
//! agree. Every case goes through the real router, so what is asserted is the wire behaviour
//! a client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`, and the orders and definitions are the fixture
//! `tests/all/calculated_attribute_values.rs` already states.

use serde_json::{json, Value};

use crate::calculated_attribute_definitions::get as get_definition;
use crate::calculated_attribute_values::{
    define_attribute, definition, domain_with_two_profiles, now_millis, order, timestamp_range,
    ACCOUNT_ONE, HOUR_MILLIS, OBJECT_TYPE,
};
use crate::domain_profile_lifecycle::Emulator;
use crate::profile_objects::ingest;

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

/// The `IsDataPartial` an answer reports, or `None` when it carries none.
fn partial_flag(body: &Value) -> Option<&str> {
    body.get("IsDataPartial").and_then(Value::as_str)
}

/// The `CalculatedAttributeValues` entry the batch read reports for one profile.
fn batch_entry(emulator_answer: &Value, profile_id: &str) -> Value {
    emulator_answer
        .get("CalculatedAttributeValues")
        .and_then(Value::as_array)
        .and_then(|values| {
            values
                .iter()
                .find(|entry| entry.get("ProfileId").and_then(Value::as_str) == Some(profile_id))
                .cloned()
        })
        .unwrap_or_default()
}

/// One completeness case: the definition it stores and what the read must then report.
struct Row {
    case: &'static str,
    /// The definition's name, which the modelled `^[a-zA-Z_][a-zA-Z_0-9-]*$` pattern admits.
    name: &'static str,
    /// `Statistic`, one of the values `smithy_query(query="shape", shape="Statistic")` lists.
    statistic: &'static str,
    /// `Conditions`, or `Value::Null` for a definition stating none.
    conditions: Value,
    /// `UseHistoricalData`, or `None` for a definition stating nothing about it.
    use_historical_data: Option<bool>,
    /// Whether the read is asked for the profile holding the orders, or for the one holding
    /// none of this object type.
    reads_the_profile_with_orders: bool,
    /// The `Value` the read must report, or `None` for an aggregation that says nothing.
    expected_value: Option<&'static str>,
    /// The `IsDataPartial` the read must report.
    expected_partial: &'static str,
}

/// RULE: a reading rests on complete data only when some object of the profile is covered —
/// asserted over a table whose rows differ in why nothing is covered and in which statistic
/// aggregates, with the covered rows as the controls.
#[tokio::test]
async fn a_reading_backed_by_no_object_is_reported_as_partial() {
    let emulator = Emulator::new();
    let domain = "partialdom";
    let (with_orders, without_orders) = domain_with_two_profiles(&emulator, domain).await;

    let rows: Vec<Row> = vec![
        Row {
            case: "a count over a profile whose orders are covered",
            name: "Covered_Count",
            statistic: "COUNT",
            conditions: json!({ "Range": timestamp_range(None) }),
            use_historical_data: None,
            reads_the_profile_with_orders: true,
            expected_value: Some("2"),
            expected_partial: "false",
        },
        Row {
            case: "a total over a profile whose orders are covered",
            name: "Covered_Sum",
            statistic: "SUM",
            conditions: json!({ "Range": timestamp_range(None) }),
            use_historical_data: None,
            reads_the_profile_with_orders: true,
            expected_value: Some("50"),
            expected_partial: "false",
        },
        Row {
            case: "a count for a profile that ingested no object of the type",
            name: "Objectless_Count",
            statistic: "COUNT",
            conditions: json!({ "Range": timestamp_range(None) }),
            use_historical_data: None,
            reads_the_profile_with_orders: false,
            // The count of no object is a count of none, which is the one aggregate an
            // empty set has — and it rests on no data at all.
            expected_value: Some("0"),
            expected_partial: "true",
        },
        Row {
            case: "a total for a profile that ingested no object of the type",
            name: "Objectless_Sum",
            statistic: "SUM",
            conditions: json!({ "Range": timestamp_range(None) }),
            use_historical_data: None,
            reads_the_profile_with_orders: false,
            expected_value: None,
            expected_partial: "true",
        },
        Row {
            case: "the most recent value for a profile that ingested no object of the type",
            name: "Objectless_Last",
            statistic: "LAST_OCCURRENCE",
            conditions: Value::Null,
            use_historical_data: None,
            reads_the_profile_with_orders: false,
            expected_value: None,
            expected_partial: "true",
        },
        Row {
            case: "every order of the profile falls outside the definition's period",
            name: "Outside_The_Period",
            statistic: "COUNT",
            conditions: json!({ "Range": timestamp_range(Some(1)) }),
            use_historical_data: None,
            reads_the_profile_with_orders: true,
            expected_value: Some("0"),
            expected_partial: "true",
        },
        Row {
            case: "a definition stating a threshold over no covered object",
            name: "Threshold_Over_Nothing",
            statistic: "SUM",
            conditions: json!({
                "Range": timestamp_range(Some(1)),
                "Threshold": { "Operator": "GREATER_THAN", "Value": "1" },
            }),
            use_historical_data: None,
            reads_the_profile_with_orders: true,
            expected_value: None,
            expected_partial: "true",
        },
    ];

    // Every definition above is created BEFORE the orders are ingested, so the only row that
    // turns on historical data is the one created after them, below.
    for row in &rows {
        let mut body = definition(row.statistic);
        if !row.conditions.is_null() {
            body["Conditions"] = row.conditions.clone();
        }
        if let Some(choice) = row.use_historical_data {
            body["UseHistoricalData"] = json!(choice);
        }
        define_attribute(&emulator, domain, row.name, body).await;
    }

    // Two orders for the first profile, placed hours rather than days ago, so each is well
    // inside the unbounded period and well outside the one-day one.
    let base = now_millis();
    for object in [
        order("q-1", ACCOUNT_ONE, json!(10), base - 49 * HOUR_MILLIS, "web"),
        order("q-2", ACCOUNT_ONE, json!(40), base - 25 * HOUR_MILLIS, "web"),
    ] {
        ingest(&emulator, domain, OBJECT_TYPE, &object).await;
    }

    for row in &rows {
        let case = row.case;
        let profile_id = if row.reads_the_profile_with_orders {
            &with_orders
        } else {
            &without_orders
        };
        let (status, body) = get_for_profile(&emulator, domain, profile_id, row.name).await;
        let reported = body.get("Value").and_then(Value::as_str);
        assert_eq!(
            (status, reported, partial_flag(&body)),
            (200, row.expected_value, Some(row.expected_partial)),
            "case {case:?}: expected 200 with Value {:?} and IsDataPartial {:?}, got \
             {status} {body:?}",
            row.expected_value,
            row.expected_partial
        );

        // The batch projection of the same reading answers the same way, so the two cannot
        // drift apart.
        let (status, answer) = emulator
            .post(
                &format!(
                    "/domains/{domain}/calculated-attributes/{}/batch-get-for-profiles",
                    row.name
                ),
                json!({ "ProfileIds": [profile_id.clone()] }),
            )
            .await;
        let entry = batch_entry(&answer, profile_id);
        assert_eq!(
            (status, partial_flag(&entry)),
            (200, Some(row.expected_partial)),
            "case {case:?}: expected the batch reading to report IsDataPartial {:?} too, got \
             {status} {answer:?}",
            row.expected_partial
        );
    }
}

/// RULE: data a definition did not ask for is not behind its reading either — a definition
/// created over orders it does not include covers none of them, so its reading is partial,
/// while the one that asked for historical data reports a complete reading once its indexing
/// is done.
#[tokio::test]
async fn historical_data_a_definition_excludes_leaves_its_reading_partial() {
    let emulator = Emulator::new();
    let domain = "partialhistdom";
    let (with_orders, _) = domain_with_two_profiles(&emulator, domain).await;

    // The orders are ingested FIRST, so every definition below is created over data that
    // already existed.
    let base = now_millis();
    for object in [
        order("r-1", ACCOUNT_ONE, json!(10), base - 25 * HOUR_MILLIS, "web"),
        order("r-2", ACCOUNT_ONE, json!(40), base - HOUR_MILLIS, "web"),
    ] {
        ingest(&emulator, domain, OBJECT_TYPE, &object).await;
    }

    // (case, the definition's name, UseHistoricalData)
    let excluding: Vec<(&str, &str, Option<bool>)> = vec![
        ("a definition that refused historical data", "No_History", Some(false)),
        ("a definition that said nothing about it", "Unstated", None),
    ];
    for (_, name, choice) in &excluding {
        let mut body = definition("SUM");
        body["Conditions"] = json!({ "Range": timestamp_range(None) });
        if let Some(choice) = choice {
            body["UseHistoricalData"] = json!(choice);
        }
        define_attribute(&emulator, domain, name, body).await;
    }
    for (case, name, _) in &excluding {
        let (status, body) = get_for_profile(&emulator, domain, &with_orders, name).await;
        assert_eq!(
            (status, body.get("Value").cloned(), partial_flag(&body)),
            (200, None, Some("true")),
            "case {case:?}: expected a reading over no included object to be partial, got \
             {status} {body:?}"
        );
    }

    // A definition that DID ask for historical data has that data indexed before the reading
    // is complete. The value is read FIRST and the definition's own `Status` after it: the
    // indexing only ever moves from under way to done, so a `Status` still reported as
    // `PREPARING` after the value read means it was under way at the value read too, and the
    // reading taken then had to be partial. A read that lands after the indexing asserts
    // nothing here, so the case never turns on how fast the host runs.
    let mut body = definition("SUM");
    body["Conditions"] = json!({ "Range": timestamp_range(None) });
    body["UseHistoricalData"] = json!(true);
    define_attribute(&emulator, domain, "With_History", body).await;

    let (status, during) = get_for_profile(&emulator, domain, &with_orders, "With_History").await;
    assert_eq!(
        status, 200,
        "reading a definition whose indexing may still be under way: expected 200, got \
         {status} {during:?}"
    );
    let (status, definition_read) = get_definition(&emulator, domain, "With_History").await;
    assert_eq!(
        status, 200,
        "reading the definition's own status: expected 200, got {status} {definition_read:?}"
    );
    if definition_read.get("Status").and_then(Value::as_str) == Some("PREPARING") {
        assert_eq!(
            partial_flag(&during),
            Some("true"),
            "case \"indexing still under way\": expected the reading to be partial, got \
             {during:?}"
        );
    }

    // Once the indexing the create owes has run, the same definition covers the historical
    // orders and reports the complete reading they back. The read waits for the CONDITION the
    // definition itself reports rather than for a span.
    crate::calculated_attribute_definitions::poll_until_status(
        &emulator,
        domain,
        "With_History",
        "COMPLETED",
    )
    .await;
    let (status, after) = get_for_profile(&emulator, domain, &with_orders, "With_History").await;
    assert_eq!(
        (
            status,
            after.get("Value").and_then(Value::as_str),
            partial_flag(&after)
        ),
        (200, Some("50"), Some("false")),
        "case \"indexing done\": expected the historical total and a complete reading, got \
         {status} {after:?}"
    );
}
