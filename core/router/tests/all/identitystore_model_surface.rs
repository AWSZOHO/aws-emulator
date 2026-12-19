// SPDX-License-Identifier: CC0-1.0

//! The identity store reports a store the ACCOUNT does not have as the missing resource,
//! asserted end to end through the production [`MultiServiceRouter`] with IAM Identity Center
//! mounted beside it, the way `core/router/src/lib.rs` assembles them.
//!
//! The rule under test: the `ResourceType` this service's not-found class reports is one the
//! model's own `ResourceType` enum admits, for every class of resource it can fail to find —
//! and the identity store itself is one of those classes. So a model refresh that renames a
//! resource class fails here instead of leaving the emulator naming the previous model's
//! value.
//!
//! Each expectation is DERIVED from the model file the crate is built from — never a second
//! copy of it — and then driven over the wire, so the two ways the surface can drift are one
//! suite: the model, and the answers the handlers rendered from it serve.
//!
//! Cross-service because the identity stores the service serves are the stores IAM Identity
//! Center's own instances have: a store the account does not have is reported as the missing
//! resource only once that service has answered which stores the account holds. The
//! single-service halves of the same reading — every operation the model declares routed to a
//! handler of its crate, every page-size bound the model states, and every profile member
//! round-tripping — are read in the owning crate, in
//! `services/service-com-amazonaws-identitystore-awsidentitystore/tests/all/error_message_rules.rs`,
//! whose test target links that crate alone.

use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_identitystore_awsidentitystore as identitystore;
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix of the identity store's `awsJson1_1` wire (its crate's
/// OPERATIONS.md, "Wire protocol").
const TARGET_PREFIX: &str = "AWSIdentityStore";

/// The `X-Amz-Target` prefix of IAM Identity Center's own wire.
const IDENTITY_CENTER_TARGET_PREFIX: &str = "SWBExternalService";

/// The access key id these calls are signed with. Signatures are not what this suite is
/// about, but the credential scope is what routes a request to its service.
const AKID: &str = "AKIDMODELSURFACE";

/// The identity store IAM Identity Center provisioned for the instance `sso-admin` seeds.
/// Read from that crate's own constant rather than restated.
const SEED_STORE: &str = identitystore::state::SEED_IDENTITY_STORE_ID;

/// Where the identity store's Smithy model sits, so every expectation below is derived from
/// the model the crate is built from instead of a copy of it.
///
/// The file is OPENED when a case needs it rather than included: an include would put all of
/// its bytes — the prose a human reader of the API is written for, and the code generator's
/// test cases, which are the bulk of a published model — into the read-only data of this test
/// target, the one binary that links every service crate of this workspace at once.
const MODEL_PATH: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../services/service-com-amazonaws-identitystore-awsidentitystore",
    "/smithy-model/com-amazonaws-identitystore-awsidentitystore.json"
);

/// A well-formed `ResourceId` no resource of a fresh store carries, for the rows that probe
/// for something the store does not hold.
const UNMINTED_ID: &str = "11111111-2222-3333-4444-555555555555";

/// A well-formed `IdentityStoreId` of the `d-` + 10 hexadecimal digits form that is not the
/// store of any instance this emulator holds.
const UNHELD_STORE: &str = "d-00000000e4";

/// The identity store AND IAM Identity Center on ONE engine, as `core/router/src/lib.rs`
/// mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Signatures are not what this suite is about; the request still carries a SigV4
    // credential scope, which is what routes it to its service.
    router.set_request_authentication(false);
    router.register_service(identitystore::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_ssoadmin_swbexternalservice::EmulatedService::new(engine),
    );
    router
}

/// One `awsJson1_1` call: the HTTP status, the wire error code and the parsed body.
async fn call_service(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: Value,
) -> (u16, String, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("host", format!("{signing_name}.us-east-1.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={AKID}/20260101/us-east-1\
                 /{signing_name}/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header_code = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let payload = response.into_body();
    let parsed: Value = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    let code = if header_code.is_empty() {
        parsed
            .get("__type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    } else {
        header_code
    };
    (status, code, parsed)
}

/// One identity-store call.
async fn call(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, String, Value) {
    call_service(router, "identitystore", TARGET_PREFIX, operation, body).await
}

/// An identity-store call that must be refused with `status` and an error code naming
/// `error`, as its body.
async fn refused(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    status: u16,
    error: &str,
    case: &str,
) -> Value {
    let (actual_status, code, parsed) = call(router, operation, body).await;
    assert_eq!(
        actual_status, status,
        "case {case:?}: expected {operation} to answer {status} {error}, \
         got {actual_status} {code} with {parsed}"
    );
    assert!(
        code.ends_with(error),
        "case {case:?}: expected {operation} to answer {error}, got {code:?} with {parsed}"
    );
    parsed
}

/// One IAM Identity Center call that must answer 200, as its body.
async fn identity_center(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    case: &str,
) -> Value {
    let (status, code, parsed) =
        call_service(router, "sso", IDENTITY_CENTER_TARGET_PREFIX, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected Identity Center's {operation} to answer 200, \
         got {status} {code} with {parsed}"
    );
    parsed
}

/// The model, read off the source tree and parsed.
fn model() -> Value {
    let text = std::fs::read_to_string(MODEL_PATH)
        .unwrap_or_else(|error| panic!("read {MODEL_PATH}: {error}"));
    serde_json::from_str(&text).expect("the identity store's model parses")
}

/// A shape's short name: what follows the `#` of its absolute id.
fn short_name(shape_id: &str) -> &str {
    shape_id.rsplit('#').next().unwrap_or(shape_id)
}

/// The shape the model declares under the short name `name`.
fn shape<'a>(model: &'a Value, name: &str) -> &'a Value {
    model["shapes"]
        .as_object()
        .expect("the model carries a shape map")
        .iter()
        .find(|(id, _)| short_name(id) == name)
        .map(|(_, shape)| shape)
        .unwrap_or_else(|| panic!("expected the model to declare the shape {name:?}"))
}

/// The HTTP status the model's own `@httpError` declares for the error shape `name`.
fn modeled_http_error(model: &Value, name: &str) -> u16 {
    shape(model, name)["traits"]["smithy.api#httpError"]
        .as_u64()
        .unwrap_or_else(|| panic!("expected the model to declare an @httpError for {name:?}"))
        as u16
}

/// The values an enum shape the model declares admits.
fn enum_values(model: &Value, name: &str) -> BTreeSet<String> {
    let shape = shape(model, name);
    let values: BTreeSet<String> = shape["members"]
        .as_object()
        .map(|members| {
            members
                .iter()
                .map(|(member, definition)| {
                    definition["traits"]["smithy.api#enumValue"]
                        .as_str()
                        .unwrap_or(member)
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default();
    assert!(
        !values.is_empty(),
        "expected the model's {name:?} to admit some value"
    );
    values
}

/// The `ResourceType` the not-found class reports is one the model's own enum admits, for
/// every class of resource this service can fail to find.
///
/// The rows are the resource classes, not the operations: a user, a group, a membership
/// and the identity store itself, each probed through the operation that reads it. The
/// store row is why this suite is cross-service — a store is missing only once IAM
/// Identity Center has answered which stores the account holds.
#[tokio::test]
async fn the_resource_type_a_not_found_reports_is_one_the_model_admits() {
    let model = model();
    let admitted = enum_values(&model, "ResourceType");
    let not_found_status = identitystore::service::error_status(
        "ResourceNotFoundException",
        modeled_http_error(&model, "ResourceNotFoundException"),
    );

    // The classes the crate names by hand are the model's own values.
    for kind in [
        identitystore::state::ResourceKind::User,
        identitystore::state::ResourceKind::Group,
        identitystore::state::ResourceKind::Membership,
    ] {
        assert!(
            admitted.contains(kind.resource_type()),
            "case {kind:?}: expected the ResourceType it reports to be one the model \
             admits, got {:?} of {admitted:?}",
            kind.resource_type()
        );
    }

    let router = build_router();
    // Asking Identity Center for the account's instances is how a client learns which
    // identity store it has — and it settles the account's enablement, so from here a
    // store no instance has is a store the account does not hold.
    let instances = identity_center(&router, "ListInstances", json!({}), "a decided account").await;
    let account_stores: Vec<String> = instances["Instances"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|instance| instance["IdentityStoreId"].as_str().map(str::to_string))
        .collect();
    assert!(
        account_stores.contains(&SEED_STORE.to_string()),
        "setup: expected Identity Center to report the seeded store, got {account_stores:?}"
    );

    // (case, operation, request, the ResourceType the answer must name)
    let rows: [(&str, &str, Value, &str); 5] = [
        (
            "a user id no store minted",
            "DescribeUser",
            json!({ "IdentityStoreId": SEED_STORE, "UserId": UNMINTED_ID }),
            "USER",
        ),
        (
            "a group id no store minted",
            "DescribeGroup",
            json!({ "IdentityStoreId": SEED_STORE, "GroupId": UNMINTED_ID }),
            "GROUP",
        ),
        (
            "a membership id no store minted",
            "DescribeGroupMembership",
            json!({ "IdentityStoreId": SEED_STORE, "MembershipId": UNMINTED_ID }),
            "GROUP_MEMBERSHIP",
        ),
        (
            "a store the account does not have, read",
            "DescribeUser",
            json!({ "IdentityStoreId": UNHELD_STORE, "UserId": UNMINTED_ID }),
            "IDENTITY_STORE",
        ),
        (
            "a store the account does not have, listed",
            "ListGroups",
            json!({ "IdentityStoreId": UNHELD_STORE }),
            "IDENTITY_STORE",
        ),
    ];

    for (case, operation, request, expected) in rows {
        assert!(
            admitted.contains(expected),
            "case {case:?}: expected {expected:?} to be a ResourceType the model admits, \
             got {admitted:?}"
        );
        let body = refused(
            &router,
            operation,
            request,
            not_found_status,
            "ResourceNotFoundException",
            case,
        )
        .await;
        assert_eq!(
            body["ResourceType"].as_str(),
            Some(expected),
            "case {case:?}: expected the ResourceType {expected:?}, got {body}"
        );
    }
}
