// SPDX-License-Identifier: CC0-1.0

//! WHERE the answer a `COGNITO_USER_POOLS`-gated method gives a request its authorizer does not
//! admit COMES FROM — its status, its body and its headers.
//!
//! THE RULE UNDER TEST, one level above the single recorded 401:
//!
//! > A request a `COGNITO_USER_POOLS` authorizer does not admit authorized nobody, and what the
//! > deployed stage answers it with is the api's `UNAUTHORIZED` gateway response AS THE
//! > DEPLOYMENT THE STAGE POINTS AT CAPTURED IT, rendered for THAT refusal: with no
//! > customization of it that is API Gateway's own `401` and the response type's default
//! > template `{"message":$context.error.messageString}` rendered with the refusal's own
//! > sentence — so the body carries nothing from the request and nothing from state — while a
//! > customization's `statusCode`, `application/json` `responseTemplates` and
//! > `responseParameters` headers are served in its place, and, a deployment being "a snapshot
//! > of your REST API configuration", only from the deployment that captured them on. The
//! > customization is keyed by RESPONSE TYPE, so a refusal of another type answered by the same
//! > stage keeps its own rendering, and an admitted request keeps reaching the integration.
//!
//! `Method$authorizationType` gives `COGNITO_USER_POOLS` "for using a Cognito user pool",
//! `Authorizer$providerARNs` is "a list of the Amazon Cognito user pool ARNs for the
//! `COGNITO_USER_POOLS` authorizer" and `Authorizer$identitySource` "specifies the request
//! header mapping expression for the custom header holding the authorization token"; a
//! `GatewayResponse` is "a gateway response of a given response type", with `statusCode` "the
//! HTTP status code for this GatewayResponse", `responseTemplates` "response templates of the
//! GatewayResponse as a string-to-string map of key-value pairs" and `responseParameters`
//! "response parameters (paths, query strings and headers) of the GatewayResponse as a
//! string-to-string map" (`smithy_query(query="shape",
//! shape="com.amazonaws.apigateway#PutGatewayResponseRequest")`).
//!
//! Why it matters: a client reading `401 {"message":"Unauthorized"}` has to be reading the
//! gateway's own refusal of its credential, not a body some handler wrote. Pinning the envelope
//! alone cannot tell the two apart — a hardcoded string passes that test. Pinning it as the
//! RENDERING of a response type can: the same refusal has to follow the developer's
//! customization of that type once it is deployed, carry the other sentence that type words
//! (an expired token's) through the same template, and leave another type's refusal alone.
//!
//! The rows span what the rule generalises over: WHAT the request presents at the authorizer's
//! identity source (nothing at all, a value that is no token, a token the pool signed whose own
//! `exp` has passed, the pool's token with its signature segment rewritten — a refusal of
//! ANOTHER response type — and the token the pool minted), WHETHER the api's `UNAUTHORIZED`
//! response is customized, and WHEN that customization was published relative to the deployment
//! the stage serves (before it, and after it with a redeployment following).
//!
//! The pool, the api and the gate are the harness of the sibling
//! [`crate::stage_cognito_token_refusal_class`] suite, which pins WHICH refusal each presented
//! value earns; this one pins what the refusal is SERVED AS. The snapshot rule itself is pinned
//! for the api-level members in [`crate::stage_serves_the_deployed_snapshot`]; the rendering
//! lives in `src/service/invoke/gateway_refusal.rs` (`refusal_rendering`).

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::stage_cognito_token_refusal_class::{
    apigw, as_str, dispatch, emulator, gated_resource, now_seconds, parts_of,
    pool_with_signed_in_user, signed_by_pool, with_claims, Answer, REGION, TOKEN_HEADER,
};

/// The stage the api is deployed to, and the one gated resource under its root.
const STAGE: &str = "prod";
const RESOURCE_PATH: &str = "secure";

/// The gateway response type every refusal of a credential is answered through, and the
/// exception class it names.
const UNAUTHORIZED_TYPE: &str = "UNAUTHORIZED";
const UNAUTHORIZED_EXCEPTION: &str = "UnauthorizedException";
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";

/// The status API Gateway answers that type with, and the two sentences it words: the one a
/// request that presented no credential this authorizer admits earns, and the one a token whose
/// own `exp` has passed earns.
const UNAUTHORIZED_STATUS: u16 = 401;
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";
const EXPIRED_MESSAGE: &str = "The incoming token has expired";

/// The refusal of ANOTHER response type the same stage answers: a token claiming a pool this
/// authorizer trusts that does not verify against that pool's published key set is a credential
/// the authorizer could not authenticate, `403` through `ACCESS_DENIED`, carrying that response
/// type's own default sentence under the IAM-shaped `Message` member.
const DENIED_STATUS: u16 = 403;
const DENIED_MESSAGE: &str = "Access Denied";

/// The customization this suite publishes for `UNAUTHORIZED`: a status of its own, a template
/// naming both of the refusal's own context values, and two header mappings — the documented
/// static literal in single quotes, and one header of the request that earned the refusal.
const CUSTOM_STATUS: u16 = 451;
const CUSTOM_TEMPLATE: &str =
    r#"{"fault":$context.error.messageString,"type":"$context.error.responseType"}"#;
const REFUSED_BY_HEADER: &str = "x-refused-by";
const REFUSED_BY_VALUE: &str = "the user pool gate";
const PRESENTED_HEADER: &str = "x-presented";

/// A value that is no token at all, as a client that holds none sends one.
const NOT_A_TOKEN: &str = "not-a-real-jwt.at.all";

/// What the GATE owes one presented value, which no customization of a gateway response
/// changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Gate {
    /// The authorizer admitted the token, so the `MOCK` integration answers the claims it
    /// published.
    Admitted,
    /// The authorizer admits nobody for this value: the `UNAUTHORIZED` response type, carrying
    /// this sentence as `$context.error.message`.
    Unauthorized(&'static str),
    /// The authorizer denies the call: the `ACCESS_DENIED` response type, which this suite
    /// customizes nothing for.
    Denied,
}

/// One request to the deployed stage: what it presents at the authorizer's identity source, and
/// what the gate owes it.
struct Presentation {
    case: &'static str,
    /// The value the identity-source header carries, or `None` to present nothing at all.
    presented: Option<String>,
    gate: Gate,
}

/// Which rendering of the `UNAUTHORIZED` type the stage is expected to serve in one phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rendering {
    /// API Gateway's own: the type's default template with the refusal's sentence.
    Default,
    /// The developer's: [`CUSTOM_STATUS`], [`CUSTOM_TEMPLATE`] and the mapped headers.
    Customized,
}

#[tokio::test]
async fn a_cognito_refusal_is_the_deployed_unauthorized_gateway_response() {
    let (router, engine) = emulator();

    // 1. The pool whose tokens the gate accepts, and one signed-in user of it.
    let pool = pool_with_signed_in_user(&router, "deployed-refusal-pool", "gate-user").await;
    let (_header, claims) = parts_of(&pool.id_token);
    let sub = as_str("the pool's identity token", &claims, "sub");

    // 2. The api: one `COGNITO_USER_POOLS`-gated `MOCK` method, deployed with NO customization
    //    of the `UNAUTHORIZED` response at all.
    let api = apigw(
        &router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": "cognito-deployed-refusal-api" })),
        201,
    )
    .await;
    let api_id = as_str("CreateRestApi", &api, "id");
    let root = as_str("CreateRestApi", &api, "rootResourceId");
    gated_resource(
        &router,
        &api_id,
        &root,
        RESOURCE_PATH,
        json!({
            "name": "deployed-refusal-gate",
            "type": "COGNITO_USER_POOLS",
            "providerARNs": [pool.arn],
            "identitySource": format!("method.request.header.{TOKEN_HEADER}")
        }),
        &[],
    )
    .await;
    deploy(&router, &api_id, "the first deployment").await;

    // 3. The two tokens no sign-in produces: one the pool's OWN key signed over a claim set
    //    whose `exp` has passed, and the minted token with its signature segment rewritten.
    let now = now_seconds();
    let expired = signed_by_pool(
        &engine,
        &pool.id,
        &with_claims(&claims, &[("exp", Some(json!(now - 3600)))]),
    );
    let tampered = {
        let (head, signature) = pool
            .id_token
            .rsplit_once('.')
            .expect("a compact JWS has a signature segment");
        let flipped: String = signature
            .chars()
            .map(|c| if c == 'A' { 'B' } else { 'A' })
            .collect();
        format!("{head}.{flipped}")
    };

    let presentations = vec![
        Presentation {
            case: "nothing at all at the identity source",
            presented: None,
            gate: Gate::Unauthorized(UNAUTHORIZED_MESSAGE),
        },
        Presentation {
            case: "a value that is no token",
            presented: Some(NOT_A_TOKEN.to_string()),
            gate: Gate::Unauthorized(UNAUTHORIZED_MESSAGE),
        },
        Presentation {
            case: "a token the pool signed whose exp has passed",
            presented: Some(expired),
            gate: Gate::Unauthorized(EXPIRED_MESSAGE),
        },
        Presentation {
            case: "the pool's token with its signature segment rewritten",
            presented: Some(tampered),
            gate: Gate::Denied,
        },
        Presentation {
            case: "the identity token the pool minted",
            presented: Some(pool.id_token.clone()),
            gate: Gate::Admitted,
        },
    ];

    // 4. As deployed, every refusal of a credential is API Gateway's own rendering of the
    //    `UNAUTHORIZED` type.
    assert_phase(
        &router,
        &api_id,
        "no customization of the response type",
        Rendering::Default,
        &presentations,
        &sub,
    )
    .await;

    // 5. The customization is published — and the SERVING stage keeps answering exactly as it
    //    did, because it serves the deployment that captured the api without it.
    let mut parameters = ::serde_json::Map::new();
    parameters.insert(
        format!("gatewayresponse.header.{REFUSED_BY_HEADER}"),
        Value::from(format!("'{REFUSED_BY_VALUE}'")),
    );
    parameters.insert(
        format!("gatewayresponse.header.{PRESENTED_HEADER}"),
        Value::from(format!("method.request.header.{TOKEN_HEADER}")),
    );
    apigw(
        &router,
        "PutGatewayResponse(UNAUTHORIZED)",
        "PUT",
        &format!("/restapis/{api_id}/gatewayresponses/{UNAUTHORIZED_TYPE}"),
        Some(json!({
            "statusCode": CUSTOM_STATUS.to_string(),
            "responseTemplates": { "application/json": CUSTOM_TEMPLATE },
            "responseParameters": Value::Object(parameters)
        })),
        201,
    )
    .await;
    assert_phase(
        &router,
        &api_id,
        "a customization published after the deployment",
        Rendering::Default,
        &presentations,
        &sub,
    )
    .await;

    // 6. Deployed again, the same refusals are served through the developer's customization —
    //    and nothing else about the stage changes.
    deploy(&router, &api_id, "the deployment after the customization").await;
    assert_phase(
        &router,
        &api_id,
        "the customization deployed",
        Rendering::Customized,
        &presentations,
        &sub,
    )
    .await;
}

/// Deploy `api` to [`STAGE`], which is what captures the api's configuration as it now stands.
async fn deploy(router: &MultiServiceRouter, api: &str, case: &str) {
    apigw(
        router,
        case,
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;
}

/// Send every presentation to the deployed stage and assert each answer against `rendering`.
async fn assert_phase(
    router: &MultiServiceRouter,
    api: &str,
    phase: &str,
    rendering: Rendering,
    presentations: &[Presentation],
    admitted_sub: &str,
) {
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    for presentation in presentations {
        let case = format!("{phase}: {}", presentation.case);
        let mut headers: Vec<(&str, &str)> = Vec::new();
        if let Some(presented) = &presentation.presented {
            headers.push((TOKEN_HEADER, presented.as_str()));
        }
        let answer = dispatch(
            router,
            "GET",
            &host,
            &format!("/{STAGE}/{RESOURCE_PATH}"),
            &headers,
            Bytes::new(),
        )
        .await;
        match presentation.gate {
            Gate::Admitted => assert_admitted(&answer, &case, admitted_sub),
            Gate::Denied => assert_denied(&answer, &case),
            Gate::Unauthorized(sentence) => match rendering {
                Rendering::Default => assert_default_refusal(&answer, &case, sentence),
                Rendering::Customized => assert_customized_refusal(
                    &answer,
                    &case,
                    sentence,
                    presentation.presented.as_deref(),
                ),
            },
        }
    }
}

/// The gate admitted the token: the integration answered, with the claims it published.
fn assert_admitted(answer: &Answer, case: &str, admitted_sub: &str) {
    assert_eq!(
        (answer.status, answer.member("sub")),
        (200, admitted_sub.to_string()),
        "case {case:?}: expected the integration's 200 carrying the token's sub \
         {admitted_sub:?}, got {}",
        answer.summary()
    );
    assert_eq!(
        answer.header(REFUSED_BY_HEADER),
        None,
        "case {case:?}: a gateway response's header mapping must not reach an answer no \
         gateway response rendered, got {:?}",
        answer.headers
    );
}

/// The authorizer denied the call: the `ACCESS_DENIED` type, which nothing here customizes, so
/// it keeps its own rendering however `UNAUTHORIZED` is customized.
fn assert_denied(answer: &Answer, case: &str) {
    assert_eq!(
        (answer.status, answer.member("Message")),
        (DENIED_STATUS, DENIED_MESSAGE.to_string()),
        "case {case:?}: expected {DENIED_STATUS} {DENIED_MESSAGE:?} from the response type this \
         suite customizes nothing for, got {}",
        answer.summary()
    );
    assert_eq!(
        answer.header(REFUSED_BY_HEADER),
        None,
        "case {case:?}: a customization of one response type must not reach another's refusal, \
         got {:?}",
        answer.headers
    );
}

/// API Gateway's own rendering of the `UNAUTHORIZED` type: its documented status and its
/// default template with the refusal's own sentence, carrying nothing from the request.
fn assert_default_refusal(answer: &Answer, case: &str, sentence: &str) {
    assert_eq!(
        answer.status, UNAUTHORIZED_STATUS,
        "case {case:?}: expected {UNAUTHORIZED_STATUS} from the uncustomized response type, got \
         {}",
        answer.summary()
    );
    assert_eq!(
        answer.body,
        json!({ "message": sentence }),
        "case {case:?}: expected the response type's own default body, got {}",
        answer.summary()
    );
    assert_eq!(
        answer.header(ERROR_TYPE_HEADER),
        Some(UNAUTHORIZED_EXCEPTION),
        "case {case:?}: expected the refusal to name {UNAUTHORIZED_EXCEPTION}, got {:?}",
        answer.headers
    );
    for header in [REFUSED_BY_HEADER, PRESENTED_HEADER] {
        assert_eq!(
            answer.header(header),
            None,
            "case {case:?}: a customization this stage has not deployed must map no {header:?}, \
             got {:?}",
            answer.headers
        );
    }
}

/// The developer's rendering of the same type: its status, its template resolved from the
/// refusal's own context values, and its mapped headers — the static literal always, and the
/// request's own identity-source header only where the request carried one.
fn assert_customized_refusal(answer: &Answer, case: &str, sentence: &str, presented: Option<&str>) {
    assert_eq!(
        answer.status, CUSTOM_STATUS,
        "case {case:?}: expected the customization's {CUSTOM_STATUS}, got {}",
        answer.summary()
    );
    assert_eq!(
        answer.body,
        json!({ "fault": sentence, "type": UNAUTHORIZED_TYPE }),
        "case {case:?}: expected the customization's template rendered for this refusal, got {}",
        answer.summary()
    );
    assert_eq!(
        answer.header(ERROR_TYPE_HEADER),
        Some(UNAUTHORIZED_EXCEPTION),
        "case {case:?}: a customized refusal still names its exception class, got {:?}",
        answer.headers
    );
    assert_eq!(
        answer.header(REFUSED_BY_HEADER),
        Some(REFUSED_BY_VALUE),
        "case {case:?}: expected the static mapping to reach the answer, got {:?}",
        answer.headers
    );
    assert_eq!(
        answer.header(PRESENTED_HEADER),
        presented,
        "case {case:?}: expected the mapped request header to carry {presented:?}, got {:?}",
        answer.headers
    );
}
