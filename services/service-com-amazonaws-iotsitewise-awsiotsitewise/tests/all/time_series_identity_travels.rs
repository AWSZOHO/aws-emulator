// SPDX-License-Identifier: CC0-1.0

//! A time series is a RESOURCE OF ITS OWN, and these suites pin the three rules
//! that follow from it, driven over HTTP through the same `MultiServiceRouter`
//! the emulator boots with:
//!
//! 1. Its `timeSeriesId` identifies the STREAM, not the asset property the
//!    stream happens to be attached to: it is minted once, it is neither
//!    derived from nor built out of the `assetId`/`propertyId` of any pair, the
//!    `timeSeriesArn` embeds it, and it stays the same value as the stream is
//!    detached from one asset property and attached to another — by either
//!    operation that attaches one.
//! 2. An asset property owns a time series only while one is attached to it, so
//!    the pair a stream has left contains no time series: the read refuses it,
//!    and the listing stops reporting it.
//! 3. An alias names one stream and a stream is attached to at most one asset
//!    property, so attaching one that is already attached is the modelled
//!    CONFLICT, which names the attachment that exists.
//!
//! Plus the listing's own rule: `assetId` and `aliasPrefix` are FILTERS over the
//! series the account holds, so a filter that selects none is an empty page.
//!
//! Every expected string below is written out BY HAND as an independent oracle:
//! this suite calls no message helper of the crate. The harness (`router`,
//! `call`, `error_code`, …) is `asset_lifecycle`'s, re-used rather than copied.

use std::collections::HashSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::asset_lifecycle::{
    call, create_model, error_code, is_modelled_id, property_id, router, REGION,
};

/// A `CustomID`-shaped id no create in this suite ever minted.
const ABSENT_ID: &str = "cccccccc-dddd-4eee-8fff-aaaaaaaaaaaa";

/// Which operation a row attaches the detached stream back with.
#[derive(Debug, Clone, Copy)]
enum Attach {
    /// `AssociateTimeSeriesToAssetProperty`, which binds an EXISTING stream.
    Associate,
    /// `UpdateAssetProperty` carrying `propertyAlias`, which binds the alias —
    /// and so the stream that alias names — to the property.
    UpdateBinds,
}

/// One row of the move table: the stream's alias, the asset property it starts
/// on, the one it ends on, and the operation that attaches it there.
#[derive(Debug)]
struct Move {
    case: &'static str,
    alias: &'static str,
    from: &'static str,
    to: &'static str,
    attach: Attach,
}

/// The rows differ along everything the rule generalises over: the data type of
/// the stream (DOUBLE, INTEGER, STRING, BOOLEAN and a STRUCT carrying a
/// `dataTypeSpec`), WHICH operation attaches it, the shape of the alias (a deep
/// path, a shallow one, a dotted segment and a single bare segment —
/// `PropertyAlias` forbids only the control characters) and whether it lands on
/// a DIFFERENT asset property or back on the one it left.
fn moves() -> Vec<Move> {
    vec![
        Move {
            case: "a DOUBLE stream associated with the other property",
            alias: "/plant/line/flow",
            from: "FlowIn",
            to: "FlowOut",
            attach: Attach::Associate,
        },
        Move {
            case: "an INTEGER stream bound to the other property by the update",
            alias: "/plant/count",
            from: "CountA",
            to: "CountB",
            attach: Attach::UpdateBinds,
        },
        Move {
            case: "a STRING stream attached back to the property it left",
            alias: "/plant/line/label.v2",
            from: "LabelA",
            to: "LabelA",
            attach: Attach::Associate,
        },
        Move {
            case: "a BOOLEAN stream under a single bare segment",
            alias: "flag",
            from: "FlagA",
            to: "FlagB",
            attach: Attach::UpdateBinds,
        },
        Move {
            case: "a STRUCT stream carrying a dataTypeSpec",
            alias: "/plant/line/alarm_state",
            from: "AlarmA",
            to: "AlarmB",
            attach: Attach::Associate,
        },
    ]
}

/// The asset model this suite's asset is created from: a PAIR of properties per
/// data type, so a stream can move from one asset property to another one that
/// can hold it ("the time series' data type must match the asset property's").
///
/// Source for the data types: `smithy_query(query="shape",
/// shape="PropertyDataType")`, and the `TimeSeriesSummary$dataTypeSpec` doc
/// ("required for time series that have the STRUCT data type. … Use
/// AWS/ALARM_STATE for alarm state").
fn property_definitions() -> Value {
    let mut definitions = Vec::new();
    for (name, data_type) in [
        ("FlowIn", "DOUBLE"),
        ("FlowOut", "DOUBLE"),
        ("CountA", "INTEGER"),
        ("CountB", "INTEGER"),
        ("LabelA", "STRING"),
        ("LabelB", "STRING"),
        ("FlagA", "BOOLEAN"),
        ("FlagB", "BOOLEAN"),
    ] {
        definitions.push(json!({
            "name": name,
            "dataType": data_type,
            "type": {"measurement": {}},
        }));
    }
    for name in ["AlarmA", "AlarmB"] {
        definitions.push(json!({
            "name": name,
            "dataType": "STRUCT",
            "dataTypeSpec": "AWS/ALARM_STATE",
            "type": {"measurement": {}},
        }));
    }
    Value::Array(definitions)
}

/// A router holding one asset of [`property_definitions`], with its
/// `DescribeAsset` body. Returns `(router, assetId, assetProperties)`.
async fn asset_fixture() -> (MultiServiceRouter, String, Value) {
    let router = router();
    let model_id = create_model(&router, "StreamMoves", property_definitions()).await;
    let (status, created) = call(
        &router,
        "POST",
        "/assets",
        Some(json!({"assetName": "Line1", "assetModelId": model_id})),
    )
    .await;
    assert_eq!(status, 202, "CreateAsset: got {status} {created}");
    let asset_id = created["assetId"]
        .as_str()
        .unwrap_or_else(|| panic!("no assetId in {created}"))
        .to_string();
    let (status, described) = call(&router, "GET", &format!("/assets/{asset_id}"), None).await;
    assert_eq!(status, 200, "DescribeAsset: got {status} {described}");
    let properties = described["assetProperties"].clone();
    (router, asset_id, properties)
}

/// `GET /timeseries/describe?<query>`.
async fn describe(router: &MultiServiceRouter, query: &str) -> (u16, Value) {
    call(router, "GET", &format!("/timeseries/describe?{query}"), None).await
}

/// `GET /timeseries?<query>`, which must answer 200, with its summaries.
async fn list(router: &MultiServiceRouter, query: &str) -> (Value, Vec<Value>) {
    let (status, body) = call(router, "GET", &format!("/timeseries?{query}"), None).await;
    assert_eq!(status, 200, "ListTimeSeries {query:?}: got {status} {body}");
    let summaries = body["TimeSeriesSummaries"]
        .as_array()
        .unwrap_or_else(|| panic!("no TimeSeriesSummaries in {body}"))
        .clone();
    (body, summaries)
}

/// The summary a listing holds for the asset property `property_id`, if any.
fn summary_of(summaries: &[Value], property_id: &str) -> Option<Value> {
    summaries
        .iter()
        .find(|summary| summary["propertyId"].as_str() == Some(property_id))
        .cloned()
}

/// `PUT /assets/{asset}/properties/{property}` — `UpdateAssetProperty`, binding
/// `alias` when it is given and clearing the property's alias when it is not.
async fn update_property(
    router: &MultiServiceRouter,
    asset_id: &str,
    property: &str,
    alias: Option<&str>,
) -> (u16, Value) {
    let mut body = json!({});
    if let Some(alias) = alias {
        body["propertyAlias"] = json!(alias);
    }
    call(
        router,
        "PUT",
        &format!("/assets/{asset_id}/properties/{property}"),
        Some(body),
    )
    .await
}

/// `POST /timeseries/associate?alias=…&assetId=…&propertyId=…`.
async fn associate(
    router: &MultiServiceRouter,
    alias: &str,
    asset_id: &str,
    property: &str,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/timeseries/associate?alias={alias}&assetId={asset_id}&propertyId={property}"),
        Some(json!({})),
    )
    .await
}

/// `POST /timeseries/disassociate?alias=…&assetId=…&propertyId=…`.
async fn disassociate(
    router: &MultiServiceRouter,
    alias: &str,
    asset_id: &str,
    property: &str,
) -> (u16, Value) {
    call(
        router,
        "POST",
        &format!("/timeseries/disassociate?alias={alias}&assetId={asset_id}&propertyId={property}"),
        Some(json!({})),
    )
    .await
}

/// The ARN a time series carries, written out by hand as the oracle: the
/// partition, the service, the region the request was made in, the account the
/// emulator mints under, and the series' OWN id.
fn series_arn(time_series_id: &str) -> String {
    format!(
        "arn:aws:iotsitewise:{REGION}:{}:time-series/{time_series_id}",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// The sentence a pair that contains no time series is refused with, written out
/// by hand as the oracle: fixed text around the two ids the request carried.
fn pair_absence(asset_label: &str, property_label: &str) -> String {
    format!("Provided assetId {asset_label} propertyId {property_label} didn't contain timeSeries")
}

/// The `message` of a refusal body.
fn message(body: &Value) -> &str {
    body.get("message").and_then(Value::as_str).unwrap_or("")
}

/// Assert `described` reports the series `expected_id` with the ARN that id
/// builds, whatever else it carries.
fn assert_identity(case: &str, described: &Value, expected_id: &str) {
    assert_eq!(
        described["timeSeriesId"].as_str().unwrap_or(""),
        expected_id,
        "case {case:?}: expected timeSeriesId {expected_id:?}, got {described}"
    );
    assert_eq!(
        described["timeSeriesArn"].as_str().unwrap_or(""),
        series_arn(expected_id),
        "case {case:?}: expected the ARN of {expected_id:?}, got {described}"
    );
}

#[tokio::test]
async fn a_time_series_keeps_its_identity_as_it_moves_between_asset_properties() {
    let (router, asset_id, properties) = asset_fixture().await;
    // No two streams of this account may report one id.
    let mut seen: HashSet<String> = HashSet::new();

    for row in moves() {
        let Move {
            case,
            alias,
            from,
            to,
            attach,
        } = row;
        let from_id = property_id(&properties, from);
        let to_id = property_id(&properties, to);

        // --- the stream, attached to the property it starts on --------------
        let (status, bound) = update_property(&router, &asset_id, &from_id, Some(alias)).await;
        assert_eq!(status, 200, "case {case:?}: binding got {status} {bound}");
        let (status, by_alias) = describe(&router, &format!("alias={alias}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the alias must name its stream, got {status} {by_alias}"
        );
        let series_id = by_alias["timeSeriesId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no timeSeriesId in {by_alias}"))
            .to_string();

        // The id is the STREAM's: a modelled `ID`-shaped value of its own, not
        // either half of the pair it is attached to and not the two joined.
        assert!(
            is_modelled_id(&series_id),
            "case {case:?}: timeSeriesId {series_id:?} is not a modelled id"
        );
        for (dimension, derived) in [
            ("the assetId", asset_id.clone()),
            ("the propertyId", from_id.clone()),
            ("the pair joined by a dot", format!("{asset_id}.{from_id}")),
            ("the pair joined the other way", format!("{from_id}.{asset_id}")),
        ] {
            assert_ne!(
                series_id, derived,
                "case {case:?}: timeSeriesId must not be {dimension}, got {series_id:?}"
            );
        }
        assert!(
            seen.insert(series_id.clone()),
            "case {case:?}: timeSeriesId {series_id:?} is shared with another stream"
        );
        assert_identity(case, &by_alias, &series_id);

        // The pair it is attached to names the same one series, and so does the
        // listing: one stream, one identity, whichever read reports it.
        let (status, by_pair) =
            describe(&router, &format!("assetId={asset_id}&propertyId={from_id}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the pair must name the stream, got {status} {by_pair}"
        );
        assert_identity(case, &by_pair, &series_id);
        let (_, summaries) = list(&router, &format!("assetId={asset_id}")).await;
        let listed = summary_of(&summaries, &from_id)
            .unwrap_or_else(|| panic!("case {case:?}: the stream is not listed"));
        assert_identity(case, &listed, &series_id);

        // --- detached: the stream keeps the id, the pair keeps none ---------
        let (status, detached) = disassociate(&router, alias, &asset_id, &from_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the disassociate got {status} {detached}"
        );
        let (status, standing) = describe(&router, &format!("alias={alias}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the detached stream must still be addressable, got {status} {standing}"
        );
        assert_identity(case, &standing, &series_id);
        assert!(
            standing.get("assetId").is_none_or(Value::is_null)
                && standing.get("propertyId").is_none_or(Value::is_null),
            "case {case:?}: a detached stream names no asset property, got {standing}"
        );
        let (status, orphaned) =
            describe(&router, &format!("assetId={asset_id}&propertyId={from_id}")).await;
        assert_eq!(
            status, 404,
            "case {case:?}: the pair owns no series now, got {status} {orphaned}"
        );
        assert_eq!(
            error_code(&orphaned),
            "ResourceNotFoundException",
            "case {case:?}: unexpected error code in {orphaned}"
        );
        assert_eq!(
            message(&orphaned),
            pair_absence(&asset_id, &from_id),
            "case {case:?}: unexpected refusal in {orphaned}"
        );
        let (_, summaries) = list(&router, &format!("assetId={asset_id}")).await;
        assert!(
            summary_of(&summaries, &from_id).is_none(),
            "case {case:?}: the detached pair is still listed as a series"
        );

        // --- attached again: the SAME series, on the new pair ---------------
        let (status, attached) = match attach {
            Attach::Associate => associate(&router, alias, &asset_id, &to_id).await,
            Attach::UpdateBinds => {
                update_property(&router, &asset_id, &to_id, Some(alias)).await
            }
        };
        assert_eq!(
            status, 200,
            "case {case:?}: attaching the stream got {status} {attached}"
        );
        let (status, moved) = describe(&router, &format!("alias={alias}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the moved stream must be addressable, got {status} {moved}"
        );
        assert_identity(case, &moved, &series_id);
        assert_eq!(
            (
                moved["assetId"].as_str().unwrap_or(""),
                moved["propertyId"].as_str().unwrap_or("")
            ),
            (asset_id.as_str(), to_id.as_str()),
            "case {case:?}: the stream must name the pair it moved to, got {moved}"
        );
        let (status, by_new_pair) =
            describe(&router, &format!("assetId={asset_id}&propertyId={to_id}")).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the new pair must name the stream, got {status} {by_new_pair}"
        );
        assert_identity(case, &by_new_pair, &series_id);
        let (_, summaries) = list(&router, &format!("assetId={asset_id}")).await;
        let listed = summary_of(&summaries, &to_id)
            .unwrap_or_else(|| panic!("case {case:?}: the moved stream is not listed"));
        assert_identity(case, &listed, &series_id);

        // Leave the asset as the next row found it: the stream goes back to
        // standing on its own, so one row's binding cannot answer another's.
        let (status, cleared) = disassociate(&router, alias, &asset_id, &to_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: clearing up got {status} {cleared}"
        );
    }
}

#[tokio::test]
async fn a_filtered_listing_that_selects_no_series_is_an_empty_page() {
    let (router, asset_id, properties) = asset_fixture().await;
    let flow = property_id(&properties, "FlowIn");
    let alias = "/plant/line/flow";
    let (status, bound) = update_property(&router, &asset_id, &flow, Some(alias)).await;
    assert_eq!(status, 200, "binding the alias got {status} {bound}");

    // The filter really filters: the row below that selects the stream finds it,
    // so the empty answers are about the filter and not about an empty store.
    let (_, matched) = list(&router, &format!("aliasPrefix={alias}")).await;
    assert_eq!(
        matched.len(),
        1,
        "the alias prefix must select the one stream under it, got {matched:?}"
    );

    // `assetId` and `aliasPrefix` select among the series the account holds, so
    // a filter that selects none is an empty page and not an absence. The rows
    // differ along which filter misses and how: an id nothing was stored under,
    // an `externalId:` label nothing answers to, a prefix no alias starts with,
    // a type no stream of this store has, and two filters that each select
    // something but nothing together.
    let rows: Vec<(&str, String)> = vec![
        ("an assetId nothing was stored under", format!("assetId={ABSENT_ID}")),
        (
            "an externalId label nothing answers to",
            "assetId=externalId:no-such-line".to_string(),
        ),
        (
            "a prefix no alias starts with",
            "aliasPrefix=/no/such/prefix".to_string(),
        ),
        (
            "a prefix that is a strict extension of a bound alias",
            format!("aliasPrefix={alias}/deeper"),
        ),
        (
            "a type no stream of this store has",
            "timeSeriesType=DISASSOCIATED".to_string(),
        ),
        (
            "an asset that holds series and a prefix that matches none of them",
            format!("assetId={asset_id}&aliasPrefix=/no/such/prefix"),
        ),
        (
            "an absent asset and a prefix that does match",
            format!("assetId={ABSENT_ID}&aliasPrefix={alias}"),
        ),
    ];
    for (case, query) in rows {
        let (body, summaries) = list(&router, &query).await;
        assert!(
            summaries.is_empty(),
            "case {case:?}: expected an empty page, got {summaries:?}"
        );
        assert!(
            body.get("nextToken").is_none_or(Value::is_null),
            "case {case:?}: an empty page resumes nothing, got {body}"
        );
    }
}

#[tokio::test]
async fn attaching_an_already_attached_alias_is_the_modelled_conflict() {
    let (router, asset_id, properties) = asset_fixture().await;

    // The rows differ along which pair the request would attach the stream to:
    // another property of the same data type, and a property of another data
    // type. Beside them, attaching it to the very property that holds it is the
    // state the caller asked for, so it is served rather than refused — the
    // contrast that keeps the conflict about a CHANGE of attachment.
    let flow_in = property_id(&properties, "FlowIn");
    let flow_out = property_id(&properties, "FlowOut");
    let count = property_id(&properties, "CountA");
    let alias = "/plant/line/flow";
    let (status, bound) = update_property(&router, &asset_id, &flow_in, Some(alias)).await;
    assert_eq!(status, 200, "binding the alias got {status} {bound}");

    for (case, target) in [
        ("another property of the same data type", flow_out.clone()),
        ("a property of another data type", count.clone()),
    ] {
        let (status, refused) = associate(&router, alias, &asset_id, &target).await;
        assert_eq!(
            status, 409,
            "case {case:?}: an attached alias is a conflict, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ConflictingOperationException",
            "case {case:?}: unexpected error code in {refused}"
        );
        // The message names the attachment that EXISTS, not the pair the refused
        // request asked for.
        assert_eq!(
            message(&refused),
            format!("Alias {alias} has already attached to assetId {asset_id} propertyId {flow_in}"),
            "case {case:?}: unexpected refusal in {refused}"
        );
        // Nothing moved: the stream is still attached where it was.
        let (status, still) = describe(&router, &format!("alias={alias}")).await;
        assert_eq!(status, 200, "case {case:?}: got {status} {still}");
        assert_eq!(
            still["propertyId"].as_str().unwrap_or(""),
            flow_in,
            "case {case:?}: the refused request moved the stream, got {still}"
        );
    }

    // Attaching it where it already is asks for the state the store is in.
    let (status, served) = associate(&router, alias, &asset_id, &flow_in).await;
    assert_eq!(
        status, 200,
        "attaching a stream to the property it is on got {status} {served}"
    );

    // And once the stream behind the alias is DELETED, the property keeps the
    // binding and owns no stream — so there is no attachment to conflict with and
    // nothing to attach: the request is the absence it is, in the sentence the
    // read of that alias states, and no conflict naming a stream that is gone.
    let (status, deleted) = call(
        &router,
        "POST",
        &format!("/timeseries/delete?alias={alias}"),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, 200, "DeleteTimeSeries: got {status} {deleted}");
    for (case, target) in [
        ("the property that carries the alias", flow_in.clone()),
        ("another property", flow_out.clone()),
    ] {
        let (status, refused) = associate(&router, alias, &asset_id, &target).await;
        assert_eq!(
            status, 404,
            "case {case:?}: the alias holds no stream to attach, got {status} {refused}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: unexpected error code in {refused}"
        );
        assert_eq!(
            message(&refused),
            format!("Provided Alias {alias} didn't contain timeSeries"),
            "case {case:?}: unexpected refusal in {refused}"
        );
    }
}
