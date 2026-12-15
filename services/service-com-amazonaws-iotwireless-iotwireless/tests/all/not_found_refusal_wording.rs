// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a `ResourceNotFoundException`, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with
//! a signed `http::Request` — so what is asserted is what an SDK client sees, not a
//! handler return value.
//!
//! The rules under test, each asserted over a SET of requests rather than one:
//!
//! * the sentence a 404 carries belongs to the API that refuses, not to the kind of
//!   resource it could not resolve: the event-configuration pair names the kind of
//!   resource its `IdentifierType` addressed and the identifier the path carried, the
//!   thing-association pair names the member at fault, the device's own reader, update and
//!   delete carry their one fixed sentence, and the membership APIs spell the resource type
//!   and the requested id out;
//! * the two optional members `ResourceNotFoundException` permits (`ResourceId`,
//!   `ResourceType`) report the resource a lookup could not resolve — the identifier the
//!   request addressed it by and the kind of resource that identifier names — wherever the
//!   refusal is about a resource this service holds by id, whether or not the sentence
//!   spells that pair out, and are unset where the refusal is about a member rather than a
//!   resource (the thing-association pair, whose sentence names the member at fault);
//! * a `WirelessDeviceId` outside the form the refusal publishes is diagnosed on its
//!   FORMAT — quoting that form — BEFORE any lookup, so the caller is told the id is wrong
//!   rather than that the device does not exist, while every id this service mints passes
//!   that gate.
//!
//! The wire harness is the one every suite in this crate shares: `tests/all/*.rs` are
//! modules of ONE test target, so `router`, `call` and `error_code` come from there rather
//! than being copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::destination_and_wireless_device_lifecycle::{call, error_code, router};

/// `IdentifierType`'s modelled values — the catalog the event-configuration pair accepts,
/// from the model-generated constant, so the table below cannot miss a kind the model
/// grows.
const IDENTIFIER_TYPES: &[&str] =
    service_com_amazonaws_iotwireless_iotwireless::ops::types::IDENTIFIER_TYPE_VALUES;

/// The sentence the device's own reader, update and delete refuse an id the account holds
/// no device under with. Spelled out here rather than imported, so a changed sentence fails
/// this suite.
const DEVICE_RECORD_NOT_FOUND: &str = "WirelessDevice record not found";

/// The sentence the thing-association pair refuses such an id with — the same
/// `<member> doesn't exist` form as its refusal of a thing the AWS IoT registry does not
/// hold.
const THING_BINDING_DEVICE_NOT_FOUND: &str = "wirelessDevice doesn't exist";

/// The form a `WirelessDeviceId` must take, as the refusal of one that does not take it
/// quotes it.
const DEVICE_ID_FORM: &str = "^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$";

/// The sentence a `WirelessDeviceId` outside [`DEVICE_ID_FORM`] is refused with: fixed
/// text naming the member at fault, then the form a correct id matches.
fn malformed_device_id_message() -> String {
    format!(
        "Wireless Device with Wireless Device Id format is not correct, input id should be \
         in the following format: {DEVICE_ID_FORM}"
    )
}

/// The sentence the membership APIs refuse a resource they could not resolve with: the
/// template that spells the resource type and the requested id out.
fn unresolved_resource_message(resource_type: &str, resource_id: &str) -> String {
    format!(
        "Cannot complete the step because resource is not found, with resource type \
         {resource_type}, resource Id {resource_id}"
    )
}

/// An id in the published form that nothing was ever created under.
const ABSENT_ID: &str = "3f2504e0-4f89-41d3-9a0c-0305e82c3301";

/// The `(ResourceId, ResourceType)` pair a refusal of a wireless-device lookup reports:
/// the identifier the request addressed the device by, and the device's own resource kind.
fn device_members(identifier: &str) -> Option<(String, String)> {
    Some((
        identifier.to_string(),
        WIRELESS_DEVICE_RESOURCE_TYPE.to_string(),
    ))
}

/// A second one, so a case that needs two absent ids does not reuse one.
const OTHER_ABSENT_ID: &str = "7b1e9c52-88aa-4c1b-8bb1-3d4e5f607182";

/// The `ResourceType` the membership refusals name a wireless device by — the service
/// constant, so the suite and the implementation cannot drift apart.
const WIRELESS_DEVICE_RESOURCE_TYPE: &str =
    service_com_amazonaws_iotwireless_iotwireless::state::WIRELESS_DEVICE_RESOURCE_TYPE;

/// One row of the wording table: the request, and the whole body its refusal must carry.
struct Refusal {
    case: String,
    method: Method,
    uri: String,
    body: Option<Value>,
    message: String,
    /// The `(ResourceId, ResourceType)` pair the answer must report, or `None` when it
    /// must report neither.
    members: Option<(String, String)>,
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

/// Create one multicast group and return its minted `Id`.
async fn seed_group(router: &MultiServiceRouter) -> String {
    let (status, created) = call(
        router,
        Method::POST,
        "/multicast-groups",
        Some(json!({ "LoRaWAN": { "RfRegion": "US915", "DlClass": "ClassC" } })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "seeding a multicast group: expected 201, got {status} {created}"
    );
    created["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("seeding a multicast group: no Id in {created}"))
        .to_string()
}

/// Create one FUOTA task and return its minted `Id`.
async fn seed_task(router: &MultiServiceRouter) -> String {
    let (status, created) = call(
        router,
        Method::POST,
        "/fuota-tasks",
        Some(json!({
            "LoRaWAN": { "RfRegion": "US915" },
            "FirmwareUpdateImage": "s3://fuota-images/wording.bin",
            "FirmwareUpdateRole": "arn:aws:iam::000000000000:role/iotwireless-fuota",
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "seeding a FUOTA task: expected 201, got {status} {created}"
    );
    created["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("seeding a FUOTA task: no Id in {created}"))
        .to_string()
}

/// Drive one row and assert the WHOLE refusal body: the status, the error class, the
/// sentence, and the two optional members.
async fn assert_refused(router: &MultiServiceRouter, row: &Refusal) {
    let Refusal {
        case,
        method,
        uri,
        body,
        message,
        members,
    } = row;
    let (status, answered) = call(router, method.clone(), uri, body.clone()).await;
    assert_eq!(
        status,
        StatusCode::NOT_FOUND,
        "case {case:?}: expected 404 from {method} {uri}, got {status} {answered}"
    );
    assert_eq!(
        error_code(&answered),
        "ResourceNotFoundException",
        "case {case:?}: expected ResourceNotFoundException, got {answered}"
    );
    assert_eq!(
        answered["Message"].as_str(),
        Some(message.as_str()),
        "case {case:?}: expected Message {message:?}, got {answered}"
    );
    assert_eq!(
        (
            answered["ResourceId"].as_str(),
            answered["ResourceType"].as_str()
        ),
        (
            members.as_ref().map(|(id, _)| id.as_str()),
            members.as_ref().map(|(_, kind)| kind.as_str())
        ),
        "case {case:?}: expected members {members:?}, got {answered}"
    );
}

/// The EVENT-CONFIGURATION pair words an identifier that resolves nothing by the kind of
/// resource its `IdentifierType` addressed and the identifier the path carried, over every
/// entry of the modelled catalog and on both operations, and reports neither optional
/// member.
#[tokio::test]
async fn the_event_configuration_pair_names_the_kind_and_the_identifier() {
    let router = router();

    // (the modelled identifier kind, the kind of resource it addresses as the sentence
    // names it, and an identifier of the SHAPE that kind takes which nothing holds — a
    // minted id for the two `Id` kinds, an EUI for the two EUI kinds, an account number
    // for the partner account).
    let cases = [
        ("WirelessGatewayId", "Wireless Gateway", ABSENT_ID),
        ("GatewayEui", "Wireless Gateway", "0f0e0d0c0b0a0908"),
        ("WirelessDeviceId", "Wireless Device", OTHER_ABSENT_ID),
        ("DevEui", "Wireless Device", "0102030405060708"),
        ("PartnerAccountId", "Partner Account", "111122223333"),
    ];

    // The modelled catalog must be covered, so a model that grows an identifier kind fails
    // here rather than going untested.
    for identifier_type in IDENTIFIER_TYPES {
        assert!(
            cases.iter().any(|(kind, _, _)| kind == identifier_type),
            "the table must cover the modelled identifier kind {identifier_type:?}"
        );
    }

    for (identifier_type, noun, identifier) in cases {
        let message = format!("{noun} with id {identifier} doesn't exist");
        let rows = [
            Refusal {
                case: format!("GetResourceEventConfiguration, {identifier_type}"),
                method: Method::GET,
                uri: format!(
                    "/event-configurations/{identifier}?identifierType={identifier_type}"
                ),
                body: None,
                message: message.clone(),
                members: None,
            },
            Refusal {
                case: format!("UpdateResourceEventConfiguration, {identifier_type}"),
                method: Method::PATCH,
                uri: format!(
                    "/event-configurations/{identifier}?identifierType={identifier_type}"
                ),
                body: Some(json!({ "Join": { "WirelessDeviceIdEventTopic": "Enabled" } })),
                message: message.clone(),
                members: None,
            },
        ];
        for row in &rows {
            assert_refused(&router, row).await;
        }
    }
}

/// Each OTHER family of APIs that resolves a wireless device words the same failure its
/// own way, and reports the two optional members exactly where its sentence spells a
/// resource type and an id out.
#[tokio::test]
async fn each_device_api_family_words_the_refusal_its_own_way() {
    let router = router();
    seed_destination(&router, "WordingDest").await;
    let group = seed_group(&router).await;
    let task = seed_task(&router).await;
    let thing_arn = "arn:aws:iot:us-west-2:000000000000:thing/wording-thing";

    let membership_members = Some((
        ABSENT_ID.to_string(),
        WIRELESS_DEVICE_RESOURCE_TYPE.to_string(),
    ));
    let rows = [
        // The device's own reader, update and delete: one fixed sentence, and the two
        // optional members reporting the resource that did not resolve — the identifier the
        // request addressed it by and the device's own resource kind.
        Refusal {
            case: "GetWirelessDevice, an absent id".to_string(),
            method: Method::GET,
            uri: format!("/wireless-devices/{ABSENT_ID}?identifierType=WirelessDeviceId"),
            body: None,
            message: DEVICE_RECORD_NOT_FOUND.to_string(),
            members: device_members(ABSENT_ID),
        },
        Refusal {
            // The reader takes an `Identifier` of several kinds rather than a
            // `WirelessDeviceId`, so a value in no id form is still a lookup that
            // resolved nothing — not a format diagnosis.
            case: "GetWirelessDevice, an identifier in no id form".to_string(),
            method: Method::GET,
            uri: "/wireless-devices/not-an-id?identifierType=WirelessDeviceId".to_string(),
            body: None,
            message: DEVICE_RECORD_NOT_FOUND.to_string(),
            members: device_members("not-an-id"),
        },
        Refusal {
            case: "UpdateWirelessDevice, an absent id".to_string(),
            method: Method::PATCH,
            uri: format!("/wireless-devices/{ABSENT_ID}"),
            body: Some(json!({ "Name": "renamed" })),
            message: DEVICE_RECORD_NOT_FOUND.to_string(),
            members: device_members(ABSENT_ID),
        },
        Refusal {
            case: "DeleteWirelessDevice, an absent id".to_string(),
            method: Method::DELETE,
            uri: format!("/wireless-devices/{ABSENT_ID}"),
            body: None,
            message: DEVICE_RECORD_NOT_FOUND.to_string(),
            members: device_members(ABSENT_ID),
        },
        // The thing-association pair: the member at fault, and neither optional member.
        Refusal {
            case: "AssociateWirelessDeviceWithThing, an absent id".to_string(),
            method: Method::PUT,
            uri: format!("/wireless-devices/{ABSENT_ID}/thing"),
            body: Some(json!({ "ThingArn": thing_arn })),
            message: THING_BINDING_DEVICE_NOT_FOUND.to_string(),
            members: None,
        },
        Refusal {
            case: "DisassociateWirelessDeviceFromThing, an absent id".to_string(),
            method: Method::DELETE,
            uri: format!("/wireless-devices/{ABSENT_ID}/thing"),
            body: None,
            message: THING_BINDING_DEVICE_NOT_FOUND.to_string(),
            members: None,
        },
        // The membership APIs: the template that spells the resource type and the
        // requested id out, so both optional members carry those same two values.
        Refusal {
            case: "AssociateWirelessDeviceWithMulticastGroup, an absent device".to_string(),
            method: Method::PUT,
            uri: format!("/multicast-groups/{group}/wireless-device"),
            body: Some(json!({ "WirelessDeviceId": ABSENT_ID })),
            message: unresolved_resource_message(WIRELESS_DEVICE_RESOURCE_TYPE, ABSENT_ID),
            members: membership_members.clone(),
        },
        Refusal {
            case: "DisassociateWirelessDeviceFromMulticastGroup, an absent device".to_string(),
            method: Method::DELETE,
            uri: format!("/multicast-groups/{group}/wireless-devices/{ABSENT_ID}"),
            body: None,
            message: unresolved_resource_message(WIRELESS_DEVICE_RESOURCE_TYPE, ABSENT_ID),
            members: membership_members.clone(),
        },
        Refusal {
            case: "AssociateWirelessDeviceWithFuotaTask, an absent device".to_string(),
            method: Method::PUT,
            uri: format!("/fuota-tasks/{task}/wireless-device"),
            body: Some(json!({ "WirelessDeviceId": ABSENT_ID })),
            message: unresolved_resource_message(WIRELESS_DEVICE_RESOURCE_TYPE, ABSENT_ID),
            members: membership_members.clone(),
        },
        Refusal {
            case: "DisassociateWirelessDeviceFromFuotaTask, an absent device".to_string(),
            method: Method::DELETE,
            uri: format!("/fuota-tasks/{task}/wireless-devices/{ABSENT_ID}"),
            body: None,
            message: unresolved_resource_message(WIRELESS_DEVICE_RESOURCE_TYPE, ABSENT_ID),
            members: membership_members.clone(),
        },
    ];

    for row in &rows {
        assert_refused(&router, row).await;
    }

    // Every refusal above persisted nothing: the real pair still associates, and the group
    // then counts exactly the one device it holds.
    let device = seed_device(&router, "WordingDest").await;
    let (status, answered) = call(
        &router,
        Method::PUT,
        &format!("/multicast-groups/{group}/wireless-device"),
        Some(json!({ "WirelessDeviceId": device })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "the real pair must still associate, got {status} {answered}"
    );
    let (status, group_body) = call(
        &router,
        Method::GET,
        &format!("/multicast-groups/{group}"),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "reading the group back: expected 200, got {status} {group_body}"
    );
    assert_eq!(
        group_body["LoRaWAN"]["NumberOfDevicesInGroup"],
        json!(1),
        "the refused calls must have joined nothing, got {group_body}"
    );
}

/// A `WirelessDeviceId` outside the published form is diagnosed on its FORMAT, quoting
/// that form, before any lookup — on every API that takes that member, over a table of
/// malformed shapes — while an id in the form is resolved against the store instead.
#[tokio::test]
async fn a_device_id_outside_the_published_form_is_diagnosed_on_its_format() {
    let router = router();
    seed_destination(&router, "FormDest").await;
    let device = seed_device(&router, "FormDest").await;
    let group = seed_group(&router).await;
    let task = seed_task(&router).await;

    // The rows differ along HOW the id departs from the published form: a value that is no
    // uuid at all, one character, the hyphen-stripped shape, the brace- and urn-wrapped
    // shapes, an upper-cased id (the form's classes admit no upper case), and a real
    // minted id upper-cased — all inside the member's `@length 0..256`.
    let malformed = [
        ("not a uuid at all", "not-a-device".to_string()),
        ("one character", "x".to_string()),
        ("the hyphens stripped", ABSENT_ID.replace('-', "")),
        ("brace-wrapped", format!("{{{ABSENT_ID}}}")),
        ("urn-wrapped", format!("urn:uuid:{ABSENT_ID}")),
        ("upper-cased, absent", ABSENT_ID.to_uppercase()),
        ("upper-cased, a real device", device.to_uppercase()),
        ("one hyphen group too short", "3f2504e0-4f89-41d3-9a0c".to_string()),
    ];
    let expected = malformed_device_id_message();

    for (case, id) in &malformed {
        // The body member on the two associate calls, the path label on the two
        // disassociate calls: the same member, so the same diagnosis.
        let rows = [
            Refusal {
                case: format!("AssociateWirelessDeviceWithMulticastGroup, {case}"),
                method: Method::PUT,
                uri: format!("/multicast-groups/{group}/wireless-device"),
                body: Some(json!({ "WirelessDeviceId": id })),
                message: expected.clone(),
                members: None,
            },
            Refusal {
                case: format!("DisassociateWirelessDeviceFromMulticastGroup, {case}"),
                method: Method::DELETE,
                uri: format!("/multicast-groups/{group}/wireless-devices/{id}"),
                body: None,
                message: expected.clone(),
                members: None,
            },
            Refusal {
                case: format!("AssociateWirelessDeviceWithFuotaTask, {case}"),
                method: Method::PUT,
                uri: format!("/fuota-tasks/{task}/wireless-device"),
                body: Some(json!({ "WirelessDeviceId": id })),
                message: expected.clone(),
                members: None,
            },
            Refusal {
                case: format!("DisassociateWirelessDeviceFromFuotaTask, {case}"),
                method: Method::DELETE,
                uri: format!("/fuota-tasks/{task}/wireless-devices/{id}"),
                body: None,
                message: expected.clone(),
                members: None,
            },
        ];
        for row in &rows {
            assert_refused(&router, row).await;
        }
    }

    // The gate admits every id this service MINTS: the real device joins the group and the
    // task, so the form check refuses nothing a caller got from a create.
    for (case, uri) in [
        (
            "the multicast group",
            format!("/multicast-groups/{group}/wireless-device"),
        ),
        ("the FUOTA task", format!("/fuota-tasks/{task}/wireless-device")),
    ] {
        let (status, answered) = call(
            &router,
            Method::PUT,
            &uri,
            Some(json!({ "WirelessDeviceId": device })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {case:?}: a minted id must pass the form gate, got {status} {answered}"
        );
    }
}
