// SPDX-License-Identifier: CC0-1.0

//! An app client's `ExplicitAuthFlows` is written in ONE of the two vocabularies that name a
//! sign-in, over the wire through the router exactly as an SDK drives it.
//!
//! The rule under test: **a write that configures an app client with a LEGACY
//! `ExplicitAuthFlows` value beside a value that begins with `ALLOW_` is refused with
//! `InvalidParameterException` (400), and a refused write leaves the app client exactly as it
//! was** — "you can't assign these legacy `ExplicitAuthFlows` values to user pool clients at
//! the same time as values that begin with `ALLOW_`, like `ALLOW_USER_SRP_AUTH`"
//! (`CreateUserPoolClient.ExplicitAuthFlows` in this service's model, which also names the
//! three legacy values: `ADMIN_NO_SRP_AUTH`, `CUSTOM_AUTH_FLOW_ONLY`, `USER_PASSWORD_AUTH`).
//!
//! The rows span what the rule generalises over: WHICH legacy value is named, which current
//! value it is named beside, where each sits in the list, how many values the list carries,
//! and whether the write is the create or the update. The accepted rows are the converse: a
//! list written wholly in the legacy vocabulary and one written wholly in the current one are
//! each a configuration an app client holds.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// A request's SigV4 credential scope is what routes it to this service. The signature is
/// never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The LEGACY values of `ExplicitAuthFlowsType`: the three the model names as the ones "you
/// will see in some environments" (`CreateUserPoolClient.ExplicitAuthFlows`).
const LEGACY_FLOWS: &[&str] = &[
    "ADMIN_NO_SRP_AUTH",
    "CUSTOM_AUTH_FLOW_ONLY",
    "USER_PASSWORD_AUTH",
];

/// Every CURRENT value of that enumerated type: the ones beginning with `ALLOW_`
/// (`smithy_query(query="shape",shape="ExplicitAuthFlowsType")`, plus the
/// machine-to-machine flow this crate's overlay model declares beside them).
const CURRENT_FLOWS: &[&str] = &[
    "ALLOW_ADMIN_USER_PASSWORD_AUTH",
    "ALLOW_CUSTOM_AUTH",
    "ALLOW_USER_PASSWORD_AUTH",
    "ALLOW_USER_SRP_AUTH",
    "ALLOW_REFRESH_TOKEN_AUTH",
    "ALLOW_USER_AUTH",
    "ALLOW_TOKEN_EXCHANGE_DELEGATION",
    "ALLOW_TOKEN_EXCHANGE_IMPERSONATION",
];

/// The message such a configuration owes: the sentence this service answers for it, naming
/// the prefix the current values carry and the legacy names it cannot be used with. Source:
/// this crate's `state::MIXED_AUTH_FLOW_MESSAGE`.
const MIXED_MESSAGE: &str = "Auth flow name with prefix 'ALLOW' cannot be used with legacy \
     auth flow names.";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.register_service(
        service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::EmulatedService::new(engine),
    );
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
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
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
        .or_else(|| payload.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// A created user pool's id.
async fn created_pool(router: &MultiServiceRouter) -> String {
    ok(
        router,
        "CreateUserPool",
        &json!({ "PoolName": "mixed-auth-flows-pool" }),
    )
    .await["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string()
}

/// The flows the app client `client_id` HOLDS, as `DescribeUserPoolClient` renders them.
async fn held_flows(router: &MultiServiceRouter, user_pool_id: &str, client_id: &str) -> Value {
    ok(
        router,
        "DescribeUserPoolClient",
        &json!({ "UserPoolId": user_pool_id, "ClientId": client_id }),
    )
    .await["UserPoolClient"]["ExplicitAuthFlows"]
        .clone()
}

/// Every list that mixes the two vocabularies, as `(case, flows)`: one row per
/// (legacy, current) pair, plus rows varying the order and the length of the list.
fn mixed_rows() -> Vec<(String, Vec<&'static str>)> {
    let mut rows: Vec<(String, Vec<&'static str>)> = Vec::new();
    for legacy in LEGACY_FLOWS {
        for current in CURRENT_FLOWS {
            rows.push((
                format!("the legacy {legacy} before the current {current}"),
                vec![legacy, current],
            ));
        }
    }
    rows.push((
        "a current value before a legacy one".to_string(),
        vec!["ALLOW_USER_SRP_AUTH", "USER_PASSWORD_AUTH"],
    ));
    rows.push((
        "a legacy value in the middle of three".to_string(),
        vec![
            "ALLOW_REFRESH_TOKEN_AUTH",
            "ADMIN_NO_SRP_AUTH",
            "ALLOW_USER_AUTH",
        ],
    ));
    rows.push((
        "every legacy value beside every current one this row names".to_string(),
        vec![
            "ADMIN_NO_SRP_AUTH",
            "CUSTOM_AUTH_FLOW_ONLY",
            "USER_PASSWORD_AUTH",
            "ALLOW_USER_SRP_AUTH",
            "ALLOW_REFRESH_TOKEN_AUTH",
        ],
    ));
    rows.push((
        "the same legacy value twice beside a current one".to_string(),
        vec![
            "USER_PASSWORD_AUTH",
            "USER_PASSWORD_AUTH",
            "ALLOW_CUSTOM_AUTH",
        ],
    ));
    rows
}

#[tokio::test]
async fn a_legacy_flow_beside_a_current_one_is_refused_by_the_create() {
    let router = router();
    let user_pool_id = created_pool(&router).await;

    for (index, (case, flows)) in mixed_rows().iter().enumerate() {
        let request = json!({
            "UserPoolId": user_pool_id,
            "ClientName": format!("mixed-create-{index}"),
            "ExplicitAuthFlows": flows,
        });
        let (status, payload) = call(&router, "CreateUserPoolClient", &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: CreateUserPoolClient must answer 400, got {status} with {payload}"
        );
        assert!(
            error_code(&payload).ends_with("InvalidParameterException"),
            "case {case:?}: expected InvalidParameterException, got {:?} ({payload})",
            error_code(&payload)
        );
        assert_eq!(
            error_message(&payload),
            MIXED_MESSAGE,
            "case {case:?}: expected the documented message, got {:?}",
            error_message(&payload)
        );
    }
}

#[tokio::test]
async fn a_legacy_flow_beside_a_current_one_is_refused_by_the_update() {
    let router = router();
    let user_pool_id = created_pool(&router).await;

    // One app client configured wholly in the current vocabulary, so every refused update can
    // be shown to have stored nothing.
    let stored = ok(
        &router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "stored-current",
            "ExplicitAuthFlows": ["ALLOW_USER_SRP_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await["UserPoolClient"]
        .clone();
    let client_id = stored["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string();
    let before = held_flows(&router, &user_pool_id, &client_id).await;

    for (case, flows) in mixed_rows() {
        let (status, payload) = call(
            &router,
            "UpdateUserPoolClient",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientId": client_id,
                "ExplicitAuthFlows": flows,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: UpdateUserPoolClient must answer 400, got {status} with {payload}"
        );
        assert!(
            error_code(&payload).ends_with("InvalidParameterException"),
            "case {case:?}: expected InvalidParameterException, got {:?} ({payload})",
            error_code(&payload)
        );
        assert_eq!(
            error_message(&payload),
            MIXED_MESSAGE,
            "case {case:?}: expected the documented message, got {:?}",
            error_message(&payload)
        );
        let after = held_flows(&router, &user_pool_id, &client_id).await;
        assert_eq!(
            after, before,
            "case {case:?}: the refused update must leave the stored flows alone, got {after}"
        );
    }
}

#[tokio::test]
async fn a_list_written_in_one_vocabulary_is_accepted() {
    let router = router();
    let user_pool_id = created_pool(&router).await;

    // The converse of the rule: each vocabulary on its own configures an app client. The rows
    // differ along which vocabulary the list is written in and how many values it carries.
    let rows: &[(&str, &[&str])] = &[
        ("one legacy value", &["USER_PASSWORD_AUTH"]),
        (
            "every legacy value together",
            &[
                "ADMIN_NO_SRP_AUTH",
                "CUSTOM_AUTH_FLOW_ONLY",
                "USER_PASSWORD_AUTH",
            ],
        ),
        ("one current value", &["ALLOW_USER_SRP_AUTH"]),
        (
            "three current values together",
            &[
                "ALLOW_USER_SRP_AUTH",
                "ALLOW_REFRESH_TOKEN_AUTH",
                "ALLOW_CUSTOM_AUTH",
            ],
        ),
    ];

    for (index, (case, flows)) in rows.iter().enumerate() {
        let (status, payload) = call(
            &router,
            "CreateUserPoolClient",
            &json!({
                "UserPoolId": user_pool_id,
                "ClientName": format!("single-vocabulary-{index}"),
                "ExplicitAuthFlows": flows,
            }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateUserPoolClient must answer 200, got {status} with {payload}"
        );
        let client_id = payload["UserPoolClient"]["ClientId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a created client carries a ClientId"))
            .to_string();
        let held = held_flows(&router, &user_pool_id, &client_id).await;
        let held_set: Vec<&str> = held
            .as_array()
            .map(|values| values.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        for flow in *flows {
            assert!(
                held_set.contains(flow),
                "case {case:?}: expected the app client to hold {flow}, got {held}"
            );
        }
    }
}
