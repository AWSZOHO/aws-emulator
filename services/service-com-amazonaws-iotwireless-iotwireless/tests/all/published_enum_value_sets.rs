// SPDX-License-Identifier: CC0-1.0

//! Which value set this service ENUMERATES when it refuses a value outside an enumerated
//! member's set, end to end over HTTP.
//!
//! The rule, one level above any one recorded request: a constraint clause about an
//! enumerated member enumerates the set this SERVICE publishes for that member — the set the
//! service holds values for, which a model snapshot may lag — in the order the service lists
//! it, and the same enumeration wherever a value outside the set arrives, since the set
//! belongs to the member's type and not to the operation that carried the value. Two writers
//! state that clause and each states it its own way:
//!
//! * the layer that refuses a MODELLED constraint names the member by the spelling its
//!   binding carries it under, lists the set a space behind the colon, and — on the stack
//!   fronting these resource trees — withholds the value the request submitted;
//! * a check of the service's OWN, for a member the snapshot leaves unconstrained (so there is
//!   no modelled constraint to refuse against and the set is a runtime rule), names the SHAPE
//!   member, lists the set against the colon, and quotes the rejected value.
//!
//! Only the SENTENCE is the published set's: what ADMITS a value is the snapshot, so every
//! member here is pinned on the other half too — a value the type declares is answered by the
//! operation rather than enumerated back.
//!
//! The rows differ along what the rule generalises over: the member (`identifierType`,
//! `serviceType`, `ResourceType`), the operation carrying it (both event-configuration
//! operations, all three log-level operations), and the submitted value (outside the set, a
//! mis-cased member of the set, one carrying surrounding punctuation, and the empty string).
//!
//! The wire harness is the one the sibling suites already have: `tests/all/*.rs` are modules
//! of ONE test target, so `call`, `error_code` and `router` are shared from there rather than
//! copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};

use service_com_amazonaws_iotwireless_iotwireless::service::refusal_wording::{
    PUBLISHED_IDENTIFIER_TYPES, PUBLISHED_WIRELESS_GATEWAY_SERVICE_TYPES,
};
use service_com_amazonaws_iotwireless_iotwireless::state::LOG_LEVEL_RESOURCE_TYPES;

// The ONE wire harness this crate's suites share.
use super::destination_and_wireless_device_lifecycle::{call, error_code, router};

/// `IdentifierType`'s values as the snapshot declares them — the model-generated constant, so
/// the suite and the service cannot drift apart.
const MODELLED_IDENTIFIER_TYPES: &[&str] =
    service_com_amazonaws_iotwireless_iotwireless::ops::types::IDENTIFIER_TYPE_VALUES;

/// `WirelessGatewayServiceType`'s values as the snapshot declares them, from the same source.
const MODELLED_SERVICE_TYPES: &[&str] =
    service_com_amazonaws_iotwireless_iotwireless::ops::types::WIRELESS_GATEWAY_SERVICE_TYPE_VALUES;

/// Values no enumerated set of this service holds: outside every set, a mis-cased member of
/// one, a member with surrounding punctuation, and the empty string.
const OUTSIDE_EVERY_SET: &[&str] = &["NotAType", "lns", "'LNS'", ""];

/// The enumerated set `identifierType`'s refusal states, in the order the service lists it.
const STATED_IDENTIFIER_TYPES: &str =
    "[PartnerAccountId, WirelessGatewayId, DevEui, FuotaTaskId, WirelessDeviceId, GatewayEui]";

/// The enumerated set `serviceType`'s refusal states, in the same way.
const STATED_SERVICE_TYPES: &str = "[LNS, CUPS, CoAP, CLAIM]";

/// The enumerated set a log-level refusal states, in the same way.
const STATED_RESOURCE_TYPES: &str = "[FuotaTask, WirelessGateway, WirelessDevice]";

/// The text of a refusal body: every error shape of this model carries it in `Message`.
fn message(body: &Value) -> String {
    body.get("Message")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The sentence the layer that refuses a MODELLED constraint states for a member of this
/// service, whose stack reports the clause with the submitted value withheld.
fn modelled_refusal(member_path: &str, stated: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member_path}' failed to satisfy constraint: \
         Member must satisfy enum value set: {stated}"
    )
}

/// The sentence a check of the SERVICE's own states: the shape member, the set against the
/// colon, and the rejected value quoted.
fn own_refusal(member: &str, value: &str, stated: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: Member must satisfy enum value set:{stated}"
    )
}

/// Every request that carries an event-configuration `identifierType`, by the operation that
/// carries it: the reader and the writer of one resource's configuration.
fn event_configuration_calls(identifier_type: &str) -> Vec<(String, Method, String, Option<Value>)> {
    let uri = format!("/event-configurations/some-identifier?identifierType={identifier_type}");
    vec![
        (
            "GetResourceEventConfiguration".to_string(),
            Method::GET,
            uri.clone(),
            None,
        ),
        (
            "UpdateResourceEventConfiguration".to_string(),
            Method::PATCH,
            uri,
            Some(json!({})),
        ),
    ]
}

/// Every request that carries a log-level `resourceType`, by the operation that carries it.
fn log_level_calls(resource_type: &str) -> Vec<(String, Method, String, Option<Value>)> {
    let uri = format!("/log-levels/some-identifier?resourceType={resource_type}");
    vec![
        (
            "GetResourceLogLevel".to_string(),
            Method::GET,
            uri.clone(),
            None,
        ),
        (
            "PutResourceLogLevel".to_string(),
            Method::PUT,
            uri.clone(),
            Some(json!({ "LogLevel": "ERROR" })),
        ),
        (
            "ResetResourceLogLevel".to_string(),
            Method::DELETE,
            uri,
            None,
        ),
    ]
}

/// RULE: a value outside `identifierType`'s set is refused with the set this service
/// publishes for the type — wider than the snapshot's enum — whichever event-configuration
/// operation carried it.
#[tokio::test]
async fn an_identifier_type_outside_the_published_set_enumerates_it() {
    let router = router();
    let expected = modelled_refusal("identifierType", STATED_IDENTIFIER_TYPES);

    for value in OUTSIDE_EVERY_SET {
        for (operation, method, uri, body) in event_configuration_calls(value) {
            let case = format!("{operation} identifierType={value:?}");
            let (status, answer) = call(&router, method, &uri, body).await;
            assert_eq!(
                status,
                StatusCode::BAD_REQUEST,
                "case {case:?}: expected 400, got {status} {answer}"
            );
            assert_eq!(
                error_code(&answer),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {answer}"
            );
            assert_eq!(
                message(&answer),
                expected,
                "case {case:?}: expected the published set enumerated, got {answer}"
            );
        }
    }
}

/// RULE (the other half): a value the snapshot's `IdentifierType` declares is ADMITTED — the
/// operation answers it, so an identifier the account holds no resource for is the 404 the
/// resource lookup states rather than an enumeration of the set.
#[tokio::test]
async fn a_modelled_identifier_type_is_answered_by_the_operation() {
    let router = router();

    for value in MODELLED_IDENTIFIER_TYPES {
        for (operation, method, uri, body) in event_configuration_calls(value) {
            let case = format!("{operation} identifierType={value:?}");
            let (status, answer) = call(&router, method, &uri, body).await;
            assert_eq!(
                status,
                StatusCode::NOT_FOUND,
                "case {case:?}: expected the resource lookup's 404, got {status} {answer}"
            );
            assert!(
                !message(&answer).contains("enum value set"),
                "case {case:?}: a declared value must not be enumerated back, got {answer}"
            );
        }
    }
}

/// RULE: a value outside `serviceType`'s set is refused with the set this service publishes
/// for the gateway protocols, which is where a caller discovers them.
#[tokio::test]
async fn a_service_type_outside_the_published_set_enumerates_it() {
    let router = router();
    let expected = modelled_refusal("serviceType", STATED_SERVICE_TYPES);

    for value in OUTSIDE_EVERY_SET {
        let case = format!("GetServiceEndpoint serviceType={value:?}");
        let (status, answer) = call(
            &router,
            Method::GET,
            &format!("/service-endpoint?serviceType={value}"),
            None,
        )
        .await;
        assert_eq!(
            status,
            StatusCode::BAD_REQUEST,
            "case {case:?}: expected 400, got {status} {answer}"
        );
        assert_eq!(
            error_code(&answer),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {answer}"
        );
        assert_eq!(
            message(&answer),
            expected,
            "case {case:?}: expected the published set enumerated, got {answer}"
        );
    }
}

/// RULE (the other half): a value the snapshot's `WirelessGatewayServiceType` declares is
/// ADMITTED — whatever the operation answers, it is not an enumeration of the set.
#[tokio::test]
async fn a_modelled_service_type_is_not_enumerated_back() {
    let router = router();

    for value in MODELLED_SERVICE_TYPES {
        let case = format!("GetServiceEndpoint serviceType={value:?}");
        let (status, answer) = call(
            &router,
            Method::GET,
            &format!("/service-endpoint?serviceType={value}"),
            None,
        )
        .await;
        assert_ne!(
            status,
            StatusCode::BAD_REQUEST,
            "case {case:?}: a declared value must not be refused, got {status} {answer}"
        );
        assert!(
            !message(&answer).contains("enum value set"),
            "case {case:?}: a declared value must not be enumerated back, got {answer}"
        );
    }
}

/// RULE: a `ResourceType` outside the set the log-level operations accept is refused by the
/// service's OWN check — the shape member named, the set against the colon, the rejected
/// value quoted — on every operation that carries the member.
#[tokio::test]
async fn a_resource_type_outside_the_accepted_set_is_stated_by_the_services_own_check() {
    let router = router();

    for value in OUTSIDE_EVERY_SET {
        let expected = own_refusal("ResourceType", value, STATED_RESOURCE_TYPES);
        for (operation, method, uri, body) in log_level_calls(value) {
            let case = format!("{operation} resourceType={value:?}");
            let (status, answer) = call(&router, method, &uri, body).await;
            assert_eq!(
                status,
                StatusCode::BAD_REQUEST,
                "case {case:?}: expected 400, got {status} {answer}"
            );
            assert_eq!(
                error_code(&answer),
                "ValidationException",
                "case {case:?}: expected ValidationException, got {answer}"
            );
            assert_eq!(
                message(&answer),
                expected,
                "case {case:?}: expected the service's own sentence, got {answer}"
            );
        }
    }
}

/// RULE (the other half): every kind the log-level operations accept is ADMITTED, so an
/// identifier the account holds no resource for is the 404 the resource lookup states.
#[tokio::test]
async fn an_accepted_resource_type_is_answered_by_the_operation() {
    let router = router();

    for value in LOG_LEVEL_RESOURCE_TYPES {
        for (operation, method, uri, body) in log_level_calls(value) {
            let case = format!("{operation} resourceType={value:?}");
            let (status, answer) = call(&router, method, &uri, body).await;
            assert_eq!(
                status,
                StatusCode::NOT_FOUND,
                "case {case:?}: expected the resource lookup's 404, got {status} {answer}"
            );
            assert!(
                !message(&answer).contains("enum value set"),
                "case {case:?}: an accepted kind must not be enumerated back, got {answer}"
            );
        }
    }
}

/// RULE: a published set HOLDS every value the snapshot declares — a published set is the
/// service's set, so it may hold more than the snapshot and never fewer, or a caller would be
/// told a value the service accepts is not permitted.
#[test]
fn every_published_set_holds_what_the_snapshot_declares() {
    // (case, the values the snapshot declares, the set the service publishes)
    let rows: &[(&str, &[&str], &[&str])] = &[
        (
            "the event-configuration identifier types",
            MODELLED_IDENTIFIER_TYPES,
            PUBLISHED_IDENTIFIER_TYPES,
        ),
        (
            "the gateway service types",
            MODELLED_SERVICE_TYPES,
            PUBLISHED_WIRELESS_GATEWAY_SERVICE_TYPES,
        ),
    ];

    for (case, declared, published) in rows {
        for value in *declared {
            assert!(
                published.contains(value),
                "case {case:?}: the published set {published:?} drops the declared {value:?}"
            );
        }
        assert!(
            published.len() >= declared.len(),
            "case {case:?}: expected the published set to hold at least the declared \
             {declared:?}, got {published:?}"
        );
    }
}
