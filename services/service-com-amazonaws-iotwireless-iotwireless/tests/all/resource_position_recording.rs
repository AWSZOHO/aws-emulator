// SPDX-License-Identifier: CC0-1.0

//! The POSITION a wireless device or a wireless gateway carries, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded
//! request:
//!
//! * a position recorded against a resource is persisted ON that resource and reported back
//!   byte for byte by its reader, over a table of payloads and for BOTH resource kinds, with
//!   the last write winning;
//! * a resource the account holds that nothing has located reports NO payload rather than
//!   one it never carried;
//! * the pair a position call addresses — a `PositionResourceType` and an identifier of that
//!   kind — is resolved only in the store that kind owns, so an identifier that store does
//!   not hold is refused with the position pair's OWN `ResourceNotFoundException` sentence
//!   (not either resource kind's), reporting the pair the request addressed, and nothing is
//!   written: an identifier nothing was created under, one whose resource was deleted, and
//!   one that names a resource of the OTHER kind;
//! * the payload is bounded, and a payload past that bound is refused as bad input while the
//!   position already recorded is left as it was.
//!
//! The wire harness is the one every suite in this crate shares: `tests/all/*.rs` are
//! modules of ONE test target, so `request_signed_for`, `call`, `error_code` and `router`
//! come from there rather than being copied.

use bytes::Bytes;
use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The payload ceiling and the refusal wording the service declares, so this suite asserts
/// what the implementation holds itself to rather than values copied by hand.
use service_com_amazonaws_iotwireless_iotwireless::state::MAX_GEO_JSON_PAYLOAD_BYTES;

use super::destination_and_wireless_device_lifecycle::{
    call, error_code, request_signed_for, router, REGION,
};

/// `PositionResourceType`'s modelled values — the catalog both operations address a
/// resource by, from the model-generated constant, so the table below cannot miss a kind the
/// model grows.
const POSITION_RESOURCE_TYPES: &[&str] =
    service_com_amazonaws_iotwireless_iotwireless::ops::types::POSITION_RESOURCE_TYPE_VALUES;

/// The sentence the position pair refuses a resource it cannot resolve with. Spelled out
/// here rather than imported, so a changed sentence fails this suite.
///
/// RECORDED: a position write to a deleted wireless gateway, and one naming a resource under
/// the other `PositionResourceType`, are both refused with exactly this text — NOT with the
/// wording either resource kind's own operations use, which the two sentences below are and
/// which this suite asserts the refusal is not.
const POSITION_NOT_FOUND: &str = "Resource not found.";

/// The sentence the wireless device's own operations refuse an id the account holds no
/// device under with.
const DEVICE_RECORD_NOT_FOUND: &str = "WirelessDevice record not found";

/// The sentence the wireless gateway's own operations refuse such an id with.
const GATEWAY_RECORD_NOT_FOUND: &str = "Wireless Gateway doesn't exist";

/// Ids in the form `PositionResourceIdentifier` publishes that nothing was ever created
/// under.
const ABSENT_ID: &str = "3f2504e0-4f89-41d3-9a0c-0305e82c3301";
const OTHER_ABSENT_ID: &str = "7b1e9c52-88aa-4c1b-8bb1-3d4e5f607182";

/// The path both position operations address a resource on.
/// Source: `smithy_query(query="operation", operation="UpdateResourcePosition")`.
fn position_uri(resource_type: &str, resource_identifier: &str) -> String {
    format!("/resource-positions/{resource_identifier}?resourceType={resource_type}")
}

/// Dispatch one call and return its status plus the RAW response body.
///
/// `GeoJsonPayload` is an `@httpPayload` blob, so the position travels as the body's own
/// bytes in both directions: the shared `call` helper parses the body into JSON, which
/// cannot answer whether what came back is byte for byte what went in.
async fn call_raw(
    router: &MultiServiceRouter,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Bytes) {
    let response = router
        .dispatch(request_signed_for(Some(REGION), method, uri, body))
        .await;
    let status = response.status();
    (status, response.into_body())
}

/// The bytes a request body carries on the wire, which is what the service stores for a blob
/// payload: the same rendering the shared request builder performs.
fn payload_bytes(payload: &Value) -> Vec<u8> {
    serde_json::to_vec(payload).expect("serialize payload")
}

/// Record `payload` as the position of one resource.
async fn update_position(
    router: &MultiServiceRouter,
    resource_type: &str,
    resource_identifier: &str,
    payload: Option<Value>,
) -> (StatusCode, Value) {
    call(
        router,
        Method::PATCH,
        &position_uri(resource_type, resource_identifier),
        payload,
    )
    .await
}

/// Read one resource's position back as the bytes the reader answers with.
async fn get_position(
    router: &MultiServiceRouter,
    resource_type: &str,
    resource_identifier: &str,
) -> (StatusCode, Bytes) {
    call_raw(
        router,
        Method::GET,
        &position_uri(resource_type, resource_identifier),
        None,
    )
    .await
}

/// Create one destination, so the devices below have something to register against.
async fn seed_destination(router: &MultiServiceRouter, name: &str) {
    let (status, body) = call(
        router,
        Method::POST,
        "/destinations",
        Some(json!({
            "Name": name,
            "ExpressionType": "RuleName",
            "Expression": format!("rule-for-{name}"),
            "RoleArn": "arn:aws:iam::000000000000:role/iotwireless-destination",
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "seeding destination {name}: expected 201, got {status} {body}"
    );
}

/// Create one wireless device and return its minted `Id`.
async fn seed_device(router: &MultiServiceRouter, destination: &str) -> String {
    let (status, created) = call(
        router,
        Method::POST,
        "/wireless-devices",
        Some(json!({ "Type": "LoRaWAN", "DestinationName": destination })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "seeding a wireless device: expected 201, got {status} {created}"
    );
    created["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("seeding a wireless device: no Id in {created}"))
        .to_string()
}

/// Create one wireless gateway and return its minted `Id`.
async fn seed_gateway(router: &MultiServiceRouter, gateway_eui: &str) -> String {
    let (status, created) = call(
        router,
        Method::POST,
        "/wireless-gateways",
        Some(json!({ "LoRaWAN": { "GatewayEui": gateway_eui, "RfRegion": "US915" } })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "seeding a wireless gateway: expected 201, got {status} {created}"
    );
    created["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("seeding a wireless gateway: no Id in {created}"))
        .to_string()
}

/// One resource of each modelled kind, each holding no position yet.
struct Resources {
    router: MultiServiceRouter,
    device: String,
    gateway: String,
}

async fn seed_one_of_each_kind() -> Resources {
    let router = router();
    seed_destination(&router, "PositionDest").await;
    let device = seed_device(&router, "PositionDest").await;
    let gateway = seed_gateway(&router, "0102030405060708").await;
    Resources {
        router,
        device,
        gateway,
    }
}

impl Resources {
    /// The identifier this store holds under `resource_type`.
    fn identifier(&self, resource_type: &str) -> &str {
        match resource_type {
            "WirelessDevice" => &self.device,
            "WirelessGateway" => &self.gateway,
            other => panic!("the suite holds no resource of kind {other:?}"),
        }
    }
}

/// The payloads the table records: the rows differ along the GeoJSON object they carry —
/// geometry type, coordinate sign and magnitude, an altitude member, nested properties and
/// non-ASCII text — so what is asserted is that the service keeps whatever it was given
/// rather than one shape of it.
///
/// Source for the member's form: `GeoJsonPayload` is "The position information of the
/// resource, displayed as a JSON payload. The payload uses the GeoJSON format"
/// (`smithy_query(query="operation", operation="UpdateResourcePosition")`).
fn position_payloads() -> Vec<(&'static str, Value)> {
    vec![
        (
            "a WGS84 point",
            json!({ "type": "Point", "coordinates": [-122.3321, 47.6062] }),
        ),
        (
            "a point with an altitude",
            json!({ "type": "Point", "coordinates": [13.405, 52.52, 34.5] }),
        ),
        (
            "a point at the antimeridian and the south pole",
            json!({ "type": "Point", "coordinates": [180.0, -90.0] }),
        ),
        (
            "a feature with properties",
            json!({
                "type": "Feature",
                "geometry": { "type": "Point", "coordinates": [2.2945, 48.8584] },
                "properties": { "horizontalAccuracy": 12.5, "verticalAccuracy": 3 },
            }),
        ),
        (
            "a feature whose properties carry non-ascii text",
            json!({
                "type": "Feature",
                "geometry": { "type": "Point", "coordinates": [8.5417, 47.3769] },
                "properties": { "name": "Zürich Hauptbahnhof — Gleis 7" },
            }),
        ),
        (
            "a line string",
            json!({
                "type": "LineString",
                "coordinates": [[-0.1276, 51.5072], [-0.1419, 51.5014]],
            }),
        ),
    ]
}

/// A payload whose wire rendering is exactly `total` bytes: a point plus a filler string,
/// which grows the rendering one byte per filler character.
fn payload_of_exactly(total: usize) -> Value {
    let base = payload_bytes(&json!({
        "type": "Point",
        "coordinates": [1.0, 2.0],
        "properties": { "pad": "" },
    }))
    .len();
    assert!(
        total >= base,
        "a payload of {total} bytes is smaller than the {base}-byte frame around the filler"
    );
    json!({
        "type": "Point",
        "coordinates": [1.0, 2.0],
        "properties": { "pad": "x".repeat(total - base) },
    })
}

/// Assert `resource_type`/`identifier` reports exactly `expected` as its position.
async fn assert_reports_position(
    router: &MultiServiceRouter,
    case: &str,
    resource_type: &str,
    identifier: &str,
    expected: &[u8],
) {
    let (status, body) = get_position(router, resource_type, identifier).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "case {case:?}: expected 200 reading {resource_type} {identifier} back, got {status} \
         {:?}",
        String::from_utf8_lossy(&body)
    );
    assert_eq!(
        body.as_ref(),
        expected,
        "case {case:?}: expected the stored payload {:?}, got {:?}",
        String::from_utf8_lossy(expected),
        String::from_utf8_lossy(&body)
    );
}

/// A recorded position is persisted on the resource it was recorded against and reported
/// back byte for byte, for every modelled resource kind and over the whole payload table,
/// with a later update replacing what the resource held.
#[tokio::test]
async fn a_recorded_position_is_reported_back_byte_for_byte() {
    let resources = seed_one_of_each_kind().await;
    let payloads = position_payloads();

    // The modelled catalog must be covered, so a model that grows a resource kind fails
    // here rather than going untested.
    for resource_type in POSITION_RESOURCE_TYPES {
        assert!(
            ["WirelessDevice", "WirelessGateway"].contains(resource_type),
            "the suite must cover the modelled resource kind {resource_type:?}"
        );
    }

    for resource_type in POSITION_RESOURCE_TYPES {
        let identifier = resources.identifier(resource_type);
        for (case, payload) in &payloads {
            let case = format!("{resource_type}, {case}");
            let (status, answered) = update_position(
                &resources.router,
                resource_type,
                identifier,
                Some(payload.clone()),
            )
            .await;
            assert_eq!(
                status,
                StatusCode::NO_CONTENT,
                "case {case:?}: expected 204 from the update, got {status} {answered}"
            );
            // Each row overwrites the one before it, so a read after it reports the LAST
            // payload recorded and never an earlier one.
            assert_reports_position(
                &resources.router,
                &case,
                resource_type,
                identifier,
                &payload_bytes(payload),
            )
            .await;
        }
    }

    // The two kinds hold their own positions: the last payload recorded against each is
    // still the one its reader answers with, so one resource's update did not reach the
    // other's record.
    let last = payload_bytes(&payloads.last().expect("a payload table row").1);
    for resource_type in POSITION_RESOURCE_TYPES {
        assert_reports_position(
            &resources.router,
            &format!("{resource_type} keeps its own position"),
            resource_type,
            resources.identifier(resource_type),
            &last,
        )
        .await;
    }
}

/// A resource the account HOLDS that nothing has located yet holds no position, so its read
/// is refused rather than answered with a payload nobody recorded — while a request that
/// names no payload is accepted on it and leaves it unlocated.
#[tokio::test]
async fn an_unlocated_resource_holds_no_position() {
    let resources = seed_one_of_each_kind().await;

    for resource_type in POSITION_RESOURCE_TYPES {
        let identifier = resources.identifier(resource_type).to_string();
        let unlocated = Refusal {
            case: format!("a live {resource_type} nothing has located"),
            resource_type,
            resource_identifier: identifier.clone(),
        };
        assert_read_refused(&resources.router, &unlocated).await;

        // A call that carries no payload names no new position, so it changes nothing: the
        // resource is still one the account holds, and still one nothing has located.
        let (status, answered) =
            update_position(&resources.router, resource_type, &identifier, None).await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {resource_type:?}: expected 204 from a payload-less update, got {status} \
             {answered}"
        );
        assert_read_refused(&resources.router, &unlocated).await;

        // Once a position IS recorded, a payload-less update leaves that one as it was.
        let recorded = json!({ "type": "Point", "coordinates": [0.0, 0.0] });
        let (status, answered) = update_position(
            &resources.router,
            resource_type,
            &identifier,
            Some(recorded.clone()),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {resource_type:?}: expected 204 from the update, got {status} {answered}"
        );
        let (status, answered) =
            update_position(&resources.router, resource_type, &identifier, None).await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {resource_type:?}: expected 204 from a payload-less update, got {status} \
             {answered}"
        );
        assert_reports_position(
            &resources.router,
            &format!("{resource_type}, a payload-less update keeps the recorded position"),
            resource_type,
            &identifier,
            &payload_bytes(&recorded),
        )
        .await;
    }
}

/// One refusal row: the pair a position call addresses, and the case it stands for. The
/// whole refusal body is the same for every row, because the sentence belongs to the API
/// rather than to the kind of resource that did not resolve.
struct Refusal {
    case: String,
    resource_type: &'static str,
    resource_identifier: String,
}

/// Assert one call's whole refusal body: the status, the error class, the sentence, that the
/// sentence is this API's rather than either resource kind's own, and the two optional
/// members — which report the pair the REQUEST addressed, whichever kind that identifier
/// names elsewhere in the store.
async fn assert_call_refused(
    router: &MultiServiceRouter,
    row: &Refusal,
    operation: &str,
    method: Method,
    body: Option<Value>,
) {
    let (status, answered) = call(
        router,
        method,
        &position_uri(row.resource_type, &row.resource_identifier),
        body,
    )
    .await;
    let case = format!("{operation}, {}", row.case);
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "case {case:?}: expected 404, got {status} {answered}"
    );
    assert_eq!(
        error_code(&answered),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {answered}"
    );
    assert_eq!(
        answered["Message"].as_str(),
        Some(POSITION_NOT_FOUND),
        "case {case:?}: expected Message {POSITION_NOT_FOUND:?}, got {answered}"
    );
    // The sentence is the API's own: neither resource kind's wording reaches this pair,
    // whichever kind the request named.
    for other in [DEVICE_RECORD_NOT_FOUND, GATEWAY_RECORD_NOT_FOUND] {
        assert_ne!(
            answered["Message"].as_str(),
            Some(other),
            "case {case:?}: the refusal must not carry {other:?}, got {answered}"
        );
    }
    assert_eq!(
        (
            answered["ResourceId"].as_str(),
            answered["ResourceType"].as_str()
        ),
        (
            Some(row.resource_identifier.as_str()),
            Some(row.resource_type)
        ),
        "case {case:?}: expected the refusal to report the pair the request addressed, got \
         {answered}"
    );
}

/// Drive one row on the READ alone — for a pair the write side resolves (a resource that is
/// there, holding no position).
async fn assert_read_refused(router: &MultiServiceRouter, row: &Refusal) {
    assert_call_refused(router, row, "GetResourcePosition", Method::GET, None).await;
}

/// Drive one row on BOTH position operations, for a pair NEITHER can resolve.
async fn assert_refused(router: &MultiServiceRouter, row: &Refusal) {
    assert_call_refused(
        router,
        row,
        "UpdateResourcePosition",
        Method::PATCH,
        Some(json!({ "type": "Point", "coordinates": [1.0, 2.0] })),
    )
    .await;
    assert_read_refused(router, row).await;
}

/// An identifier the store the named kind owns does not hold is refused with the position
/// pair's own 404 — whether nothing was ever created under it, its resource was deleted, or
/// it names a resource of the OTHER kind — and the refusals persist nothing.
#[tokio::test]
async fn a_pair_the_store_does_not_hold_is_refused_with_this_apis_own_wording() {
    let resources = seed_one_of_each_kind().await;
    let router = &resources.router;

    // A resource of each kind that the refusals below must leave untouched.
    let kept = json!({ "type": "Point", "coordinates": [7.5, -3.25] });
    for resource_type in POSITION_RESOURCE_TYPES {
        let (status, answered) = update_position(
            router,
            resource_type,
            resources.identifier(resource_type),
            Some(kept.clone()),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "seeding a {resource_type} position: expected 204, got {status} {answered}"
        );
    }

    // A second device and a second gateway, deleted straight after, so the deleted-resource
    // rows address an id the account really did hold.
    let deleted_device = seed_device(router, "PositionDest").await;
    let (status, answered) = call(
        router,
        Method::DELETE,
        &format!("/wireless-devices/{deleted_device}"),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "deleting the device: expected 204, got {status} {answered}"
    );
    let deleted_gateway = seed_gateway(router, "0a0b0c0d0e0f0102").await;
    let (status, answered) = call(
        router,
        Method::DELETE,
        &format!("/wireless-gateways/{deleted_gateway}"),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "deleting the gateway: expected 204, got {status} {answered}"
    );

    let rows = [
        Refusal {
            case: "an id nothing was created under, as a device".to_string(),
            resource_type: "WirelessDevice",
            resource_identifier: ABSENT_ID.to_string(),
        },
        Refusal {
            case: "an id nothing was created under, as a gateway".to_string(),
            resource_type: "WirelessGateway",
            resource_identifier: OTHER_ABSENT_ID.to_string(),
        },
        Refusal {
            case: "a deleted device".to_string(),
            resource_type: "WirelessDevice",
            resource_identifier: deleted_device.clone(),
        },
        Refusal {
            case: "a deleted gateway".to_string(),
            resource_type: "WirelessGateway",
            resource_identifier: deleted_gateway.clone(),
        },
        Refusal {
            case: "a live device id addressed as a gateway".to_string(),
            resource_type: "WirelessGateway",
            resource_identifier: resources.device.clone(),
        },
        Refusal {
            case: "a live gateway id addressed as a device".to_string(),
            resource_type: "WirelessDevice",
            resource_identifier: resources.gateway.clone(),
        },
    ];
    for row in &rows {
        assert_refused(router, row).await;
    }

    // Every refusal above wrote nothing: each live resource still reports the position it
    // was given, under its own kind.
    let expected = payload_bytes(&kept);
    for resource_type in POSITION_RESOURCE_TYPES {
        assert_reports_position(
            router,
            &format!("{resource_type} after the refusals"),
            resource_type,
            resources.identifier(resource_type),
            &expected,
        )
        .await;
    }
}

/// The payload is bounded: one of exactly the largest accepted size is recorded, one byte
/// more is refused as bad input, and the refusal leaves the recorded position as it was.
#[tokio::test]
async fn a_payload_past_the_bound_is_refused_and_records_nothing() {
    let resources = seed_one_of_each_kind().await;
    let router = &resources.router;

    for resource_type in POSITION_RESOURCE_TYPES {
        let identifier = resources.identifier(resource_type);

        let largest = payload_of_exactly(MAX_GEO_JSON_PAYLOAD_BYTES);
        let largest_bytes = payload_bytes(&largest);
        assert_eq!(
            largest_bytes.len(),
            MAX_GEO_JSON_PAYLOAD_BYTES,
            "the bound case must render exactly {MAX_GEO_JSON_PAYLOAD_BYTES} bytes, got {}",
            largest_bytes.len()
        );
        let (status, answered) =
            update_position(router, resource_type, identifier, Some(largest)).await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {resource_type:?}: a payload at the bound must be accepted, got {status} \
             {answered}"
        );
        assert_reports_position(
            router,
            &format!("{resource_type}, a payload at the bound"),
            resource_type,
            identifier,
            &largest_bytes,
        )
        .await;

        let over = payload_of_exactly(MAX_GEO_JSON_PAYLOAD_BYTES + 1);
        let (status, answered) =
            update_position(router, resource_type, identifier, Some(over)).await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case {resource_type:?}: a payload past the bound must be refused, got {status} \
             {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "ValidationException",
            "case {resource_type:?}: expected ValidationException, got {answered}"
        );
        assert!(
            answered["Message"]
                .as_str()
                .is_some_and(|message| message.contains("GeoJsonPayload")
                    && message.contains(&MAX_GEO_JSON_PAYLOAD_BYTES.to_string())),
            "case {resource_type:?}: the refusal must name the member and the bound, got \
             {answered}"
        );
        // The refused call recorded nothing: the position at the bound is still the one the
        // reader answers with.
        assert_reports_position(
            router,
            &format!("{resource_type}, after the refused oversize payload"),
            resource_type,
            identifier,
            &largest_bytes,
        )
        .await;
    }
}
