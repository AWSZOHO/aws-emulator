// SPDX-License-Identifier: CC0-1.0

//! What an `AWS_LAMBDA` AUTHORIZER's answer publishes about the request it decided, and what a
//! request whose authorizer never answered is told — end to end over the real
//! `MultiServiceRouter`, with AppSync, Lambda, IAM, STS, CloudFormation and CloudWatch mounted
//! on one engine.
//!
//! RULE — an API whose authorization mode is `AWS_LAMBDA` invokes its authorizer per request on
//! an API that holds no decision ("the default is 0 seconds, which disables caching"), and what
//! that invocation returned is what the request is served under: the `resolverContext` a
//! resolver reads as `$context.identity.resolverContext` is the one taken for THAT request, so
//! several requests presenting ONE token each read their own — including what the authorizer read
//! off the `requestHeaders` of that request's own event, which carries the viewer request's own
//! fields. A decision the authorizer has not answered within the ten seconds AppSync allows one is
//! CUT OFF: the request reaches no field of the API and is refused as an unauthorized call under
//! the sentence naming that lapse, however the function would have decided it had it answered.
//!
//! Two services have to agree for that to hold — Lambda runs the function and AppSync builds the
//! event, applies the answer and publishes the endpoint — so this is the suite that can pin it.
//! The emulator, the function packaging and the socket client are the sibling suite's
//! ([`crate::appsync_lambda_data_source_and_authorizer`]), reused rather than copied; what an
//! authorizer that RAISED is answered is
//! [`crate::appsync_lambda_authorizer_answer_decides_every_request`]'s row, and which invocation
//! a resolver's own request object asks for is pinned in the AppSync crate's own
//! `graphql_api_lambda_invocation_type` suite.
//!
//! The rows span what the rule generalises over: three requests presenting one token, each
//! naming its own operation and sending a marker of its own as a variable AND as a request field,
//! and an authorizer still running when its span closes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::appsync_lambda_data_source_and_authorizer::{
    allowing, appsync_ok, build_router, create_function, create_role, post_published_uri,
};

/// The data source the resolver of this suite resolves against.
const DATA_SOURCE: &str = "handler";

/// How long a poll loop waits for a state another service owes, and how often it looks again.
/// Generous: what is under test is what the endpoint answers, never how fast the host reaches a
/// transition.
const BUDGET: Duration = Duration::from_secs(120);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// The status, the class and the sentence an unauthorized call on a GraphQL API's data plane is
/// refused with, where the refusal is a decision that was CUT OFF: AppSync stops waiting for a
/// Lambda authorizer after the span it allows one and states that lapse, which is a different
/// sentence from the plain denial an answered authorizer earns. The service's own copies are
/// `service::graphql_api::authorizer::UNAUTHORIZED_STATUS` and `TIMED_OUT_MESSAGE`.
const UNAUTHORIZED_STATUS: u16 = 401;
const UNAUTHORIZED_ERROR_TYPE: &str = "UnauthorizedException";
const TIMED_OUT_MESSAGE: &str =
    "You are not authorized to make this call because the lambda invocation timed out.";

/// The field of the viewer request the authorizer of this suite reads its marker off, which is
/// what proves the event's `requestHeaders` carries the request's own fields.
const MIRROR_FIELD: &str = "x-mirror-marker";

/// The schema both APIs of this suite are created with: the one field a resolver reads the
/// published context through.
const SCHEMA: &str = "\
type Seen {\n  marker: String\n  operation: String\n  header: String\n}\n\
\n\
type Query {\n  seen: Seen\n}\n";

/// The function the API's authorizer and its one resolver are both served by.
///
/// Which role it is playing is read off the EVENT it was given, as a handler written for both
/// has to: an authorizer's event carries the token presented, and a Direct Lambda resolver's
/// carries the field's own resolver context. So the context the resolver reports is exactly what
/// the authorizer published for that request's own event.
const HANDLER: &str = r#"
def handler(event, context):
    if isinstance(event, dict) and "authorizationToken" in event:
        request = event.get("requestContext") or {}
        variables = request.get("variables") or {}
        headers = event.get("requestHeaders") or {}
        return {
            "isAuthorized": True,
            "resolverContext": {
                "marker": str(variables.get("marker")),
                "operation": str(request.get("operationName")),
                "header": str(headers.get("x-mirror-marker")),
            },
            "deniedFields": [],
            "ttlOverride": 0,
        }
    published = (event.get("identity") or {}).get("resolverContext") or {}
    return {
        "marker": published.get("marker"),
        "operation": published.get("operation"),
        "header": published.get("header"),
    }
"#;

/// The authorizer the cut-off row is gated by: it would ADMIT the call, and it answers long
/// after the span AppSync allows a decision, so the only reason a request of it is refused is
/// that the decision was cut off. Its own `Timeout` is far longer than that span
/// ([`crate::appsync_lambda_data_source_and_authorizer::create_function`] states it), so nothing
/// but the cutoff decides the request.
const SLOW_AUTHORIZER: &str = r#"
import time


def handler(event, context):
    time.sleep(15)
    return {"isAuthorized": True, "resolverContext": {}, "ttlOverride": 0}
"#;

/// Create one API whose mode is the authorizer `authorizer_arn`, install [`SCHEMA`], attach the
/// Direct Lambda resolver of its one field, and answer the URL the API published for its
/// GraphQL endpoint — the address every request below is made to.
async fn create_api(
    router: &MultiServiceRouter,
    name: &str,
    authorizer_arn: &str,
    role_arn: &str,
) -> String {
    let created = appsync_ok(
        router,
        "POST",
        "/v1/apis",
        Some(json!({
            "name": name,
            "authenticationType": "AWS_LAMBDA",
            "lambdaAuthorizerConfig": {
                "authorizerUri": authorizer_arn,
                // No window at all, so every request is decided by its own invocation.
                "authorizerResultTtlInSeconds": 0,
            },
        })),
    )
    .await;
    let api = &created["graphqlApi"];
    let api_id = api["apiId"].as_str().unwrap_or_default().to_string();
    let graphql_uri = api["uris"]["GRAPHQL"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/schemacreation"),
        Some(json!({"definition": ::aws_smithy_types::base64::encode(SCHEMA)})),
    )
    .await;
    let deadline = Instant::now() + BUDGET;
    loop {
        let settled = appsync_ok(
            router,
            "GET",
            &format!("/v1/apis/{api_id}/schemacreation"),
            None,
        )
        .await;
        if settled["status"].as_str() == Some("SUCCESS") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "setup: the schema creation must be performed, last read {settled}"
        );
        tokio::time::sleep(LOOK_AGAIN).await;
    }
    appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/datasources"),
        Some(json!({
            "name": DATA_SOURCE,
            "type": "AWS_LAMBDA",
            "serviceRoleArn": role_arn,
            "lambdaConfig": {"lambdaFunctionArn": authorizer_arn},
        })),
    )
    .await;
    appsync_ok(
        router,
        "POST",
        &format!("/v1/apis/{api_id}/types/Query/resolvers"),
        Some(json!({
            "fieldName": "seen",
            "kind": "UNIT",
            "dataSourceName": DATA_SOURCE,
        })),
    )
    .await;
    graphql_uri
}

/// The document one request carries: `operation` names which operation to run, and `marker` is
/// the variable that request sends.
fn request_document(operation: &str, marker: &str) -> Value {
    json!({
        "query": format!(
            "query {operation}($marker: String) {{ seen {{ marker operation header }} }}"
        ),
        "operationName": operation,
        "variables": {"marker": marker},
    })
}

/// RULE: the authorizer's answer for one request is the context that request's resolver reads,
/// and a decision still unanswered when its span closes is cut off rather than waited on.
#[tokio::test]
async fn a_lambda_authorizers_answer_is_the_one_taken_for_that_request() {
    let router = build_router();
    let role = create_role(
        &router,
        "appsync-authorizer-event",
        &allowing("lambda:InvokeFunction"),
    )
    .await;
    let function = create_function(&router, "authorizer-event-handler", HANDLER).await;
    let graphql_uri = create_api(&router, "authorizer-events", &function, &role).await;

    // The rows differ along what each request SENDS under the one token it presents, so the
    // context each request's resolver reads is the decision taken for that request rather than
    // one taken for another.
    for (case, operation, marker) in [
        ("the first request", "First", "m-first"),
        ("the second request under the same token", "Second", "m-second"),
        ("the first request again, with a third marker", "First", "m-third"),
    ] {
        // The field this request carries of its own, which the authorizer reads off the event's
        // `requestHeaders`: a value per request, so what the resolver reports is this request's.
        let field_marker = format!("{marker}-header");
        let (status, answered) = post_published_uri(
            case,
            &graphql_uri,
            &request_document(operation, marker),
            &[
                ("authorization", "allow-the-call".to_string()),
                (MIRROR_FIELD, field_marker.clone()),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200, got {status} {answered}"
        );
        assert_eq!(
            answered["data"],
            json!({"seen": {
                "marker": marker,
                "operation": operation,
                "header": field_marker,
            }}),
            "case {case:?}: expected the resolverContext of this request's own authorizer \
             event, got {answered}"
        );
    }

    // And the decision that was never answered: the authorizer would have ADMITTED this call,
    // and answers long after the span AppSync allows a decision, so a request it decides is
    // refused as an unauthorized call rather than served on an answer nothing waited for.
    let case = "an authorizer still running when its span closes";
    let slow = create_function(&router, "slow-authorizer-handler", SLOW_AUTHORIZER).await;
    let slow_uri = create_api(&router, "slow-authorizer", &slow, &role).await;
    let (status, answered) = post_published_uri(
        case,
        &slow_uri,
        &request_document("First", "m-slow"),
        &[("authorization", "allow-the-call".to_string())],
    )
    .await;
    assert_eq!(
        status, UNAUTHORIZED_STATUS,
        "case {case:?}: expected HTTP {UNAUTHORIZED_STATUS}, got {status} {answered}"
    );
    assert!(
        answered.get("data").is_none(),
        "case {case:?}: expected no data, the request reaching no field, got {answered}"
    );
    assert_eq!(
        (
            answered["errors"][0]["errorType"].as_str(),
            answered["errors"][0]["message"].as_str(),
        ),
        (Some(UNAUTHORIZED_ERROR_TYPE), Some(TIMED_OUT_MESSAGE)),
        "case {case:?}: expected the sentence naming the lapse rather than the plain denial, \
         got {answered}"
    );
}
