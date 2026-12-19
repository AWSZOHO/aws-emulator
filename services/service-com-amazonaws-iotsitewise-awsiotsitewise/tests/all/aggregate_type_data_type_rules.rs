// SPDX-License-Identifier: CC0-1.0

//! Which `AggregateType`s a data stream admits, driven over HTTP through the same
//! `MultiServiceRouter` the emulator boots with.
//!
//! The rule these suites pin: every aggregate function except `COUNT` reduces the
//! NUMBERS of the data points in a window, so it is defined only for a stream
//! whose readings carry a number; `COUNT` counts data points whatever they hold.
//! An aggregate read naming a function the identified stream's `PropertyDataType`
//! does not admit is refused — HTTP 400 `InvalidRequestException` — before any
//! window is computed, and the refusal states the requested function, the data
//! type, and the bracketed list of the functions that data type DOES admit. Both
//! aggregate readers are held to it: the single-property one refuses the whole
//! call, the batch one the entry.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over:
//! the property's data type (both numeric ones and the non-numeric ones a
//! measurement can carry), which aggregate function is asked for, how many of them
//! one request names and in which order, and which of the two readers asks.
//!
//! The wire harness (`router`, `call`, `create_model`, …) lives in
//! `super::asset_lifecycle`.

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::asset_lifecycle::{call, create_asset, create_model, error_code, property_id, router};

/// Where `GetAssetPropertyAggregates` is bound: `GET /properties/aggregates`.
const AGGREGATES: &str = "/properties/aggregates";

/// Where `BatchGetAssetPropertyAggregates` is bound:
/// `POST /properties/batch/aggregates`.
const BATCH_AGGREGATES: &str = "/properties/batch/aggregates";

/// Where `BatchPutAssetPropertyValue` is bound: `POST /properties`.
const BATCH_PUT: &str = "/properties";

/// Seconds in a day: the span each suite reads over, and the alignment [`base`]
/// takes so every modelled resolution's windows start on it.
const DAY: i64 = 86_400;

/// The epoch second every reading of these suites is written at: a UTC midnight
/// two days back, so the readings sit inside the `[-7 days, +10 minutes]` window
/// `BatchPutAssetPropertyValue` accepts and every window boundary aligns on it.
/// Fixed once per test binary.
fn base() -> i64 {
    static BASE: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *BASE.get_or_init(|| {
        let now = DateTime::from(std::time::SystemTime::now()).secs();
        now.div_euclid(DAY) * DAY - 2 * DAY
    })
}

/// An epoch second as the ISO-8601 `date-time` an `@httpQuery`-bound timestamp
/// travels as.
fn iso(seconds: i64) -> String {
    DateTime::from_secs(seconds)
        .fmt(Format::DateTime)
        .expect("a formattable instant")
}

/// The `Variant` a reading of `data_type` carries, as a value of that type.
///
/// Source: the `PropertyDataType` catalogue (`smithy_query(query="shape",
/// shape="PropertyDataType")`) paired with the `Variant` member each type's
/// reading sets.
fn reading_of(data_type: &str) -> Value {
    match data_type {
        "DOUBLE" => json!({"doubleValue": 12.5}),
        "INTEGER" => json!({"integerValue": 7}),
        "STRING" => json!({"stringValue": "running"}),
        "BOOLEAN" => json!({"booleanValue": true}),
        other => panic!("{other} is no measurement data type of this suite"),
    }
}

/// An asset of a model carrying one measurement property of each data type in
/// `data_types`, with one reading written into every one of them.
///
/// Returns `(assetId, the property id of each data type, in order)`.
async fn asset_with_a_reading_per_type(
    router: &MultiServiceRouter,
    name: &str,
    data_types: &[&str],
) -> (String, Vec<String>) {
    let properties: Vec<Value> = data_types
        .iter()
        .map(|data_type| {
            json!({
                "name": format!("{data_type}Reading"),
                "dataType": data_type,
                "type": {"measurement": {}},
            })
        })
        .collect();
    let model_id = create_model(router, name, Value::Array(properties)).await;
    let asset_id = create_asset(router, name, &model_id).await;
    let (status, described) = call(router, "GET", &format!("/assets/{asset_id}"), None).await;
    assert_eq!(status, 200, "DescribeAsset({name}): got {status} {described}");
    let ids: Vec<String> = data_types
        .iter()
        .map(|data_type| {
            property_id(
                &described["assetProperties"],
                &format!("{data_type}Reading"),
            )
        })
        .collect();

    for (data_type, property) in data_types.iter().zip(ids.iter()) {
        let (status, body) = call(
            router,
            "POST",
            BATCH_PUT,
            Some(json!({"entries": [{
                "entryId": format!("w-{data_type}"),
                "assetId": asset_id,
                "propertyId": property,
                "propertyValues": [{
                    "value": reading_of(data_type),
                    "timestamp": {"timeInSeconds": base() + 10},
                }],
            }]})),
        )
        .await;
        assert_eq!(status, 200, "writing a {data_type} reading: got {status} {body}");
        assert_eq!(
            body["errorEntries"].as_array().map(Vec::len),
            Some(0),
            "writing a {data_type} reading: expected no errorEntries, got {body}"
        );
    }
    (asset_id, ids)
}

/// The sentence a read of a `data_type` stream asking for `aggregate_type` is
/// refused with, written out here rather than taken from the service.
fn refusal(aggregate_type: &str, data_type: &str) -> String {
    format!(
        "Aggregate type {aggregate_type} is not implemented for property data type {data_type}. \
         The following aggregate types are allowed: [COUNT]"
    )
}

/// Every `AggregateType` the model declares, in the order
/// `smithy_query(query="shape", shape="AggregateType")` reports them.
const AGGREGATE_TYPES: [&str; 6] = [
    "AVERAGE",
    "COUNT",
    "MAXIMUM",
    "MINIMUM",
    "SUM",
    "STANDARD_DEVIATION",
];

/// The data types a measurement can carry, paired with whether their readings
/// carry a NUMBER — which is what every function but `COUNT` reduces.
const DATA_TYPES: [(&str, bool); 4] = [
    ("DOUBLE", true),
    ("INTEGER", true),
    ("STRING", false),
    ("BOOLEAN", false),
];

#[tokio::test]
async fn an_aggregate_a_data_type_does_not_admit_is_refused_by_the_single_read() {
    let router = router();
    let types: Vec<&str> = DATA_TYPES.iter().map(|(name, _)| *name).collect();
    let (asset_id, properties) =
        asset_with_a_reading_per_type(&router, "Mixer", &types).await;

    // Every (data type, aggregate type) pair: a numeric stream admits all six, a
    // non-numeric one admits COUNT alone.
    for ((data_type, numeric), property) in DATA_TYPES.iter().zip(properties.iter()) {
        for aggregate_type in AGGREGATE_TYPES {
            let uri = format!(
                "{AGGREGATES}?assetId={asset_id}&propertyId={property}&resolution=1h\
                 &startDate={}&endDate={}&aggregateTypes={aggregate_type}",
                iso(base()),
                iso(base() + DAY),
            );
            let (status, body) = call(&router, "GET", &uri, None).await;
            let case = format!("{data_type}/{aggregate_type}");
            if *numeric || aggregate_type == "COUNT" {
                assert_eq!(status, 200, "case {case:?}: got {status} {body}");
                assert_eq!(
                    body["aggregatedValues"].as_array().map(Vec::len),
                    Some(1),
                    "case {case:?}: the one reading's window must be reported, got {body}"
                );
            } else {
                assert_eq!(status, 400, "case {case:?}: got {status} {body}");
                assert_eq!(
                    error_code(&body),
                    "InvalidRequestException",
                    "case {case:?}: expected the modelled request error, got {body}"
                );
                assert_eq!(
                    body["message"],
                    Value::String(refusal(aggregate_type, data_type)),
                    "case {case:?}: expected the allowed-type sentence, got {body}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_refusal_names_the_first_aggregate_type_the_data_type_does_not_admit() {
    let router = router();
    let (asset_id, properties) =
        asset_with_a_reading_per_type(&router, "Kiln", &["STRING"]).await;
    let property = &properties[0];

    // Rows differ along how many aggregate types the request names and where the
    // first unadmitted one sits in the list.
    let rows: [(&str, &[&str], Option<&str>); 5] = [
        ("COUNT alone", &["COUNT"], None),
        ("COUNT repeated", &["COUNT", "COUNT"], None),
        ("AVERAGE alone", &["AVERAGE"], Some("AVERAGE")),
        ("COUNT then SUM", &["COUNT", "SUM"], Some("SUM")),
        (
            "MINIMUM before MAXIMUM",
            &["MINIMUM", "MAXIMUM"],
            Some("MINIMUM"),
        ),
    ];
    for (case, asked, refused) in rows {
        let listed: Vec<String> = asked
            .iter()
            .map(|aggregate_type| format!("aggregateTypes={aggregate_type}"))
            .collect();
        let uri = format!(
            "{AGGREGATES}?assetId={asset_id}&propertyId={property}&resolution=1h\
             &startDate={}&endDate={}&{}",
            iso(base()),
            iso(base() + DAY),
            listed.join("&"),
        );
        let (status, body) = call(&router, "GET", &uri, None).await;
        match refused {
            None => assert_eq!(status, 200, "case {case:?}: got {status} {body}"),
            Some(aggregate_type) => {
                assert_eq!(status, 400, "case {case:?}: got {status} {body}");
                assert_eq!(
                    body["message"],
                    Value::String(refusal(aggregate_type, "STRING")),
                    "case {case:?}: expected the sentence naming {aggregate_type}, got {body}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_batch_read_refuses_the_entry_that_asks_for_an_unadmitted_aggregate() {
    let router = router();
    let types: Vec<&str> = DATA_TYPES.iter().map(|(name, _)| *name).collect();
    let (asset_id, properties) =
        asset_with_a_reading_per_type(&router, "Press", &types).await;

    // One entry per data type, each asking for AVERAGE: the numeric streams are
    // served, the others refused, inside ONE batch — so the rule is per entry and
    // a refused sibling does not take a served one down with it.
    let entries: Vec<Value> = DATA_TYPES
        .iter()
        .zip(properties.iter())
        .map(|((data_type, _), property)| {
            json!({
                "entryId": data_type.to_lowercase(),
                "assetId": asset_id,
                "propertyId": property,
                "resolution": "1h",
                "aggregateTypes": ["AVERAGE"],
                "startDate": base(),
                "endDate": base() + DAY,
            })
        })
        .collect();
    let (status, body) = call(
        &router,
        "POST",
        BATCH_AGGREGATES,
        Some(json!({"entries": entries})),
    )
    .await;
    assert_eq!(status, 200, "BatchGetAssetPropertyAggregates: got {status} {body}");

    for (data_type, numeric) in DATA_TYPES {
        let entry_id = data_type.to_lowercase();
        let errors = body["errorEntries"].as_array().cloned().unwrap_or_default();
        let refused = errors
            .iter()
            .find(|error| error["entryId"] == Value::String(entry_id.clone()));
        let served = body["successEntries"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .any(|success| success["entryId"] == Value::String(entry_id.clone()));
        if numeric {
            assert!(
                served && refused.is_none(),
                "case {data_type:?}: a numeric stream admits AVERAGE, got {body}"
            );
        } else {
            let refused = refused.unwrap_or_else(|| {
                panic!("case {data_type:?}: expected a refused entry, got {body}")
            });
            assert_eq!(
                refused["errorCode"], "InvalidRequestException",
                "case {data_type:?}: expected the modelled request error, got {body}"
            );
            assert_eq!(
                refused["errorMessage"],
                Value::String(refusal("AVERAGE", data_type)),
                "case {data_type:?}: expected the allowed-type sentence, got {body}"
            );
            assert!(
                !served,
                "case {data_type:?}: a refused entry reports no aggregates, got {body}"
            );
        }
    }
}
