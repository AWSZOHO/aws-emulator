// SPDX-License-Identifier: CC0-1.0

//! Where a `JWT` authorizer's reported key-set locator POINTS: the authority is the CONFIGURED
//! issuer's.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > `jwksUri` is "the JSON Web Key Set (JWKS) URI that API Gateway resolved from the
//! > issuer's OpenID Connect discovery document. This value is read-only and cannot be set"
//! > (`JwtIssuer$jwksUri`). An issuer publishes that discovery document under its own URL and
//! > the document locates the key set at the well-known path beneath the same issuer, so the
//! > reported locator is the issuer the declaration named — authority and path prefix, exactly
//! > as supplied, bar a trailing slash — with `/.well-known/jwks.json` appended, and never a
//! > locator rebuilt onto another authority.
//!
//! Why it matters: `jwksUri` is the read-only member a client, or a token-verifying library fed
//! from `GetAuthorizer`, locates the signing keys of the issuer it configured by. A value whose
//! authority is not that issuer's says the authorizer trusts a different key source from the
//! issuer it reports in the same breath, which is the one thing a reader of a read-only member
//! cannot check for itself.
//!
//! The rows differ along what the rule generalises over: which endpoint of this emulator the
//! issuer's pool was created through, which spelling of that pool's issuer the declaration names
//! (the form AWS documents for a pool of its Region, the address the pool announces, that
//! address with a trailing slash), and an issuer no mounted service publishes at all. Every row
//! is checked in all three readers of a stored authorizer (the create's own 201, a direct read,
//! and the listing).

use serde_json::{json, Value};

use crate::authorizer_lifecycle::{create_authorizer, get_authorizer};
use crate::rest_api_lifecycle::{
    create_api, gateway_with_cognito, page_items, string_member, Gateway,
};

/// The Region this crate's harness signs every call for, and so the Region of the pools the
/// `CreateUserPool` calls below mint.
const REGION: &str = "us-east-1";

/// The path an OpenID Connect provider publishes its key set under, which is the fixed
/// suffix of the locator its discovery document announces.
const JWKS_PATH: &str = "/.well-known/jwks.json";

/// The algorithm a user pool of this emulator publishes a signing key for — the `alg` of the
/// keys in the set its own tokens are verified against. Written out here rather than read
/// from the user-pool crate so a change of what a pool publishes is caught rather than
/// followed.
const PUBLISHED_ALGORITHM: &str = "RS256";

/// The identity source a `JWT` authorizer declares: "for a `JWT` authorizer, this is required
/// and must be a single request-header mapping expression, `method.request.header.<name>`"
/// (`Authorizer$identitySource`).
const JWT_IDENTITY_SOURCE: &str = "method.request.header.Authorization";

/// `CreateUserPool` through the mounted user-pool service, addressed at `endpoint` — the
/// `host[:port]` a client dialled this emulator at — answering the pool's id.
///
/// The endpoint matters because a pool publishes its documents on the address it was created
/// through, which is an address that differs from the issuer AWS documents for the pool: a
/// reported locator that followed the pool's address rather than the configured issuer would
/// show up here.
async fn create_pool(gateway: &Gateway, endpoint: &str, pool_name: &str) -> String {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", endpoint)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/cognito-idp/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            "AWSCognitoIdentityProviderService.CreateUserPool",
        )
        .body(bytes::Bytes::from(
            json!({ "PoolName": pool_name }).to_string(),
        ))
        .expect("the setup request is well formed");
    let response = gateway.send(request).await;
    let status = response.status().as_u16();
    let body: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    assert_eq!(
        status, 200,
        "setup CreateUserPool({pool_name:?}) at {endpoint}: expected 200, got {status} with \
         {body:?}"
    );
    string_member(
        &body["UserPool"],
        "Id",
        &format!("CreateUserPool({pool_name:?})"),
    )
}

/// The authority and the path of an absolute `https` locator — the two halves a client needs
/// to dial it: the host it resolves, and the path it asks that host for.
fn dialled_parts(locator: &str) -> (&str, &str) {
    let rest = locator
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("a published locator is an absolute https URL, got {locator:?}"));
    match rest.find('/') {
        Some(slash) => (&rest[..slash], &rest[slash..]),
        None => (rest, "/"),
    }
}

/// DIAL `locator` the way a relying party fetches a key set: an anonymous GET of its path, at
/// the authority the locator itself names.
async fn fetch(gateway: &Gateway, locator: &str) -> (u16, Value) {
    let (authority, path) = dialled_parts(locator);
    let request = http::Request::builder()
        .method("GET")
        .uri(path)
        .header("host", authority)
        .body(bytes::Bytes::new())
        .expect("the fetch request is well formed");
    let response = gateway.send(request).await;
    let status = response.status().as_u16();
    let body: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, body)
}

/// A `JWT` authorizer request trusting the single issuer `issuer`, so a row varies the
/// spelling of that issuer alone.
fn jwt_request(name: &str, issuer: &str) -> Value {
    json!({
        "name": name,
        "type": "JWT",
        "identitySource": JWT_IDENTITY_SOURCE,
        "jwtConfiguration": {
            "issuers": [{ "issuer": issuer, "audiences": ["api.example.com"] }],
            "defaultAlgorithms": [PUBLISHED_ALGORITHM],
        },
    })
}

/// The locator the authorizer `body` reports for its first trusted issuer.
fn reported_locator(body: &Value, case: &str) -> String {
    body["jwtConfiguration"]["issuers"][0]["jwksUri"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: a reported JWT issuer carries a jwksUri, got {body:?}")
        })
        .to_string()
}

/// The issuer the authorizer `body` reports for its first trusted issuer, which round-trips as
/// the declaration wrote it.
fn reported_issuer(body: &Value, case: &str) -> String {
    body["jwtConfiguration"]["issuers"][0]["issuer"]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: a reported JWT issuer carries its issuer, got {body:?}")
        })
        .to_string()
}

/// `GetAuthorizers` for `api`, as the locators it reports per authorizer id.
async fn listed_locators(gateway: &Gateway, api: &str) -> Vec<(String, String)> {
    let listed = gateway
        .call("GET", &format!("/restapis/{api}/authorizers"), None)
        .await;
    assert_eq!(
        listed.status, 200,
        "case GetAuthorizers: expected 200, got {} with {:?}",
        listed.status, listed.body
    );
    page_items(&listed.body, "GetAuthorizers")
        .iter()
        .map(|item| {
            let id = string_member(item, "id", "GetAuthorizers");
            let locator = reported_locator(item, "GetAuthorizers");
            (id, locator)
        })
        .collect()
}

/// RULE: the `jwksUri` a `JWT` authorizer reports for an issuer is that issuer's own URL with
/// the key set's well-known path appended — whichever spelling of the issuer the declaration
/// named, whichever endpoint of this emulator the issuer's own records were created through,
/// and whichever host the authorizer call was addressed to.
#[tokio::test]
async fn a_jwt_authorizer_reports_the_key_set_locator_under_the_configured_issuer() {
    let gateway = gateway_with_cognito();
    let (api, _root) = create_api(&gateway, "jwt-key-set-locator").await;

    // Two spellings of this emulator's OWN endpoint — an address an operator serves it on,
    // which is the only authority a client of this emulator resolves — so a pool created
    // through each announces its documents on a different one, and neither is the issuer AWS
    // documents for that pool.
    let endpoints = ["127.0.0.1:9297", "localhost:4566"];
    // An issuer no mounted service publishes: nothing here dereferences it.
    let unserved = "https://issuer.example.com/tenant";

    // Every authorizer created below, by id, with the case it was created for and the
    // locator it has to report — checked again through the listing at the end.
    let mut created_locators: Vec<(String, String, String)> = Vec::new();

    for (endpoint_index, endpoint) in endpoints.iter().enumerate() {
        let endpoint = *endpoint;
        // A pool name carries no `:`, so the endpoint spelling names the pool by its position
        // rather than by its authority (`CreateUserPool`'s `PoolName` pattern).
        let pool = create_pool(
            &gateway,
            endpoint,
            &format!("key-set-locator-pool-{endpoint_index}"),
        )
        .await;
        // The address this pool SERVES its key set at, which its own discovery document
        // announces: an address of this emulator, and not the authority of the issuer AWS
        // documents for the pool.
        let served = format!("https://{endpoint}/{pool}{JWKS_PATH}");
        // (the case, the issuer the declaration names, the locator the authorizer must report)
        let rows: Vec<(String, String, String)> = vec![
            (
                format!("the issuer form AWS documents for a pool of this Region, at {endpoint}"),
                format!("https://cognito-idp.{REGION}.amazonaws.com/{pool}"),
                format!("https://cognito-idp.{REGION}.amazonaws.com/{pool}{JWKS_PATH}"),
            ),
            (
                format!("the issuer the pool announces, at {endpoint}"),
                format!("https://{endpoint}/{pool}"),
                served.clone(),
            ),
            (
                format!("the announced issuer with a trailing slash, at {endpoint}"),
                format!("https://{endpoint}/{pool}/"),
                served.clone(),
            ),
            (
                format!("an issuer this emulator serves no document for, beside {endpoint}"),
                unserved.to_string(),
                format!("{unserved}{JWKS_PATH}"),
            ),
        ];

        // The pool's own discovery document states where its key set is published — an address
        // of this emulator — which is NOT the authority of every issuer below: a locator that
        // followed the issuer's own records rather than the configured issuer would report this
        // value for all four rows.
        let (status, discovery) = fetch(
            &gateway,
            &format!("https://{endpoint}/{pool}/.well-known/openid-configuration"),
        )
        .await;
        assert_eq!(
            status, 200,
            "case the discovery document of the pool at {endpoint}: expected 200, got {status} \
             with {discovery:?}"
        );
        assert_eq!(
            discovery["jwks_uri"].as_str(),
            Some(served.as_str()),
            "case the discovery document of the pool at {endpoint}: it announces the address \
             this emulator serves the key set at, got {:?}",
            discovery["jwks_uri"]
        );

        for (index, (case, issuer, expected)) in rows.iter().enumerate() {
            let name = format!("key-set-locator-{}-{index}", created_locators.len());
            let created = create_authorizer(&gateway, &api, jwt_request(&name, issuer)).await;
            assert_eq!(
                created.status, 201,
                "case {case:?}: expected 201 from CreateAuthorizer, got {} with {:?}",
                created.status, created.body
            );
            let reported = reported_locator(&created.body, case);
            assert_eq!(
                &reported, expected,
                "case {case:?}: CreateAuthorizer reports the locator under the configured \
                 issuer, expected {expected:?}, got {reported:?}"
            );
            // ... and the locator sits under the issuer the SAME read reports, which is the
            // declaration as written.
            let issuer_read_back = reported_issuer(&created.body, case);
            assert_eq!(
                &issuer_read_back, issuer,
                "case {case:?}: the issuer round-trips as declared, expected {issuer:?}, got \
                 {issuer_read_back:?}"
            );
            assert_eq!(
                reported,
                format!("{}{JWKS_PATH}", issuer_read_back.trim_end_matches('/')),
                "case {case:?}: the locator is the reported issuer plus the well-known path, \
                 got {reported:?}"
            );

            let id = string_member(&created.body, "id", case);
            let read = get_authorizer(&gateway, &api, &id).await;
            assert_eq!(
                read.status, 200,
                "case {case:?}: expected 200 from GetAuthorizer, got {} with {:?}",
                read.status, read.body
            );
            let read_back = reported_locator(&read.body, case);
            assert_eq!(
                &read_back, expected,
                "case {case:?}: the read reports the same locator, expected {expected:?}, \
                 got {read_back:?}"
            );

            created_locators.push((id, case.clone(), expected.clone()));
        }

        // And the pool really does publish a key set for the declared algorithm under the
        // address its own document announces, so the rows above are about WHICH locator is
        // reported and not about an issuer that publishes nothing.
        let (status, key_set) = fetch(&gateway, &served).await;
        assert_eq!(
            status, 200,
            "case the key set at {served}: expected 200, got {status} with {key_set:?}"
        );
        let published: Vec<String> = key_set["keys"]
            .as_array()
            .unwrap_or_else(|| panic!("a key set carries a keys array, got {key_set:?}"))
            .iter()
            .filter(|jwk| jwk["kid"].as_str().is_some_and(|kid| !kid.is_empty()))
            .filter_map(|jwk| jwk["alg"].as_str().map(str::to_string))
            .collect();
        assert!(
            published.contains(&PUBLISHED_ALGORITHM.to_string()),
            "case the key set at {served}: it holds a signing key with a key ID for the \
             declared algorithm, got {published:?}"
        );
    }

    // The listing is the third reader of the same records, and reports the same locator for
    // each of them.
    let listed = listed_locators(&gateway, &api).await;
    for (id, case, expected) in &created_locators {
        let found = listed
            .iter()
            .find(|(listed_id, _)| listed_id == id)
            .unwrap_or_else(|| panic!("case {case:?}: the listing holds {id}, got {listed:?}"));
        assert_eq!(
            &found.1, expected,
            "case {case:?}: the listing reports the same locator, expected {expected:?}, \
             got {:?}",
            found.1
        );
    }
}
