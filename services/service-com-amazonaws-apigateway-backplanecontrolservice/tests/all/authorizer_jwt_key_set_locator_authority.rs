// SPDX-License-Identifier: CC0-1.0

//! Where a `JWT` authorizer's reported key-set locator POINTS: the authority the issuer
//! actually serves its key set on.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > `jwksUri` is "the JSON Web Key Set (JWKS) URI that API Gateway resolved from the
//! > issuer's OpenID Connect discovery document. This value is read-only and cannot be set"
//! > (`JwtIssuer$jwksUri`) — so for an issuer whose document THIS process resolves (a user
//! > pool of the mounted user-pool service, which publishes its key set under its own
//! > issuer), the reported locator is the one that pool's own document announces: the
//! > endpoint of this emulator the pool publishes on, which answers the key set, and never a
//! > locator composed onto a host nothing here serves.
//!
//! The locator is a fact of the ISSUER, not of the call that read it or of the spelling the
//! declaration named the issuer by: a pool answers for more than one spelling of its own
//! issuer (the form AWS documents for a pool of its Region, and the address it publishes its
//! documents on), and the authorizer calls below are all addressed to this service's own
//! control-plane host, so a reported locator that followed the request's addressing or the
//! declared spelling instead of the pool's record would show up here.
//!
//! The rows differ along what the rule generalises over: which endpoint of this emulator the
//! pool was created through, which spelling of that pool's issuer the declaration names, and
//! — for the contrast row — an issuer this emulator serves no document for at all. Every row
//! is checked in all three readers of a stored authorizer (the create's own 201, a direct
//! read, and the listing) and the reported address is then DIALLED for the key set.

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
/// through, which is the address a client of this emulator can actually fetch them from.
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

/// RULE: the `jwksUri` a `JWT` authorizer reports for an issuer this emulator serves is the
/// locator that issuer's own discovery document announces — the address of THIS emulator the
/// issuer publishes its key set on — whichever spelling of the issuer the declaration named
/// and whichever host the authorizer call was addressed to; the key set is served there. An
/// issuer this emulator resolves no document for keeps the well-known location under the
/// issuer itself.
#[tokio::test]
async fn a_jwt_authorizer_reports_the_key_set_locator_its_issuer_serves() {
    let gateway = gateway_with_cognito();
    let (api, _root) = create_api(&gateway, "jwt-key-set-locator").await;

    // Two spellings of this emulator's OWN endpoint — an address an operator serves it on,
    // which is the only authority a client of this emulator resolves — so a pool created
    // through each publishes its documents on a different one.
    let endpoints = ["127.0.0.1:9297", "localhost:4566"];
    // An issuer no mounted service publishes: nothing here dereferences it, so no document
    // is resolved for it.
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
        // The address this pool serves its key set at: what its own discovery document
        // announces, asserted below against the document itself.
        let served = format!("https://{endpoint}/{pool}{JWKS_PATH}");
        let rows: Vec<(String, String, String)> = vec![
            (
                format!("the issuer form AWS documents for a pool of this Region, at {endpoint}"),
                format!("https://cognito-idp.{REGION}.amazonaws.com/{pool}"),
                served.clone(),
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

        // The pool's own discovery document states where its key set is published; that is
        // the locator every reader of an authorizer trusting it has to report.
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
                "case {case:?}: CreateAuthorizer reports the locator the issuer publishes, \
                 expected {expected:?}, got {reported:?}"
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

        // And the address reported for the served issuer ANSWERS the key set the authorizer
        // verifies a token with: the keys a relying party dialling that locator reads.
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
