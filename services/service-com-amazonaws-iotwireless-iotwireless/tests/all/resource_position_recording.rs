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
//!   as a GeoJSON DOCUMENT — the geometry the update submitted, plus the properties every
//!   held position carries (both accuracies and the instant the position is for) — over a
//!   table of payloads and for BOTH resource kinds, with the last write winning and an
//!   overwrite leaving a document as complete as the first write did;
//! * that document is announced as the JSON it is, not as an opaque download;
//! * a resource the account holds that nothing has located is REPORTED, with no position in
//!   the answer, rather than refused: the 404 is about the resource, not about what it
//!   carries;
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

/// The media type a position document is announced as.
const POSITION_MEDIA_TYPE: &str = "application/json";

/// The GeoJSON members a held position's own attributes are stated under.
const PROPERTIES: &str = "properties";
const HORIZONTAL_ACCURACY: &str = "horizontalAccuracy";
const VERTICAL_ACCURACY: &str = "verticalAccuracy";
const TIMESTAMP: &str = "timestamp";

/// The accuracy a position the caller SPECIFIED carries, which is what a read reports
/// whatever the update stated under those members. Source: `smithy_query(query="doc",
/// shape="Accuracy")` — "A value of '0.0' value indicates that position data is available.
/// This data corresponds to the position information that you specified instead of the
/// position computed by solver."
const SPECIFIED_ACCURACY: i64 = 0;

/// The path both position operations address a resource on.
/// Source: `smithy_query(query="operation", operation="UpdateResourcePosition")`.
fn position_uri(resource_type: &str, resource_identifier: &str) -> String {
    format!("/resource-positions/{resource_identifier}?resourceType={resource_type}")
}

/// Dispatch one call and return its status, the media type it announced and the RAW response
/// body.
///
/// `GeoJsonPayload` is an `@httpPayload` blob, so the position travels as the body's own
/// bytes in both directions: the shared `call` helper parses the body into JSON and discards
/// the headers, neither of which can answer what a client reading the document sees.
async fn call_raw(
    router: &MultiServiceRouter,
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Option<String>, Bytes) {
    let response = router
        .dispatch(request_signed_for(Some(REGION), method, uri, body))
        .await;
    let status = response.status();
    let media_type = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .map(ToString::to_string);
    (status, media_type, response.into_body())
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

/// Read one resource's position back: the status, the media type announced and the body's own
/// bytes.
async fn get_position(
    router: &MultiServiceRouter,
    resource_type: &str,
    resource_identifier: &str,
) -> (StatusCode, Option<String>, Bytes) {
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

/// Whether `text` is an instant in the printed DATE form a position's timestamp is reported
/// in: `EEE MMM dd HH:mm:ss zzz yyyy` — the weekday and month English abbreviations that form
/// names, a zero-padded day, a 24-hour time, the zone and a four-digit year.
fn is_printed_date(text: &str) -> bool {
    /// The weekday abbreviations the form's `EEE` field takes.
    const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    /// The month abbreviations its `MMM` field takes.
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let fields: Vec<&str> = text.split(' ').collect();
    let [weekday, month, day, time, zone, year] = fields[..] else {
        return false;
    };
    let digits = |field: &str, width: usize| {
        field.len() == width && field.chars().all(|c| c.is_ascii_digit())
    };
    let time_of_day = time.len() == 8
        && time
            .split(':')
            .enumerate()
            .all(|(index, field)| index < 3 && digits(field, 2));
    WEEKDAYS.contains(&weekday)
        && MONTHS.contains(&month)
        && digits(day, 2)
        && time_of_day
        && !zone.is_empty()
        && digits(year, 4)
}

/// Assert `resource_type`/`identifier` reports the position `submitted` recorded: a GeoJSON
/// document announced as JSON, carrying the members the update submitted and the properties
/// every held position states.
async fn assert_reports_position(
    router: &MultiServiceRouter,
    case: &str,
    resource_type: &str,
    identifier: &str,
    submitted: &Value,
) {
    let (status, media_type, body) = get_position(router, resource_type, identifier).await;
    let answered = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status,
        StatusCode::OK,
        "case {case:?}: expected 200 reading {resource_type} {identifier} back, got {status} \
         {answered:?}"
    );
    assert_eq!(
        media_type.as_deref(),
        Some(POSITION_MEDIA_TYPE),
        "case {case:?}: expected the document announced as {POSITION_MEDIA_TYPE:?}, got \
         {media_type:?}"
    );
    let document: Value = serde_json::from_slice(&body)
        .unwrap_or_else(|_| panic!("case {case:?}: the answered document must be JSON, got {answered:?}"));

    // Every member the update submitted beside the properties is held as submitted.
    let submitted_members = submitted
        .as_object()
        .unwrap_or_else(|| panic!("case {case:?}: the submitted payload must be an object"));
    for (member, value) in submitted_members {
        if member == PROPERTIES {
            continue;
        }
        assert_eq!(
            &document[member], value,
            "case {case:?}: expected {member} held as submitted, got {document}"
        );
    }

    // The properties the service states: both accuracies — the one a caller-specified
    // position carries — and an instant in the printed date form.
    let properties = document.get(PROPERTIES).unwrap_or_else(|| {
        panic!("case {case:?}: expected a properties object, got {document}")
    });
    let stated = submitted.get(PROPERTIES);
    for accuracy in [HORIZONTAL_ACCURACY, VERTICAL_ACCURACY] {
        assert_eq!(
            properties[accuracy].as_i64(),
            Some(SPECIFIED_ACCURACY),
            "case {case:?}: expected {accuracy} {SPECIFIED_ACCURACY}, got {document}"
        );
    }
    // Any other property the update stated is held too.
    for (member, value) in stated.and_then(Value::as_object).into_iter().flatten() {
        if member == TIMESTAMP || member == HORIZONTAL_ACCURACY || member == VERTICAL_ACCURACY {
            continue;
        }
        assert_eq!(
            &properties[member], value,
            "case {case:?}: expected the stated property {member} held, got {document}"
        );
    }
    let timestamp = properties[TIMESTAMP].as_str().unwrap_or_default();
    assert!(
        is_printed_date(timestamp),
        "case {case:?}: expected a printed date timestamp, got {timestamp:?} in {document}"
    );
}

/// A recorded position is persisted on the resource it was recorded against and reported
/// back as a complete GeoJSON document, for every modelled resource kind and over the whole
/// payload table, with a later update replacing what the resource held.
#[tokio::test]
async fn a_recorded_position_is_reported_back_as_a_geojson_document() {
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
            // payload recorded and never an earlier one — and the document an overwrite
            // leaves behind is as complete as the first write's.
            assert_reports_position(&resources.router, &case, resource_type, identifier, payload)
                .await;
        }
    }

    // The two kinds hold their own positions: the last payload recorded against each is
    // still the one its reader answers with, so one resource's update did not reach the
    // other's record.
    let last = payloads.last().expect("a payload table row").1.clone();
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

/// A resource the account HOLDS that nothing has located yet is REPORTED, with no position in
/// the answer rather than one nobody recorded and rather than the refusal reserved for a
/// resource that is not there — while a request that names no payload is accepted on it and
/// leaves it unlocated.
#[tokio::test]
async fn an_unlocated_resource_is_reported_with_no_position() {
    let resources = seed_one_of_each_kind().await;

    for resource_type in POSITION_RESOURCE_TYPES {
        let identifier = resources.identifier(resource_type).to_string();
        assert_reports_no_position(
            &resources.router,
            &format!("a live {resource_type} nothing has located"),
            resource_type,
            &identifier,
        )
        .await;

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
        assert_reports_no_position(
            &resources.router,
            &format!("a payload-less update leaves a {resource_type} unlocated"),
            resource_type,
            &identifier,
        )
        .await;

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
            &recorded,
        )
        .await;
    }
}

/// Assert `resource_type`/`identifier` is reported with NO position: a 200 whose body
/// carries no bytes at all, because the payload IS the body.
async fn assert_reports_no_position(
    router: &MultiServiceRouter,
    case: &str,
    resource_type: &str,
    identifier: &str,
) {
    let (status, _, body) = get_position(router, resource_type, identifier).await;
    let answered = String::from_utf8_lossy(&body).to_string();
    assert_eq!(
        status,
        StatusCode::OK,
        "case {case:?}: expected 200, got {status} {answered:?}"
    );
    assert!(
        body.is_empty(),
        "case {case:?}: expected no position in the answer, got {answered:?}"
    );
}

/// The properties a held position states, over the values an update can name them with: both
/// accuracies are the one a position the caller SPECIFIED carries, whatever the update stated
/// under them, and the instant is the one the update named — printed as a date — or the one
/// the position was recorded at.
#[tokio::test]
async fn the_stated_properties_are_the_accuracies_and_the_instant() {
    let resources = seed_one_of_each_kind().await;

    // (case, the properties the update states, the timestamp read back — `None` where it is
    // the recording instant, which is a per-run value and is asserted by its form alone). The
    // printed form of an instant the update names is the Java `Date` layout
    // `EEE MMM dd HH:mm:ss zzz yyyy`, worked out by hand here so the suite pins the rendering
    // rather than echoing the implementation's.
    let rows: &[(&str, Value, Option<&str>)] = &[
        (
            "properties naming neither accuracy nor an instant",
            json!({}),
            None,
        ),
        (
            "an instant on a winter day",
            json!({ "timestamp": "2018-11-30T18:35:24Z" }),
            Some("Fri Nov 30 18:35:24 UTC 2018"),
        ),
        (
            "an instant at midnight on a leap day, with both accuracies stated",
            json!({
                "timestamp": "2020-02-29T00:00:00Z",
                "horizontalAccuracy": 12,
                "verticalAccuracy": 4,
            }),
            Some("Sat Feb 29 00:00:00 UTC 2020"),
        ),
        (
            "an instant stated at an offset, with one accuracy stated",
            json!({ "timestamp": "2021-07-04T12:00:00+02:00", "horizontalAccuracy": 7 }),
            Some("Sun Jul 04 10:00:00 UTC 2021"),
        ),
        (
            "an instant with a sub-second fraction",
            json!({ "timestamp": "2026-01-02T03:04:05.750Z" }),
            Some("Fri Jan 02 03:04:05 UTC 2026"),
        ),
    ];

    for resource_type in POSITION_RESOURCE_TYPES {
        let identifier = resources.identifier(resource_type);
        for (case, properties, printed) in rows {
            let case = format!("{resource_type}, {case}");
            let payload = json!({
                "type": "Feature",
                "geometry": { "type": "Point", "coordinates": [8.5417, 47.3769] },
                "properties": properties.clone(),
            });
            let (status, answered) =
                update_position(&resources.router, resource_type, identifier, Some(payload)).await;
            assert_eq!(
                status,
                StatusCode::NO_CONTENT,
                "case {case:?}: expected 204 from the update, got {status} {answered}"
            );

            let (status, media_type, body) =
                get_position(&resources.router, resource_type, identifier).await;
            let document: Value = serde_json::from_slice(&body).unwrap_or_else(|_| {
                panic!(
                    "case {case:?}: expected a JSON document, got {status} {:?}",
                    String::from_utf8_lossy(&body)
                )
            });
            assert_eq!(
                (status, media_type.as_deref()),
                (StatusCode::OK, Some(POSITION_MEDIA_TYPE)),
                "case {case:?}: expected a 200 announced as {POSITION_MEDIA_TYPE:?}, got \
                 {status} {media_type:?}"
            );
            let stated = &document[PROPERTIES];
            assert_eq!(
                (
                    stated[HORIZONTAL_ACCURACY].as_i64(),
                    stated[VERTICAL_ACCURACY].as_i64()
                ),
                (Some(SPECIFIED_ACCURACY), Some(SPECIFIED_ACCURACY)),
                "case {case:?}: expected both accuracies {SPECIFIED_ACCURACY}, got {document}"
            );
            let timestamp = stated[TIMESTAMP].as_str().unwrap_or_default();
            match printed {
                Some(expected) => assert_eq!(
                    timestamp, *expected,
                    "case {case:?}: expected the timestamp {expected:?}, got {document}"
                ),
                // The recording instant is the clock's, so only its FORM is a requirement.
                None => assert!(
                    is_printed_date(timestamp),
                    "case {case:?}: expected a printed date timestamp, got {document}"
                ),
            }
        }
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
    for resource_type in POSITION_RESOURCE_TYPES {
        assert_reports_position(
            router,
            &format!("{resource_type} after the refusals"),
            resource_type,
            resources.identifier(resource_type),
            &kept,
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
            update_position(router, resource_type, identifier, Some(largest.clone())).await;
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
            &largest,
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
            &largest,
        )
        .await;
    }
}
