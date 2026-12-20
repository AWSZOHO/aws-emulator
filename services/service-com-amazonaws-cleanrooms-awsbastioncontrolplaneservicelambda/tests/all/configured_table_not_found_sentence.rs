// SPDX-License-Identifier: CC0-1.0

//! The sentence Clean Rooms refuses a CONFIGURED TABLE lookup with.
//!
//! RULE: every operation whose path addresses a configured table by its identifier answers an
//! identifier the store does not hold with HTTP 404 `ResourceNotFoundException` whose message is
//! `No such table '<configuredTableIdentifier>'` — the quotes and the words around the
//! identifier are fixed text, and the identifier is the one the request carried, echoed as sent
//! — while reporting that table as the missing resource (`resourceId` / `resourceType`).
//!
//! The table below crosses the OPERATIONS that address a configured table (its read, its update,
//! its delete and the create of its analysis rule) with the kinds of identifier that resolve to
//! nothing (one nothing ever minted, one a delete has removed, and the id of a real resource of
//! another kind), so the recorded case — a repeated delete — is one row among many.
//!
//! Every request goes over the wire through the same `MultiServiceRouter` the production router
//! uses.

use serde_json::{json, Value};

use super::cleanrooms_collaboration_lifecycle::{
    error_code, error_message, minimal_collaboration, Emulator,
};
use super::cleanrooms_configured_table::create_body;

/// The `ResourceType` a configured-table 404 reports (model shape `ResourceType`:
/// CONFIGURED_TABLE | COLLABORATION | MEMBERSHIP | CONFIGURED_TABLE_ASSOCIATION).
const CONFIGURED_TABLE: &str = "CONFIGURED_TABLE";

/// Identifiers in the model's `ConfiguredTableIdentifier` form (36 chars,
/// `^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$`) that no create mints: both
/// extremes of the space that form admits, and one in between.
const NEVER_MINTED_IDS: [&str; 3] = [
    "00000000-0000-0000-0000-000000000000",
    "ffffffff-ffff-ffff-ffff-ffffffffffff",
    "0123456f-89ab-cdef-0123-456789abcdef",
];

/// One operation that addresses a configured table by its identifier: how to call it, and the
/// name this suite reports it by.
struct Addressing {
    operation: &'static str,
    method: &'static str,
    /// The path under `/configuredTables/<id>`, empty for the resource itself.
    suffix: &'static str,
    body: Option<Value>,
}

/// Every such operation, with a well-formed body where the operation takes one — so what the
/// 404 is about is the identifier and nothing else about the request.
fn addressings() -> Vec<Addressing> {
    vec![
        Addressing {
            operation: "GetConfiguredTable",
            method: "GET",
            suffix: "",
            body: None,
        },
        Addressing {
            operation: "DeleteConfiguredTable",
            method: "DELETE",
            suffix: "",
            body: None,
        },
        Addressing {
            operation: "UpdateConfiguredTable",
            method: "PATCH",
            suffix: "",
            body: Some(json!({ "description": "a table this call would rename" })),
        },
        Addressing {
            operation: "CreateConfiguredTableAnalysisRule",
            method: "POST",
            suffix: "/analysisRule",
            body: Some(json!({
                "analysisRuleType": "LIST",
                "analysisRulePolicy": {
                    "v1": {
                        "list": {
                            "joinColumns": ["customer_region"],
                            "listColumns": ["order_id", "amount"],
                        },
                    },
                },
            })),
        },
    ]
}

/// The identifiers that resolve to no configured table: two nothing ever minted, the id of a
/// table this suite created and then deleted, and the id of a collaboration — a real resource of
/// another kind, which is no configured table either.
async fn identifiers_that_hold_no_table(emulator: &Emulator) -> Vec<(String, String)> {
    let (status, created) = emulator
        .create_configured_table(create_body(
            "removed_table",
            "GLUE",
            "DIRECT_QUERY",
            None,
            3,
        ))
        .await;
    assert_eq!(
        status, 200,
        "setup: CreateConfiguredTable answered {status} with {created}"
    );
    let removed = created["configuredTable"]["id"]
        .as_str()
        .expect("setup: the created table carries an id")
        .to_string();
    let (status, deleted) = emulator
        .call("DELETE", &format!("/configuredTables/{removed}"), None)
        .await;
    assert_eq!(
        status, 204,
        "setup: DeleteConfiguredTable answered {status} with {deleted}"
    );

    let (status, collaboration) = emulator
        .create_collaboration(minimal_collaboration("not-a-configured-table"))
        .await;
    assert_eq!(
        status, 200,
        "setup: CreateCollaboration answered {status} with {collaboration}"
    );
    let elsewhere = collaboration["collaboration"]["id"]
        .as_str()
        .expect("setup: the created collaboration carries an id")
        .to_string();

    let mut rows: Vec<(String, String)> = NEVER_MINTED_IDS
        .iter()
        .map(|id| (format!("an identifier nothing minted ({id})"), id.to_string()))
        .collect();
    rows.push(("an identifier a delete removed".to_string(), removed));
    rows.push(("a collaboration's own id".to_string(), elsewhere));
    rows
}

#[tokio::test]
async fn a_configured_table_lookup_that_resolves_to_nothing_is_refused_in_awss_words() {
    let emulator = Emulator::new();
    // One table that DOES exist throughout, so a refusal is about the identifier addressed
    // rather than about an empty store.
    let (status, held) = emulator
        .create_configured_table(create_body("held_table", "GLUE", "DIRECT_QUERY", None, 3))
        .await;
    assert_eq!(
        status, 200,
        "setup: CreateConfiguredTable answered {status} with {held}"
    );

    let rows = identifiers_that_hold_no_table(&emulator).await;
    for addressing in addressings() {
        for (kind, identifier) in &rows {
            let case = format!("{} with {kind}", addressing.operation);
            let (status, answered) = emulator
                .call(
                    addressing.method,
                    &format!("/configuredTables/{identifier}{}", addressing.suffix),
                    addressing.body.clone(),
                )
                .await;
            assert_eq!(
                status, 404,
                "case {case:?}: expected HTTP 404, got {status} with {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "ResourceNotFoundException",
                "case {case:?}: unexpected error code in {answered}"
            );
            assert_eq!(
                error_message(&answered),
                format!("No such table '{identifier}'"),
                "case {case:?}: unexpected refusal sentence in {answered}"
            );
            assert_eq!(
                answered["resourceId"].as_str(),
                Some(identifier.as_str()),
                "case {case:?}: the refusal must name the table addressed, got {answered}"
            );
            assert_eq!(
                answered["resourceType"].as_str(),
                Some(CONFIGURED_TABLE),
                "case {case:?}: the refusal must report the configured-table kind, got {answered}"
            );
        }
    }

    // The table that exists is untouched by every refusal above: a refused lookup reads nothing
    // else and writes nothing.
    let id = held["configuredTable"]["id"]
        .as_str()
        .expect("the held table carries an id");
    let (status, read) = emulator.get_configured_table(id).await;
    assert_eq!(
        status, 200,
        "the table that exists still reads back, got {status} with {read}"
    );
    assert_eq!(
        read["configuredTable"], held["configuredTable"],
        "the refusals must not have changed the stored table, got {read}"
    );

    // Nor did a refused call bring into existence what it addressed: the store still holds the
    // one table that exists, and the refused analysis-rule creates persisted no rule.
    let store = emulator.store();
    let store = store.lock();
    assert_eq!(
        store.configured_tables.len(),
        1,
        "expected the one held table to be all the store holds, got {} table(s)",
        store.configured_tables.len()
    );
    assert!(
        store.configured_table_analysis_rules.is_empty(),
        "expected no analysis rule for a table the store does not hold, got {} rule(s)",
        store.configured_table_analysis_rules.len()
    );
}
