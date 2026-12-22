// SPDX-License-Identifier: CC0-1.0

//! WHAT A GATEWAY'S CREATE OWES THE CLOCK, read off the authorizer the gateway was created
//! with, and what that means for the first call its owner makes on it.
//!
//! RULE: a create owes a `CREATING` dwell only while the service has something to PUT IN
//! PLACE for the resource. What a gateway's create puts in place is its AUTHORIZER — an
//! inbound caller is validated against it before the gateway serves anything — so a gateway
//! created with `NONE`, "No authorization"
//! (`smithy_query(query="doc",shape="CreateGatewayRequest",member="authorizerType")`), has
//! nothing to wait for and is `READY` from the call that created it, while every other
//! `AuthorizerType` is `CREATING` until the clock owes it `READY`. The consequence the
//! owner sees is the one this suite drives: an operation served only from a settled status —
//! the gateway's own DELETE — is served straight away on a gateway with no authorizer, and
//! is refused with the modelled `ValidationException` on one that still has a transition
//! owed (`tests/all/gateway_delete_is_served_from_every_status.rs` pins that half).
//!
//! The table spans every value `AuthorizerType` declares
//! (`smithy_query(query="shape",shape="AuthorizerType")`), which is what the rule
//! generalises over, and each row is driven through the wire path.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::harness::{authorization, error_code, router, text};

/// The role every row's gateway names. `roleArn` is `@required` on `CreateGateway` and is
/// not what the status rule reads.
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/GatewayRole";

/// Drive one request through the router and read its status and body.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    let payload = body.map_or_else(Bytes::new, |value| {
        Bytes::from(serde_json::to_vec(value).expect("the request body serializes"))
    });
    let mut request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("authorization", authorization())
        .header("host", "bedrock-agentcore-control.amazonaws.com");
    if body.is_some() {
        request = request.header("content-type", "application/json");
    }
    let response = router
        .dispatch(request.body(payload).expect("a well-formed request"))
        .await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A `CreateGateway` body: `CUSTOM_JWT` is the one `authorizerType` whose value changes what
/// the request must carry, so only it gets a configuration.
fn gateway_body(name: &str, authorizer_type: &str) -> Value {
    let mut body = json!({
        "name": name,
        "roleArn": ROLE_ARN,
        "authorizerType": authorizer_type,
    });
    if authorizer_type == "CUSTOM_JWT" {
        body["authorizerConfiguration"] = json!({
            "customJWTAuthorizer": {
                "discoveryUrl": "https://example.com/.well-known/openid-configuration",
                "allowedClients": ["client-1"]
            }
        });
    }
    body
}

/// RULE (see the module docs): the status a create reports, and whether the owner's delete
/// is served at once, follow from whether the gateway has an authorizer to put in place.
#[tokio::test]
async fn a_gateway_with_no_authorizer_is_ready_from_its_create_and_serves_its_delete() {
    // (case, authorizerType, the status the create reports, whether the delete issued
    // straight after the create is served)
    let rows: [(&str, &str, &str, bool); 4] = [
        ("no authorization at all", "NONE", "READY", true),
        ("IAM credentials", "AWS_IAM", "CREATING", false),
        ("authentication only", "AUTHENTICATE_ONLY", "CREATING", false),
        ("a bearer token", "CUSTOM_JWT", "CREATING", false),
    ];

    for (index, (case, authorizer_type, created_status, delete_served)) in
        rows.into_iter().enumerate()
    {
        let router = router();
        let name = format!("authlessgw{index}");
        let (status, created) =
            send(&router, "POST", "/gateways/", Some(&gateway_body(&name, authorizer_type))).await;
        assert_eq!(
            (status, text(&created, "status").as_str()),
            (202, created_status),
            "case {case:?}: expected the create to report {created_status}, got {status} {} \
             ({created})",
            text(&created, "status")
        );
        let id = text(&created, "gatewayId");

        // A read reports exactly what the create did: the status is the stored due
        // instant's, and reading does not move it.
        let (status, read) = send(&router, "GET", &format!("/gateways/{id}/"), None).await;
        assert_eq!(
            (status, text(&read, "status").as_str()),
            (200, created_status),
            "case {case:?}: the read reports the status the create did, got {status} {} ({read})",
            text(&read, "status")
        );

        // The owner's delete, issued straight after the create: served on a gateway with
        // nothing left to provision, refused with the modelled 400 on one that has.
        let (status, answered) = send(&router, "DELETE", &format!("/gateways/{id}/"), None).await;
        if delete_served {
            assert_eq!(
                (
                    status,
                    text(&answered, "gatewayId").as_str(),
                    text(&answered, "status").as_str()
                ),
                (202, id.as_str(), "DELETING"),
                "case {case:?}: expected the delete to be accepted for this gateway, got \
                 {status} ({answered})"
            );
        } else {
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected the modelled 400 while the gateway is still \
                 provisioning, got {status} ({answered})"
            );
            assert_eq!(
                text(&answered, "message"),
                "DeleteGateway operation can't be performed on gateway when it is in Creating \
                 state. Retry the request when the gateway is in a valid state.",
                "case {case:?}: expected the status-conflict sentence, got {}",
                text(&answered, "message")
            );
        }
    }
}
