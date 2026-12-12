// SPDX-License-Identifier: CC0-1.0

//! An `HTTP_PROXY` route whose integration maps the request it FORWARDS, over an endpoint
//! ANOTHER service of this emulator publishes — a Lambda function URL.
//!
//! RULE: `Integration$RequestParameters` is "a key-value map specifying how to transform HTTP
//! requests before sending them to the backend. The key should follow the pattern
//! `<action>:<header|querystring|path>.<location>` … For values, you can provide static
//! values, or map request data, stage variables, or context variables that are evaluated at
//! runtime", so the message the backend receives is the client's request AS THAT MAPPING
//! LEAVES IT: the path an `overwrite:path` entry built, and the headers the mapped values
//! name. A value is static text and mapping expressions together, so `/rewritten/$request.
//! path.ref` addresses the backend under the path variable the route matched.
//!
//! And the hop that carries it is made wherever THIS EMULATOR serves the upstream — here the
//! function URL Lambda published — over the in-process transport, so what the client reads is
//! the answer that endpoint's own records produced. Nothing below is a value this emulator
//! filled in: every assertion is on what the FUNCTION reported about the request it was
//! handed, so a row whose hop was not made (the caller sent to the upstream with a `307`
//! instead, which carries no mapped header at all) fails here.
//!
//! The rows differ along what the rule generalises over: each action of the mapping grammar
//! over each part of the request it names, and the source each mapped value reads — a path
//! variable of the matched route, a member of the request body, a variable of the serving
//! stage, a static value, and an expression this call carries no value for.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::http_api_backend_dispatch::{
    control, emulator_with_lambda, given_function, lambda, INTEGRATION_FAULT,
};
use crate::websocket_handshake_data_plane::{send_with_body, Answer};

/// The route the client calls, whose `{ref}` variable a mapped path reads.
const ROUTE_KEY: &str = "POST /mapped/{ref}";

/// The path variable's value this call carries, and the path the mapping builds from it.
const REFERENCE: &str = "r-17";
const MAPPED_PATH: &str = "/rewritten/r-17";

/// The path the integration's own `IntegrationUri` names, which the mapped path replaces.
const CONFIGURED_PATH: &str = "configured";

/// The stage the api is deployed to, and the variable it carries for a mapped value to read.
const STAGE_TIER: &str = "gold";

/// The body the client sends, whose member a mapped header reads.
const SENT_BODY: &str = r#"{"order":"ord-42"}"#;
const SENT_ORDER: &str = "ord-42";

/// A handler that REPORTS the request a function URL handed it: the path it was addressed at
/// and the headers it carries, which is what shows the mapping reached the backend.
const REPORT_THE_REQUEST: &str = "import json\n\
     def lambda_handler(event, context):\n\
     \x20   headers = {name.lower(): value for name, value in (event.get('headers') or {}).items()}\n\
     \x20   return {'statusCode': 200, 'headers': {'content-type': 'application/json'},\n\
     \x20           'body': json.dumps({\n\
     \x20               'path': event.get('rawPath'),\n\
     \x20               'order': headers.get('order'),\n\
     \x20               'tier': headers.get('tier'),\n\
     \x20               'injected': headers.get('x-injected'),\n\
     \x20               'absent': headers.get('x-absent'),\n\
     \x20               'query': event.get('rawQueryString'),\n\
     \x20           })}\n";

/// How long a row keeps asking while the backend's function is still starting, and how often
/// it looks: the FIRST invocation of a function starts its runtime, which the gateway answers
/// its own `500` for while it is starting. Generous, and bounding no behaviour asserted here.
const ANSWER_WAIT: Duration = Duration::from_secs(120);
const LOOK_INTERVAL: Duration = Duration::from_millis(100);

/// The function URL Lambda publishes for `function`, with the public granted the invocation
/// an `AuthType=NONE` endpoint is reached under — which is what makes the gateway's hop one
/// that function admits.
async fn given_function_url(emulator: &MultiServiceRouter, case: &str, function: &str) -> String {
    let (status, created) = lambda(
        emulator,
        "POST",
        &format!("/2021-10-31/functions/{function}/url"),
        Some(json!({ "AuthType": "NONE" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateFunctionUrlConfig answered {status} {created}"
    );
    // An anonymous request through a function URL is performed under the endpoint's own
    // action AND the invoke action behind it, so the public is granted both.
    for (statement, action) in [
        ("public-url", "lambda:InvokeFunctionUrl"),
        ("public-invoke", "lambda:InvokeFunction"),
    ] {
        let (status, granted) = lambda(
            emulator,
            "POST",
            &format!("/2015-03-31/functions/{function}/policy"),
            Some(json!({
                "StatementId": statement,
                "Action": action,
                "Principal": "*",
                "FunctionUrlAuthType": "NONE",
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: AddPermission({action}) answered {status} {granted}"
        );
    }
    created
        .get("FunctionUrl")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: CreateFunctionUrlConfig answered no FunctionUrl"))
        .to_string()
}

/// An HTTP api whose one route fronts `upstream` through an `HTTP_PROXY` integration carrying
/// `request_parameters`, deployed on a `$default` stage that auto-deploys and carries the
/// variable a mapped value reads. Answers the host its `ApiEndpoint` names.
async fn given_mapped_api(
    emulator: &MultiServiceRouter,
    case: &str,
    upstream: &str,
    request_parameters: Value,
) -> String {
    let (status, api) = control(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": "mapped-hop-api", "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateApi answered {status} {api}"
    );
    let api_id = api
        .get("apiId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let host = api
        .get("apiEndpoint")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .split_once("://")
        .map(|(_scheme, rest)| rest.to_string())
        .unwrap_or_default();
    let (status, created) = control(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/integrations"),
        Some(json!({
            "integrationType": "HTTP_PROXY",
            "integrationMethod": "POST",
            "integrationUri": upstream,
            "payloadFormatVersion": "1.0",
            "requestParameters": request_parameters
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateIntegration answered {status} {created}"
    );
    let integration_id = created
        .get("integrationId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let (status, route) = control(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/routes"),
        Some(json!({
            "routeKey": ROUTE_KEY,
            "target": format!("integrations/{integration_id}")
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateRoute answered {status} {route}"
    );
    let (status, stage) = control(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({
            "stageName": "$default",
            "autoDeploy": true,
            "stageVariables": { "tier": STAGE_TIER }
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateStage answered {status} {stage}"
    );
    host
}

/// Call the mapped route until the backend answers it, or until [`ANSWER_WAIT`] passes: the
/// wait is for an ANSWER, and nothing here asserts on the clock.
async fn answered_by_the_backend(
    emulator: &MultiServiceRouter,
    case: &str,
    host: &str,
    path: &str,
) -> Answer {
    let deadline = std::time::Instant::now() + ANSWER_WAIT;
    loop {
        let answer = send_with_body(
            emulator,
            host,
            "POST",
            path,
            &[("content-type", "application/json")],
            SENT_BODY.as_bytes().to_vec(),
        )
        .await;
        if answer.status != INTEGRATION_FAULT {
            return answer;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the route's integration to be performed, got {}",
            answer.summary()
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// RULE: the backend of an `HTTP_PROXY` route is reached with the request the integration's
/// own `RequestParameters` left behind — the mapped path and the mapped headers — and the
/// answer the client reads is that endpoint's own.
#[tokio::test]
async fn the_backend_of_a_mapped_http_proxy_route_is_reached_with_the_mapped_request() {
    let case = "a mapped hop onto a published function URL";
    let (emulator, engine): (MultiServiceRouter, Arc<engine::InMemoryEngine>) =
        emulator_with_lambda();
    given_function(&emulator, &engine, case, "mapped-hop-backend", REPORT_THE_REQUEST).await;
    let endpoint = given_function_url(&emulator, case, "mapped-hop-backend").await;
    let upstream = format!("{}/{CONFIGURED_PATH}", endpoint.trim_end_matches('/'));
    let host = given_mapped_api(
        &emulator,
        case,
        &upstream,
        json!({
            // The path the backend is addressed at, built from the route's own variable.
            "overwrite:path": "/rewritten/$request.path.ref",
            // A header read off the request body, one read off the serving stage's own
            // variables, and one that is a static value of the mapping itself.
            "overwrite:header.order": "$request.body.order",
            "overwrite:header.tier": "$stageVariables.tier",
            "append:header.x-injected": "by-the-mapping",
            // An expression this call carries no value for maps nothing at all, so the
            // backend reads no such header.
            "overwrite:header.x-absent": "$request.header.x-never-sent"
        }),
    )
    .await;

    let answer = answered_by_the_backend(
        &emulator,
        case,
        &host,
        &format!("/mapped/{REFERENCE}?page=2"),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected the backend's own answer, got {}",
        answer.summary()
    );
    // The rows span what the mapping decided about the request the backend saw: the path an
    // `overwrite:path` entry built from the route's variable, a header mapped from the body,
    // one mapped from the stage's variables, one mapped a static value, and one whose source
    // this call carries nothing for.
    let cases: &[(&str, Option<&str>)] = &[
        ("path", Some(MAPPED_PATH)),
        ("order", Some(SENT_ORDER)),
        ("tier", Some(STAGE_TIER)),
        ("injected", Some("by-the-mapping")),
        ("absent", None),
    ];
    for (member, expected) in cases {
        let reported = answer.body.get(*member).and_then(Value::as_str);
        assert_eq!(
            reported, *expected,
            "case {member:?}: expected the backend to report {expected:?}, got {}",
            answer.summary()
        );
    }
    // And the client's own query string travels on, as a proxy integration passes the request
    // through.
    let query = answer.body.get("query").and_then(Value::as_str);
    assert_eq!(
        query,
        Some("page=2"),
        "case {:?}: expected the client's query string at the backend, got {}",
        "the query string the hop carries",
        answer.summary()
    );
}
