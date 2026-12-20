// SPDX-License-Identifier: CC0-1.0

//! What a deployed method whose `authorizationType` is `JWT` serves, and which refusal a token
//! its authorizer does not admit earns.
//!
//! A method of that type is gated by the `Authorizer` it names, whose verdict is a function of
//! the presented token and of the `jwtConfiguration` that authorizer carries — the issuers it
//! trusts, the signing algorithms it accepts, the audiences each issuer issues tokens for and
//! the additional claim rules it declares. Every one of those is a record this emulator holds,
//! and so is the issuer: this suite mounts the user-pool service beside API Gateway on one
//! engine, so every token a row presents is one a pool MINTED, or that same pool's own signing
//! key applied to a claim set a row changed.
//!
//! THE RULE THE ROWS ASSERT, one level above the recorded case:
//!
//! > A deployed stage serves a request to a `JWT`-gated method when the token at the
//! > authorizer's identity source meets every clause of the declaration — its `iss` names a
//! > trusted issuer, its `alg` is one the authorizer accepts, its signature checks out against
//! > that issuer's published key set, it is inside its own validity window, its `aud` carries at
//! > least one of that issuer's audiences, and every additional claim rule of that issuer is met
//! > — and the integration answers the call with the token's claims readable as
//! > `$context.authorizer.claims.<name>`. A request carrying nothing the authorizer could accept
//! > authorized nobody: `401` `{"message":"Unauthorized"}`, with a token whose own `exp` has
//! > elapsed carrying the sentence of an expired token at that same `401`. A token that DID
//! > authenticate and fails one of the issuer's claim rules, a value claiming a trusted issuer
//! > that the issuer never signed, and one claiming an issuer whose key set this process cannot
//! > read at all — where nothing verified the token — are the authorizer refusing the call:
//! > `403` `{"Message":"Access Denied"}`. A question about a token is never answered with the
//! > `500` of an authorizer whose decision could not be obtained.
//!
//! The rows span what the rule generalises over: WHAT was presented (nothing, an empty header, a
//! value that is not a token, another issuer's token, the issuer's own token, that token signed
//! afresh over a changed claim set, and the same token with its signature rewritten), HOW it was
//! presented (bare and under the RFC 6750 bearer scheme) and WHICH gate it met (a claim rule
//! pinning the token's use, one pinning another use, one requiring a claim's presence alone, one
//! requiring a claim the token does not carry, a gate trusting another issuer, one pinning
//! another audience, and one trusting an issuer this emulator publishes no key set for — where
//! nothing can verify a presented token, so the gate refuses it rather than admitting it on
//! claims nothing checked).
//!
//! The SIGNING-ALGORITHM clause is not a row here: an authorizer accepting only an algorithm the
//! declared issuer publishes no key for is refused when it is CREATED, so no stage ever serves
//! one (`authorizer_jwt_issuer_signing_keys.rs` pins that refusal, and the evaluation's own
//! table covers the clause).

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stage_cognito_token_refusal_class::{
    apigw, as_str, dispatch, emulator, now_seconds, parts_of, pool_with_signed_in_user,
    signed_by_pool, with_claims, Pool, REGION, TOKEN_HEADER,
};

/// The stage the api is deployed to.
const STAGE: &str = "live";

/// The `401` a request this authorizer does not admit earns, and the sentence it carries.
const UNAUTHORIZED: u16 = 401;
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";

/// The sentence a request whose token has expired earns, at that same `401`.
const EXPIRED_MESSAGE: &str = "The incoming token has expired";

/// The `403` the authorizer refuses a call with, and the sentence it carries in the IAM-shaped
/// `Message` member an `ACCESS_DENIED` refusal states its sentence under.
const DENIED: u16 = 403;
const DENIED_MESSAGE: &str = "Access Denied";

/// The sentence the `API_CONFIGURATION_ERROR` / `AUTHORIZER_CONFIGURATION_ERROR` gateway
/// responses carry: the `500` that must never answer a question about a token.
const CONFIGURATION_ERROR: &str = "Internal server error";

/// The algorithm a user pool of this emulator signs its identity tokens under, which is what the
/// gates below accept.
const POOL_ALGORITHM: &str = "RS256";

/// The claim an Amazon Cognito token names its KIND in, which the claim rules below are written
/// over: an identity token carries `id` and an access token `access`.
const TOKEN_USE_CLAIM: &str = "token_use";

/// An issuer no mounted service publishes a key set for: nothing in this process can verify a
/// token claiming it, and nothing is fetched off the host to try.
const UNSERVED_ISSUER: &str = "https://issuer.example.com/tenant";

/// The body the `MOCK` integration behind each gated resource answers: the route it stands for
/// and two claims of the token the authorizer accepted, which is how a row observes that the
/// gate let the request THROUGH and what it published.
fn served_template(route: &str) -> String {
    format!(
        "{{\"route\":\"{route}\",\"sub\":\"$context.authorizer.claims.sub\",\
         \"use\":\"$context.authorizer.claims.{TOKEN_USE_CLAIM}\"}}"
    )
}

/// One claim rule of a declared issuer, as `JwtAdditionalClaim` carries one: the claim it names,
/// whether the token must carry it, and the accepted value where the rule names one.
fn claim_rule(claim_name: &str, required: bool, expected: Option<&str>) -> Value {
    let mut rule = json!({
        "claimName": claim_name,
        // The one value `JwtClaimFormat` accepts.
        "format": "SINGLE_STRING",
        "required": required,
    });
    if let Some(expected) = expected {
        if let Some(members) = rule.as_object_mut() {
            members.insert("expectedValues".to_string(), json!([expected]));
        }
    }
    rule
}

/// A `JWT` authorizer declaration trusting `issuer` for `audiences`, accepting `algorithms` and
/// declaring `claims`.
fn jwt_authorizer(
    name: &str,
    issuer: &str,
    audiences: &[&str],
    algorithms: &[&str],
    claims: Vec<Value>,
) -> Value {
    json!({
        "name": name,
        "type": "JWT",
        // "For a JWT authorizer, this is required and must be a single request-header mapping
        // expression" (`Authorizer$identitySource`).
        "identitySource": format!("method.request.header.{TOKEN_HEADER}"),
        "jwtConfiguration": {
            "issuers": [{
                "issuer": issuer,
                "audiences": audiences,
                "additionalClaims": claims,
            }],
            "defaultAlgorithms": algorithms,
        },
    })
}

/// One `JWT`-gated `MOCK` method under the api's root, answering the route it stands for and the
/// claims the authorizer published.
async fn gated_resource(
    router: &MultiServiceRouter,
    api: &str,
    root: &str,
    path_part: &str,
    authorizer: Value,
) {
    let created = apigw(
        router,
        &format!("CreateAuthorizer({path_part})"),
        "POST",
        &format!("/restapis/{api}/authorizers"),
        Some(authorizer),
        201,
    )
    .await;
    let authorizer_id = as_str("CreateAuthorizer", &created, "id");
    let resource = apigw(
        router,
        &format!("CreateResource({path_part})"),
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": path_part })),
        201,
    )
    .await;
    let resource_id = as_str("CreateResource", &resource, "id");
    apigw(
        router,
        &format!("PutMethod({path_part})"),
        "PUT",
        &format!("/restapis/{api}/resources/{resource_id}/methods/GET"),
        Some(json!({ "authorizationType": "JWT", "authorizerId": authorizer_id })),
        201,
    )
    .await;
    apigw(
        router,
        &format!("PutIntegration({path_part})"),
        "PUT",
        &format!("/restapis/{api}/resources/{resource_id}/methods/GET/integration"),
        Some(json!({ "type": "MOCK" })),
        201,
    )
    .await;
    apigw(
        router,
        &format!("PutMethodResponse({path_part})"),
        "PUT",
        &format!("/restapis/{api}/resources/{resource_id}/methods/GET/responses/200"),
        Some(json!({})),
        201,
    )
    .await;
    apigw(
        router,
        &format!("PutIntegrationResponse({path_part})"),
        "PUT",
        &format!("/restapis/{api}/resources/{resource_id}/methods/GET/integration/responses/200"),
        Some(json!({
            "responseTemplates": { "application/json": served_template(path_part) }
        })),
        201,
    )
    .await;
}

/// What the gate owes one row.
#[derive(Debug, Clone)]
enum Expected {
    /// The gate admitted the request and the `MOCK` integration answered it: the route it
    /// addressed, and the `sub` of the token presented.
    Served(&'static str, String),
    /// The authorizer does not admit what the request presented, so it authorized nobody:
    /// `401`, carrying `sentence` under the `message` member.
    Unauthorized(&'static str),
    /// The authorizer refuses the call: `403`, carrying its sentence under the IAM-shaped
    /// `Message` member.
    Denied,
}

/// One request to the deployed stage: the gated resource it addresses, the value presented at
/// that resource's authorizer identity source, and what the gate owes it.
struct Row {
    case: String,
    path_part: &'static str,
    /// The value the `Authorization` header carries, or `None` to present nothing at all.
    presented: Option<String>,
    expected: Expected,
}

/// The issuer a pool's own tokens name: read off a token the pool MINTED rather than composed
/// here, so the declaration names the issuer those tokens really carry.
fn minted_issuer(pool: &Pool) -> String {
    let (_header, claims) = parts_of(&pool.id_token);
    as_str("the pool's identity token", &claims, "iss")
}

#[tokio::test]
async fn a_jwt_gated_method_serves_a_conforming_token_and_refuses_the_rest() {
    let (router, engine) = emulator();

    // 1. The issuer the api trusts, and a second issuer whose tokens are FOREIGN to it.
    let home = pool_with_signed_in_user(&router, "jwt-gate-pool", "jwt-user").await;
    let foreign = pool_with_signed_in_user(&router, "jwt-gate-other-pool", "other-user").await;
    let issuer = minted_issuer(&home);
    let other_issuer = minted_issuer(&foreign);
    let (header, claims) = parts_of(&home.id_token);
    let sub = as_str("the pool's identity token", &claims, "sub");
    assert_eq!(
        header.get("alg").and_then(Value::as_str),
        Some(POOL_ALGORITHM),
        "the pool signs its identity tokens under the algorithm the gates accept, got {header}"
    );
    assert_eq!(
        claims.get(TOKEN_USE_CLAIM).and_then(Value::as_str),
        Some("id"),
        "the pool's identity token names its kind, got {claims}"
    );

    // 2. The api: one gate per clause of the declaration, and the stage they are deployed to.
    let api = apigw(
        &router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "jwt-authorizer-api" })),
        201,
    )
    .await;
    let api_id = as_str("CreateRestApi", &api, "id");
    let root = as_str("CreateRestApi", &api, "rootResourceId");
    let audience = home.client_id.as_str();
    for (path_part, authorizer) in [
        (
            // The conforming gate: the issuer the token names, the audience it was minted for,
            // the algorithm it was signed under and a rule its `token_use` meets.
            "profile",
            jwt_authorizer(
                "profile-gate",
                &issuer,
                &[audience],
                &[POOL_ALGORITHM],
                vec![claim_rule(TOKEN_USE_CLAIM, true, Some("id"))],
            ),
        ),
        (
            // The same gate but for the OTHER kind of token, which an identity token is not.
            "ledger",
            jwt_authorizer(
                "ledger-gate",
                &issuer,
                &[audience],
                &[POOL_ALGORITHM],
                vec![claim_rule(TOKEN_USE_CLAIM, true, Some("access"))],
            ),
        ),
        (
            // A rule naming no accepted value, which the claim's PRESENCE meets, beside one over
            // a claim the token does not carry at all and does not have to.
            "presence",
            jwt_authorizer(
                "presence-gate",
                &issuer,
                &[audience],
                &[POOL_ALGORITHM],
                vec![
                    claim_rule(TOKEN_USE_CLAIM, true, None),
                    claim_rule("tenant", false, Some("acme")),
                ],
            ),
        ),
        (
            // A rule over a claim the token does not carry, which the issuer REQUIRES.
            "required",
            jwt_authorizer(
                "required-gate",
                &issuer,
                &[audience],
                &[POOL_ALGORITHM],
                vec![claim_rule("tenant", true, Some("acme"))],
            ),
        ),
        (
            // Another issuer: the presented token's `iss` names none this gate trusts.
            "elsewhere",
            jwt_authorizer(
                "elsewhere-gate",
                &other_issuer,
                &[foreign.client_id.as_str()],
                &[POOL_ALGORITHM],
                Vec::new(),
            ),
        ),
        (
            // Another audience: the issuer is trusted and issues tokens for someone else.
            "audience",
            jwt_authorizer(
                "audience-gate",
                &issuer,
                &[foreign.client_id.as_str()],
                &[POOL_ALGORITHM],
                Vec::new(),
            ),
        ),
        (
            // An issuer this emulator publishes no key set for: a token claiming it can be
            // verified by nothing here.
            "unverifiable",
            jwt_authorizer(
                "unverifiable-gate",
                UNSERVED_ISSUER,
                &[audience],
                &[POOL_ALGORITHM],
                Vec::new(),
            ),
        ),
    ] {
        gated_resource(&router, &api_id, &root, path_part, authorizer).await;
    }
    apigw(
        &router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api_id}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    // 3. The tokens no sign-in produces, each signed by the home pool's OWN key over a claim set
    //    that differs from the minted one in exactly what the row is about.
    let now = now_seconds();
    let expired = signed_by_pool(
        &engine,
        &home.id,
        &with_claims(&claims, &[("exp", Some(json!(now - 3600)))]),
    );
    let access_token_use = signed_by_pool(
        &engine,
        &home.id,
        &with_claims(&claims, &[(TOKEN_USE_CLAIM, Some(json!("access")))]),
    );
    let tenant_claim = signed_by_pool(
        &engine,
        &home.id,
        &with_claims(&claims, &[("tenant", Some(json!("acme")))]),
    );
    let no_token_use = signed_by_pool(&engine, &home.id, &with_claims(&claims, &[(TOKEN_USE_CLAIM, None)]));
    // A token claiming the issuer the unverifiable gate trusts, signed by a key that gate can
    // reach no key set for: every claim of it is a value its sender wrote.
    let unserved_issuer_token = signed_by_pool(
        &engine,
        &home.id,
        &with_claims(&claims, &[("iss", Some(json!(UNSERVED_ISSUER)))]),
    );
    // The minted token with its SIGNATURE segment rewritten, everything else left exactly as the
    // pool signed it: a value claiming a trusted issuer that the issuer never signed.
    let tampered_signature = {
        let (head, signature) = home
            .id_token
            .rsplit_once('.')
            .expect("a compact JWS has a signature segment");
        let flipped: String = signature
            .chars()
            .map(|character| if character == 'A' { 'B' } else { 'A' })
            .collect();
        format!("{head}.{flipped}")
    };

    let rows: Vec<Row> = vec![
        Row {
            case: "the issuer's identity token, bare".to_string(),
            path_part: "profile",
            presented: Some(home.id_token.clone()),
            expected: Expected::Served("profile", sub.clone()),
        },
        Row {
            case: "the same token under the RFC 6750 bearer scheme".to_string(),
            path_part: "profile",
            presented: Some(format!("Bearer {}", home.id_token)),
            expected: Expected::Served("profile", sub.clone()),
        },
        Row {
            case: "the same token at a gate requiring the claim's presence alone".to_string(),
            path_part: "presence",
            presented: Some(format!("Bearer {}", home.id_token)),
            expected: Expected::Served("presence", sub.clone()),
        },
        Row {
            case: "a token carrying the claim the required rule names".to_string(),
            path_part: "required",
            presented: Some(format!("Bearer {}", tenant_claim)),
            expected: Expected::Served("required", sub.clone()),
        },
        Row {
            case: "a token whose token_use is the one the ledger gate accepts".to_string(),
            path_part: "ledger",
            presented: Some(format!("Bearer {}", access_token_use)),
            expected: Expected::Served("ledger", sub.clone()),
        },
        Row {
            case: "no token at all".to_string(),
            path_part: "profile",
            presented: None,
            expected: Expected::Unauthorized(UNAUTHORIZED_MESSAGE),
        },
        Row {
            case: "an empty token header".to_string(),
            path_part: "profile",
            presented: Some(String::new()),
            expected: Expected::Unauthorized(UNAUTHORIZED_MESSAGE),
        },
        Row {
            case: "a value that is not a token at all".to_string(),
            path_part: "profile",
            presented: Some("not-a-token".to_string()),
            expected: Expected::Unauthorized(UNAUTHORIZED_MESSAGE),
        },
        Row {
            case: "another issuer's token at a gate trusting this one".to_string(),
            path_part: "profile",
            presented: Some(foreign.id_token.clone()),
            expected: Expected::Unauthorized(UNAUTHORIZED_MESSAGE),
        },
        Row {
            case: "the token at a gate trusting another issuer".to_string(),
            path_part: "elsewhere",
            presented: Some(home.id_token.clone()),
            expected: Expected::Unauthorized(UNAUTHORIZED_MESSAGE),
        },
        Row {
            case: "the token at a gate pinning another audience".to_string(),
            path_part: "audience",
            presented: Some(home.id_token.clone()),
            expected: Expected::Unauthorized(UNAUTHORIZED_MESSAGE),
        },
        Row {
            case: "a token the issuer signed whose exp has passed".to_string(),
            path_part: "profile",
            presented: Some(expired),
            expected: Expected::Unauthorized(EXPIRED_MESSAGE),
        },
        Row {
            case: "the identity token at a gate accepting the other token_use".to_string(),
            path_part: "ledger",
            presented: Some(home.id_token.clone()),
            expected: Expected::Denied,
        },
        Row {
            case: "a token carrying no token_use at a gate requiring it".to_string(),
            path_part: "profile",
            presented: Some(no_token_use),
            expected: Expected::Denied,
        },
        Row {
            case: "a token carrying none of the claim the required rule names".to_string(),
            path_part: "required",
            presented: Some(home.id_token.clone()),
            expected: Expected::Denied,
        },
        Row {
            case: "the token with its signature segment rewritten".to_string(),
            path_part: "profile",
            presented: Some(tampered_signature),
            expected: Expected::Denied,
        },
        Row {
            case: "a token of an issuer this emulator publishes no key set for".to_string(),
            path_part: "unverifiable",
            presented: Some(format!("Bearer {unserved_issuer_token}")),
            expected: Expected::Denied,
        },
    ];

    let invoke_host = format!("{api_id}.execute-api.{REGION}.amazonaws.com");
    for row in &rows {
        let mut headers: Vec<(&str, &str)> = Vec::new();
        if let Some(presented) = &row.presented {
            headers.push((TOKEN_HEADER, presented.as_str()));
        }
        let answer = dispatch(
            &router,
            "GET",
            &invoke_host,
            &format!("/{STAGE}/{}", row.path_part),
            &headers,
            Bytes::new(),
        )
        .await;
        // A question about a token is never answered by the 500 of an authorizer whose decision
        // could not be obtained.
        assert_ne!(
            answer.member("message"),
            CONFIGURATION_ERROR,
            "case {:?}: the authorizer must decide the call, not report a configuration error; \
             got {}",
            row.case,
            answer.summary()
        );
        match &row.expected {
            Expected::Unauthorized(sentence) => {
                assert_eq!(
                    (answer.status, answer.member("message")),
                    (UNAUTHORIZED, (*sentence).to_string()),
                    "case {:?}: expected {UNAUTHORIZED} {sentence:?}, got {}",
                    row.case,
                    answer.summary()
                );
            }
            Expected::Denied => {
                assert_eq!(
                    (answer.status, answer.member("Message")),
                    (DENIED, DENIED_MESSAGE.to_string()),
                    "case {:?}: expected {DENIED} {DENIED_MESSAGE:?}, got {}",
                    row.case,
                    answer.summary()
                );
            }
            Expected::Served(route, expected_sub) => {
                assert_eq!(
                    answer.status,
                    200,
                    "case {:?}: expected the integration's 200, got {}",
                    row.case,
                    answer.summary()
                );
                assert_eq!(
                    answer.member("route"),
                    *route,
                    "case {:?}: expected the integration of {route:?} to answer, got {}",
                    row.case,
                    answer.summary()
                );
                assert_eq!(
                    answer.member("sub"),
                    *expected_sub,
                    "case {:?}: expected the token's sub {expected_sub:?} to reach the \
                     integration, got {}",
                    row.case,
                    answer.summary()
                );
            }
        }
    }
}
