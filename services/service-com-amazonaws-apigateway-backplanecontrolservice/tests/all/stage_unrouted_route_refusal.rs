// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a deployed stage answers a request it holds NO METHOD for.
//!
//! RULE: a request a deployed stage cannot route is refused by what the CALLER presented, not
//! by what the deployment holds at the path. A request carrying no credential authenticated
//! nobody for a decision to be taken about, and is refused `403`
//! `{"message":"Missing Authentication Token"}`; a request whose credential authenticates and
//! whose policies admit `execute-api:Invoke` on the method ARN it named is told what it asked
//! for is not there — `404`, naming the route and the HTTP method looked for. So the two paths
//! that hold no method — one the deployment has no resource for at all, and one whose resource
//! declares another verb — are answered alike.
//!
//! Every case drives the real wire path — an HTTP request through the multi-service router
//! into the mounted service, on the api's own invoke host — with the control plane driven
//! through the same emulator ([`Gateway`]), so what is asserted is what a client of the
//! published invoke URL sees.
//!
//! The rows span what the rule generalises over: WHICH route the request named (a path the
//! deployment holds no resource for, a deeper path under a resource it does hold, a path whose
//! resource declares another verb, and the route a method IS deployed for), WHETHER the
//! request presented a credential, and WHICH verb it used — which the `404` names back.

use serde_json::json;

use crate::execute_api_data_plane::{
    deploy, integration_response, invoke, json_template, method_response, put_integration,
    put_method,
};
use crate::rest_api_lifecycle::{create_api, resource_under, Gateway};

/// The stage every case deploys to.
const STAGE: &str = "live";

/// The body the one deployed method answers.
const SERVED_BODY: &str = r#"{"served":true}"#;

/// A SigV4 credential scope naming this endpoint, as a signed request carries one: what tells
/// a caller that PRESENTED a credential from one that presented none. The signature itself is
/// not verified here (the harness runs with request authentication off), so only its presence
/// is what a row varies.
const SIGNED: &str =
    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/execute-api/aws4_request, \
     SignedHeaders=host, Signature=0123456789abcdef";

/// The sentence a route the stage holds no method for is named back in; its fixed text is
/// `No method found matching route ` / ` for http method ` and the closing full stop.
fn not_found_sentence(route: &str, verb: &str) -> String {
    format!("No method found matching route {route} for http method {verb}.")
}

/// What one row expects.
enum Answer {
    /// The integration answered.
    Served,
    /// The route is named back: `404`, with the route and verb the sentence states.
    NotFound {
        route: &'static str,
        verb: &'static str,
    },
    /// The request authenticated nobody: `403` with the missing-token sentence.
    MissingToken,
}

/// One row: the verb and path a request names, whether it carries a credential, and the
/// answer the records earn it.
struct Row {
    case: &'static str,
    verb: &'static str,
    path: &'static str,
    signed: bool,
    answer: Answer,
}

#[tokio::test]
async fn a_route_the_stage_holds_no_method_for_is_named_back_to_a_caller_allowed_to_ask() {
    let gateway = Gateway::new();
    let (api, root) = create_api(&gateway, "unrouted-route").await;
    // One deployed method, on `/alpha/shelf`: the api therefore HOLDS resources whose paths
    // some rows address and holds none for the paths of others.
    let alpha = resource_under(&gateway, &api, &root, "alpha").await;
    let shelf = resource_under(&gateway, &api, &alpha, "shelf").await;
    put_method(
        &gateway,
        &api,
        &shelf,
        "GET",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    put_integration(
        &gateway,
        &api,
        &shelf,
        "GET",
        json!({
            "type": "MOCK",
            "requestTemplates": { "application/json": r#"{"statusCode": 200}"# },
        }),
    )
    .await;
    method_response(&gateway, &api, &shelf, "GET", "200", json!({})).await;
    integration_response(
        &gateway,
        &api,
        &shelf,
        "GET",
        "200",
        json!({ "responseTemplates": json_template(SERVED_BODY) }),
    )
    .await;
    deploy(&gateway, &api, STAGE).await;

    let rows = [
        Row {
            case: "the route the deployed method serves",
            verb: "GET",
            path: "/alpha/shelf",
            signed: false,
            answer: Answer::Served,
        },
        Row {
            case: "a deeper path under a resource the deployment holds, signed",
            verb: "GET",
            path: "/alpha/shelf/k7",
            signed: true,
            answer: Answer::NotFound {
                route: "alpha/shelf/k7",
                verb: "GET",
            },
        },
        Row {
            case: "the same path with no credential at all",
            verb: "GET",
            path: "/alpha/shelf/k7",
            signed: false,
            answer: Answer::MissingToken,
        },
        Row {
            case: "a path the deployment holds no resource for at all, signed",
            verb: "GET",
            path: "/beta",
            signed: true,
            answer: Answer::NotFound {
                route: "beta",
                verb: "GET",
            },
        },
        Row {
            case: "a resource the deployment holds, with a verb it declares no method for",
            verb: "DELETE",
            path: "/alpha/shelf",
            signed: true,
            answer: Answer::NotFound {
                route: "alpha/shelf",
                verb: "DELETE",
            },
        },
        Row {
            case: "a resource the deployment holds but carries no method at all, signed",
            verb: "GET",
            path: "/alpha",
            signed: true,
            answer: Answer::NotFound {
                route: "alpha",
                verb: "GET",
            },
        },
        Row {
            case: "the same, with no credential at all",
            verb: "GET",
            path: "/alpha",
            signed: false,
            answer: Answer::MissingToken,
        },
    ];

    for row in &rows {
        let headers: Vec<(&str, &str)> = if row.signed {
            vec![("authorization", SIGNED)]
        } else {
            Vec::new()
        };
        let answered = invoke(
            &gateway,
            &api,
            row.verb,
            &format!("/{STAGE}{}", row.path),
            &headers,
        )
        .await;
        match row.answer {
            Answer::Served => {
                assert_eq!(
                    (answered.status, answered.body.as_str()),
                    (200, SERVED_BODY),
                    "case {:?}: expected the integration's own answer, got {} with {:?}",
                    row.case,
                    answered.status,
                    answered.body
                );
            }
            Answer::NotFound { route, verb } => {
                assert_eq!(
                    answered.status, 404,
                    "case {:?}: expected the route to be named back with a 404, got {} with {:?}",
                    row.case, answered.status, answered.body
                );
                assert_eq!(
                    answered.message().as_deref(),
                    Some(not_found_sentence(route, verb).as_str()),
                    "case {:?}: expected the sentence naming route {route:?} and method \
                     {verb:?}, got {:?}",
                    row.case,
                    answered.body
                );
            }
            Answer::MissingToken => {
                assert_eq!(
                    (answered.status, answered.message().as_deref()),
                    (403, Some("Missing Authentication Token")),
                    "case {:?}: expected the missing-token refusal, got {} with {:?}",
                    row.case,
                    answered.status,
                    answered.body
                );
            }
        }
    }
}
