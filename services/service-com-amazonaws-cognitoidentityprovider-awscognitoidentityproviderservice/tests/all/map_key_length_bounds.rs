// SPDX-License-Identifier: CC0-1.0

//! The `@length` a map's KEY SHAPE declares, over the wire, driven exactly as an SDK drives
//! it (`POST /` with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! The rule under test: **a map KEY is a constrained value like any other — the `@length` its
//! key shape declares is a requirement of the REQUEST — so a key outside it is ONE validation
//! error naming the MAP member, quoting the map the request carried and listing that key
//! shape's whole declared set, answered BEFORE the operation judges anything about the
//! resource the request names.** The validating walk in front of every operation treats a
//! map's key as a path step rather than as a constrained leaf, so these are the constraints
//! the endpoint applies itself.
//!
//! The rows span what the rule generalises over: which map member carries the key
//! (`ClientMetadata`, whose key shape is a `StringType` of at most 131072 characters, and
//! `AttributeMapping`, whose `AttributeMappingKeyType` admits 1 to 32), which operation
//! carries that member, which end of the `@length` a key misses, and both sides of each bound
//! — the longest key admitted and one character past it, the shortest and one short of it.
//! One row carries the metadata key on a user whose status the operation would otherwise
//! refuse, which is what shows the input is judged ahead of the resource.
//!
//! The pools, app clients and users are all real: they come from `CreateUserPool`,
//! `CreateUserPoolClient`, `SignUp` and `AdminCreateUser`, and every write a boundary row
//! makes is read back through `AdminGetUser` or `DescribeIdentityProvider`.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes an administrative call to this service.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The error code every refusal of a bad parameter of this service carries.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// A password satisfying a default pool's password policy.
const GOOD_PASSWORD: &str = "Passw0rd!2024";

/// The longest a `ClientMetadata` key may be: the `@length` maximum of its key shape
/// (`smithy_query(query="shape",shape="ClientMetadataType")`, whose key is a `StringType`).
const CLIENT_METADATA_KEY_MAX: usize = 131_072;

/// The shortest one may be: that shape's `@length` minimum.
const CLIENT_METADATA_KEY_MIN: i64 = 0;

/// The bounds an `AttributeMapping` key is held to: `AttributeMappingKeyType`'s `@length`
/// (`smithy_query(query="shape",shape="AttributeMappingType")`).
const ATTRIBUTE_MAPPING_KEY_MAX: usize = 32;
const ATTRIBUTE_MAPPING_KEY_MIN: i64 = 1;

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(engine));
    router.set_request_authentication(false);
    router
}

/// Dispatch `operation` with `body` and return its status and JSON response body.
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

/// The `message` of an error body.
fn error_message(payload: &Value) -> &str {
    payload
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// A pool named `name`, and its minted id.
async fn pool(router: &MultiServiceRouter, name: &str) -> String {
    let created = ok(router, "CreateUserPool", &json!({ "PoolName": name })).await;
    created["UserPool"]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted pool id: {created}"))
        .to_string()
}

/// An app client of `user_pool_id`, and its minted id.
async fn app_client(router: &MultiServiceRouter, user_pool_id: &str, name: &str) -> String {
    let created = ok(
        router,
        "CreateUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientName": name }),
    )
    .await;
    created["UserPoolClient"]["ClientId"]
        .as_str()
        .unwrap_or_else(|| panic!("a minted client id: {created}"))
        .to_string()
}

/// The whole message a map-KEY refusal states: the envelope, the member, the map it quotes
/// and the key shape's whole declared set, in the order a clause lists them.
fn key_clause(member: &str, quoted_map: &str, max: usize, min: i64) -> String {
    format!(
        "1 validation error detected: Value '{quoted_map}' at '{member}' failed to satisfy \
         constraint: Map keys must satisfy constraint: [Member must have length less than or \
         equal to {max}, Member must have length greater than or equal to {min}]"
    )
}

/// RULE: a `ClientMetadata` key past the `@length` its shape declares is one validation error
/// at the map, on every operation that carries the member — and it is stated before the
/// operation judges the user it names.
#[tokio::test]
async fn a_client_metadata_key_past_its_length_is_one_validation_error_at_its_map() {
    let router = router();
    let user_pool_id = pool(&router, "metadata-key-pool").await;
    let client_id = app_client(&router, &user_pool_id, "metadata-key-client").await;
    // The user is created administratively, so it is left owing a new password:
    // `AdminConfirmSignUp` refuses that status, which is the judgement the input error has to
    // be reported ahead of.
    ok(
        &router,
        "AdminCreateUser",
        &json!({ "UserPoolId": user_pool_id, "Username": "invitee" }),
    )
    .await;
    // And one user that DID sign up, for the rows whose operation needs an unconfirmed one.
    ok(
        &router,
        "SignUp",
        &json!({
            "ClientId": client_id,
            "Username": "newcomer",
            "Password": GOOD_PASSWORD,
        }),
    )
    .await;

    let over_long = "k".repeat(CLIENT_METADATA_KEY_MAX + 1);
    let metadata = json!({ over_long.clone(): "west" });
    // The rows span the operation the member arrives on: the administrative confirmation the
    // recorded case used (on a user whose status that operation refuses), the self-service
    // confirmation, the administrative create and the self-service password reset.
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "the administrative confirmation of a user owing a new password",
            "AdminConfirmSignUp",
            json!({
                "UserPoolId": user_pool_id,
                "Username": "invitee",
                "ClientMetadata": metadata,
            }),
        ),
        (
            "the administrative confirmation of a user awaiting confirmation",
            "AdminConfirmSignUp",
            json!({
                "UserPoolId": user_pool_id,
                "Username": "newcomer",
                "ClientMetadata": metadata,
            }),
        ),
        (
            "the administrative create",
            "AdminCreateUser",
            json!({
                "UserPoolId": user_pool_id,
                "Username": "another-invitee",
                "ClientMetadata": metadata,
            }),
        ),
        (
            "the self-service password reset",
            "ForgotPassword",
            json!({
                "ClientId": client_id,
                "Username": "newcomer",
                "ClientMetadata": metadata,
            }),
        ),
    ];

    let expected = key_clause(
        "clientMetadata",
        &format!("{{{over_long}=west}}"),
        CLIENT_METADATA_KEY_MAX,
        CLIENT_METADATA_KEY_MIN,
    );
    for (case, operation, body) in rows {
        let (status, payload) = call(&router, operation, &body).await;
        assert_eq!(
            (status, error_code(&payload)),
            (400, INVALID_PARAMETER),
            "case {case:?}: expected a 400 {INVALID_PARAMETER}, got {status} with {payload}"
        );
        let message = error_message(&payload);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // Nothing the refused rows named was written: the user they would have created is not
    // there, and the one they would have confirmed is still awaiting confirmation.
    let (status, payload) = call(
        &router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": "another-invitee" }),
    )
    .await;
    assert_eq!(
        error_code(&payload),
        "UserNotFoundException",
        "a refused create stores no user, got {status} with {payload}"
    );
    let read = ok(
        &router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": "newcomer" }),
    )
    .await;
    assert_eq!(
        read["UserStatus"],
        json!("UNCONFIRMED"),
        "a refused confirmation confirms nothing, got {read}"
    );

    // The boundary in the other direction: a key EXACTLY at the maximum is served, and the
    // confirmation it carried is performed.
    let at_maximum = "k".repeat(CLIENT_METADATA_KEY_MAX);
    ok(
        &router,
        "AdminConfirmSignUp",
        &json!({
            "UserPoolId": user_pool_id,
            "Username": "newcomer",
            "ClientMetadata": { at_maximum.clone(): "west" },
        }),
    )
    .await;
    let read = ok(
        &router,
        "AdminGetUser",
        &json!({ "UserPoolId": user_pool_id, "Username": "newcomer" }),
    )
    .await;
    assert_eq!(
        read["UserStatus"],
        json!("CONFIRMED"),
        "a key at the maximum is served and the confirmation performed, got {read}"
    );
}

/// RULE: the same bound on another map of this model — an `AttributeMapping` key is held to
/// the 1..32 its own key shape declares, at both ends.
#[tokio::test]
async fn an_attribute_mapping_key_outside_its_length_is_one_validation_error_at_its_map() {
    let router = router();
    let user_pool_id = pool(&router, "attribute-mapping-pool").await;
    let over_long = "a".repeat(ATTRIBUTE_MAPPING_KEY_MAX + 1);

    // The rows span both ends of the bound: one character past the maximum, and a key with no
    // characters at all, which is under the floor.
    for (case, key) in [
        ("a key one character past the maximum", over_long.as_str()),
        ("a key with no characters at all", ""),
    ] {
        let (status, payload) = call(
            &router,
            "CreateIdentityProvider",
            &json!({
                "UserPoolId": user_pool_id,
                "ProviderName": "LoginWithAmazon",
                "ProviderType": "LoginWithAmazon",
                "ProviderDetails": { "client_id": "amzn-client", "client_secret": "amzn-secret",
                                     "authorize_scopes": "profile" },
                "AttributeMapping": { key: "email" },
            }),
        )
        .await;
        let expected = key_clause(
            "attributeMapping",
            &format!("{{{key}=email}}"),
            ATTRIBUTE_MAPPING_KEY_MAX,
            ATTRIBUTE_MAPPING_KEY_MIN,
        );
        assert_eq!(
            (status, error_code(&payload), error_message(&payload)),
            (400, INVALID_PARAMETER, expected.as_str()),
            "case {case:?}: expected a 400 {INVALID_PARAMETER} stating {expected:?}, got {status} \
             with {payload}"
        );
    }

    // The boundary in the other direction: a key EXACTLY at the maximum is stored, and the
    // provider's own read reports the mapping under it.
    let at_maximum = "a".repeat(ATTRIBUTE_MAPPING_KEY_MAX);
    ok(
        &router,
        "CreateIdentityProvider",
        &json!({
            "UserPoolId": user_pool_id,
            "ProviderName": "LoginWithAmazon",
            "ProviderType": "LoginWithAmazon",
            "ProviderDetails": { "client_id": "amzn-client", "client_secret": "amzn-secret",
                                 "authorize_scopes": "profile" },
            "AttributeMapping": { at_maximum.clone(): "email" },
        }),
    )
    .await;
    let read = ok(
        &router,
        "DescribeIdentityProvider",
        &json!({ "UserPoolId": user_pool_id, "ProviderName": "LoginWithAmazon" }),
    )
    .await;
    assert_eq!(
        read["IdentityProvider"]["AttributeMapping"][at_maximum.as_str()],
        json!("email"),
        "a key at the maximum is stored and read back, got {read}"
    );
}
