// SPDX-License-Identifier: CC0-1.0

//! The source address a sign-in carries in `UserContextData`, over the wire,
//! driven exactly as an SDK drives it (`POST /` with
//! `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: `UserContextData.IpAddress` is the threat-protection
//! context a request carries about the user's device — "the source IP address of
//! your user's device" (`UserContextDataType` in this service's model) — and only
//! an app client CONFIGURED to propagate it may send one: "when `true`, your
//! application can include additional `UserContextData` in authentication
//! requests… If you don't include this parameter, you can't send the source IP
//! address to Amazon Cognito threat protection features"
//! (`EnablePropagateAdditionalUserContextData`). So a sign-in through such a
//! client carrying an address inside the member's modelled bound (`StringType`,
//! `@length` 0..131072) is SERVED, and the access token it hands back resolves the
//! signing user through `GetUser`; the same request through an app client that does
//! not propagate it is refused with `InvalidParameterException`. A value past that
//! maximum is refused as the validation error naming the member and its limit; no
//! refusal echoes the value itself, because `UserContextDataType` is `@sensitive`.
//!
//! The rows differ along the length and form of the address: the empty string
//! (the modelled minimum, which sends no address at all), an ordinary IPv4
//! address, an IPv6 address, a value at the modelled maximum, and one character
//! past it — each crossed with whether the app client propagates the address.
//!
//! Whether the address may be sent is a question about the REQUEST, so it is
//! asked of every `AuthFlow` the sign-in may declare, before the flow is served;
//! and it is asked of the flag the app client CURRENTLY holds, so an update that
//! activates or deactivates propagation changes the answer the very next sign-in
//! gets.

use bytes::Bytes;
use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;
// The flows a sign-in may declare, generated beside the shapes from this service's model,
// so the table below stays in step with `AuthFlowType` rather than restating it.
use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::ops::types::AUTH_FLOW_TYPE_VALUES;

// The `SECRET_HASH` a confidential app client requires of a request, read through the one
// definition of that tag this test target holds.
use super::confidential_client_sign_in::secret_hash;

/// A request's SigV4 credential scope is what routes an administrative call to
/// this service. The signature is never checked here: the suite turns request
/// authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The user every sign-in below is attempted for.
const USERNAME: &str = "context-data-user";

/// `UserContextDataType.IpAddress` targets `StringType` with `@length` 0..131072
/// (`smithy_query(query="shape",shape="UserContextDataType")`).
const IP_ADDRESS_MAX_LENGTH: usize = 131_072;

/// The status this endpoint answers every refusal of the caller with, whatever
/// `@httpError` the error shape declares: the error class travels in the body's
/// `__type`.
const CLIENT_REFUSAL_STATUS: u16 = 400;

/// The message a request carrying a source address its app client does not
/// propagate is refused with — spelled out here rather than read off the crate, so
/// the suite holds the service to the sentence Amazon Cognito answers.
const NOT_PROPAGATED_MESSAGE: &str = "Cannot use IP Address passed into UserContextData";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// Call `operation` with `body` and return its status and JSON response body.
async fn call(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "cognito-idp.us-east-1.amazonaws.com")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityProviderService.{operation}"),
        )
        .header("authorization", AUTHORIZATION)
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(response.body())
            )
        })
    };
    (status, payload)
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, payload) = call(router, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// The `__type` of an error body, which is the wire error code.
fn error_code(payload: &Value) -> &str {
    payload
        .get("__type")
        .and_then(Value::as_str)
        .unwrap_or("<no __type>")
}

/// The `message` of an error body, under either casing the protocol admits.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .or_else(|| payload.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// A pool with two app clients allowing the password sign-in — one that
/// propagates additional user context data (which "you can only activate … in an
/// app client that has a client secret", so it holds one) and one that does not —
/// and one confirmed user holding [`GOOD_PASSWORD`].
struct Fixture {
    user_pool_id: String,
    client_id: String,
    propagating_client_id: String,
    propagating_client_secret: String,
}

async fn fixture(router: &MultiServiceRouter, name: &str) -> Fixture {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await;
    let user_pool_id = created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string();
    let flows = json!(["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"]);
    let client = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "context-data-client",
            "ExplicitAuthFlows": flows,
        }),
    )
    .await;
    let propagating = ok(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "context-data-propagating-client",
            "ExplicitAuthFlows": flows,
            "GenerateSecret": true,
            "EnablePropagateAdditionalUserContextData": true,
        }),
    )
    .await;
    ok(
        router,
        "AdminCreateUser",
        &json!({ "UserPoolId": user_pool_id, "Username": USERNAME }),
    )
    .await;
    ok(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": USERNAME,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    Fixture {
        user_pool_id,
        client_id: client["UserPoolClient"]["ClientId"]
            .as_str()
            .unwrap_or_else(|| panic!("a minted client id: {client}"))
            .to_string(),
        propagating_client_id: propagating["UserPoolClient"]["ClientId"]
            .as_str()
            .unwrap_or_else(|| panic!("a minted client id: {propagating}"))
            .to_string(),
        propagating_client_secret: propagating["UserPoolClient"]["ClientSecret"]
            .as_str()
            .unwrap_or_else(|| panic!("a generated client secret: {propagating}"))
            .to_string(),
    }
}

/// An `InitiateAuth` password sign-in of [`USERNAME`] through `client_id`,
/// carrying `address` in `UserContextData` when one is given and the
/// `SECRET_HASH` of `client_secret` when the app client holds one.
fn sign_in_request(
    client_id: &str,
    client_secret: Option<&str>,
    address: Option<&str>,
) -> Value {
    let mut parameters = Map::new();
    parameters.insert("USERNAME".to_string(), json!(USERNAME));
    parameters.insert("PASSWORD".to_string(), json!(GOOD_PASSWORD));
    if let Some(secret) = client_secret {
        parameters.insert(
            "SECRET_HASH".to_string(),
            json!(secret_hash(secret, USERNAME, client_id)),
        );
    }
    let mut body = Map::new();
    body.insert("ClientId".to_string(), json!(client_id));
    body.insert("AuthFlow".to_string(), json!("USER_PASSWORD_AUTH"));
    body.insert("AuthParameters".to_string(), Value::Object(parameters));
    if let Some(address) = address {
        body.insert(
            "UserContextData".to_string(),
            json!({ "IpAddress": address }),
        );
    }
    Value::Object(body)
}

#[tokio::test]
async fn a_propagating_client_signs_in_carrying_a_source_address_inside_its_bound() {
    let router = router();
    let fixture = fixture(&router, "context-data-pool").await;
    let secret = fixture.propagating_client_secret.as_str();
    let at_maximum = "7".repeat(IP_ADDRESS_MAX_LENGTH);

    for (case, address) in [
        ("no user context data at all", None),
        ("the empty string, the modelled length minimum", Some("")),
        ("an ordinary IPv4 address", Some("192.0.2.44")),
        ("an IPv6 address", Some("2001:db8::1")),
        (
            "a value at the modelled length maximum 131072",
            Some(at_maximum.as_str()),
        ),
    ] {
        let (status, payload) = call(
            &router,
            "InitiateAuth",
            &sign_in_request(&fixture.propagating_client_id, Some(secret), address),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a sign-in through a propagating client carrying a source address \
             inside its bound is served, got {status} with {payload}"
        );
        let access_token = payload["AuthenticationResult"]["AccessToken"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the served sign-in issues tokens: {payload}"));

        // The token the sign-in handed back resolves the user it signed in.
        let read = ok(&router, "GetUser", &json!({ "AccessToken": access_token })).await;
        assert_eq!(
            read["Username"],
            json!(USERNAME),
            "case {case:?}: the access token resolves the signing user, got {read}"
        );
    }
}

#[tokio::test]
async fn a_client_that_does_not_propagate_may_not_send_a_source_address() {
    let router = router();
    let fixture = fixture(&router, "context-data-plain-pool").await;
    let at_maximum = "7".repeat(IP_ADDRESS_MAX_LENGTH);

    // Sending NO address, and sending the empty string the member's `@length`
    // admits, sends no source address at all: both are served.
    for (case, address) in [
        ("no user context data at all", None),
        ("the empty string, the modelled length minimum", Some("")),
    ] {
        let (status, payload) = call(
            &router,
            "InitiateAuth",
            &sign_in_request(&fixture.client_id, None, address),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a request that sends no source address is served whatever its app \
             client is configured for, got {status} with {payload}"
        );
    }

    // Every address it DOES send is refused, whatever its form or length.
    for (case, address) in [
        ("an ordinary IPv4 address", "192.0.2.44"),
        ("an IPv6 address", "2001:db8::1"),
        (
            "a value at the modelled length maximum 131072",
            at_maximum.as_str(),
        ),
    ] {
        let (status, payload) = call(
            &router,
            "InitiateAuth",
            &sign_in_request(&fixture.client_id, None, Some(address)),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (
                CLIENT_REFUSAL_STATUS,
                "InvalidParameterException",
                NOT_PROPAGATED_MESSAGE
            ),
            "case {case:?}: an app client that does not propagate the source address may not \
             send one, got {status} with {payload}"
        );
        assert!(
            !error_message(&payload).contains(address),
            "case {case:?}: the refusal echoes no sensitive value, got a message of {} \
             characters",
            error_message(&payload).chars().count()
        );
    }
}

#[tokio::test]
async fn a_source_address_past_its_maximum_is_refused_as_the_members_length_error() {
    let router = router();
    let fixture = fixture(&router, "context-data-bound-pool").await;
    // One character past the modelled maximum, sent by the app client that is
    // allowed to send an address at all: the member's own bound is what refuses
    // it.
    let past_maximum = "7".repeat(IP_ADDRESS_MAX_LENGTH + 1);

    let (status, payload) = call(
        &router,
        "InitiateAuth",
        &sign_in_request(
            &fixture.propagating_client_id,
            Some(fixture.propagating_client_secret.as_str()),
            Some(past_maximum.as_str()),
        ),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload)),
        (CLIENT_REFUSAL_STATUS, "InvalidParameterException"),
        "case \"one character past the modelled maximum\": expected the member's length \
         error, got {status} with {payload}"
    );
    let message = error_message(&payload);
    assert!(
        message.contains("userContextData.ipAddress")
            && message.contains(&IP_ADDRESS_MAX_LENGTH.to_string()),
        "case \"one character past the modelled maximum\": the refusal names the member and \
         its limit, got {message:?}"
    );
    assert!(
        !message.contains(past_maximum.as_str()),
        "case \"one character past the modelled maximum\": the refusal echoes no sensitive \
         value, got a message of {} characters",
        message.chars().count()
    );
}

/// The source address one sign-in carries in the tests below. Its form is
/// covered by the rows above; what varies here is the flow carrying it and the
/// flag the app client holds.
const ONE_ADDRESS: &str = "192.0.2.90";

/// The sign-in [`sign_in_request`] builds, declaring `auth_flow` instead of the
/// password flow.
fn sign_in_request_in_flow(
    auth_flow: &str,
    client_id: &str,
    client_secret: Option<&str>,
    address: Option<&str>,
) -> Value {
    let mut body = sign_in_request(client_id, client_secret, address);
    body["AuthFlow"] = json!(auth_flow);
    body
}

#[tokio::test]
async fn whether_the_address_may_be_sent_is_decided_before_the_declared_flow_is_served() {
    let router = router();
    let fixture = fixture(&router, "context-data-flow-pool").await;
    let secret = fixture.propagating_client_secret.as_str();

    // Every flow a sign-in may declare — the values `AuthFlowType` accepts on the
    // wire, generated from this service's model.

    for auth_flow in AUTH_FLOW_TYPE_VALUES {
        // Sending an address the app client does not propagate is a request this
        // service does not accept, whatever the request asks for, so the flow it
        // declares — one this app client allows, one it does not, and one no
        // app-client-facing sign-in may use at all — changes nothing.
        let (status, payload) = call(
            &router,
            "InitiateAuth",
            &sign_in_request_in_flow(auth_flow, &fixture.client_id, None, Some(ONE_ADDRESS)),
        )
        .await;
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (
                CLIENT_REFUSAL_STATUS,
                "InvalidParameterException",
                NOT_PROPAGATED_MESSAGE
            ),
            "case {auth_flow:?}: an app client that does not propagate the source address may \
             not send one in any flow, got {status} with {payload}"
        );

        // The same flow through an app client that DOES propagate it is answered
        // what that flow owes: the answer the identical request without any user
        // context data gets.
        let (baseline_status, baseline_payload) = call(
            &router,
            "InitiateAuth",
            &sign_in_request_in_flow(
                auth_flow,
                &fixture.propagating_client_id,
                Some(secret),
                None,
            ),
        )
        .await;
        let (carried_status, carried_payload) = call(
            &router,
            "InitiateAuth",
            &sign_in_request_in_flow(
                auth_flow,
                &fixture.propagating_client_id,
                Some(secret),
                Some(ONE_ADDRESS),
            ),
        )
        .await;
        assert_ne!(
            error_message(&carried_payload),
            NOT_PROPAGATED_MESSAGE,
            "case {auth_flow:?}: an app client that propagates the source address may send one, \
             got {carried_status} with {carried_payload}"
        );
        assert_eq!(
            (carried_status, error_code(&carried_payload)),
            (baseline_status, error_code(&baseline_payload)),
            "case {auth_flow:?}: carrying a source address an app client propagates changes no \
             answer its flow owes, expected {baseline_status} with {baseline_payload}, got \
             {carried_status} with {carried_payload}"
        );
    }
}

/// One row of the flag's history: what an `UpdateUserPoolClient` call writes to
/// it, and whether the app client propagates the source address afterwards.
struct FlagCase<'a> {
    case: &'a str,
    /// `None` leaves the app client as it was created; `Some(flag)` updates it,
    /// carrying `EnablePropagateAdditionalUserContextData` when `flag` names a
    /// value and omitting the member when it does not.
    update: Option<Option<bool>>,
    propagates: bool,
}

#[tokio::test]
async fn the_propagation_flag_consulted_is_the_one_the_app_client_currently_holds() {
    let router = router();
    let fixture = fixture(&router, "context-data-flip-pool").await;
    let flows = json!(["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"]);
    // "You can only activate `EnablePropagateAdditionalUserContextData` in an app
    // client that has a client secret", so the app client under test holds one
    // throughout and the flag is the only thing that changes about it.
    let created = ok(
        &router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": fixture.user_pool_id,
            "ClientName": "context-data-flipped-client",
            "ExplicitAuthFlows": flows,
            "GenerateSecret": true,
        }),
    )
    .await;
    let client_id = created["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id: {created}"))
        .to_string();
    let client_secret = created["UserPoolClient"]["ClientSecret"]
        .as_str()
        .unwrap_or_else(|| panic!("a generated client secret: {created}"))
        .to_string();

    // The rows differ along what the app client's stored flag was last written
    // by: its creation, an update that activates propagation, an update that
    // names no flag (whose documented default deactivates it again) and an
    // update that deactivates it explicitly.
    for FlagCase {
        case,
        update,
        propagates,
    } in [
        FlagCase {
            case: "the app client as created, which propagates nothing",
            update: None,
            propagates: false,
        },
        FlagCase {
            case: "after an update that activates propagation",
            update: Some(Some(true)),
            propagates: true,
        },
        FlagCase {
            case: "after an update that names no flag at all",
            update: Some(None),
            propagates: false,
        },
        FlagCase {
            case: "after an update that activates propagation again",
            update: Some(Some(true)),
            propagates: true,
        },
        FlagCase {
            case: "after an update that deactivates it explicitly",
            update: Some(Some(false)),
            propagates: false,
        },
    ] {
        if let Some(flag) = update {
            let mut body = json!({
                "UserPoolId": fixture.user_pool_id,
                "ClientId": client_id,
                "ExplicitAuthFlows": flows,
            });
            if let Some(flag) = flag {
                body["EnablePropagateAdditionalUserContextData"] = json!(flag);
            }
            ok(&router, "UpdateUserPoolClient", &body).await;
        }
        let read = ok(
            &router,
            "DescribeUserPoolClient",
            &json!({ "UserPoolId": fixture.user_pool_id, "ClientId": client_id }),
        )
        .await;
        assert_eq!(
            read["UserPoolClient"]["EnablePropagateAdditionalUserContextData"],
            json!(propagates),
            "case {case:?}: the app client holds the flag its last write left, got {read}"
        );

        let (status, payload) = call(
            &router,
            "InitiateAuth",
            &sign_in_request(&client_id, Some(&client_secret), Some(ONE_ADDRESS)),
        )
        .await;
        if propagates {
            assert_eq!(
                status, 200,
                "case {case:?}: the app client propagates the source address, so the sign-in \
                 carrying one is served, got {status} with {payload}"
            );
            assert!(
                payload["AuthenticationResult"]["AccessToken"].is_string(),
                "case {case:?}: the served sign-in issues tokens, got {payload}"
            );
        } else {
            assert_eq!(
                (status, error_code(&payload), error_message(&payload)),
                (
                    CLIENT_REFUSAL_STATUS,
                    "InvalidParameterException",
                    NOT_PROPAGATED_MESSAGE
                ),
                "case {case:?}: the app client does not propagate the source address, so the \
                 sign-in carrying one is refused, got {status} with {payload}"
            );
        }
    }
}
