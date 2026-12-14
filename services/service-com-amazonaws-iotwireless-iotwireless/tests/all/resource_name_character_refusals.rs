// SPDX-License-Identifier: CC0-1.0

//! The characters a resource `Name` may not carry, end to end over HTTP.
//!
//! Every case drives the real `restJson1` wire path — `MultiServiceRouter::dispatch` with a
//! signed `http::Request` — so what is asserted is what an SDK client sees, not a handler
//! return value.
//!
//! The rules under test, each asserted over a SET of inputs rather than one recorded
//! request:
//!
//! * every `Name` member whose documentation excludes a fixed set of special characters
//!   (`smithy_query(query="doc", shape="UpdateWirelessDeviceRequest", member="Name")` and
//!   its siblings: "The following special characters aren't accepted: <>^#~$") is refused
//!   400 `ValidationException` when the submitted name carries one of them, whichever
//!   operation writes it — the creates and the updates alike — and the refusal states the
//!   kind of resource and the whole excluded set;
//! * the refusal happens before anything is written: a refused create mints nothing and a
//!   refused rename leaves the stored name exactly as it stood;
//! * a character OUTSIDE the excluded set is accepted in the same position, so the guard is
//!   the documented set and not punctuation in general.
//!
//! The wire harness is the one the sibling suites already have: `tests/all/*.rs` are modules
//! of ONE test target, so `call`, `error_code` and `router` are shared from there rather
//! than copied.

use http::{Method, StatusCode};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_iotwireless_iotwireless::state::{
    DEVICE_PROFILE_KIND, FORBIDDEN_NAME_CHARS, SERVICE_PROFILE_KIND, WIRELESS_DEVICE_KIND,
    WIRELESS_GATEWAY_KIND,
};

use super::destination_and_wireless_device_lifecycle::{call, error_code, router};

/// The member every error shape of this model declares its text in, which a refusal a
/// HANDLER returned reports its sentence in.
/// Source: `smithy_query(query="shape", shape="ValidationException")`.
const MODELLED_MEMBER: &str = "Message";

/// The destination every wireless device this suite creates routes its uplinks to.
const DESTINATION: &str = "NameGuardDest";

/// The sentence this service refuses an excluded character with, for `resource_kind` — the
/// whole fixed text, the missing space after the first period included, with the excluded
/// set written out as the documentation writes it.
fn invalid_name_message(resource_kind: &str) -> String {
    format!(
        "{resource_kind} name contains invalid characters.The following special characters \
         are not allowed: <>^#~$"
    )
}

/// One resource whose `Name` carries the documented exclusion: how its create is addressed,
/// and the kind its refusal names.
struct Resource {
    /// The kind the refusal names, as the service publishes it.
    kind: &'static str,
    /// The collection its create posts to.
    collection: &'static str,
    /// The members its create needs beside `Name`.
    required: Value,
}

/// Every resource of this service whose `Name` documentation excludes the set, from those
/// members' own docs (`smithy_query(query="doc", shape="<Create…Request>", member="Name")`
/// for each): the two wireless resources and the two profiles.
fn resources() -> Vec<Resource> {
    vec![
        Resource {
            kind: WIRELESS_DEVICE_KIND,
            collection: "/wireless-devices",
            required: json!({ "Type": "LoRaWAN", "DestinationName": DESTINATION }),
        },
        Resource {
            kind: WIRELESS_GATEWAY_KIND,
            collection: "/wireless-gateways",
            required: json!({ "LoRaWAN": {} }),
        },
        Resource {
            kind: DEVICE_PROFILE_KIND,
            collection: "/device-profiles",
            required: json!({}),
        },
        Resource {
            kind: SERVICE_PROFILE_KIND,
            collection: "/service-profiles",
            required: json!({}),
        },
    ]
}

impl Resource {
    /// This resource's create body, carrying `name`.
    fn body(&self, name: &str) -> Value {
        let mut body = self.required.clone();
        body["Name"] = json!(name);
        body
    }
}

/// One resource this service lets a caller RENAME: its create, and how a read addresses it.
struct Renamable {
    /// The kind the refusal names.
    kind: &'static str,
    /// The collection its create posts to, and whose `/{Id}` its patch addresses.
    collection: &'static str,
    /// The create body, carrying the name the rename must leave standing when refused.
    create: Value,
    /// The read that reports the stored name, given the minted id.
    read_uri: fn(&str) -> String,
}

/// Seed the destination the wireless-device cases reference.
async fn seed_destination(router: &MultiServiceRouter) {
    let (status, created) = call(
        router,
        Method::POST,
        "/destinations",
        Some(json!({
            "Name": DESTINATION,
            "ExpressionType": "RuleName",
            "Expression": "iot-rule",
            "RoleArn": "arn:aws:iam::000000000000:role/iotwireless-destination",
        })),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "expected 201 from the destination seed, got {status} {created}"
    );
}

/// Assert `answered` is the refusal an excluded character earns for `resource_kind`.
fn assert_refused(case: &str, resource_kind: &str, status: StatusCode, answered: &Value) {
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "case {case:?}: expected 400, got {status} {answered}"
    );
    assert_eq!(
        error_code(answered),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {answered}"
    );
    let expected = invalid_name_message(resource_kind);
    assert_eq!(
        answered.get(MODELLED_MEMBER).and_then(Value::as_str),
        Some(expected.as_str()),
        "case {case:?}: expected {expected:?}, got {answered}"
    );
}

/// RULE: a create whose `Name` carries one of the excluded characters is refused with the
/// service's sentence for that resource kind and mints nothing. The rows span every
/// character of the documented set, every position in the name it can take, and every
/// resource whose `Name` carries the exclusion.
#[tokio::test]
async fn a_create_naming_an_excluded_character_is_refused() {
    let router = router();
    seed_destination(&router).await;

    for resource in resources() {
        for excluded in FORBIDDEN_NAME_CHARS {
            // The same character at the front, in the middle and at the end, plus a name
            // that is nothing but the character.
            for name in [
                format!("{excluded}LeadingName"),
                format!("Name{excluded}7"),
                format!("TrailingName{excluded}"),
                excluded.to_string(),
            ] {
                let case = format!("{} create Name={name:?}", resource.kind);
                let (status, answered) = call(
                    &router,
                    Method::POST,
                    resource.collection,
                    Some(resource.body(&name)),
                )
                .await;
                assert_refused(&case, resource.kind, status, &answered);
                assert!(
                    answered.get("Id").is_none() && answered.get("Name").is_none(),
                    "case {case:?}: a refused create must mint nothing, got {answered}"
                );
            }
        }

        // A name every character of which the service accepts — including punctuation
        // OUTSIDE the excluded set — is created.
        for accepted in ["PlainName", "Name-7", "Name_7.1", "Name 7", "Name&7+8"] {
            let case = format!("{} create Name={accepted:?}", resource.kind);
            let (status, created) = call(
                &router,
                Method::POST,
                resource.collection,
                Some(resource.body(accepted)),
            )
            .await;
            assert_eq!(
                status,
                StatusCode::CREATED,
                "case {case:?}: expected 201 for a name outside the excluded set, got \
                 {status} {created}"
            );
        }
    }
}

/// RULE: a rename whose `Name` carries one of the excluded characters is refused the same
/// way and leaves the STORED name standing, while the same rename with a character outside
/// the set is applied. Asserted on both resources this service lets a caller rename.
#[tokio::test]
async fn a_refused_rename_leaves_the_stored_name_standing() {
    let router = router();
    seed_destination(&router).await;

    let renamable = vec![
        Renamable {
            kind: WIRELESS_DEVICE_KIND,
            collection: "/wireless-devices",
            create: json!({
                "Type": "LoRaWAN",
                "DestinationName": DESTINATION,
                "Name": "DeviceBefore",
            }),
            read_uri: |id| format!("/wireless-devices/{id}?identifierType=WirelessDeviceId"),
        },
        Renamable {
            kind: WIRELESS_GATEWAY_KIND,
            collection: "/wireless-gateways",
            create: json!({ "LoRaWAN": {}, "Name": "GatewayBefore" }),
            read_uri: |id| format!("/wireless-gateways/{id}?identifierType=WirelessGatewayId"),
        },
    ];

    for Renamable {
        kind,
        collection,
        create,
        read_uri,
    } in renamable
    {
        let stored_name = create["Name"].as_str().expect("a seeded name").to_string();

        for excluded in FORBIDDEN_NAME_CHARS {
            let (status, created) =
                call(&router, Method::POST, collection, Some(create.clone())).await;
            assert_eq!(
                status,
                StatusCode::CREATED,
                "case {kind:?}: expected 201 from the seed, got {status} {created}"
            );
            let id = created["Id"]
                .as_str()
                .unwrap_or_else(|| panic!("case {kind:?}: no Id in {created}"))
                .to_string();

            let rejected = format!("{stored_name}{excluded}7");
            let case = format!("{kind} rename to {rejected:?}");
            let (status, answered) = call(
                &router,
                Method::PATCH,
                &format!("{collection}/{id}"),
                Some(json!({ "Name": rejected })),
            )
            .await;
            assert_refused(&case, kind, status, &answered);

            let (status, fetched) = call(&router, Method::GET, &read_uri(&id), None).await;
            assert_eq!(
                status,
                StatusCode::OK,
                "case {case:?}: the resource must still resolve, got {status} {fetched}"
            );
            assert_eq!(
                fetched.get("Name").and_then(Value::as_str),
                Some(stored_name.as_str()),
                "case {case:?}: a refused rename must leave the stored name standing, got \
                 {:?}",
                fetched.get("Name")
            );

            // The SAME rename with a character outside the set is applied.
            let accepted = format!("{stored_name}-7");
            let (status, answered) = call(
                &router,
                Method::PATCH,
                &format!("{collection}/{id}"),
                Some(json!({ "Name": accepted })),
            )
            .await;
            assert_eq!(
                status,
                StatusCode::NO_CONTENT,
                "case {case:?}: expected 204 for the accepted rename, got {status} \
                 {answered}"
            );
            let (_, fetched) = call(&router, Method::GET, &read_uri(&id), None).await;
            assert_eq!(
                fetched.get("Name").and_then(Value::as_str),
                Some(accepted.as_str()),
                "case {case:?}: expected the accepted rename to be applied, got {:?}",
                fetched.get("Name")
            );
        }
    }
}
