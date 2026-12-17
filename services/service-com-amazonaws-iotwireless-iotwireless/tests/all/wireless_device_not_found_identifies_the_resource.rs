// SPDX-License-Identifier: CC0-1.0

//! What a wireless-device `ResourceNotFoundException` IDENTIFIES, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with
//! a signed `http::Request` — so what is asserted is what an SDK client sees, not a
//! handler return value.
//!
//! The rule under test, asserted over a SET of requests rather than one: a 404 a
//! wireless-device lookup answers reports BOTH optional members the error shape permits —
//! `ResourceId` the identifier the request addressed the device by, whichever modelled
//! identifier kind that is, and `ResourceType` the kind of resource the operation reads,
//! one fixed string — so the fault is attributable without re-parsing its sentence. The
//! rows differ along the identifier KIND (every modelled `WirelessDeviceIdType`), the
//! identifier's FORM (a minted id, an EUI, a thing name, a Sidewalk serial, a value in no
//! id form), and WHETHER the device ever existed (never created, or created and then
//! deleted).
//!
//! The wire harness is the one every suite in this crate shares: `tests/all/*.rs` are
//! modules of ONE test target, so `router`, `call` and `error_code` come from there rather
//! than being copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::destination_and_wireless_device_lifecycle::{call, error_code, router};

/// The identifier kinds `GetWirelessDevice` accepts, from the model-generated constant,
/// so the table below cannot miss a kind the model grows.
/// Source: `smithy_query(query="shape", shape="WirelessDeviceIdType")`.
const WIRELESS_DEVICE_ID_TYPES: &[&str] =
    service_com_amazonaws_iotwireless_iotwireless::ops::types::WIRELESS_DEVICE_ID_TYPE_VALUES;

/// The `ResourceType` a wireless device's refusals name: the resource class the operation
/// reads, fixed text. Spelled out here rather than imported, so a changed value fails this
/// suite.
const DEVICE_RESOURCE_TYPE: &str = "WirelessDevice";

/// The sentence the device's own reader and delete refuse an identifier the account holds
/// no device under with. Spelled out here for the same reason.
const DEVICE_RECORD_NOT_FOUND: &str = "WirelessDevice record not found";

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

/// Create one wireless device from `body` and return its minted `Id`.
async fn seed_device(router: &MultiServiceRouter, case: &str, body: Value) -> String {
    let (status, created) = call(router, Method::POST, "/wireless-devices", Some(body)).await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "case {case:?}: seeding a wireless device: expected 201, got {status} {created}"
    );
    created["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no Id in {created}"))
        .to_string()
}

/// Read a device by one identifier kind and assert it RESOLVES, so the refusals below are
/// about a device that is gone rather than about a lookup that never worked.
async fn assert_resolves(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    identifier_type: &str,
    expected_id: &str,
) {
    let (status, body) = call(
        router,
        Method::GET,
        &format!("/wireless-devices/{identifier}?identifierType={identifier_type}"),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "case {case:?}: identifierType={identifier_type} must resolve, got {status} {body}"
    );
    assert_eq!(
        body["Id"].as_str(),
        Some(expected_id),
        "case {case:?}: identifierType={identifier_type} resolved to {:?}, expected \
         {expected_id}",
        body["Id"]
    );
}

/// Drive one `GetWirelessDevice` that must not resolve and assert the WHOLE refusal body:
/// the status, the error class, the sentence, and the two identifying members.
async fn assert_refusal_identifies(
    router: &MultiServiceRouter,
    case: &str,
    identifier: &str,
    identifier_type: &str,
) {
    let uri = format!("/wireless-devices/{identifier}?identifierType={identifier_type}");
    let (status, body) = call(router, Method::GET, &uri, None).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "case {case:?}: expected 404 from GET {uri}, got {status} {body}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {body}"
    );
    assert_eq!(
        body["Message"].as_str(),
        Some(DEVICE_RECORD_NOT_FOUND),
        "case {case:?}: expected Message {DEVICE_RECORD_NOT_FOUND:?}, got {body}"
    );
    assert_eq!(
        body["ResourceId"].as_str(),
        Some(identifier),
        "case {case:?}: expected ResourceId {identifier:?}, got {body}"
    );
    assert_eq!(
        body["ResourceType"].as_str(),
        Some(DEVICE_RESOURCE_TYPE),
        "case {case:?}: expected ResourceType {DEVICE_RESOURCE_TYPE:?}, got {body}"
    );
}

/// An identifier whose characters are meaningful INSIDE the error envelope is reported in
/// `ResourceId` exactly as the request addressed the device by it, and the body a client
/// parses is still one well-formed envelope: the member is data the serializer encodes,
/// not text spliced into the body.
#[tokio::test]
async fn an_identifier_carrying_envelope_characters_is_reported_as_data() {
    let router = router();

    // (the case, how the request spells the identifier in the URI path, the identifier the
    // service therefore addressed the device by). A path label is percent-decoded, so the
    // rows that carry a character a URI may not hold raw send it encoded and expect the
    // decoded character back.
    let rows = [
        ("a double quote", "a%22b", "a\"b"),
        ("a backslash", "a%5Cb", "a\\b"),
        ("a brace and a colon", "%7B%22Message%22:1%7D", "{\"Message\":1}"),
        ("an XML element", "%3CResourceId%3E", "<ResourceId>"),
        ("an ampersand entity", "a&amp;b", "a&amp;b"),
        ("a quote and a comma", "a'b,c", "a'b,c"),
    ];

    for (case, in_uri, addressed) in rows {
        let uri = format!("/wireless-devices/{in_uri}?identifierType=WirelessDeviceId");
        let (status, body) = call(&router, Method::GET, &uri, None).await;
        assert_eq!(
            status,
            StatusCode::NOT_FOUND,
            "case {case:?}: expected 404 from GET {uri}, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {body}"
        );
        assert_eq!(
            body["ResourceId"].as_str(),
            Some(addressed),
            "case {case:?}: expected ResourceId {addressed:?}, got {body}"
        );
        assert_eq!(
            body["ResourceType"].as_str(),
            Some(DEVICE_RESOURCE_TYPE),
            "case {case:?}: expected ResourceType {DEVICE_RESOURCE_TYPE:?}, got {body}"
        );
        // The envelope carries exactly the three members and nothing the identifier
        // injected: a body that had been spliced would either fail to parse (and so carry
        // no error code above) or grow a member of its own.
        let mut members: Vec<&str> = body
            .as_object()
            .unwrap_or_else(|| panic!("case {case:?}: expected a JSON object, got {body}"))
            .keys()
            .map(String::as_str)
            .filter(|member| !member.starts_with("__"))
            .collect();
        members.sort_unstable();
        assert_eq!(
            members,
            vec!["Message", "ResourceId", "ResourceType"],
            "case {case:?}: expected only the modelled members, got {body}"
        );
    }
}

/// A device that WAS there and was deleted is refused by every identifier kind that used
/// to resolve it, and each refusal names back the identifier that call addressed — the
/// minted id, the `DevEui`, the thing name or the Sidewalk serial — with the device's own
/// resource class.
#[tokio::test]
async fn a_deleted_device_is_refused_naming_the_identifier_the_request_carried() {
    let router = router();
    seed_destination(&router, "GoneLoRaDest").await;
    seed_destination(&router, "GoneSidewalkDest").await;

    let dev_eui = "0102030405060708";
    let manufacturing_sn = "SMSN0000000000000042";

    // Two devices, so the table covers both device types and the identifier kinds each
    // one is addressable by.
    let lorawan = seed_device(
        &router,
        "a LoRaWAN device",
        json!({
            "Type": "LoRaWAN",
            "Name": "gone-lorawan",
            "DestinationName": "GoneLoRaDest",
            "LoRaWAN": { "DevEui": dev_eui },
        }),
    )
    .await;
    let sidewalk = seed_device(
        &router,
        "a Sidewalk device",
        json!({
            "Type": "Sidewalk",
            "Name": "gone-sidewalk",
            "DestinationName": "GoneSidewalkDest",
            "Sidewalk": {
                "DeviceProfileId": "dp-gone-sidewalk",
                "SidewalkManufacturingSn": manufacturing_sn,
            },
        }),
    )
    .await;

    // (the case, the identifier, its kind, the device it resolves to while it exists)
    let lookups = [
        (
            "the LoRaWAN device by its minted id",
            lorawan.clone(),
            "WirelessDeviceId",
            lorawan.clone(),
        ),
        (
            "the LoRaWAN device by its DevEui",
            dev_eui.to_string(),
            "DevEui",
            lorawan.clone(),
        ),
        (
            "the Sidewalk device by its minted id",
            sidewalk.clone(),
            "WirelessDeviceId",
            sidewalk.clone(),
        ),
        (
            "the Sidewalk device by its manufacturing serial",
            manufacturing_sn.to_string(),
            "SidewalkManufacturingSn",
            sidewalk.clone(),
        ),
    ];

    for (case, identifier, identifier_type, device) in &lookups {
        assert_resolves(&router, case, identifier, identifier_type, device).await;
    }

    for (case, device) in [("the LoRaWAN device", &lorawan), ("the Sidewalk device", &sidewalk)] {
        let (status, body) = call(
            &router,
            Method::DELETE,
            &format!("/wireless-devices/{device}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {case:?}: deleting it: expected 204, got {status} {body}"
        );
    }

    for (case, identifier, identifier_type, _) in &lookups {
        assert_refusal_identifies(&router, case, identifier, identifier_type).await;
    }
}

/// Every modelled identifier kind, over identifiers of the FORM that kind takes which
/// nothing was ever created under, reports the addressed identifier verbatim and the
/// device's resource class — while the one device this account does hold keeps resolving,
/// so the refusals are lookups that found nothing rather than a reader that refuses
/// everything.
#[tokio::test]
async fn every_identifier_kind_reports_the_addressed_identifier_and_the_device_class() {
    let router = router();
    seed_destination(&router, "AbsentDest").await;
    let held = seed_device(
        &router,
        "the device the account holds",
        json!({
            "Type": "LoRaWAN",
            "DestinationName": "AbsentDest",
            "LoRaWAN": { "DevEui": "00000000000000ff" },
        }),
    )
    .await;

    // (the modelled identifier kind, identifiers of the shape that kind takes which
    // nothing holds: a minted-form id and a value in no id form for the id kind, EUIs for
    // the EUI kind, thing names for the thing kind, serials for the Sidewalk kind).
    let per_kind: [(&str, &[&str]); 4] = [
        (
            "WirelessDeviceId",
            &[
                "3f2504e0-4f89-41d3-9a0c-0305e82c3301",
                "7b1e9c52-88aa-4c1b-8bb1-3d4e5f607182",
                "not-an-id",
                "x",
            ],
        ),
        ("DevEui", &["0f0e0d0c0b0a0908", "ffffffffffffffff", "0"]),
        ("ThingName", &["absent-thing", "thing_with_underscores", "T"]),
        (
            "SidewalkManufacturingSn",
            &["SMSN0000000000000099", "SMSNFFFFFFFFFFFFFFFF"],
        ),
    ];

    // The modelled catalog must be covered, so a model that grows an identifier kind fails
    // here rather than going untested.
    for identifier_type in WIRELESS_DEVICE_ID_TYPES {
        assert!(
            per_kind.iter().any(|(kind, _)| kind == identifier_type),
            "the table must cover the modelled identifier kind {identifier_type:?}"
        );
    }

    for (identifier_type, identifiers) in per_kind {
        for identifier in identifiers {
            let case = format!("identifierType={identifier_type}, identifier={identifier:?}");
            assert_refusal_identifies(&router, &case, identifier, identifier_type).await;
        }
    }

    assert_resolves(
        &router,
        "the device the account holds",
        &held,
        "WirelessDeviceId",
        &held,
    )
    .await;
}
