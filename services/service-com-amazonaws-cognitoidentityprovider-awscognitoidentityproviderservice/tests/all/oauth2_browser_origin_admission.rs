// SPDX-License-Identifier: CC0-1.0

//! WHAT ADMITS a request at the OAuth2 endpoints of a pool's hosted authorization server: the
//! credential the request presents, and not the browser headers it carries.
//!
//! RULE under test: **a pool's authorization server is a public endpoint any client reaches,
//! so nothing of the `Origin` or `Sec-Fetch-Site` headers a request carries decides whether it
//! is served** — each of these endpoints admits a request on the credential the request itself
//! presents (the app client's own secret at the token and revocation endpoints, the bearer
//! access token at the user-info endpoint), which no page of another site holds, and the
//! origin a request states shapes only who may READ the answer. So a request a browser sent
//! from another site is answered the OAuth2 refusal of the grant it made, never a refusal of
//! the headers it carried.
//!
//! The rows differ along which headers the request carries and which endpoint it addresses.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// A request's SigV4 credential scope is what routes the modelled calls of this suite to the
/// service. The signature is never checked here: the suite turns request authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=AKIDEXAMPLE/20260101/us-east-1/cognito-idp/aws4_request, \
     SignedHeaders=host;x-amz-date, Signature=0000";

/// The loopback address a browser of this emulator reaches it on.
const LOCAL_HOST: &str = "127.0.0.1:9297";

/// One emulator with just this service mounted.
fn router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.register_service(cognito_idp::EmulatedService::new(Arc::new(
        engine::InMemoryEngine::new(),
    )));
    router.set_request_authentication(false);
    router
}

/// Call `operation`, requiring success, and return its response body.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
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
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "{operation} must succeed, got {status} with {payload}"
    );
    payload
}

/// Send a form-encoded POST to `path` with `headers`, and report the status, the parsed body
/// and the origin the answer permits to read it.
async fn post_form(
    router: &MultiServiceRouter,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, Value, Option<String>) {
    let mut request = http::Request::builder()
        .method("POST")
        .uri(path)
        .header("host", LOCAL_HOST)
        .header("content-type", "application/x-www-form-urlencoded");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let permitted = response
        .headers()
        .iter()
        .find(|(name, _)| name.as_str().eq_ignore_ascii_case("access-control-allow-origin"))
        .map(|(_, value)| value.to_str().unwrap_or_default().to_string());
    let payload: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, payload, permitted)
}

/// One row: the case, the headers the request carries, and the origin its answer must permit.
type HeaderRow<'r> = (&'r str, &'r [(&'r str, &'r str)], Option<&'r str>);

/// Every endpoint of a pool's authorization server serves a request whatever browser headers
/// it carries, answering the OAuth2 refusal of the grant the request made.
#[tokio::test]
async fn every_hosted_endpoint_serves_a_request_whatever_browser_headers_it_carries() {
    let router = router();
    let user_pool_id = ok(
        &router,
        "CreateUserPool",
        &json!({ "PoolName": "browser-origin-pool" }),
    )
    .await["UserPool"]["Id"]
        .as_str()
        .expect("a minted pool id")
        .to_string();
    let client_id = ok(
        &router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": user_pool_id,
            "ClientName": "browser-origin-client",
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string();
    let domain = "browser-origin-domain";
    ok(
        &router,
        "CreateUserPoolDomain",
        &json!({ "UserPoolId": user_pool_id, "Domain": domain }),
    )
    .await;

    // The rows differ along the headers a browser sets: a page of another site, a page whose
    // browser classifies the request itself, a sandboxed page, and a client that is no
    // browser at all.
    let rows: [HeaderRow<'_>; 6] = [
        (
            "a page of another site, by its Origin alone",
            &[("origin", "https://app.example")],
            Some("https://app.example"),
        ),
        (
            "a page whose browser classifies the request cross-site",
            &[
                ("origin", "https://app.example"),
                ("sec-fetch-site", "cross-site"),
            ],
            Some("https://app.example"),
        ),
        (
            "a page of the same site but another origin",
            &[("sec-fetch-site", "same-site"), ("origin", "https://sub.example")],
            Some("https://sub.example"),
        ),
        (
            "a sandboxed page, whose origin is null",
            &[("origin", "null")],
            None,
        ),
        ("a client that sets neither header", &[], None),
        (
            "a page of this same origin",
            &[("sec-fetch-site", "same-origin"), ("origin", "https://127.0.0.1:9297")],
            Some("https://127.0.0.1:9297"),
        ),
    ];

    for (case, headers, permitted) in rows {
        // The token endpoint: the grant states no refresh token, which is the request's own
        // refusal — not a refusal of where the request came from.
        let (status, payload, answered_origin) = post_form(
            &router,
            &format!("/{domain}/oauth2/token"),
            headers,
            &format!("grant_type=refresh_token&client_id={client_id}"),
        )
        .await;
        assert_eq!(
            (status, payload["error"].as_str()),
            (400, Some("invalid_request")),
            "case {case:?}: expected the endpoint to serve the request and refuse the grant \
             for the field it left out, got {status} with {payload}"
        );
        assert_eq!(
            answered_origin.as_deref(),
            permitted,
            "case {case:?}: expected the answer to permit {permitted:?} to read it, got \
             {answered_origin:?}"
        );

        // The revocation endpoint: the request states no token to revoke.
        let (status, payload, _) = post_form(
            &router,
            &format!("/{domain}/oauth2/revoke"),
            headers,
            &format!("client_id={client_id}"),
        )
        .await;
        assert_eq!(
            (status, payload["error"].as_str()),
            (400, Some("invalid_request")),
            "case {case:?}: expected the revocation endpoint to refuse the request itself, got \
             {status} with {payload}"
        );

        // The user-info endpoint: the request presents no bearer credential.
        let (status, payload, _) = post_form(
            &router,
            &format!("/{domain}/oauth2/userInfo"),
            headers,
            "",
        )
        .await;
        assert_eq!(
            (status, payload["error"].as_str()),
            (400, Some("invalid_request")),
            "case {case:?}: expected the user-info endpoint to refuse the credential it was \
             not presented, got {status} with {payload}"
        );
    }
}
