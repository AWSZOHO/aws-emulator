// SPDX-License-Identifier: CC0-1.0

//! WHICH browser requests the BROWSER-FACING pages of a pool's hosted authorization server
//! answer: its sign-in page and its authorization endpoint.
//!
//! RULE under test: **a page of another site cannot drive the sign-in pages of an
//! authorization server running on the developer's own machine** — the sign-in form is
//! submitted with a `POST` a page may send cross-site with no preflight, and a visit to the
//! authorization endpoint acts on the browser's own session cookie, so a request the
//! browser-set headers classify as sent from another site is refused before either page acts.
//! A request a page of THIS endpoint's own origin sent — one stating the very origin it was
//! addressed to — is served, as is a navigation a browser made of its own accord and a request
//! from a client that is no browser at all.
//!
//! The OAuth2 endpoints beside these pages admit a request on the credential it presents
//! instead, whatever headers it carries; `oauth2_browser_origin_admission.rs` holds those rows.
//!
//! The rows differ along the headers the request carries and along which page it addresses.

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

/// The origin a page served BY this emulator is served from, which is the address above.
const OWN_ORIGIN: &str = "https://127.0.0.1:9297";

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

/// Send one request to a browser-facing page, and report its status and body.
async fn send(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, String) {
    let mut request = http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", LOCAL_HOST);
    if method.eq_ignore_ascii_case("POST") {
        request = request.header("content-type", "application/x-www-form-urlencoded");
    }
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let request = request
        .body(Bytes::from(body.to_string()))
        .expect("the request is well formed");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// One row: the case, the headers the request carries, and whether the pages answer it.
type HeaderRow<'r> = (&'r str, &'r [(&'r str, &'r str)], bool);

/// The sign-in page and the authorization endpoint refuse a request a browser sent from
/// another site, and serve one a page of this endpoint's own origin sent.
#[tokio::test]
async fn the_browser_facing_pages_refuse_a_request_sent_from_another_site() {
    let router = router();
    let user_pool_id = ok(
        &router,
        "CreateUserPool",
        &json!({ "PoolName": "cross-site-pages-pool" }),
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
            "ClientName": "cross-site-pages-client",
            "ExplicitAuthFlows": ["ALLOW_USER_PASSWORD_AUTH"],
            "CallbackURLs": ["https://app.example.com/callback"],
            "AllowedOAuthFlows": ["code"],
            "AllowedOAuthScopes": ["openid"],
            "AllowedOAuthFlowsUserPoolClient": true,
        }),
    )
    .await["UserPoolClient"]["ClientId"]
        .as_str()
        .expect("a minted client id")
        .to_string();
    let domain = "cross-site-pages-domain";
    ok(
        &router,
        "CreateUserPoolDomain",
        &json!({ "UserPoolId": user_pool_id, "Domain": domain }),
    )
    .await;

    let rows: [HeaderRow<'_>; 7] = [
        (
            "a page of another site, by its Origin alone",
            &[("origin", "https://attacker.example")],
            false,
        ),
        (
            "a page whose browser classifies the request cross-site",
            &[
                ("origin", "https://attacker.example"),
                ("sec-fetch-site", "cross-site"),
            ],
            false,
        ),
        (
            "a page of the same site but another origin",
            &[("sec-fetch-site", "same-site"), ("origin", "https://sub.example")],
            false,
        ),
        (
            "a sandboxed page, whose origin is null",
            &[("origin", "null")],
            false,
        ),
        (
            "a page of this endpoint's own origin, by its Origin alone",
            &[("origin", OWN_ORIGIN)],
            true,
        ),
        (
            "a navigation a browser made of its own accord",
            &[("sec-fetch-site", "none")],
            true,
        ),
        ("a client that is no browser at all", &[], true),
    ];

    let query = format!("client_id={client_id}&response_type=code&scope=openid");
    for (case, headers, answered) in rows {
        // The sign-in page, rendered: served pages carry the form, refused ones do not.
        let (status, body) = send(
            &router,
            "GET",
            &format!("/{domain}/login?{query}"),
            headers,
            "",
        )
        .await;
        assert_eq!(
            (status, body.contains("<form")),
            (if answered { 200 } else { 403 }, answered),
            "case {case:?}: expected the sign-in page to be {}, got {status} with {body:?}",
            if answered { "served" } else { "refused" }
        );

        // The sign-in form, submitted: a refused submission is not judged at all.
        let (status, _) = send(
            &router,
            "POST",
            &format!("/{domain}/login?{query}"),
            headers,
            "username=nobody&password=nothing",
        )
        .await;
        assert_eq!(
            status,
            if answered { 200 } else { 403 },
            "case {case:?}: expected the submission to be {}, got {status}",
            if answered { "judged" } else { "refused" }
        );

        // The authorization endpoint, which acts on the browser's own session cookie.
        let (status, _) = send(
            &router,
            "GET",
            &format!("/{domain}/oauth2/authorize?{query}"),
            headers,
            "",
        )
        .await;
        assert_eq!(
            status,
            if answered { 302 } else { 403 },
            "case {case:?}: expected the authorization endpoint to be {}, got {status}",
            if answered { "served" } else { "refused" }
        );
    }
}
