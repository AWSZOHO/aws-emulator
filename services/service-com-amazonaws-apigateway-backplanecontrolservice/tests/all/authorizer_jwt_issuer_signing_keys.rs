// SPDX-License-Identifier: CC0-1.0

//! `CreateAuthorizer` for a `JWT` authorizer whose declared signing algorithms are checked
//! against the keys its trusted issuers actually publish.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > `defaultAlgorithms` is "the signing algorithms that the authorizer accepts, applied to
//! > every issuer" (`JwtConfigurationInput$defaultAlgorithms`) and `jwksUri` is "the JSON Web
//! > Key Set (JWKS) URI that API Gateway resolved from the issuer's OpenID Connect discovery
//! > document" (`JwtIssuer$jwksUri`) — so a declaration is admitted only when the key set each
//! > trusted issuer publishes holds a signing key, named by a key id, for at least one
//! > algorithm the authorizer declares; a declaration naming an issuer whose key set offers
//! > none could verify no token of that issuer at all and is refused with
//! > `BadRequestException` (HTTP 400), nothing stored for it.
//!
//! The issuers whose key set this emulator resolves are the ones it SERVES: a user pool of
//! the mounted user-pool service publishes its key set under its own issuer, and the locator
//! the authorizer reports for such an issuer is the one that pool's discovery document
//! announces — an address this emulator answers the key set on. An issuer this emulator does
//! not serve is dereferenced by nobody here, so no clause is applied to it and the
//! declaration is stored as written, its locator the well-known location under the issuer
//! itself — which the last rows pin.
//!
//! The rows differ along what the rule generalises over: how many algorithms the declaration
//! accepts, whether an offered one is among them and in which position, which algorithms of
//! the modelled catalog they are, how many issuers the declaration carries and which of them
//! is at fault.

use serde_json::{json, Value};

use crate::authorizer_lifecycle::get_authorizer;
use crate::rest_api_lifecycle::{
    assert_failure, create_api, gateway_with_cognito, page_items, string_member, Answer, Gateway,
};

/// The error code a semantic refusal of a well-formed request carries, as `CreateAuthorizer`
/// models it.
const BAD_REQUEST_EXCEPTION: &str = "BadRequestException";

/// The identity source a `JWT` authorizer declares: "for a `JWT` authorizer, this is required
/// and must be a single request-header mapping expression, `method.request.header.<name>`"
/// (`Authorizer$identitySource`).
const JWT_IDENTITY_SOURCE: &str = "method.request.header.Authorization";

/// The Region this crate's harness signs every call for, and so the Region of the pool a
/// `CreateUserPool` below mints.
const REGION: &str = "us-east-1";

/// The algorithm a user pool of this emulator publishes a signing key for — the `alg` of the
/// keys in the key set its own tokens are verified against. Written out here rather than read
/// from the user-pool crate so a change of what a pool publishes is caught rather than
/// followed.
const PUBLISHED_ALGORITHM: &str = "RS256";

/// An algorithm of the `defaultAlgorithms` catalog ("valid values are RS256, RS384, RS512,
/// ES256, ES384, and ES512", `JwtConfigurationInput$defaultAlgorithms`) that such a pool
/// publishes no key for.
const UNPUBLISHED_ALGORITHM: &str = "ES256";

/// Create one user pool through the mounted user-pool service and answer the issuer it
/// publishes: `https://cognito-idp.<region>.amazonaws.com/<UserPoolId>`, the issuer form a
/// pool of that Region announces and the value a `jwtConfiguration` names it by.
async fn pool_issuer(gateway: &Gateway, pool_name: &str) -> Issuer {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("cognito-idp.{REGION}.amazonaws.com"))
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
        "setup CreateUserPool({pool_name:?}): expected 200, got {status} with {body:?}"
    );
    let id = string_member(
        &body["UserPool"],
        "Id",
        &format!("CreateUserPool({pool_name:?})"),
    );
    Issuer {
        url: format!("https://cognito-idp.{REGION}.amazonaws.com/{id}"),
        id,
    }
}

/// One issuer this emulator serves: the user pool's id, and the issuer URL a declaration
/// names it by.
struct Issuer {
    id: String,
    url: String,
}

/// One document this emulator publishes, fetched from the address its own locator names: the
/// `path` of that address, dispatched as an anonymous GET, which is how a relying party reads
/// a key set or a discovery document.
async fn published_document(gateway: &Gateway, path: &str) -> (u16, Value) {
    let request = http::Request::builder()
        .method("GET")
        .uri(path)
        .header("host", format!("cognito-idp.{REGION}.amazonaws.com"))
        .body(bytes::Bytes::new())
        .expect("the fetch request is well formed");
    let response = gateway.send(request).await;
    let status = response.status().as_u16();
    let body: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, body)
}

/// The path part of an absolute `https` locator — what a client dials the authority with.
fn path_of(locator: &str) -> String {
    let rest = locator
        .strip_prefix("https://")
        .unwrap_or_else(|| panic!("a published locator is an absolute https URL, got {locator:?}"));
    match rest.find('/') {
        Some(slash) => rest[slash..].to_string(),
        None => "/".to_string(),
    }
}

/// A `JWT` authorizer request trusting `issuers` and accepting `algorithms`, so a row varies
/// the declaration alone.
fn jwt_request(name: &str, issuers: &[&str], algorithms: &[&str]) -> Value {
    json!({
        "name": name,
        "type": "JWT",
        "identitySource": JWT_IDENTITY_SOURCE,
        "jwtConfiguration": {
            "issuers": issuers
                .iter()
                .map(|issuer| json!({ "issuer": issuer, "audiences": ["api.example.com"] }))
                .collect::<Vec<Value>>(),
            "defaultAlgorithms": algorithms,
        },
    })
}

/// `CreateAuthorizer` on `api` with `request`.
async fn create(gateway: &Gateway, api: &str, request: Value) -> Answer {
    gateway
        .call("POST", &format!("/restapis/{api}/authorizers"), Some(request))
        .await
}

/// `GetAuthorizers` for `api`.
async fn list(gateway: &Gateway, api: &str) -> Answer {
    gateway
        .call("GET", &format!("/restapis/{api}/authorizers"), None)
        .await
}

/// The refusal an issuer whose key set offers no declared algorithm earns, written out here
/// rather than read from the crate so a change of wording is caught rather than followed.
fn invalid_issuer(issuer: &str, declared: &[&str]) -> String {
    format!(
        "Invalid issuer: {issuer}. Issuer's JSON Web Key Set should have a signing key with a \
         key ID for at least one of these algorithms: {}.",
        declared.join(", ")
    )
}

/// One row of the table below: the case, the issuers the declaration trusts, the algorithms
/// it accepts, and the issuer a refusal has to name — `None` for a declaration this service
/// admits.
type Row<'a> = (&'a str, Vec<&'a str>, Vec<&'a str>, Option<&'a str>);

/// RULE: a `JWT` authorizer is created only when every issuer whose key set this emulator
/// resolves publishes a signing key for one of the algorithms the declaration accepts; one
/// that does not is refused with `BadRequestException` 400 naming that issuer and the
/// algorithms declared, and nothing is stored for it.
#[tokio::test]
async fn a_jwt_authorizer_is_admitted_only_for_algorithms_its_issuers_publish() {
    let gateway = gateway_with_cognito();
    // Two pools of this emulator, so a declaration can carry more than one resolvable issuer
    // and a row can put the issuer at fault first or last.
    let first = pool_issuer(&gateway, "jwt-issuer-first").await;
    let second = pool_issuer(&gateway, "jwt-issuer-second").await;
    // An issuer this emulator does not serve: nothing here dereferences it, so no key set
    // resolves for it.
    let unserved = "https://issuer.example.com";
    let (api, _root) = create_api(&gateway, "jwt-issuer-signing-keys").await;

    let rows: Vec<Row<'_>> = vec![
        (
            "the one algorithm the issuer publishes",
            vec![first.url.as_str()],
            vec![PUBLISHED_ALGORITHM],
            None,
        ),
        (
            "the published algorithm first of two",
            vec![first.url.as_str()],
            vec![PUBLISHED_ALGORITHM, UNPUBLISHED_ALGORITHM],
            None,
        ),
        (
            "the published algorithm last of three",
            vec![first.url.as_str()],
            vec!["ES384", "ES512", PUBLISHED_ALGORITHM],
            None,
        ),
        (
            "two resolvable issuers, both publishing a declared algorithm",
            vec![first.url.as_str(), second.url.as_str()],
            vec![PUBLISHED_ALGORITHM],
            None,
        ),
        (
            "an issuer this emulator does not serve, whatever it declares",
            vec![unserved],
            vec![UNPUBLISHED_ALGORITHM],
            None,
        ),
        (
            "a resolvable issuer beside one this emulator does not serve",
            vec![first.url.as_str(), unserved],
            vec![PUBLISHED_ALGORITHM],
            None,
        ),
        (
            "one algorithm the issuer publishes no key for",
            vec![first.url.as_str()],
            vec![UNPUBLISHED_ALGORITHM],
            Some(first.url.as_str()),
        ),
        (
            "another algorithm of the same family, still unpublished",
            vec![first.url.as_str()],
            vec!["RS512"],
            Some(first.url.as_str()),
        ),
        (
            "three algorithms, none of them published",
            vec![first.url.as_str()],
            vec!["ES256", "ES384", "ES512"],
            Some(first.url.as_str()),
        ),
        (
            "the FIRST of two resolvable issuers at fault",
            vec![first.url.as_str(), second.url.as_str()],
            vec!["RS384"],
            Some(first.url.as_str()),
        ),
        (
            "an unserved issuer declared before the one at fault",
            vec![unserved, second.url.as_str()],
            vec!["ES512"],
            Some(second.url.as_str()),
        ),
    ];

    let mut admitted: Vec<String> = Vec::new();
    for (index, (case, issuers, algorithms, refused)) in rows.iter().enumerate() {
        let name = format!("jwt-gate-{index}");
        let answer = create(
            &gateway,
            &api,
            jwt_request(&name, issuers, algorithms),
        )
        .await;
        match refused {
            None => {
                assert_eq!(
                    answer.status, 201,
                    "case {case:?}: expected 201 from CreateAuthorizer, got {} with {:?}",
                    answer.status, answer.body
                );
                admitted.push(string_member(&answer.body, "id", case));
            }
            Some(issuer) => {
                assert_failure(&answer, 400, BAD_REQUEST_EXCEPTION, case);
                let expected = invalid_issuer(issuer, algorithms);
                assert_eq!(
                    answer.body["message"].as_str(),
                    Some(expected.as_str()),
                    "case {case:?}: expected the refusal to name the issuer and the declared \
                     algorithms, got {:?}",
                    answer.body["message"]
                );
            }
        }
    }

    // Nothing is stored for a refused declaration: the API holds exactly the authorizers the
    // admitted rows created, and each of them reads back.
    let listed = list(&gateway, &api).await;
    assert_eq!(
        listed.status, 200,
        "case GetAuthorizers: expected 200, got {} with {:?}",
        listed.status, listed.body
    );
    let stored: Vec<String> = page_items(&listed.body, "GetAuthorizers")
        .iter()
        .map(|item| string_member(item, "id", "GetAuthorizers"))
        .collect();
    assert_eq!(
        stored, admitted,
        "the listing holds exactly the admitted authorizers, got {stored:?}"
    );
    for id in &admitted {
        let read = get_authorizer(&gateway, &api, id).await;
        assert_eq!(
            read.status, 200,
            "case GetAuthorizer({id}): expected 200, got {} with {:?}",
            read.status, read.body
        );
    }
}

/// RULE: a declaration naming an issuer this emulator serves is stored and read back with the
/// algorithms it accepts, and its `jwksUri` is the locator that issuer's own discovery
/// document announces — the address the key set the authorizer was judged against is served
/// at. An issuer this emulator does not serve is reported at the well-known location under
/// the issuer, since nothing resolved a document for it.
#[tokio::test]
async fn an_admitted_declaration_reports_the_locator_its_issuer_publishes() {
    let gateway = gateway_with_cognito();
    let issuer = pool_issuer(&gateway, "jwt-issuer-round-trip").await;
    let unserved = "https://issuer.example.com";
    let (api, _root) = create_api(&gateway, "jwt-issuer-round-trip-api").await;
    let created = create(
        &gateway,
        &api,
        jwt_request(
            "round-trip",
            &[issuer.url.as_str(), unserved],
            &[PUBLISHED_ALGORITHM],
        ),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case CreateAuthorizer: expected 201, got {} with {:?}",
        created.status, created.body
    );
    let id = string_member(&created.body, "id", "CreateAuthorizer");
    let read = get_authorizer(&gateway, &api, &id).await;
    assert_eq!(
        read.status, 200,
        "case GetAuthorizer: expected 200, got {} with {:?}",
        read.status, read.body
    );
    assert_eq!(
        read.body["jwtConfiguration"], created.body["jwtConfiguration"],
        "the stored declaration reads back member for member, got {:?}",
        read.body["jwtConfiguration"]
    );
    assert_eq!(
        read.body["jwtConfiguration"]["defaultAlgorithms"],
        json!([PUBLISHED_ALGORITHM]),
        "the accepted algorithms are reported as declared, got {:?}",
        read.body["jwtConfiguration"]["defaultAlgorithms"]
    );
    assert_eq!(
        read.body["jwtConfiguration"]["issuers"][0]["issuer"].as_str(),
        Some(issuer.url.as_str()),
        "the trusted issuer is reported as declared, got {:?}",
        read.body["jwtConfiguration"]["issuers"][0]
    );

    // The issuer's OWN discovery document says where its key set is published; that is the
    // locator the authorizer reports for it.
    let (status, discovery) = published_document(
        &gateway,
        &format!("/{}/.well-known/openid-configuration", issuer.id),
    )
    .await;
    assert_eq!(
        status, 200,
        "case the issuer's discovery document: expected 200, got {status} with {discovery:?}"
    );
    let announced = string_member(&discovery, "jwks_uri", "the issuer's discovery document");
    let reported = read.body["jwtConfiguration"]["issuers"][0]["jwksUri"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert_eq!(
        reported, announced,
        "the reported jwksUri is the one the issuer's document announces, got {reported:?}"
    );

    // And that address SERVES the key set the declaration was judged against: the keys the
    // authorizer would verify a presented token with.
    let (status, key_set) = published_document(&gateway, &path_of(&reported)).await;
    assert_eq!(
        status, 200,
        "case the key set at the reported jwksUri: expected 200, got {status} with {key_set:?}"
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
        "the served key set holds a signing key with a key ID for the declared algorithm, \
         got {published:?}"
    );

    // The issuer this emulator does not serve resolves no document, so its locator is the
    // well-known location under the issuer itself.
    assert_eq!(
        read.body["jwtConfiguration"]["issuers"][1]["jwksUri"].as_str(),
        Some(format!("{unserved}/.well-known/jwks.json").as_str()),
        "an unresolvable issuer reports the well-known location under it, got {:?}",
        read.body["jwtConfiguration"]["issuers"][1]
    );
}
