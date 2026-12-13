// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the SIZE BOUNDS the `execute-api` endpoint admits a request within:
//! the length of the METHOD ARN the request names, and the size of its HEADER BLOCK.
//!
//! RULES, each over a table of inputs rather than one recorded call:
//!
//! * the METHOD ARN of a request — `arn:aws:execute-api:{region}:{account}:{api-id}/{stage}/
//!   {verb}/{path}`, which is what the invoke is authorized against and logged under — is
//!   bounded at 1,600 bytes, API Gateway's published ARN-length quota for a method: a request
//!   within the bound is served and one past it is refused `414` with the error type
//!   `RequestURITooLongException` and the sentence `Request URI too long`;
//! * the HEADER BLOCK of a request is bounded at 20,480 bytes, API Gateway's published
//!   combined request-line-and-header-values quota: a request within the bound is served and
//!   one past it is refused `413` with the sentence naming the bound that refused it.
//!
//! Both are the ENDPOINT's bounds, read before the stage's own records decide anything, so
//! each is asserted AT the published bound and one byte past it — and the ARN bound is
//! asserted for a path the deployment holds no method for as well, which the endpoint refuses
//! for its size rather than routing.
//!
//! Every case drives the real wire path — an HTTP request through the multi-service router
//! into the mounted service, on the api's own invoke host — with the control plane driven
//! through the same emulator ([`Gateway`]), so what is asserted is what a client of the
//! published invoke URL sees.

use serde_json::{json, Value};

use crate::execute_api_data_plane::{
    deploy, integration_response, invoke, json_template, method_response, put_integration,
    put_method, Invoked,
};
use crate::rest_api_lifecycle::{create_api, resource_under, Gateway};

/// The stage every case deploys to.
const STAGE: &str = "live";

/// The resource the served method sits on, whose greedy child is what a case lengthens the
/// request path with.
const RESOURCE: &str = "deep";

/// The Region the api's own ARNs name, which the control plane is called in.
const REGION: &str = "us-east-1";

/// The account every emulator-minted ARN names.
const ACCOUNT: &str = "000000000000";

/// The body the served method answers, which is what tells a served request from a refused
/// one.
const SERVED_BODY: &str = r#"{"served":true}"#;

/// The published bound on the length of a method ARN, in bytes.
const MAX_METHOD_ARN_BYTES: usize = 1600;

/// The published bound on the size of one request's header block, in bytes.
const MAX_HEADER_BLOCK_BYTES: usize = 20_480;

/// The bytes one header line spends on framing — `: ` between the name and the value, and the
/// `\r\n` that ends the line — which the header block counts beside the name and the value.
const HEADER_LINE_FRAMING: usize = 4;

/// The length of the method ARN of a `GET` of `request_path` on `api`'s [`STAGE`], as the
/// endpoint composes it: the ARN's own prefix, then the api, the stage, the verb and the path
/// with no leading separator of its own.
fn method_arn_length(api: &str, request_path: &str) -> usize {
    format!(
        "arn:aws:execute-api:{REGION}:{ACCOUNT}:{api}/{STAGE}/GET/{path}",
        path = request_path.trim_start_matches('/'),
    )
    .len()
}

/// A request path under `prefix` whose method ARN is exactly `target` bytes long, padded out
/// with one path segment of `x`s.
fn path_of_arn_length(api: &str, prefix: &str, target: usize) -> String {
    let empty = format!("/{prefix}/");
    let fixed = method_arn_length(api, &empty);
    assert!(
        fixed < target,
        "the fixed part of the ARN ({fixed} bytes) must leave room for a padded segment"
    );
    format!("{empty}{}", "x".repeat(target - fixed))
}

/// One header line of `name` whose own framed size is `bytes`.
fn padded_header(name: &str, bytes: usize) -> (String, String) {
    let value = "x".repeat(bytes - name.len() - HEADER_LINE_FRAMING);
    (name.to_string(), value)
}

/// One api carrying a served `GET` under a greedy child of [`RESOURCE`], deployed to
/// [`STAGE`]: the greedy parameter is what lets one method serve a path of any length.
async fn served_api(gateway: &Gateway, name: &str) -> String {
    let (api, root) = create_api(gateway, name).await;
    let parent = resource_under(gateway, &api, &root, RESOURCE).await;
    let resource = resource_under(gateway, &api, &parent, "{rest+}").await;
    put_method(
        gateway,
        &api,
        &resource,
        "GET",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    put_integration(
        gateway,
        &api,
        &resource,
        "GET",
        json!({
            "type": "MOCK",
            "requestTemplates": { "application/json": r#"{"statusCode": 200}"# },
        }),
    )
    .await;
    method_response(gateway, &api, &resource, "GET", "200", json!({})).await;
    integration_response(
        gateway,
        &api,
        &resource,
        "GET",
        "200",
        json!({ "responseTemplates": json_template(SERVED_BODY) }),
    )
    .await;
    deploy(gateway, &api, STAGE).await;
    api
}

/// The `message` member of an answered invoke's body, which every refusal of this endpoint
/// states its sentence under; the body verbatim for an answer that is no such object.
fn sentence(answered: &Invoked) -> String {
    serde_json::from_str::<Value>(&answered.body)
        .ok()
        .and_then(|body| {
            body.get("message")
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| answered.body.clone())
}

#[tokio::test]
async fn a_request_past_the_method_arn_bound_is_refused_for_its_uri() {
    let gateway = Gateway::new();
    let api = served_api(&gateway, "method-arn-bound").await;

    // Rows differ along the ARN length the request's own path produces — at the bound, one
    // byte past it, and far past it — and along whether the deployment holds a method for
    // that path at all, which the bound is read ahead of.
    let rows: &[(&str, &str, usize, u16)] = &[
        (
            "a path whose ARN is exactly at the bound",
            RESOURCE,
            MAX_METHOD_ARN_BYTES,
            200,
        ),
        (
            "a path whose ARN is one byte past the bound",
            RESOURCE,
            MAX_METHOD_ARN_BYTES + 1,
            414,
        ),
        (
            "a path whose ARN is far past the bound",
            RESOURCE,
            MAX_METHOD_ARN_BYTES * 2,
            414,
        ),
        (
            "a path the deployment holds no method for, one byte past the bound",
            "absent",
            MAX_METHOD_ARN_BYTES + 1,
            414,
        ),
    ];

    for (case, prefix, arn_length, expected) in rows {
        let path = path_of_arn_length(&api, prefix, *arn_length);
        let answered = invoke(&gateway, &api, "GET", &format!("/{STAGE}{path}"), &[]).await;
        assert_eq!(
            answered.status, *expected,
            "case {case:?}: expected {expected} for an ARN of {arn_length} bytes, got {} with \
             {:?}",
            answered.status, answered.body
        );
        if *expected == 414 {
            assert_eq!(
                sentence(&answered),
                "Request URI too long",
                "case {case:?}: expected the over-long-URI sentence, got {:?}",
                answered.body
            );
            assert_eq!(
                answered.header("x-amzn-errortype"),
                Some("RequestURITooLongException"),
                "case {case:?}: expected the over-long-URI error type, got {:?}",
                answered.header("x-amzn-errortype")
            );
        } else {
            assert_eq!(
                answered.body, SERVED_BODY,
                "case {case:?}: expected the integration's own body, got {:?}",
                answered.body
            );
        }
    }
}

#[tokio::test]
async fn a_request_past_the_header_block_bound_is_refused_for_its_headers() {
    let gateway = Gateway::new();
    let api = served_api(&gateway, "header-block-bound").await;
    let path = format!("/{STAGE}/{RESOURCE}/x");
    // The `Host` line is the only one the harness sends beside the pads, and it counts
    // towards the block exactly as they do.
    let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
    let host_line = "host".len() + host.len() + HEADER_LINE_FRAMING;

    // Rows differ along the size of the block the request sends — at the bound, one byte past
    // it, and well past it — and along how many lines it is spread over, since the bound is
    // on the block and not on one line.
    let rows: &[(&str, usize, usize, u16)] = &[
        ("one line taking the block to the bound", 1, 0, 200),
        ("one line taking it one byte past", 1, 1, 413),
        ("many lines taking the block to the bound", 20, 0, 200),
        ("many lines taking it one byte past", 20, 1, 413),
        ("many lines taking it well past", 20, 4096, 413),
    ];

    for (case, lines, past, expected) in rows {
        let budget = MAX_HEADER_BLOCK_BYTES + past - host_line;
        // Spread over `lines` lines, with the remainder on the last one, so the block is
        // exactly `budget` bytes however many lines carry it.
        let each = budget / lines;
        let mut sent: Vec<(String, String)> = (0..*lines)
            .map(|index| {
                let name = format!("X-Pad-{index}");
                let bytes = if index + 1 == *lines {
                    budget - each * (lines - 1)
                } else {
                    each
                };
                padded_header(&name, bytes)
            })
            .collect();
        sent.sort();
        let borrowed: Vec<(&str, &str)> = sent
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let answered = invoke(&gateway, &api, "GET", &path, &borrowed).await;
        assert_eq!(
            answered.status, *expected,
            "case {case:?}: expected {expected} for a block of {} bytes, got {} with {:?}",
            host_line + budget,
            answered.status,
            answered.body
        );
        if *expected == 413 {
            assert_eq!(
                sentence(&answered),
                format!("HTTP header is larger than {MAX_HEADER_BLOCK_BYTES} bytes."),
                "case {case:?}: expected the sentence naming the bound that refused it, got {:?}",
                answered.body
            );
        } else {
            assert_eq!(
                answered.body, SERVED_BODY,
                "case {case:?}: expected the integration's own body, got {:?}",
                answered.body
            );
        }
    }
}
