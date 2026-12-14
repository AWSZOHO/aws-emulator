// SPDX-License-Identifier: CC0-1.0

//! How this service refuses a create whose resource ALREADY EXISTS, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded
//! request:
//!
//! * a create refused because the identifier it carries is already held by a live resource
//!   answers 409 `ConflictException` in this service's already-exists sentence — the
//!   type-and-id sibling of the not-found sentence its lookups word
//!   (`tests/all/not_found_refusal_wording.rs`) — naming the resource type and the
//!   identifier THE REQUEST carried;
//! * the holder's own identity stays out of the refusal: neither its internal id nor its
//!   name appears in the sentence or in the two optional members the shape permits;
//! * the refusal changes nothing — the holder keeps resolving with the state it was created
//!   with — and the identifier becomes free again once the holder is deleted.
//!
//! The wire harness is the one the sibling suites already have: `tests/all/*.rs` are modules
//! of ONE test target, so `call`, `error_code` and `router` are shared from there rather
//! than copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};

use service_com_amazonaws_iotwireless_iotwireless::state::{
    DESTINATION_RESOURCE_TYPE, NETWORK_ANALYZER_CONFIGURATION_RESOURCE_TYPE,
    WIRELESS_GATEWAY_RESOURCE_TYPE,
};

use super::destination_and_wireless_device_lifecycle::{call, error_code, router};

/// The member every error shape of this model declares its text in.
/// Source: `smithy_query(query="shape", shape="ConflictException")`.
const MODELLED_MEMBER: &str = "Message";

/// The sentence this service refuses an already-held identifier with: fixed text, then the
/// resource type, then the identifier the request carried.
fn already_exists_message(resource_type: &str, resource_id: &str) -> String {
    format!(
        "Cannot complete the step because resource already exists, with resource type \
         {resource_type}, resource Id {resource_id}"
    )
}

/// Assert `answered` is the already-exists refusal for `resource_type`/`resource_id`.
fn assert_already_exists(
    case: &str,
    resource_type: &str,
    resource_id: &str,
    status: StatusCode,
    answered: &Value,
) {
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "case {case:?}: expected 409, got {status} {answered}"
    );
    assert_eq!(
        error_code(answered),
        "ConflictException",
        "case {case:?}: expected ConflictException, got {answered}"
    );
    let expected = already_exists_message(resource_type, resource_id);
    assert_eq!(
        answered.get(MODELLED_MEMBER).and_then(Value::as_str),
        Some(expected.as_str()),
        "case {case:?}: expected {expected:?}, got {answered}"
    );
    assert_eq!(
        answered.get("ResourceType").and_then(Value::as_str),
        Some(resource_type),
        "case {case:?}: expected ResourceType {resource_type:?}, got {answered}"
    );
    assert_eq!(
        answered.get("ResourceId").and_then(Value::as_str),
        Some(resource_id),
        "case {case:?}: expected the request's own identifier in ResourceId, got {answered}"
    );
}

/// RULE: a second gateway claiming a `GatewayEui` a live gateway holds is refused with the
/// already-exists sentence naming the EUI from the REQUEST, not the holder's id; once the
/// holder is deleted the EUI is free again. The rows span the EUI forms the member's
/// published expression admits (`smithy_query(query="shape", shape="LoRaWANGateway")`).
#[tokio::test]
async fn a_duplicate_gateway_eui_is_refused_by_the_eui_the_request_carried() {
    let router = router();

    // (case, the GatewayEui, as the published expression writes it)
    let euis = [
        ("bare 16 hex", "a84041000181bd01"),
        ("upper case hex", "A84041000181BD02"),
        ("colon separated", "a8:40:41:00:01:81:bd:03"),
        ("hyphen separated", "a8-40-41-00-01-81-bd-04"),
    ];

    for (case, eui) in euis {
        let (status, first) = call(
            &router,
            Method::POST,
            "/wireless-gateways",
            Some(json!({
                "Name": format!("Holder-{case}"),
                "LoRaWAN": { "GatewayEui": eui, "RfRegion": "US915" },
            })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {case:?}: expected 201 for the first claimant, got {status} {first}"
        );
        let holder = first["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no Id in {first}"))
            .to_string();

        let (status, answered) = call(
            &router,
            Method::POST,
            "/wireless-gateways",
            Some(json!({
                "Name": format!("Second-{case}"),
                "LoRaWAN": { "GatewayEui": eui, "RfRegion": "US915" },
            })),
        )
        .await;
        assert_already_exists(case, WIRELESS_GATEWAY_RESOURCE_TYPE, eui, status, &answered);
        let message = answered[MODELLED_MEMBER].as_str().unwrap_or_default();
        assert!(
            !message.contains(&holder),
            "case {case:?}: the holder's id must stay out of the refusal, got {message:?}"
        );
        assert!(
            answered.get("Id").is_none(),
            "case {case:?}: a refused create must mint nothing, got {answered}"
        );

        // The holder is untouched and still resolves by the EUI it claimed.
        let (status, fetched) = call(
            &router,
            Method::GET,
            &format!("/wireless-gateways/{eui}?identifierType=GatewayEui"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::OK,
            "case {case:?}: the holder must still resolve, got {status} {fetched}"
        );
        assert_eq!(
            fetched.get("Id").and_then(Value::as_str),
            Some(holder.as_str()),
            "case {case:?}: the EUI must still resolve to the first claimant, got {fetched}"
        );

        // Deleting the holder frees the identifier, so the same create now succeeds.
        let (status, deleted) = call(
            &router,
            Method::DELETE,
            &format!("/wireless-gateways/{holder}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::NO_CONTENT,
            "case {case:?}: expected 204 from the delete, got {status} {deleted}"
        );
        let (status, recreated) = call(
            &router,
            Method::POST,
            "/wireless-gateways",
            Some(json!({
                "Name": format!("Successor-{case}"),
                "LoRaWAN": { "GatewayEui": eui, "RfRegion": "US915" },
            })),
        )
        .await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {case:?}: a freed EUI must be claimable again, got {status} {recreated}"
        );
    }
}

/// RULE: the same sentence words every other create this service refuses because the
/// resource already exists, with that resource's own type and the name the request carried.
/// The rows are the two resources whose caller-supplied `Name` is their key.
#[tokio::test]
async fn a_duplicate_resource_name_is_refused_by_the_name_the_request_carried() {
    let router = router();

    // (case, the resource type the refusal names, the collection, the create body)
    let rows: Vec<(&str, &str, &str, Value)> = vec![
        (
            "a destination",
            DESTINATION_RESOURCE_TYPE,
            "/destinations",
            json!({
                "Name": "AlreadyExistsDest",
                "ExpressionType": "RuleName",
                "Expression": "iot-rule",
                "RoleArn": "arn:aws:iam::000000000000:role/iotwireless-destination",
            }),
        ),
        (
            "a network analyzer configuration",
            NETWORK_ANALYZER_CONFIGURATION_RESOURCE_TYPE,
            "/network-analyzer-configurations",
            json!({ "Name": "AlreadyExistsConfig", "Description": "first" }),
        ),
    ];

    for (case, resource_type, collection, body) in rows {
        let name = body["Name"].as_str().expect("a name").to_string();

        let (status, created) = call(&router, Method::POST, collection, Some(body.clone())).await;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "case {case:?}: expected 201 for the first claimant, got {status} {created}"
        );

        let (status, answered) = call(&router, Method::POST, collection, Some(body)).await;
        assert_already_exists(case, resource_type, &name, status, &answered);
    }
}
