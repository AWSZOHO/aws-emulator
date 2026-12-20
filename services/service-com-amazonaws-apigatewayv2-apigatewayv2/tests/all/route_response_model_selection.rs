// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for ONE rule of the ApiGatewayV2 `RouteResponse` writers: what a
//! response naming RESPONSE MODELS has to carry beside them.
//!
//! The rule these cases assert: **a route response's `ResponseModels` bind a model per
//! content type and its `ModelSelectionExpression` is what picks one of those bindings, so a
//! write that would leave the response naming models with no expression to select one by is
//! refused `400 BadRequestException` with the sentence
//! `If response models are provided, then a model selection expression should be provided as
//! well.`, and nothing is written** — the record a later `GetRouteResponse` reports carries no
//! response models the api could never select. A map carried EMPTY names no model, so it binds
//! nothing and needs nothing to select among.
//!
//! The rule is about the RECORD, so both writers of a route response apply it, and a patch is
//! weighed on the record it would leave behind: supplying models for a response carrying no
//! expression is refused, and so is clearing the expression of a response whose models stay.
//!
//! The rows span what the rule generalises over: WHICH writer carries the models (the create,
//! the patch), how many entries the map holds (none, one, several), which content types key
//! them, whether the expression arrives in the same request or is already stored, and how a
//! stored expression is taken away (carried empty). The recorded patch that filed the issue —
//! `responseModels` supplied for a response with no model selection expression — is ONE row.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, carries_nothing, emulator, error_code};

/// The one `RouteResponseKey` the service serves: the crate's own constant, so the suite
/// tracks it rather than restating a literal.
const ROUTE_RESPONSE_KEY: &str =
    service_com_amazonaws_apigatewayv2_apigatewayv2::state::SUPPORTED_ROUTE_RESPONSE_KEY;

/// The sentence API Gateway refuses a response-model binding nothing could select with, as
/// the recorded service words it: fixed text in full.
const MODEL_SELECTION_REQUIRED: &str =
    "If response models are provided, then a model selection expression should be provided \
     as well.";

/// A WebSocket api, the protocol whose routes carry route responses.
fn websocket_api(name: &str) -> Value {
    json!({
        "name": name,
        "protocolType": "WEBSOCKET",
        "routeSelectionExpression": "$request.body.action"
    })
}

/// Create one api and answer its `ApiId`.
async fn create_api(emulator: &MultiServiceRouter, case: &str) -> String {
    let (status, created) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(websocket_api("route-response-models")),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// Create one route under `api_id` and answer its `RouteId`. A route carries at most one
/// route response, so every case takes a route of its own.
async fn create_route(
    emulator: &MultiServiceRouter,
    case: &str,
    api_id: &str,
    route_key: &str,
) -> String {
    let (status, created) = call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/routes"),
        Some(json!({ "routeKey": route_key })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateRoute, got {status} {created}"
    );
    as_str(&created, "routeId")
}

/// The maps of response models the rows drive, keyed as a route response keys them (by
/// content type, plus the catch-all selection key): none, one and several entries.
fn model_maps() -> Vec<(&'static str, Value)> {
    vec![
        ("one entry keyed by a content type", json!({ "application/json": "ReplyModel" })),
        ("one entry under the catch-all key", json!({ "$default": "Empty" })),
        (
            "several entries",
            json!({ "$default": "Empty", "application/json": "ReplyModel", "text/plain": "Empty" }),
        ),
    ]
}

/// Assert `body` is the refusal this rule carries, with the status and the error the model
/// declares for it (`BadRequestException`, 400).
fn assert_refused(case: &str, status: u16, body: &Value) {
    assert_eq!(status, 400, "case {case:?}: expected 400, got {status} {body}");
    assert_eq!(
        error_code(body),
        "BadRequestException",
        "case {case:?}: expected the modelled BadRequestException, got {body}"
    );
    assert_eq!(
        as_str(body, "message"),
        MODEL_SELECTION_REQUIRED,
        "case {case:?}: expected the model-selection sentence, got {body}"
    );
}

#[tokio::test]
async fn a_create_naming_response_models_needs_an_expression_to_select_one_by() {
    let emulator = emulator();
    let api_id = create_api(&emulator, "the owning api").await;

    for (index, (case, models)) in model_maps().into_iter().enumerate() {
        let route_id = create_route(&emulator, case, &api_id, &format!("models{index}")).await;
        let responses = format!("/v2/apis/{api_id}/routes/{route_id}/routeresponses");

        // Without the expression: refused, and the route holds no route response at all.
        let (status, refused) = call(
            &emulator,
            "POST",
            &responses,
            Some(json!({ "routeResponseKey": ROUTE_RESPONSE_KEY, "responseModels": models })),
        )
        .await;
        assert_refused(case, status, &refused);
        let (status, listed) = call(&emulator, "GET", &responses, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetRouteResponses, got {status} {listed}"
        );
        assert_eq!(
            listed["items"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: a refused create must store no route response, got {listed}"
        );

        // With it: accepted, and the stored record reports both members.
        let (status, created) = call(
            &emulator,
            "POST",
            &responses,
            Some(json!({
                "routeResponseKey": ROUTE_RESPONSE_KEY,
                "modelSelectionExpression": "$request.body.action",
                "responseModels": models
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 once an expression selects a model, got {status} \
             {created}"
        );
        let route_response_id = as_str(&created, "routeResponseId");
        let (status, fetched) = call(
            &emulator,
            "GET",
            &format!("{responses}/{route_response_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetRouteResponse, got {status} {fetched}"
        );
        assert_eq!(
            fetched.get("responseModels"),
            Some(&models),
            "case {case:?}: expected the stored record to report the models, got {fetched}"
        );
        assert_eq!(
            fetched.get("modelSelectionExpression"),
            Some(&json!("$request.body.action")),
            "case {case:?}: expected the stored record to report the expression, got {fetched}"
        );
    }
}

#[tokio::test]
async fn a_create_naming_no_response_model_needs_no_expression() {
    let emulator = emulator();
    let api_id = create_api(&emulator, "the owning api").await;

    // A record that binds no model selects nothing, however the request said so: the member
    // left out, or a map carried empty.
    for (index, (case, request)) in [
        (
            "no responseModels member at all",
            json!({ "routeResponseKey": ROUTE_RESPONSE_KEY }),
        ),
        (
            "a responseModels map carried empty",
            json!({ "routeResponseKey": ROUTE_RESPONSE_KEY, "responseModels": {} }),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let route_id = create_route(&emulator, case, &api_id, &format!("nomodels{index}")).await;
        let (status, created) = call(
            &emulator,
            "POST",
            &format!("/v2/apis/{api_id}/routes/{route_id}/routeresponses"),
            Some(request),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateRouteResponse, got {status} {created}"
        );
        assert!(
            carries_nothing(&created, "responseModels"),
            "case {case:?}: the record binds no model, so it must carry nothing for the \
             member, got {created}"
        );
    }
}

#[tokio::test]
async fn a_patch_is_weighed_on_the_models_and_expression_it_would_leave_behind() {
    let emulator = emulator();
    let api_id = create_api(&emulator, "the owning api").await;

    // (case, the create, the patch, refused?) — the rows span supplying models to a response
    // that selects none, supplying them to one that does, and taking the expression away from
    // a response whose models stay.
    let rows: Vec<(&str, Value, Value, bool)> = vec![
        (
            "models supplied to a response that selects none",
            json!({ "routeResponseKey": ROUTE_RESPONSE_KEY }),
            json!({ "responseModels": { "application/json": "ReplyModel" } }),
            true,
        ),
        (
            "models and the expression supplied together",
            json!({ "routeResponseKey": ROUTE_RESPONSE_KEY }),
            json!({
                "modelSelectionExpression": "$request.body.action",
                "responseModels": { "application/json": "ReplyModel" }
            }),
            false,
        ),
        (
            "models supplied to a response that already selects one",
            json!({
                "routeResponseKey": ROUTE_RESPONSE_KEY,
                "modelSelectionExpression": "$request.body.action"
            }),
            json!({ "responseModels": { "$default": "Empty", "text/plain": "Empty" } }),
            false,
        ),
        (
            "the expression taken away while the models stay",
            json!({
                "routeResponseKey": ROUTE_RESPONSE_KEY,
                "modelSelectionExpression": "$request.body.action",
                "responseModels": { "$default": "Empty" }
            }),
            json!({ "modelSelectionExpression": "" }),
            true,
        ),
        (
            "the expression and the models taken away together",
            json!({
                "routeResponseKey": ROUTE_RESPONSE_KEY,
                "modelSelectionExpression": "$request.body.action",
                "responseModels": { "$default": "Empty" }
            }),
            json!({ "modelSelectionExpression": "", "responseModels": {} }),
            false,
        ),
        (
            "a patch of neither member on a response that selects a model",
            json!({
                "routeResponseKey": ROUTE_RESPONSE_KEY,
                "modelSelectionExpression": "$request.body.action",
                "responseModels": { "$default": "Empty" }
            }),
            json!({ "routeResponseKey": ROUTE_RESPONSE_KEY }),
            false,
        ),
    ];

    for (index, (case, create, patch, refused)) in rows.into_iter().enumerate() {
        let route_id = create_route(&emulator, case, &api_id, &format!("patch{index}")).await;
        let responses = format!("/v2/apis/{api_id}/routes/{route_id}/routeresponses");
        let (status, created) = call(&emulator, "POST", &responses, Some(create)).await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201 from CreateRouteResponse, got {status} {created}"
        );
        let route_response_id = as_str(&created, "routeResponseId");
        let uri = format!("{responses}/{route_response_id}");

        let (status, answered) = call(&emulator, "PATCH", &uri, Some(patch)).await;
        let (status_read, fetched) = call(&emulator, "GET", &uri, None).await;
        assert_eq!(
            status_read, 200,
            "case {case:?}: expected 200 from GetRouteResponse, got {status_read} {fetched}"
        );
        if refused {
            assert_refused(case, status, &answered);
            assert_eq!(
                fetched, created,
                "case {case:?}: a refused patch must leave the stored record exactly as it was"
            );
        } else {
            assert_eq!(
                status, 201,
                "case {case:?}: expected the patch to be accepted, got {status} {answered}"
            );
            assert_eq!(
                fetched, answered,
                "case {case:?}: expected GetRouteResponse to report the patched record"
            );
        }
    }
}
