// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the calculated attribute definitions the SERVICE provides.
//!
//! The rule under test: a definition the service provides exists in a domain from the
//! moment the domain is created, so `ListCalculatedAttributeDefinitions` reports the set
//! for a domain nobody has created a definition in — each `COMPLETED`, with the empty tag
//! map and no historical-data choice of its own — and `GetCalculatedAttributeDefinition`
//! serves any one of them by name, beside whatever a caller created.
//!
//! The one entry an observation of the service states a label and a sentence for
//! (`_asset_first_occurrence`) is asserted on those values exactly; every other entry is
//! asserted on what the catalog really establishes — its name, that it is labelled by that
//! name because the service's own label for it is not known, that it reports no
//! description, and the attribute and aggregation its name states.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing lives in this crate's one test harness,
//! `tests/all/domain_profile_lifecycle.rs`; the calculated-attribute request helpers in
//! `tests/all/calculated_attribute_definitions.rs`.

use serde_json::{json, Value};

use service_com_amazonaws_customerprofiles_customerprofiles_20200815::state::standard_calculated_attribute_names;

use crate::calculated_attribute_definitions::{
    create, create_domain_with_object_type, definition, get, item_names, list,
};
use crate::domain_profile_lifecycle::Emulator;

/// The one entry an observation of the service states a label and a sentence for, with
/// those values.
const OBSERVED: (&str, &str, &str) = (
    "_asset_first_occurrence",
    "First asset purchased date",
    "Returns purchase date of the customer's first asset.",
);

/// Every item of a listing, keyed by the name it reports.
fn items_by_name(body: &Value) -> Vec<(String, Value)> {
    body.get("Items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    (
                        item.get("CalculatedAttributeName")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        item.clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Walk the whole listing, following its cursor, and answer every item it reported.
async fn list_every_item(
    emulator: &Emulator,
    domain: &str,
    page_size: usize,
) -> Vec<(String, Value)> {
    let mut items: Vec<(String, Value)> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let query = match &token {
            Some(cursor) => format!("?max-results={page_size}&next-token={cursor}"),
            None => format!("?max-results={page_size}"),
        };
        let (status, body) = list(emulator, domain, &query).await;
        assert_eq!(
            status, 200,
            "listing {domain:?} at page size {page_size}: expected 200, got {status} {body:?}"
        );
        items.extend(items_by_name(&body));
        match body.get("NextToken").and_then(Value::as_str) {
            Some(cursor) => token = Some(cursor.to_string()),
            None => break,
        }
        assert!(
            items.len() <= standard_calculated_attribute_names().len() + 8,
            "listing {domain:?}: the cursor must terminate, got {items:?}"
        );
    }
    items
}

/// RULE: a domain nobody has created a definition in already holds the ones the service
/// provides, and the listing reports each of them ready, with the empty tag map — the
/// observed entry with the label and sentence it was observed with, and every other with
/// its own name as its label and no sentence.
#[tokio::test]
async fn a_new_domain_lists_the_definitions_the_service_provides() {
    let emulator = Emulator::new();
    emulator.create_domain("seeded", 90).await;

    let items = list_every_item(&emulator, "seeded", 100).await;
    let listed: Vec<String> = items.iter().map(|(name, _)| name.clone()).collect();
    let provided: Vec<String> = standard_calculated_attribute_names()
        .into_iter()
        .map(str::to_string)
        .collect();
    assert_eq!(
        listed, provided,
        "case \"a fresh domain\": expected every definition the service provides, in name \
         order, got {listed:?}"
    );

    let (observed_name, observed_label, observed_sentence) = OBSERVED;
    for (name, item) in &items {
        let case = name.as_str();
        let (expected_label, expected_sentence) = if case == observed_name {
            (observed_label, Some(observed_sentence))
        } else {
            // The service's own label for this definition is not known here, so the
            // definition is labelled by its own name and describes itself with nothing —
            // never with a sentence this emulator made up.
            (case, None)
        };
        assert_eq!(
            item.get("DisplayName").and_then(Value::as_str),
            Some(expected_label),
            "case {case:?}: expected the label {expected_label:?}, got {item:?}"
        );
        assert_eq!(
            item.get("Description").and_then(Value::as_str),
            expected_sentence,
            "case {case:?}: expected {expected_sentence:?} as the sentence, got {item:?}"
        );
        assert_eq!(
            item.get("Status").and_then(Value::as_str),
            Some("COMPLETED"),
            "case {case:?}: a provided definition has nothing to index, so it is ready, \
             got {item:?}"
        );
        assert_eq!(
            item.get("Tags"),
            Some(&json!({})),
            "case {case:?}: expected the empty tag map, got {item:?}"
        );
        assert_eq!(
            item.get("UseHistoricalData"),
            None,
            "case {case:?}: a provided definition makes no historical-data choice, got {item:?}"
        );
    }
}

/// RULE, the reader half: each provided definition is addressable by name, reads back as
/// the listing reported it, and reports the attribute and the aggregation its NAME states,
/// in the `{ObjectTypeName.AttributeName}` form the model documents. Asserted over the
/// whole set, with the expression and statistic of each row spelled out.
#[tokio::test]
async fn each_provided_definition_is_readable_by_name() {
    let emulator = Emulator::new();
    emulator.create_domain("readdom", 90).await;

    // The attribute each name states and the aggregation it ends with. `_asset`'s own
    // purchase date for the entries the observed sentence describes that way, and the
    // asset's identifier for the one that counts the objects.
    let rows = [
        (
            "_asset_first_occurrence",
            "{_asset.PurchaseDate}",
            "FIRST_OCCURRENCE",
        ),
        (
            "_asset_last_occurrence",
            "{_asset.PurchaseDate}",
            "LAST_OCCURRENCE",
        ),
        ("_assets_count", "{_asset.AssetId}", "COUNT"),
        (
            "_assets_name_first_occurrence",
            "{_asset.Name}",
            "FIRST_OCCURRENCE",
        ),
        (
            "_assets_name_last_occurrence",
            "{_asset.Name}",
            "LAST_OCCURRENCE",
        ),
        ("_assets_price_average", "{_asset.Price}", "AVERAGE"),
    ];
    assert_eq!(
        rows.len(),
        standard_calculated_attribute_names().len(),
        "case \"the table\": every provided definition must have a row, got {:?}",
        standard_calculated_attribute_names()
    );

    let listed = list_every_item(&emulator, "readdom", 100).await;
    for (name, expression, statistic) in rows {
        let case = name;
        let (status, read) = get(&emulator, "readdom", name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected a provided definition to be readable, got {status} {read:?}"
        );
        let item = listed
            .iter()
            .find(|(listed_name, _)| listed_name == name)
            .map(|(_, item)| item.clone())
            .unwrap_or_else(|| panic!("case {case:?}: expected the listing to report it"));
        for member in ["DisplayName", "Description", "Status", "Tags"] {
            assert_eq!(
                read.get(member),
                item.get(member),
                "case {case:?}: the reader and the listing must agree on {member}, got {:?} \
                 and {:?}",
                read.get(member),
                item.get(member)
            );
        }
        assert_eq!(
            (
                read.pointer("/AttributeDetails/Expression")
                    .and_then(Value::as_str),
                read.get("Statistic").and_then(Value::as_str)
            ),
            (Some(expression), Some(statistic)),
            "case {case:?}: expected the attribute and aggregation its name states, got {read:?}"
        );
        assert_eq!(
            read.pointer("/Readiness/ProgressPercentage")
                .and_then(Value::as_i64),
            Some(100),
            "case {case:?}: a provided definition has nothing left to index, got {read:?}"
        );
    }

    // A name the catalog does not hold is not a provided definition, even when it carries
    // the same leading underscore: the reader refuses it as absent.
    let (status, read) = get(&emulator, "readdom", "_assets_price_sum").await;
    assert_eq!(
        status, 404,
        "case \"a name the service does not provide\": expected 404, got {status} {read:?}"
    );
}

/// RULE, beside a caller's own: a created definition is listed alongside the provided ones
/// and does not displace them, and the listing pages through the whole set.
#[tokio::test]
async fn a_created_definition_is_listed_beside_the_provided_ones() {
    let emulator = Emulator::new();
    create_domain_with_object_type(&emulator, "mixdom", 30).await;

    let (status, created) = create(&emulator, "mixdom", "Order_Total", definition("SUM")).await;
    assert_eq!(
        status, 200,
        "case \"the created definition\": expected 200, got {status} {created:?}"
    );

    let provided = standard_calculated_attribute_names();
    // One page at the modelled maximum, and the same set walked one item at a time: the
    // cursor must report each definition exactly once either way.
    for page_size in [1usize, 7, 100] {
        let listed: Vec<String> = list_every_item(&emulator, "mixdom", page_size)
            .await
            .into_iter()
            .map(|(name, _)| name)
            .collect();
        let mut expected: Vec<String> = provided.iter().map(|name| (*name).to_string()).collect();
        expected.push("Order_Total".to_string());
        expected.sort();
        assert_eq!(
            listed, expected,
            "case \"page size {page_size}\": expected the created definition beside every \
             provided one, in name order, got {listed:?}"
        );
    }

    // A provided definition is a definition like any other: the name is taken, so a create
    // of it is refused as already existing.
    let (status, refused) = create(&emulator, "mixdom", "_assets_count", definition("COUNT")).await;
    assert_eq!(
        status, 400,
        "case \"a create of a provided name\": expected 400, got {status} {refused:?}"
    );
    // A name the catalog does NOT hold is free, leading underscore and all.
    let (status, admitted) = create(&emulator, "mixdom", "_my_own_total", definition("SUM")).await;
    assert_eq!(
        status, 200,
        "case \"a name the service does not provide\": expected 200, got {status} {admitted:?}"
    );

    // Another domain holds its own copies: the set is per domain, not shared state.
    emulator.create_domain("otherdom", 90).await;
    let (status, other) = list(&emulator, "otherdom", "?max-results=100").await;
    assert_eq!(
        status, 200,
        "case \"another domain\": expected 200, got {status} {other:?}"
    );
    assert!(
        !item_names(&other).contains(&"Order_Total".to_string()),
        "case \"another domain\": a created definition belongs to its own domain, got {other:?}"
    );
    assert!(
        item_names(&other).contains(&"_assets_count".to_string()),
        "case \"another domain\": every domain holds the provided definitions, got {other:?}"
    );
}
