// SPDX-License-Identifier: CC0-1.0

//! Which MODEL a WebSocket route selects for an incoming frame, and what the gateway answers a
//! frame it selects none for.
//!
//! RULE: **a WEBSOCKET route that declares `RequestModels` has every frame it serves validated
//! before its integration is performed: the model is the entry its `ModelSelectionExpression`'s
//! value keys, or the `$default` entry when the map does not hold that key, and a frame for
//! which neither names a model — like a frame the selected model's schema refuses — is answered
//! with the gateway's own `{"message": "Invalid request body"}` frame, with the integration not
//! invoked and the connection left serving.**
//!
//! `Route$RequestModels` is "the request models for the route" (a map keyed by a selection key)
//! and `Route$ModelSelectionExpression` "the model selection expression for the route", both
//! "supported only for WebSocket APIs"; a selection expression's "result is compared against one
//! or more selection keys to find a matching key" (`SelectionExpression`, `SelectionKey`), and
//! `$default` is the key API Gateway's own console writes for the entry that answers for every
//! other result. So a route carrying models is one whose messages are validated, and a key that
//! selects no entry of the map leaves the gateway with no schema to validate against — which is
//! the client's own error, not leave to hand the frame to the backend.
//!
//! The rows span what the rule generalises over: whether the selected key names an entry of the
//! map, whether the map carries a `$default` entry behind it, whether the body the SELECTED
//! model is applied to satisfies it, whether the expression reaches a key in the frame at all,
//! and a route of the same api that declares no model whatever the frame carries. The recorded
//! case — a route keyed by `$request.body.kind` whose map holds one entry under another key,
//! sent a frame whose key matches nothing — is ONE row.
//!
//! What `websocket_lambda_routes.rs` already owns and this does not restate: the same refusal on
//! a route whose map holds the `$default` entry alone and whose backend is a FUNCTION. What is
//! added here is the SELECTION: which entry of the map a frame is checked against, and the
//! refusal of a frame that selects none.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator};
use crate::websocket_transport_data_plane::{
    create_integration, create_integration_response, create_selecting_api, create_stage,
    exchanged_reply, handshake_at, ClientSocket, ACTION_SELECTION_EXPRESSION,
};

/// The stage every case below deploys and dials.
const STAGE: &str = "prod";

/// The sentence API Gateway's own frame carries for a message its route's request models do not
/// admit — fixed text, naming nothing of the frame.
const INVALID_BODY_FRAME: &str = "Invalid request body";

/// The model the modelled route names: one REQUIRED member, of type `string`, written in the
/// dialect `Model$Schema` documents ("for application/json models, this should be JSON schema
/// draft 4 model").
const NOTE_BODY_SCHEMA: &str = r#"{
    "$schema": "http://json-schema.org/draft-04/schema#",
    "title": "NoteBody",
    "type": "object",
    "required": ["text"],
    "properties": { "text": { "type": "string" } }
}"#;

/// The name that model is created under, which is the value the route's `RequestModels` carries.
const NOTE_BODY_MODEL: &str = "NoteBody";

/// The expression the modelled route selects its model by: a path into the frame, read exactly as
/// the api's own `RouteSelectionExpression` is.
const MODEL_SELECTION_EXPRESSION: &str = "$request.body.kind";

/// The two routes of the api: the one that declares a model, and the control beside it that
/// declares none at all.
const MODELLED_ROUTE: &str = "post";
const UNMODELLED_ROUTE: &str = "echo";

/// Create one resource of the api and answer the document the create stored.
async fn created(emulator: &MultiServiceRouter, case: &str, path: &str, body: Value) -> Value {
    let (status, created) = call(emulator, "POST", path, Some(body)).await;
    assert_eq!(
        status, 201,
        "case {case:?}: POST {path} must answer 201, got {status} {created}"
    );
    created
}

/// A route over a MOCK integration that answers `{"served":"<route key>"}`, with the request
/// models and selection expression the case asks for — so a frame the gateway served is told
/// from a frame it refused by the body alone.
async fn given_route(
    emulator: &MultiServiceRouter,
    case: &str,
    api_id: &str,
    route_key: &str,
    request_models: Option<Value>,
) {
    let integration = create_integration(
        emulator,
        case,
        api_id,
        json!({
            "integrationType": "MOCK",
            "requestTemplates": { "$default": "{\"statusCode\": 200}" }
        }),
    )
    .await;
    create_integration_response(
        emulator,
        case,
        api_id,
        &integration,
        json!({
            "integrationResponseKey": "$default",
            "responseTemplates": { "$default": format!("{{\"served\":\"{route_key}\"}}") }
        }),
    )
    .await;
    let mut route = json!({
        "routeKey": route_key,
        "target": format!("integrations/{integration}")
    });
    if let Some(models) = request_models {
        route["requestModels"] = models;
        route["modelSelectionExpression"] = json!(MODEL_SELECTION_EXPRESSION);
    }
    let stored = created(
        emulator,
        case,
        &format!("/v2/apis/{api_id}/routes"),
        route,
    )
    .await;
    // A two-way route: "to define a two-way route, create a route response", which is what makes
    // the integration's own reply reach the client.
    let route_id = as_str(&stored, "routeId");
    created(
        emulator,
        case,
        &format!("/v2/apis/{api_id}/routes/{route_id}/routeresponses"),
        json!({ "routeResponseKey": "$default" }),
    )
    .await;
}

/// Release a deployment of the api's CURRENT configuration to the stage every case dials, which
/// is what makes a route changed under a live connection take effect for its later frames.
async fn deploy(emulator: &MultiServiceRouter, case: &str, api_id: &str) {
    created(
        emulator,
        case,
        &format!("/v2/apis/{api_id}/deployments"),
        json!({ "stageName": STAGE }),
    )
    .await;
}

/// What a frame must be answered with: the route that served it, or the gateway's own refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answered {
    /// The route key whose integration response rendered the reply.
    ServedBy(&'static str),
    /// The gateway refused the frame itself, with [`INVALID_BODY_FRAME`].
    Refused,
}

/// One row: the frame a client sends, and what the api must answer it with.
struct Row {
    case: &'static str,
    sent: &'static str,
    expected: Answered,
}

/// Send `row`'s frame over the live connection and assert the api answered what the row expects.
async fn assert_answered(case: &str, socket: &mut ClientSocket, row: &Row) {
    let answered = exchanged_reply(row.case, socket, row.sent).await;
    let parsed: Value = serde_json::from_str(&answered).unwrap_or_else(|error| {
        panic!(
            "case {case:?} / {}: expected a JSON frame, got {answered:?} ({error})",
            row.case
        )
    });
    let expected = match row.expected {
        Answered::ServedBy(route_key) => json!({ "served": route_key }),
        Answered::Refused => json!({ "message": INVALID_BODY_FRAME }),
    };
    assert_eq!(
        parsed["served"], expected["served"],
        "case {case:?} / {}: expected {expected}, got {parsed}",
        row.case
    );
    assert_eq!(
        parsed["message"], expected["message"],
        "case {case:?} / {}: expected {expected}, got {parsed}",
        row.case
    );
}

#[tokio::test]
async fn the_model_a_frame_selects_decides_whether_its_integration_is_performed() {
    let case = "a route whose RequestModels is keyed by a path into the frame";
    let emulator = emulator();
    let api = create_selecting_api(
        &emulator,
        case,
        "model-selection-api",
        ACTION_SELECTION_EXPRESSION,
    )
    .await;
    created(
        &emulator,
        case,
        &format!("/v2/apis/{}/models", api.api_id),
        json!({
            "name": NOTE_BODY_MODEL,
            "contentType": "application/json",
            "schema": NOTE_BODY_SCHEMA
        }),
    )
    .await;
    // The map holds ONE entry, under a key the expression's value may or may not reach, and no
    // `$default` entry at all — the shape the recorded case carries.
    given_route(
        &emulator,
        case,
        &api.api_id,
        MODELLED_ROUTE,
        Some(json!({ "note": NOTE_BODY_MODEL })),
    )
    .await;
    given_route(&emulator, case, &api.api_id, UNMODELLED_ROUTE, None).await;
    create_stage(&emulator, case, &api.api_id, STAGE, true).await;

    let mut socket = handshake_at(case, &api.authority, &format!("/{STAGE}"))
        .await
        .unwrap_or_else(|status| {
            panic!("case {case:?}: the handshake must complete, got {status}")
        });

    // The rows differ along the SELECTION: a key the map holds whose model the body satisfies,
    // the same key with a body it refuses, a key the map does not hold, a frame the expression
    // reaches no value in, a frame that is no JSON document at all, and the same unmatched key on
    // the route that declares no model.
    let rows: [Row; 6] = [
        Row {
            case: "a selected key the map holds, with a body its model admits",
            sent: r#"{"action":"post","kind":"note","text":"hello"}"#,
            expected: Answered::ServedBy(MODELLED_ROUTE),
        },
        Row {
            case: "a selected key the map holds, with a body its model refuses",
            sent: r#"{"action":"post","kind":"note","text":12345}"#,
            expected: Answered::Refused,
        },
        Row {
            case: "the recorded case: a selected key the map does not hold, with no $default \
                   entry behind it",
            sent: r#"{"action":"post","kind":"memo","text":"hello"}"#,
            expected: Answered::Refused,
        },
        Row {
            case: "a frame the selection expression reaches no value in",
            sent: r#"{"action":"post","text":"hello"}"#,
            expected: Answered::Refused,
        },
        Row {
            case: "a frame whose selected value is no scalar key at all",
            sent: r#"{"action":"post","kind":{"of":"note"},"text":"hello"}"#,
            expected: Answered::Refused,
        },
        Row {
            case: "the same unmatched key on a route that declares no model",
            sent: r#"{"action":"echo","kind":"memo","text":12345}"#,
            expected: Answered::ServedBy(UNMODELLED_ROUTE),
        },
    ];
    for row in &rows {
        assert_answered(case, &mut socket, row).await;
    }

    // THE ONE CHANGE: a `$default` entry added to the same route's map, released to the same
    // stage. The key that matched nothing now selects that entry, so the frame is validated
    // against it rather than refused outright — and a frame that entry's model refuses is still
    // the gateway's own answer.
    let (status, routes) = call(
        &emulator,
        "GET",
        &format!("/v2/apis/{}/routes", api.api_id),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetRoutes must answer 200, got {status} {routes}"
    );
    let route_id = routes
        .get("items")
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|route| route.get("routeKey").and_then(Value::as_str) == Some(MODELLED_ROUTE))
        })
        .map(|route| as_str(route, "routeId"))
        .unwrap_or_else(|| panic!("case {case:?}: GetRoutes must report the modelled route"));
    let (status, patched) = call(
        &emulator,
        "PATCH",
        &format!("/v2/apis/{}/routes/{route_id}", api.api_id),
        Some(json!({
            "requestModels": { "note": NOTE_BODY_MODEL, "$default": NOTE_BODY_MODEL }
        })),
    )
    .await;
    // `UpdateRoute` answers `201` here, the status this service's own suite for mutating
    // success statuses pins for a patch of a child of an api (`mutating_success_status`).
    assert_eq!(
        status, 201,
        "case {case:?}: UpdateRoute must be accepted, got {status} {patched}"
    );
    deploy(&emulator, case, &api.api_id).await;

    let with_default: [Row; 2] = [
        Row {
            case: "the previously unmatched key, now validated against the $default entry",
            sent: r#"{"action":"post","kind":"memo","text":"hello"}"#,
            expected: Answered::ServedBy(MODELLED_ROUTE),
        },
        Row {
            case: "the same key with a body the $default entry's model refuses",
            sent: r#"{"action":"post","kind":"memo"}"#,
            expected: Answered::Refused,
        },
    ];
    for row in &with_default {
        assert_answered(case, &mut socket, row).await;
    }
}
