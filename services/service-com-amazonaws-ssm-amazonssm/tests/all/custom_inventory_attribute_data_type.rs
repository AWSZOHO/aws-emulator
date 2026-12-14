// SPDX-License-Identifier: CC0-1.0

//! The DATA TYPE `GetInventorySchema` reports for an attribute, read the way a client that
//! builds a query from the schema reads it.
//!
//! RULE: "the data type of the inventory item attribute"
//! (`smithy_query(query="shape", shape="InventoryItemAttribute")`) is a property of the TYPE
//! the attribute belongs to, not of one value some node reported. Nothing a caller sends
//! declares a type of its own — `PutInventory` carries its content as a map of string to
//! string (`InventoryItemEntry`) — so every attribute of a type the caller's own put defined
//! is reported with the text data type, whatever the values written under it look like, while
//! the number data type belongs to the attributes whose PUBLISHED schema declares it.
//!
//! Every case goes through the front door a client uses — the shared harness in
//! `all/parameter_store.rs` dispatches `POST /` with `X-Amz-Target: AmazonSSM.<Operation>`
//! through the multi-service router, and the node every put is about is registered through
//! the same seam `all/custom_inventory.rs` registers it with (no call of this model registers
//! a node). Every inventory item is written through `PutInventory` itself.
//!
//! The rows span what the rule generalises over: the FORM of the value written under an
//! attribute (text, a whole number, a decimal, a signed one, an exponent, a leading-zero
//! one, a number with a unit, the empty value), how many attributes an item carries, and both
//! namespaces a schema read reports — the caller's own and the published one.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::custom_inventory::{item, put, register, CUSTOM_TYPE, NODE, SECOND_CUSTOM_TYPE};
use crate::parameter_store::{call_in_region, router_with_engine, REGION};

/// The text data type, in the uppercase wire form this service serializes
/// (`InventoryAttributeDataType`).
const DATA_TYPE_STRING: &str = "STRING";

/// The number data type, in the same form.
const DATA_TYPE_NUMBER: &str = "NUMBER";

/// A published type whose schema declares attributes of the number data type: the roll-up of
/// the last patch operation on a node, whose counters are published as numbers.
const PUBLISHED_NUMERIC_TYPE: &str = "AWS:PatchSummary";

/// One attribute of that type the published schema declares a number.
const PUBLISHED_NUMERIC_ATTRIBUTE: &str = "InstalledCount";

/// The attribute values one item writes, one per FORM a value can take: the rule holds for
/// every one of them, so no attribute of the type is reported as a number.
const VALUE_FORMS: &[(&str, &str)] = &[
    ("Text", "Bay B/Row 4"),
    ("Whole", "42"),
    ("Decimal", "1.5"),
    ("Signed", "-7"),
    ("Exponent", "1e3"),
    ("LeadingZero", "007"),
    ("Unitful", "42U"),
    ("Empty", ""),
];

/// The schemas `GetInventorySchema` reports for `body`, asserting the read succeeded.
async fn schemas(router: &MultiServiceRouter, case: &str, body: &Value) -> Vec<Value> {
    let (status, response) = call_in_region(router, REGION, "GetInventorySchema", body).await;
    assert_eq!(
        status, 200,
        "case {case}: a schema read of {body} must succeed, got {status} {response}"
    );
    response["Schemas"].as_array().cloned().unwrap_or_default()
}

/// The `(name, data type)` pairs one reported schema carries, in NAME order — what the rule
/// is about is the data type each attribute carries, and the order a schema reports its
/// attributes in is `all/custom_inventory.rs`'s subject.
fn attributes(case: &str, schema: &Value) -> Vec<(String, String)> {
    let mut held: Vec<(String, String)> = schema["Attributes"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: a schema carries its Attributes, got {schema}"))
        .iter()
        .map(|attribute| {
            let name = attribute["Name"].as_str().unwrap_or_else(|| {
                panic!("case {case}: every attribute names itself, got {attribute}")
            });
            let data_type = attribute["DataType"].as_str().unwrap_or_else(|| {
                panic!("case {case}: every attribute carries its data type, got {attribute}")
            });
            (name.to_string(), data_type.to_string())
        })
        .collect();
    held.sort();
    held
}

/// RULE: every attribute of a type a caller's own put defined is reported with the text data
/// type, whatever the value written under it looks like.
#[tokio::test]
async fn a_custom_type_reports_every_attribute_as_text() {
    let (router, engine) = router_with_engine();
    register(&engine, REGION, NODE);

    // One item carrying every value form at once, and a second type carrying one numeric-
    // looking value alone — so the rule is checked both where a text value sits beside the
    // numbers and where nothing but a number was ever written.
    let content: Value = Value::Object(
        VALUE_FORMS
            .iter()
            .map(|(name, value)| ((*name).to_string(), json!(value)))
            .collect(),
    );
    let (status, body) = put(
        &router,
        REGION,
        NODE,
        json!([
            item(CUSTOM_TYPE, json!([content])),
            item(SECOND_CUSTOM_TYPE, json!([{ "Units": "42" }])),
        ]),
    )
    .await;
    assert_eq!(
        status, 200,
        "the put of the custom items must be served, got {status} with {body}"
    );

    // One row per type the put defined: the attribute names its schema must report, in name
    // order, every one of which carries the text data type.
    let mut forms: Vec<String> = VALUE_FORMS
        .iter()
        .map(|(name, _)| (*name).to_string())
        .collect();
    forms.sort();
    let rows = [
        ("every value form under one type", CUSTOM_TYPE, forms),
        (
            "a type whose only value is a number",
            SECOND_CUSTOM_TYPE,
            vec!["Units".to_string()],
        ),
    ];

    for (case, type_name, expected) in &rows {
        let reported = schemas(&router, case, &json!({ "TypeName": type_name })).await;
        let schema = reported.first().unwrap_or_else(|| {
            panic!("case {case}: the type a put defined has a schema, got {reported:?}")
        });
        let held = attributes(case, schema);
        assert_eq!(
            held.iter()
                .map(|(name, _)| name.clone())
                .collect::<Vec<String>>(),
            *expected,
            "case {case}: expected {type_name} to report the attributes its items carry, got \
             {schema}"
        );
        for (name, data_type) in &held {
            assert_eq!(
                data_type, DATA_TYPE_STRING,
                "case {case}: expected the attribute {name} of {type_name} to carry the text \
                 data type, got {schema}"
            );
        }
    }
}

/// RULE, the half that keeps the number data type where it belongs: a PUBLISHED type reports
/// the data type its own published schema declares, so the attributes published as numbers
/// stay numbers while the rest of the catalog stays text.
#[tokio::test]
async fn a_published_type_reports_the_data_type_its_schema_declares() {
    let (router, _engine) = router_with_engine();

    let reported = schemas(
        &router,
        "the published patch roll-up",
        &json!({ "TypeName": PUBLISHED_NUMERIC_TYPE }),
    )
    .await;
    let schema = reported.first().unwrap_or_else(|| {
        panic!("the catalog publishes {PUBLISHED_NUMERIC_TYPE}, got {reported:?}")
    });
    let held = attributes("the published patch roll-up", schema);
    let data_type = |name: &str| -> Option<String> {
        held.iter()
            .find(|(held, _)| held == name)
            .map(|(_, data_type)| data_type.clone())
    };
    assert_eq!(
        data_type(PUBLISHED_NUMERIC_ATTRIBUTE),
        Some(DATA_TYPE_NUMBER.to_string()),
        "case the published patch roll-up: {PUBLISHED_NUMERIC_ATTRIBUTE} is published as a \
         number, got {schema}"
    );
    assert_eq!(
        data_type("BaselineId"),
        Some(DATA_TYPE_STRING.to_string()),
        "case the published patch roll-up: an attribute published as text stays text, got \
         {schema}"
    );
}
