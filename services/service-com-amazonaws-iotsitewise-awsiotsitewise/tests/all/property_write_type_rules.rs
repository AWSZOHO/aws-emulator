// SPDX-License-Identifier: CC0-1.0

//! What `BatchPutAssetPropertyValue` accepts into an asset property, driven over
//! HTTP through the same `MultiServiceRouter` the emulator boots with.
//!
//! Two rules these suites pin:
//!
//! * only an INGESTED series can be written to. An `attribute` and a
//!   `measurement` hold the values a client sends; a `transform` and a `metric`
//!   hold what their expression computes over the properties their variables name,
//!   so an entry writing into one is refused per entry — errorCode
//!   `InvalidRequestException`, the sentence naming the offending property type
//!   and the types that CAN be written, and every timestamp the entry asked to
//!   write — while the sibling entries of the same request are still stored.
//! * a value must be a reading of the property's own `PropertyDataType`, and the
//!   refusal of one that is not states that declared type.
//!
//! Each suite is a TABLE whose rows differ along what the rules generalise over:
//! the property type the entry addressed, the property's data type, which
//! `Variant` member the value set, and how many values the entry carried.
//!
//! The wire harness (`router`, `call`, `create_model`, …) lives in
//! `super::asset_lifecycle`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::asset_lifecycle::{call, create_asset, create_model, property_id, router};

/// Where `BatchPutAssetPropertyValue` is bound: `POST /properties`.
const BATCH_PUT: &str = "/properties";

/// Where `GetAssetPropertyValueHistory` is bound: `GET /properties/history`.
const HISTORY: &str = "/properties/history";

/// The epoch second this suite's readings are written at: a few minutes back, so
/// they sit well inside the `[-7 days, +10 minutes]` window the write accepts.
/// Fixed once per test binary.
fn base() -> i64 {
    static BASE: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *BASE.get_or_init(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("a clock after the Unix epoch")
            .as_secs() as i64
            - 600
    })
}

/// The model these suites write into: one property of each of the four property
/// types, the two computed ones reading the measurement.
///
/// Source: `smithy_query(query="shape", shape="PropertyType")` — attribute,
/// measurement, transform and metric are the four a definition may set.
fn every_property_type() -> Value {
    json!([
        {"name": "Pressure", "dataType": "DOUBLE", "type": {"measurement": {}}},
        {"name": "Setpoint", "dataType": "DOUBLE", "type": {"attribute": {"defaultValue": "1.5"}}},
        {"name": "PressureDoubled", "dataType": "DOUBLE", "type": {"transform": {
            "expression": "p * 2",
            "variables": [{"name": "p", "value": {"propertyId": "Pressure"}}],
        }}},
        {"name": "AveragePressure", "dataType": "DOUBLE", "type": {"metric": {
            "expression": "avg(p)",
            "variables": [{"name": "p", "value": {"propertyId": "Pressure"}}],
            "window": {"tumbling": {"interval": "1m"}},
        }}},
    ])
}

/// An asset of a model carrying every property type, and the property ids of that
/// asset keyed by name.
async fn asset_of_every_property_type(
    router: &MultiServiceRouter,
    name: &str,
) -> (String, Value) {
    let model_id = create_model(router, name, every_property_type()).await;
    let asset_id = create_asset(router, name, &model_id).await;
    let (status, described) = call(router, "GET", &format!("/assets/{asset_id}"), None).await;
    assert_eq!(status, 200, "DescribeAsset({name}): got {status} {described}");
    let properties = described["assetProperties"].clone();
    (asset_id, properties)
}

/// One entry writing `value` into `property` at `seconds` past [`base`].
fn entry(entry_id: &str, asset_id: &str, property: &str, value: Value, seconds: i64) -> Value {
    json!({
        "entryId": entry_id,
        "assetId": asset_id,
        "propertyId": property,
        "propertyValues": [{
            "value": value,
            "timestamp": {"timeInSeconds": base() + seconds},
        }],
    })
}

/// The error entry of `body` keyed by `entry_id`, if the answer carries one.
fn error_entry_of(body: &Value, entry_id: &str) -> Option<Value> {
    body["errorEntries"]
        .as_array()?
        .iter()
        .find(|error| error["entryId"] == Value::String(entry_id.to_string()))
        .cloned()
}

#[tokio::test]
async fn only_an_attribute_and_a_measurement_accept_a_written_data_point() {
    let router = router();
    let (asset_id, properties) = asset_of_every_property_type(&router, "Boiler").await;

    // Rows: one entry per property type, all in ONE request, each writing a
    // DOUBLE reading the property's own data type accepts — so the only thing the
    // rows differ along is the property TYPE.
    let rows: [(&str, &str, Option<&str>); 4] = [
        ("measurement", "Pressure", None),
        ("attribute", "Setpoint", None),
        ("transform", "PressureDoubled", Some("transform")),
        ("metric", "AveragePressure", Some("metric")),
    ];
    let entries: Vec<Value> = rows
        .iter()
        .enumerate()
        .map(|(at, (case, property, _))| {
            entry(
                case,
                &asset_id,
                &property_id(&properties, property),
                json!({"doubleValue": 4.0}),
                at as i64,
            )
        })
        .collect();
    let (status, body) = call(
        &router,
        "POST",
        BATCH_PUT,
        Some(json!({"entries": entries})),
    )
    .await;
    assert_eq!(status, 200, "BatchPutAssetPropertyValue: got {status} {body}");

    for (at, (case, _, refused)) in rows.iter().enumerate() {
        let reported = error_entry_of(&body, case);
        match refused {
            None => assert!(
                reported.is_none(),
                "case {case:?}: a writable property type stores the value, got {body}"
            ),
            Some(property_type) => {
                let reported = reported.unwrap_or_else(|| {
                    panic!("case {case:?}: expected a refused entry, got {body}")
                });
                let errors = reported["errors"].as_array().cloned().unwrap_or_default();
                assert_eq!(
                    errors.len(),
                    1,
                    "case {case:?}: expected one error, got {reported}"
                );
                assert_eq!(
                    errors[0]["errorCode"], "InvalidRequestException",
                    "case {case:?}: expected the modelled request error, got {reported}"
                );
                assert_eq!(
                    errors[0]["errorMessage"],
                    Value::String(format!(
                        "Property type '{property_type}' cannot be updated. The following \
                         property types can be updated: [attribute, measurement]"
                    )),
                    "case {case:?}: expected the writable-types sentence, got {reported}"
                );
                assert_eq!(
                    errors[0]["timestamps"],
                    json!([{"timeInSeconds": base() + at as i64}]),
                    "case {case:?}: expected the entry's own timestamps, got {reported}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_sibling_entry_of_a_refused_one_is_still_stored() {
    let router = router();
    let (asset_id, properties) = asset_of_every_property_type(&router, "Turbine").await;
    let measurement = property_id(&properties, "Pressure");
    let computed = property_id(&properties, "PressureDoubled");

    // The recorded shape of the rule: one request carrying the measurement that
    // FEEDS a transform beside a write into that transform. Exactly the computed
    // entry is refused.
    let (status, body) = call(
        &router,
        "POST",
        BATCH_PUT,
        Some(json!({"entries": [
            entry("input", &asset_id, &measurement, json!({"doubleValue": 3.0}), 0),
            entry("computed", &asset_id, &computed, json!({"doubleValue": 99.0}), 0),
        ]})),
    )
    .await;
    assert_eq!(status, 200, "BatchPutAssetPropertyValue: got {status} {body}");
    let refused: Vec<String> = body["errorEntries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|error| error["entryId"].as_str().map(str::to_string))
        .collect();
    assert_eq!(
        refused,
        vec!["computed".to_string()],
        "expected exactly the transform entry refused, got {body}"
    );

    // The measurement landed, so the transform reports what its expression
    // computes from it — 3.0 * 2 — and not the 99.0 the refused entry carried.
    let (status, history) = call(
        &router,
        "GET",
        &format!("{HISTORY}?assetId={asset_id}&propertyId={computed}"),
        None,
    )
    .await;
    assert_eq!(status, 200, "history: got {status} {history}");
    let points = history["assetPropertyValueHistory"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(points.len(), 1, "expected one computed point, got {history}");
    assert_eq!(
        points[0]["value"]["doubleValue"].as_f64(),
        Some(6.0),
        "expected the expression's value, got {history}"
    );
}

#[tokio::test]
async fn an_entry_addressing_a_computed_property_by_alias_is_refused_too() {
    let router = router();
    let (asset_id, properties) = asset_of_every_property_type(&router, "Column").await;
    let computed = property_id(&properties, "PressureDoubled");
    let alias = "/plant/column-1/pressure-doubled";

    // The alias is bound to the transform property, so it addresses that property's
    // own stream: the entry resolves to the same place the `(assetId, propertyId)`
    // pair does and is held to the same rule.
    let (status, bound) = call(
        &router,
        "PUT",
        &format!("/assets/{asset_id}/properties/{computed}"),
        Some(json!({"propertyAlias": alias})),
    )
    .await;
    assert_eq!(status, 200, "binding the alias: got {status} {bound}");

    let (status, body) = call(
        &router,
        "POST",
        BATCH_PUT,
        Some(json!({"entries": [{
            "entryId": "by-alias",
            "propertyAlias": alias,
            "propertyValues": [{
                "value": {"doubleValue": 99.0},
                "timestamp": {"timeInSeconds": base()},
            }],
        }]})),
    )
    .await;
    assert_eq!(status, 200, "BatchPutAssetPropertyValue: got {status} {body}");
    let reported = error_entry_of(&body, "by-alias")
        .unwrap_or_else(|| panic!("expected a refused entry, got {body}"));
    assert_eq!(
        reported["errors"][0]["errorCode"], "InvalidRequestException",
        "expected the modelled request error, got {reported}"
    );
    assert_eq!(
        reported["errors"][0]["errorMessage"],
        Value::String(
            "Property type 'transform' cannot be updated. The following property types can be \
             updated: [attribute, measurement]"
                .to_string()
        ),
        "expected the writable-types sentence, got {reported}"
    );

    // Nothing was stored: the transform's series is still only what its expression
    // computes, which over no measurement at all is nothing.
    let (status, history) = call(
        &router,
        "GET",
        &format!("{HISTORY}?propertyAlias={alias}"),
        None,
    )
    .await;
    assert_eq!(status, 200, "history: got {status} {history}");
    assert_eq!(
        history["assetPropertyValueHistory"].as_array().map(Vec::len),
        Some(0),
        "a refused entry stores nothing, got {history}"
    );
}

#[tokio::test]
async fn a_value_of_another_data_type_is_refused_naming_the_declared_type() {
    let router = router();
    // One measurement per data type a `Variant` carries a scalar for. Source:
    // `smithy_query(query="shape", shape="Variant")` — stringValue, integerValue,
    // doubleValue, booleanValue — paired with the `PropertyDataType` each stands
    // for.
    let properties = json!([
        {"name": "Opening", "dataType": "DOUBLE", "type": {"measurement": {}}},
        {"name": "Mode", "dataType": "STRING", "type": {"measurement": {}}},
        {"name": "Cycles", "dataType": "INTEGER", "type": {"measurement": {}}},
        {"name": "Running", "dataType": "BOOLEAN", "type": {"measurement": {}}},
    ]);
    let model_id = create_model(&router, "Valve", properties).await;
    let asset_id = create_asset(&router, "Valve", &model_id).await;
    let (status, described) = call(&router, "GET", &format!("/assets/{asset_id}"), None).await;
    assert_eq!(status, 200, "DescribeAsset: got {status} {described}");
    let held = described["assetProperties"].clone();

    // Rows: every property, written once with a matching value and once with each
    // of the other three variants, so the message is pinned for each declared
    // type over every mismatching one.
    let variants: [(&str, Value); 4] = [
        ("DOUBLE", json!({"doubleValue": 1.5})),
        ("STRING", json!({"stringValue": "open"})),
        ("INTEGER", json!({"integerValue": 3})),
        ("BOOLEAN", json!({"booleanValue": false})),
    ];
    let declared: [(&str, &str); 4] = [
        ("Opening", "DOUBLE"),
        ("Mode", "STRING"),
        ("Cycles", "INTEGER"),
        ("Running", "BOOLEAN"),
    ];
    for (property, data_type) in declared {
        for (sent, value) in &variants {
            let case = format!("{data_type} given a {sent} value");
            let (status, body) = call(
                &router,
                "POST",
                BATCH_PUT,
                Some(json!({"entries": [entry(
                    "e",
                    &asset_id,
                    &property_id(&held, property),
                    value.clone(),
                    0,
                )]})),
            )
            .await;
            assert_eq!(status, 200, "case {case:?}: got {status} {body}");
            let reported = error_entry_of(&body, "e");
            if sent == &data_type {
                assert!(
                    reported.is_none(),
                    "case {case:?}: a matching value is stored, got {body}"
                );
                continue;
            }
            let reported = reported
                .unwrap_or_else(|| panic!("case {case:?}: expected a refused entry, got {body}"));
            let errors = reported["errors"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                errors.len(),
                1,
                "case {case:?}: expected one error, got {reported}"
            );
            assert_eq!(
                errors[0]["errorCode"], "InvalidRequestException",
                "case {case:?}: expected the modelled request error, got {reported}"
            );
            assert_eq!(
                errors[0]["errorMessage"],
                Value::String(format!("Property value does not match data type {data_type}")),
                "case {case:?}: expected the data-type sentence, got {reported}"
            );
            assert_eq!(
                errors[0]["timestamps"],
                json!([{"timeInSeconds": base()}]),
                "case {case:?}: expected the refused timestamp, got {reported}"
            );
        }
    }
}
