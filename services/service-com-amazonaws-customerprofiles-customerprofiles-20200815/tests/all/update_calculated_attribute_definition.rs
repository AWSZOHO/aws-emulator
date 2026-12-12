// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for `UpdateCalculatedAttributeDefinition`.
//!
//! The rule under test: an update of a stored calculated attribute definition APPLIES
//! every mutable member the request carries — `DisplayName`, `Description` and the
//! `Conditions` structure, each REPLACING the stored value — leaves every member the
//! request omits exactly as it was, and writes the result to the state the definition's
//! readers serve, so the `GetCalculatedAttributeDefinition` that follows an update reports
//! the updated definition and a later re-read reports the same thing. A (domain, name)
//! pair the store does not hold is nothing to update and is refused
//! `ResourceNotFoundException` (404).
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing lives in this crate's one test harness,
//! `tests/all/domain_profile_lifecycle.rs`; the calculated-attribute request helpers in
//! `tests/all/calculated_attribute_definitions.rs`.

use serde_json::{json, Value};

use crate::calculated_attribute_definitions::{
    attribute_details, create, create_domain_with_object_type, get,
};
use crate::domain_profile_lifecycle::{error_code, Emulator};
use crate::profile_object_types::error_message;

/// `UpdateCalculatedAttributeDefinition` over the wire:
/// `PUT /domains/{DomainName}/calculated-attributes/{CalculatedAttributeName}`.
async fn update(emulator: &Emulator, domain: &str, name: &str, body: Value) -> (u16, Value) {
    emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/calculated-attributes/{name}"),
            Some(body),
        )
        .await
}

/// The definition every row below edits: a create carrying a display name, a description
/// and conditions with no threshold, so each row's edit has something to replace and
/// something to leave alone.
fn created_definition() -> Value {
    json!({
        "AttributeDetails": attribute_details("Orders", &["Amount"]),
        "Statistic": "SUM",
        "DisplayName": "Order total",
        "Description": "the total of every order",
        "Conditions": {
            "Range": { "Value": 30, "Unit": "DAYS" },
            "ObjectCount": 10,
        },
        "UseHistoricalData": false,
        "Tags": { "team": "crm" },
    })
}

/// The three mutable members, as the definition's readers report them.
fn mutable_members(body: &Value) -> (Option<&str>, Option<&str>, Option<&Value>) {
    (
        body.get("DisplayName").and_then(Value::as_str),
        body.get("Description").and_then(Value::as_str),
        body.get("Conditions"),
    )
}

/// RULE: each update applies the members it carries and leaves the rest alone, and the
/// reader serves the result. The rows are applied in sequence to ONE definition, and they
/// differ along what the rule generalises over: which of the mutable members the request
/// carries, whether the conditions it supplies INTRODUCE a structure the definition did
/// not have (a `Threshold`), whether they drop one it did, and a second edit of the same
/// members with different values.
#[tokio::test]
async fn an_update_applies_every_member_it_carries_and_the_reader_serves_the_result() {
    let emulator = Emulator::new();
    create_domain_with_object_type(&emulator, "upddom", 30).await;

    let name = "Order_Total";
    let (status, created) = create(&emulator, "upddom", name, created_definition()).await;
    assert_eq!(
        status, 200,
        "case \"the create the rows edit\": expected 200, got {status} {created:?}"
    );

    // (case, the request, the display name, the description and the conditions the
    // definition must report afterwards)
    let rows: Vec<(&str, Value, &str, &str, Value)> = vec![
        (
            "a display name on its own",
            json!({ "DisplayName": "Order total 30d" }),
            "Order total 30d",
            "the total of every order",
            json!({ "Range": { "Value": 30, "Unit": "DAYS" }, "ObjectCount": 10, "Threshold": null }),
        ),
        (
            "a description on its own",
            json!({ "Description": "the total of every order this quarter" }),
            "Order total 30d",
            "the total of every order this quarter",
            json!({ "Range": { "Value": 30, "Unit": "DAYS" }, "ObjectCount": 10, "Threshold": null }),
        ),
        (
            "conditions that introduce a threshold the create left unset",
            json!({
                "Conditions": {
                    "Range": { "Value": 90, "Unit": "DAYS" },
                    "ObjectCount": 50,
                    "Threshold": { "Value": "100", "Operator": "GREATER_THAN" },
                },
            }),
            "Order total 30d",
            "the total of every order this quarter",
            json!({
                "Range": { "Value": 90, "Unit": "DAYS" },
                "ObjectCount": 50,
                "Threshold": { "Value": "100", "Operator": "GREATER_THAN" },
            }),
        ),
        (
            "every mutable member at once, with conditions that drop the threshold",
            json!({
                "DisplayName": "Order total 60d",
                "Description": "the total of every order in the window",
                "Conditions": {
                    "Range": { "Value": 60, "Unit": "DAYS" },
                    "ObjectCount": 100,
                },
            }),
            "Order total 60d",
            "the total of every order in the window",
            json!({ "Range": { "Value": 60, "Unit": "DAYS" }, "ObjectCount": 100, "Threshold": null }),
        ),
        (
            "a second edit of the same members with different values",
            json!({
                "Conditions": {
                    "Range": { "Value": 180, "Unit": "DAYS" },
                    "ObjectCount": 20,
                },
            }),
            "Order total 60d",
            "the total of every order in the window",
            json!({ "Range": { "Value": 180, "Unit": "DAYS" }, "ObjectCount": 20, "Threshold": null }),
        ),
        (
            "a request carrying no mutable member at all",
            json!({}),
            "Order total 60d",
            "the total of every order in the window",
            json!({ "Range": { "Value": 180, "Unit": "DAYS" }, "ObjectCount": 20, "Threshold": null }),
        ),
    ];

    for (case, request, display_name, description, conditions) in rows {
        let (status, updated) = update(&emulator, "upddom", name, request.clone()).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 for {request:?}, got {status} {updated:?}"
        );
        let expected = (Some(display_name), Some(description), Some(&conditions));
        assert_eq!(
            mutable_members(&updated),
            expected,
            "case {case:?}: expected the update to answer {expected:?}, got {updated:?}"
        );

        // The reader serves what the update wrote, and keeps serving it: the state is the
        // definition's, not the answer of the call that wrote it.
        for (reader, read) in [
            ("the read after the update", get(&emulator, "upddom", name).await),
            ("a later re-read", get(&emulator, "upddom", name).await),
        ] {
            let (status, read) = read;
            assert_eq!(
                status, 200,
                "case {case:?}: expected {reader} to answer 200, got {status} {read:?}"
            );
            assert_eq!(
                mutable_members(&read),
                expected,
                "case {case:?}: expected {reader} to report {expected:?}, got {read:?}"
            );

            // The members this operation does not take are the create's, untouched.
            for member in [
                "CalculatedAttributeName",
                "Statistic",
                "AttributeDetails",
                "CreatedAt",
                "UseHistoricalData",
                "Tags",
            ] {
                assert_eq!(
                    read.get(member),
                    created.get(member),
                    "case {case:?}: an update must leave {member} as the create stored it, \
                     expected {:?}, got {:?}",
                    created.get(member),
                    read.get(member)
                );
            }
        }
    }
}

/// RULE, the edit-stamp half: a successful update is an edit of the definition, so the
/// instant it reports as most recently edited moves forward from the create's while the
/// created instant never moves.
#[tokio::test]
async fn an_update_moves_the_edit_timestamp_and_leaves_the_created_one() {
    let emulator = Emulator::new();
    create_domain_with_object_type(&emulator, "stampdom", 30).await;

    let name = "Stamped";
    let (_, created) = create(&emulator, "stampdom", name, created_definition()).await;
    let created_at = created.get("CreatedAt").cloned();
    let first_edit = created.get("LastUpdatedAt").and_then(Value::as_i64);

    let mut previous = first_edit.expect("the create reports LastUpdatedAt");
    for (case, request) in [
        ("the first edit", json!({ "DisplayName": "First" })),
        ("the second edit", json!({ "DisplayName": "Second" })),
        ("the third edit", json!({ "Description": "third" })),
    ] {
        let (status, updated) = update(&emulator, "stampdom", name, request).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} {updated:?}"
        );
        let stamp = updated
            .get("LastUpdatedAt")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| panic!("case {case:?}: no LastUpdatedAt in {updated:?}"));
        assert!(
            stamp > previous,
            "case {case:?}: expected the edit stamp past {previous}, got {stamp}"
        );
        assert_eq!(
            updated.get("CreatedAt").cloned(),
            created_at,
            "case {case:?}: the created instant never moves, expected {created_at:?}, got {:?}",
            updated.get("CreatedAt")
        );
        previous = stamp;

        let (_, read) = get(&emulator, "stampdom", name).await;
        assert_eq!(
            read.get("LastUpdatedAt").and_then(Value::as_i64),
            Some(stamp),
            "case {case:?}: the reader must report the stamp the update wrote, got {read:?}"
        );
    }
}

/// RULE, refusal half: a (domain, name) pair the store does not hold is nothing to update
/// — `ResourceNotFoundException` (404) in the sentences this service words those absences
/// with — and input outside a modelled constraint is refused (400) without changing the
/// stored definition.
#[tokio::test]
async fn an_update_of_an_absent_pair_or_invalid_input_is_refused() {
    let emulator = Emulator::new();
    create_domain_with_object_type(&emulator, "refusedom", 30).await;
    create(&emulator, "refusedom", "Held", created_definition()).await;

    for (case, domain, name, message) in [
        (
            "a domain that was never created",
            "nosuchdomain",
            "Held",
            "Domain nosuchdomain is not found".to_string(),
        ),
        (
            "a name the domain does not hold",
            "refusedom",
            "NeverDefined",
            "Calculated attribute definition with name NeverDefined not found".to_string(),
        ),
    ] {
        let (status, refused) =
            update(&emulator, domain, name, json!({ "DisplayName": "Nope" })).await;
        assert_eq!(
            (status, error_code(&refused)),
            (404, "ResourceNotFoundException"),
            "case {case:?}: expected 404 ResourceNotFoundException, got {status} {refused:?}"
        );
        assert_eq!(
            error_message(&refused),
            message,
            "case {case:?}: expected {message:?}, got {refused:?}"
        );
    }

    // `Description` is `sensitiveText` len 1..1000, `DisplayName` is `displayName`
    // len 1..255 with a pattern, and `Conditions$ObjectCount` has range min 1 — each on
    // its published bound and one past it.
    let (status, read_before) = get(&emulator, "refusedom", "Held").await;
    assert_eq!(status, 200, "the definition the rows edit must be readable");

    for (case, request) in [
        (
            "a Description one past the maximum length",
            json!({ "Description": "d".repeat(1001) }),
        ),
        (
            "a Description below the minimum length",
            json!({ "Description": "" }),
        ),
        (
            "a DisplayName one past the maximum length",
            json!({ "DisplayName": format!("L{}", "o".repeat(255)) }),
        ),
        (
            "a DisplayName outside the modelled pattern",
            json!({ "DisplayName": "9 starts with a digit" }),
        ),
        (
            "an ObjectCount below the modelled minimum",
            json!({ "Conditions": { "ObjectCount": 0 } }),
        ),
    ] {
        let (status, refused) = update(&emulator, "refusedom", "Held", request.clone()).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 for {request:?}, got {status} {refused:?}"
        );
        let (status, read) = get(&emulator, "refusedom", "Held").await;
        assert_eq!(
            (status, mutable_members(&read)),
            (200, mutable_members(&read_before)),
            "case {case:?}: a refused update must change nothing, got {status} {read:?}"
        );
    }

    // The bounds themselves are applied: a description and a display name at their
    // maximum length, and the smallest object count.
    let at_the_bounds = json!({
        "DisplayName": format!("L{}", "o".repeat(254)),
        "Description": "d".repeat(1000),
        "Conditions": { "ObjectCount": 1 },
    });
    let (status, updated) = update(&emulator, "refusedom", "Held", at_the_bounds).await;
    assert_eq!(
        status, 200,
        "case \"input at the published bounds\": expected 200, got {status} {updated:?}"
    );
    let (_, read) = get(&emulator, "refusedom", "Held").await;
    assert_eq!(
        read.pointer("/Conditions/ObjectCount").and_then(Value::as_i64),
        Some(1),
        "case \"input at the published bounds\": expected the applied object count, got {read:?}"
    );
}
