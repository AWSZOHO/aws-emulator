// SPDX-License-Identifier: CC0-1.0

//! A computed data point keeps the variable values it was computed with, driven
//! over HTTP through the same `MultiServiceRouter` the emulator boots with.
//!
//! The rule this suite pins: a formula property's data point is computed with the
//! variable values IN FORCE at that point's own instant — for a transform, the
//! instant of the input data point it maps — so writing a new value to a property
//! one of its variables names affects only the data points of later instants. A
//! data point a reader has already been served never changes value, and the write
//! alone adds none.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over:
//! where the new attribute value is stamped relative to the computed points
//! (before both, between them, exactly on one, after all of them). Every reader of
//! the series is then asked — the history, the latest value and the aggregates —
//! because they all report the same computed series.
//!
//! The wire harness (`router`, `call`, `create_model`, …) lives in
//! `super::asset_lifecycle`.

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::asset_lifecycle::{call, create_asset, create_model, property_id, router};
use super::support::now_seconds;

/// Where `BatchPutAssetPropertyValue` is bound: `POST /properties`.
const BATCH_PUT: &str = "/properties";

/// Where `GetAssetPropertyValueHistory` is bound: `GET /properties/history`.
const HISTORY: &str = "/properties/history";

/// Where `GetAssetPropertyValue` is bound: `GET /properties/latest`.
const LATEST: &str = "/properties/latest";

/// Where `GetAssetPropertyAggregates` is bound: `GET /properties/aggregates`.
const AGGREGATES: &str = "/properties/aggregates";

/// Seconds in a minute, the shortest modelled `Resolution`.
const MINUTE: i64 = 60;

/// The `defaultValue` the gain attribute carries on every asset of the model, from
/// the instant that asset was created.
const DEFAULT_GAIN: f64 = 2.5;

/// The gain value the suite writes later on.
const NEW_GAIN: f64 = 4.0;

/// How far past the asset's creation the first input reading is stamped.
///
/// The readings are stamped just AFTER the asset exists — where a client sending
/// live data puts them — so the attribute's own value is already in force at them;
/// `BatchPutAssetPropertyValue` accepts a timestamp up to ten minutes ahead of the
/// clock, which is minutes of room for the whole row to run in rather than a
/// budget anything races against.
const FIRST_READING_LEAD: i64 = 2;

/// An epoch second as the ISO-8601 `date-time` an `@httpQuery`-bound timestamp
/// travels as.
fn iso(seconds: i64) -> String {
    DateTime::from_secs(seconds)
        .fmt(Format::DateTime)
        .expect("a formattable instant")
}

/// An asset whose model carries a measurement, a gain attribute and a transform
/// scaling the one by the other; returns `(assetId, its properties)`.
async fn scaled_signal_asset(router: &MultiServiceRouter, name: &str) -> (String, Value) {
    let model_id = create_model(
        router,
        name,
        json!([
            {"name": "raw_signal", "dataType": "DOUBLE", "type": {"measurement": {}}},
            {"name": "gain", "dataType": "DOUBLE", "type": {"attribute": {
                "defaultValue": DEFAULT_GAIN.to_string(),
            }}},
            {"name": "scaled_signal", "dataType": "DOUBLE", "type": {"transform": {
                "expression": "signal * k",
                "variables": [
                    {"name": "signal", "value": {"propertyId": "raw_signal"}},
                    {"name": "k", "value": {"propertyId": "gain"}},
                ],
            }}},
        ]),
    )
    .await;
    let asset_id = create_asset(router, name, &model_id).await;
    let (status, described) = call(router, "GET", &format!("/assets/{asset_id}"), None).await;
    assert_eq!(status, 200, "DescribeAsset({name}): got {status} {described}");
    (asset_id, described["assetProperties"].clone())
}

/// Write `value` into `property` at `at`, asserting the entry was accepted.
async fn write(
    router: &MultiServiceRouter,
    case: &str,
    asset_id: &str,
    property: &str,
    at: i64,
    value: f64,
) {
    let (status, body) = call(
        router,
        "POST",
        BATCH_PUT,
        Some(json!({"entries": [{
            "entryId": "w",
            "assetId": asset_id,
            "propertyId": property,
            "propertyValues": [{
                "value": {"doubleValue": value},
                "timestamp": {"timeInSeconds": at},
            }],
        }]})),
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: write got {status} {body}");
    assert_eq!(
        body["errorEntries"].as_array().map(Vec::len),
        Some(0),
        "case {case:?}: expected the write accepted, got {body}"
    );
}

/// The data points `GetAssetPropertyValueHistory` reports, as
/// `(epoch second, doubleValue)` pairs, oldest first.
async fn history(
    router: &MultiServiceRouter,
    case: &str,
    asset_id: &str,
    property: &str,
) -> Vec<(i64, f64)> {
    let (status, body) = call(
        router,
        "GET",
        &format!("{HISTORY}?assetId={asset_id}&propertyId={property}"),
        None,
    )
    .await;
    assert_eq!(status, 200, "case {case:?}: history got {status} {body}");
    body["assetPropertyValueHistory"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|point| {
            (
                point["timestamp"]["timeInSeconds"]
                    .as_i64()
                    .unwrap_or_else(|| panic!("case {case:?}: a point with no second: {point}")),
                point["value"]["doubleValue"]
                    .as_f64()
                    .unwrap_or_else(|| panic!("case {case:?}: a point with no number: {point}")),
            )
        })
        .collect()
}

/// Where the new gain is written, relative to the two input readings.
#[derive(Debug, Clone, Copy)]
enum GainAt {
    /// Before both readings (but after the asset, so the attribute already holds
    /// its default).
    BeforeBoth,
    /// Between the two readings.
    Between,
    /// Exactly on the later reading's instant.
    OnTheLater,
    /// After both readings.
    AfterBoth,
}

#[tokio::test]
async fn an_attribute_write_changes_no_transform_point_of_an_earlier_instant() {
    // Rows differ along WHERE the new gain is stamped relative to the readings,
    // which is what decides, per point, which gain was in force at it.
    // (case, where the gain is written, the gain each reading's point carries)
    let rows: [(&str, GainAt, [f64; 2]); 4] = [
        ("after both readings", GainAt::AfterBoth, [DEFAULT_GAIN, DEFAULT_GAIN]),
        ("on the later reading", GainAt::OnTheLater, [DEFAULT_GAIN, NEW_GAIN]),
        ("between the readings", GainAt::Between, [DEFAULT_GAIN, NEW_GAIN]),
        ("before both readings", GainAt::BeforeBoth, [NEW_GAIN, NEW_GAIN]),
    ];
    for (case, gain_at, gains) in rows {
        let router = router();
        let (asset_id, properties) = scaled_signal_asset(&router, "Tank").await;
        let signal = property_id(&properties, "raw_signal");
        let gain = property_id(&properties, "gain");
        let computed = property_id(&properties, "scaled_signal");

        // Anchored AFTER the asset exists, so the attribute's declared default is
        // the value in force at both readings until the write below.
        let first = now_seconds() + FIRST_READING_LEAD;
        let second = first + 2 * MINUTE;
        let written_at = match gain_at {
            GainAt::BeforeBoth => first - 1,
            GainAt::Between => first + MINUTE,
            GainAt::OnTheLater => second,
            GainAt::AfterBoth => second + MINUTE,
        };

        write(&router, case, &asset_id, &signal, first, 4.0).await;
        write(&router, case, &asset_id, &signal, second, 10.0).await;

        // What the transform served BEFORE the attribute was touched: both points
        // under the default gain the model declares.
        let before = history(&router, case, &asset_id, &computed).await;
        assert_eq!(
            before,
            vec![(first, 4.0 * DEFAULT_GAIN), (second, 10.0 * DEFAULT_GAIN)],
            "case {case:?}: expected both points under the default gain, got {before:?}"
        );

        write(&router, case, &asset_id, &gain, written_at, NEW_GAIN).await;

        // The attribute write alone adds no data point and rewrites none: each
        // point keeps the gain that was in force at its own instant.
        let after = history(&router, case, &asset_id, &computed).await;
        let expected = vec![(first, 4.0 * gains[0]), (second, 10.0 * gains[1])];
        assert_eq!(
            after, expected,
            "case {case:?}: expected {expected:?}, got {after:?}"
        );

        // Every reader of the series reports the same points: the latest value and
        // the aggregates agree with the history.
        let (status, latest) = call(
            &router,
            "GET",
            &format!("{LATEST}?assetId={asset_id}&propertyId={computed}"),
            None,
        )
        .await;
        assert_eq!(status, 200, "case {case:?}: latest got {status} {latest}");
        assert_eq!(
            latest["propertyValue"]["value"]["doubleValue"].as_f64(),
            Some(10.0 * gains[1]),
            "case {case:?}: expected the newest point, got {latest}"
        );

        let (status, aggregated) = call(
            &router,
            "GET",
            &format!(
                "{AGGREGATES}?assetId={asset_id}&propertyId={computed}&resolution=1m\
                 &aggregateTypes=AVERAGE&startDate={}&endDate={}",
                iso(first - MINUTE),
                iso(second + MINUTE),
            ),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: aggregates got {status} {aggregated}"
        );
        let averages: Vec<f64> = aggregated["aggregatedValues"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|window| window["value"]["average"].as_f64())
            .collect();
        assert_eq!(
            averages,
            vec![4.0 * gains[0], 10.0 * gains[1]],
            "case {case:?}: expected one window per point, got {aggregated}"
        );
    }
}

#[tokio::test]
async fn a_reading_that_arrives_after_an_attribute_write_uses_the_new_value() {
    let router = router();
    let (asset_id, properties) = scaled_signal_asset(&router, "Pump").await;
    let signal = property_id(&properties, "raw_signal");
    let gain = property_id(&properties, "gain");
    let computed = property_id(&properties, "scaled_signal");
    let case = "a later reading";
    let first = now_seconds() + FIRST_READING_LEAD;

    write(&router, case, &asset_id, &signal, first, 4.0).await;
    write(&router, case, &asset_id, &gain, first + MINUTE, NEW_GAIN).await;
    write(&router, case, &asset_id, &signal, first + 2 * MINUTE, 4.0).await;

    // The same reading, mapped under the gain in force at each of the two
    // instants: the earlier point keeps the default, the later one takes the new
    // value.
    let points = history(&router, case, &asset_id, &computed).await;
    assert_eq!(
        points,
        vec![
            (first, 4.0 * DEFAULT_GAIN),
            (first + 2 * MINUTE, 4.0 * NEW_GAIN),
        ],
        "case {case:?}: expected each point under its own gain, got {points:?}"
    );
}
