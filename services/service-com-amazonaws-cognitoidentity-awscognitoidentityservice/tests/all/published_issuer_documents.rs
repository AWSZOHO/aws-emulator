// SPDX-License-Identifier: CC0-1.0

//! WHERE a holder of a token this service minted finds the key that signed it.
//!
//! RULE: the `iss` claim of a minted token is an address the issuer SERVES: a GET of
//! `<iss>/.well-known/openid-configuration` answers that issuer's OpenID Connect discovery
//! document, which names the same issuer and locates its key set at
//! `<iss>/.well-known/jwks.json`, and a GET of that locator answers the JSON Web Key Set
//! holding the public half of the key the token's own `kid` names — so the RFC 7515 §5.2
//! signature check every consumer makes (read `iss`, fetch the discovery document, fetch
//! `jwks_uri`, verify under the key named by `kid`) completes against the issuer the token
//! itself names. Both documents are fetched ANONYMOUSLY, as a relying party holding no
//! credential of this service fetches them.
//!
//! Why it matters: verifying the token offline is the whole point of the basic flow. An issuer
//! announced at an address the holder of the token cannot reach leaves every pool-issued token
//! unverifiable.
//!
//! The rows differ along what the rule generalises over: which mint issued the token
//! (`GetOpenIdToken` for a guest, `GetOpenIdToken` for a federated login,
//! `GetOpenIdTokenForDeveloperIdentity`), and the form the document request's target takes
//! (origin form with a `Host`, and the absolute form a client built from the issuer URL
//! sends).

use serde_json::{json, Value};

use crate::vended_role_session::Emulator;

/// The authority the calls below reach this emulator at: a loopback address, which is what a
/// client on this machine dials and the only kind of address that names no service of its own.
const AUTHORITY: &str = "127.0.0.1:9297";

/// A public login provider the fixture pool accepts.
const PUBLIC_PROVIDER: &str = "graph.facebook.com";

/// The pool's own `DeveloperProviderName`.
const DEVELOPER_PROVIDER: &str = "login.example.backend";

/// The path under an issuer its discovery document is published at (OpenID Connect Discovery
/// 1.0 §4, RFC 8414 §3), spelled here as a literal so the published location is pinned by the
/// test.
const DISCOVERY_PATH: &str = "/.well-known/openid-configuration";

/// The path under an issuer its key set is published at.
const KEY_SET_PATH: &str = "/.well-known/jwks.json";

/// One awsJson1_1 call to this service addressed to [`AUTHORITY`] — the emulator's own
/// endpoint, which is the endpoint whose address a URL this service publishes has to carry.
async fn call_at_the_endpoint(emulator: &Emulator, operation: &str, body: &Value) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{AUTHORITY}/"))
        .header("host", AUTHORITY)
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AWSCognitoIdentityService.{operation}"),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("the request builds");
    let (status, text) = emulator.dispatch(request).await;
    assert_eq!(
        status, 200,
        "{operation} at {AUTHORITY} expected HTTP 200, got {status} with {text}"
    );
    serde_json::from_str(&text)
        .unwrap_or_else(|error| panic!("{operation} answered a body that is not JSON ({error}): {text}"))
}

/// One ANONYMOUS GET of a document the issuer publishes — no `Authorization` header at all,
/// as a relying party holding no credential of this service sends it — answered as its status
/// and parsed body.
///
/// `absolute` picks the form the request target takes: the absolute form a client built from
/// the issuer URL sends, or the origin form a client that dialled the host sends beside a
/// `Host` header.
async fn get_document(emulator: &Emulator, url: &str, absolute: bool) -> (u16, Value) {
    let path = url
        .split_once("://")
        .map(|(_, rest)| match rest.find('/') {
            Some(slash) => rest[slash..].to_string(),
            None => "/".to_string(),
        })
        .unwrap_or_else(|| panic!("the published locator {url} is a URL"));
    let request = http::Request::builder()
        .method("GET")
        .uri(if absolute { url.to_string() } else { path })
        .header("host", AUTHORITY)
        .body(bytes::Bytes::new())
        .expect("the request builds");
    let (status, text) = emulator.dispatch(request).await;
    let parsed = if text.is_empty() {
        Value::Null
    } else {
        serde_json::from_str(&text).unwrap_or_else(|error| {
            panic!("GET {url} answered a body that is not JSON ({error}): {text}")
        })
    };
    (status, parsed)
}

/// A pool that admits guests, accepts the public provider's logins and names a developer
/// provider. Answers its `IdentityPoolId`.
async fn minting_pool(emulator: &Emulator, name: &str) -> String {
    let created = call_at_the_endpoint(
        emulator,
        "CreateIdentityPool",
        &json!({
            "IdentityPoolName": name,
            "AllowUnauthenticatedIdentities": true,
            "DeveloperProviderName": DEVELOPER_PROVIDER,
            "SupportedLoginProviders": {PUBLIC_PROVIDER: "0123456789"},
        }),
    )
    .await;
    created["IdentityPoolId"]
        .as_str()
        .unwrap_or_else(|| panic!("CreateIdentityPool answers an IdentityPoolId: {created}"))
        .to_string()
}

/// Mint one row's token at the emulator's own endpoint.
async fn minted_token(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    request: &Value,
) -> String {
    let minted = call_at_the_endpoint(emulator, operation, request).await;
    minted["Token"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a mint answers a Token: {minted}"))
        .to_string()
}

/// RULE: every minted token's `iss` leads to the discovery document and the key set that
/// verify it.
#[tokio::test]
async fn a_minted_tokens_issuer_serves_its_discovery_document_and_key_set() {
    let emulator = Emulator::new();
    let pool_id = minting_pool(&emulator, "published-issuer").await;

    // The identities each row's token is minted for, resolved at the same endpoint.
    let guest = call_at_the_endpoint(&emulator, "GetId", &json!({"IdentityPoolId": &pool_id}))
        .await["IdentityId"]
        .as_str()
        .expect("GetId answers an IdentityId")
        .to_string();
    let federated_login = json!({PUBLIC_PROVIDER: "a-facebook-access-token"});
    let federated = call_at_the_endpoint(
        &emulator,
        "GetId",
        &json!({"IdentityPoolId": &pool_id, "Logins": federated_login.clone()}),
    )
    .await["IdentityId"]
        .as_str()
        .expect("GetId answers an IdentityId")
        .to_string();

    // (case, the mint, its request, whether the document requests use an absolute target)
    let rows: Vec<(&str, &str, Value, bool)> = vec![
        (
            "a guest identity's token",
            "GetOpenIdToken",
            json!({"IdentityId": &guest}),
            false,
        ),
        (
            "a federated login's token",
            "GetOpenIdToken",
            json!({"IdentityId": &federated, "Logins": federated_login}),
            true,
        ),
        (
            "a developer-authenticated identity's token",
            "GetOpenIdTokenForDeveloperIdentity",
            json!({
                "IdentityPoolId": &pool_id,
                "Logins": {DEVELOPER_PROVIDER: "backend-user-1"},
            }),
            false,
        ),
    ];

    for (case, operation, request, absolute) in rows {
        let token = minted_token(&emulator, case, operation, &request).await;
        let segments: Vec<&str> = token.split('.').collect();
        assert_eq!(
            segments.len(),
            3,
            "case {case:?}: a compact JWS has three segments, got {token:?}"
        );
        let read = ::service_common::jwt::read_unsecured(&token)
            .unwrap_or_else(|defect| panic!("case {case:?}: the token does not read: {defect:?}"));
        let issuer = read
            .claim_str("iss")
            .unwrap_or_else(|| panic!("case {case:?}: a token names its issuer: {:?}", read.claims))
            .to_string();
        assert_eq!(
            issuer,
            format!("https://{AUTHORITY}"),
            "case {case:?}: expected the issuer to be served at the endpoint the mint reached, \
             got {issuer:?}"
        );

        // The discovery document, at the well-known path under the issuer the token names.
        let (status, discovery) =
            get_document(&emulator, &format!("{issuer}{DISCOVERY_PATH}"), absolute).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the discovery document at {issuer}{DISCOVERY_PATH}, got \
             {status} with {discovery}"
        );
        assert_eq!(
            discovery["issuer"].as_str(),
            Some(issuer.as_str()),
            "case {case:?}: the document names the issuer it was fetched under, got {discovery}"
        );
        let key_set_uri = discovery["jwks_uri"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the document locates a key set: {discovery}"))
            .to_string();
        assert_eq!(
            key_set_uri,
            format!("{issuer}{KEY_SET_PATH}"),
            "case {case:?}: expected the key set under the issuer, got {key_set_uri:?}"
        );

        // The key set the document locates, and the signature check it is published for.
        let (status, key_set) = get_document(&emulator, &key_set_uri, absolute).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the key set at {key_set_uri}, got {status} with {key_set}"
        );
        let named = read
            .header
            .get("kid")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: the token names its key: {:?}", read.header));
        let keys = key_set["keys"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: a key set carries keys, got {key_set}"));
        assert!(
            keys.iter()
                .any(|key| key.get("kid").and_then(Value::as_str) == Some(named)),
            "case {case:?}: expected the published set to hold {named:?}, got {key_set}"
        );
        for key in keys {
            for parameter in ["d", "p", "q", "dp", "dq", "qi", "oth"] {
                assert!(
                    key.get(parameter).is_none(),
                    "case {case:?}: a published key carries no private parameter, got {key_set}"
                );
            }
        }
        let verified = ::service_common::jwt::verify(&token, &key_set).unwrap_or_else(|defect| {
            panic!("case {case:?}: the token does not verify against the published key set: {defect}")
        });
        assert_eq!(
            verified.claims.get("iss").and_then(Value::as_str),
            Some(issuer.as_str()),
            "case {case:?}: the verified claims name the issuer, got {:?}",
            verified.claims
        );
    }
}

/// RULE, what the published paths do NOT serve: a document no issuer of this service
/// publishes, and a segment that names no issuer of it, are not answered as one.
#[tokio::test]
async fn only_the_issuers_own_well_known_paths_are_served() {
    let emulator = Emulator::new();
    for (case, path) in [
        (
            "a document this issuer does not publish",
            "/.well-known/oauth-authorization-server",
        ),
        (
            "a document under a segment naming no issuer of this service",
            "/us-east-1_notanissuer/.well-known/openid-configuration",
        ),
        ("the issuer itself", "/"),
    ] {
        let (status, body) = get_document(
            &emulator,
            &format!("https://{AUTHORITY}{path}"),
            false,
        )
        .await;
        assert_ne!(
            status, 200,
            "case {case:?}: expected no document to be served at {path}, got {status} with {body}"
        );
    }
}
