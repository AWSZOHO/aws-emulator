// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for ONE rule of the ApiGatewayV2 `Model` writers: which `Name` a
//! PATCH of a model may ask for.
//!
//! The rule these cases assert: **`UpdateModel` applies the `Name` the request asks for and
//! answers the stored record, whatever other model of the same api carries that name** — the
//! name-uniqueness conflict (`ConflictException`, 409, `Model name already exists for this
//! REST API`) belongs to `CreateModel`, the operation that mints a model, so a rename is
//! served and every later reader — `GetModel` and `GetModels` — reports the new name. The
//! create's own refusal is unchanged, which is what makes this a rule about the patch and not
//! about the collection.
//!
//! The rows span what the rule generalises over: which name the patch asks for (a sibling's,
//! its own, a free one), how many models the api holds (two, three), whether other members
//! move in the same patch, and the order two models' names are swapped in. The recorded patch
//! that filed the issue — a model renamed to a sibling's name — is ONE row.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator, error_code};

/// The status API Gateway answers a PATCH that rewrites a child of an api with.
const PATCHED: u16 = 201;

/// A WebSocket api: a `Model` is a WebSocket-only resource.
fn websocket_api(name: &str) -> Value {
    json!({
        "name": name,
        "protocolType": "WEBSOCKET",
        "routeSelectionExpression": "$request.body.action"
    })
}

/// Create one api and answer its `ApiId`.
async fn create_api(emulator: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, created) = call(emulator, "POST", "/v2/apis", Some(websocket_api(name))).await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// Create one model under `api_id` and answer its `ModelId`.
async fn create_model(
    emulator: &MultiServiceRouter,
    case: &str,
    api_id: &str,
    name: &str,
) -> String {
    let (status, created) = call(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/models"),
        Some(json!({
            "name": name,
            "contentType": "application/json",
            "schema": "{\"type\":\"object\"}"
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateModel for {name:?}, got {status} {created}"
    );
    as_str(&created, "modelId")
}

/// Patch one model and answer `(status, body)`.
async fn update_model(
    emulator: &MultiServiceRouter,
    api_id: &str,
    model_id: &str,
    patch: &Value,
) -> (u16, Value) {
    call(
        emulator,
        "PATCH",
        &format!("/v2/apis/{api_id}/models/{model_id}"),
        Some(patch.clone()),
    )
    .await
}

/// The `Name` the api's own collection reader reports for `model_id`.
async fn listed_name(
    emulator: &MultiServiceRouter,
    case: &str,
    api_id: &str,
    model_id: &str,
) -> String {
    let (status, page) = call(emulator, "GET", &format!("/v2/apis/{api_id}/models"), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetModels, got {status} {page}"
    );
    let item = page["items"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| as_str(item, "modelId") == model_id)
                .cloned()
        })
        .unwrap_or_else(|| panic!("case {case:?}: GetModels must list {model_id}, got {page}"));
    as_str(&item, "name")
}

#[tokio::test]
async fn a_patch_may_take_a_name_a_sibling_model_already_holds() {
    let emulator = emulator();

    // (case, the names the api's models are created under, the patch, the name the patched
    // model ends up with) — the first model of each row is the one patched.
    let rows: Vec<(&str, Vec<&str>, Value, &str)> = vec![
        (
            "the sibling's name",
            vec!["Order", "Sibling"],
            json!({ "name": "Sibling" }),
            "Sibling",
        ),
        (
            "the sibling's name beside another member",
            vec!["Order", "Reply"],
            json!({ "name": "Reply", "description": "renamed onto the sibling" }),
            "Reply",
        ),
        (
            "a name held by one of several siblings",
            vec!["Order", "Reply", "Receipt"],
            json!({ "name": "Receipt" }),
            "Receipt",
        ),
        (
            "its own name, which collides with nothing",
            vec!["Order", "Sibling"],
            json!({ "name": "Order" }),
            "Order",
        ),
        (
            "a name no model of the api holds",
            vec!["Order", "Sibling"],
            json!({ "name": "Fresh" }),
            "Fresh",
        ),
    ];

    for (index, (case, names, patch, expected)) in rows.into_iter().enumerate() {
        let api_id = create_api(&emulator, case, &format!("model-rename-{index}")).await;
        let mut model_ids = Vec::new();
        for name in &names {
            model_ids.push(create_model(&emulator, case, &api_id, name).await);
        }

        let (status, patched) = update_model(&emulator, &api_id, &model_ids[0], &patch).await;
        assert_eq!(
            status, PATCHED,
            "case {case:?}: expected {PATCHED} from UpdateModel, got {status} {patched}"
        );
        assert_eq!(
            as_str(&patched, "name"),
            expected,
            "case {case:?}: expected the patch to answer the requested name, got {patched}"
        );
        assert_eq!(
            as_str(&patched, "modelId"),
            model_ids[0],
            "case {case:?}: the ModelId is identity and is never patched, got {patched}"
        );

        // The round trip: both readers report the stored record.
        let (status, fetched) = call(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/models/{}", model_ids[0]),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetModel, got {status} {fetched}"
        );
        assert_eq!(
            fetched, patched,
            "case {case:?}: expected GetModel to report the patched record"
        );
        assert_eq!(
            listed_name(&emulator, case, &api_id, &model_ids[0]).await,
            expected,
            "case {case:?}: expected GetModels to list the patched name"
        );

        // Every sibling kept its own record: the rename touched one model.
        for (name, model_id) in names.iter().zip(&model_ids).skip(1) {
            assert_eq!(
                listed_name(&emulator, case, &api_id, model_id).await,
                *name,
                "case {case:?}: expected the sibling {model_id} to keep the name it was \
                 created under"
            );
        }
    }
}

#[tokio::test]
async fn two_models_can_swap_their_names_through_the_patch() {
    let emulator = emulator();
    let case = "a swap in two patches";
    let api_id = create_api(&emulator, case, "model-rename-swap").await;
    let first = create_model(&emulator, case, &api_id, "Order").await;
    let second = create_model(&emulator, case, &api_id, "Reply").await;

    // The first model takes the second's name, then the second takes the first's: the
    // intermediate state, where both models answer to one name, is what the create's
    // uniqueness conflict would have blocked.
    for (model_id, name) in [(&first, "Reply"), (&second, "Order")] {
        let (status, patched) = update_model(&emulator, &api_id, model_id, &json!({ "name": name }))
            .await;
        assert_eq!(
            status, PATCHED,
            "case {case:?}: expected {PATCHED} renaming {model_id} to {name:?}, got {status} \
             {patched}"
        );
    }

    assert_eq!(
        listed_name(&emulator, case, &api_id, &first).await,
        "Reply",
        "case {case:?}: expected the first model to hold the swapped name"
    );
    assert_eq!(
        listed_name(&emulator, case, &api_id, &second).await,
        "Order",
        "case {case:?}: expected the second model to hold the swapped name"
    );
}

#[tokio::test]
async fn the_name_uniqueness_conflict_still_belongs_to_the_create() {
    let emulator = emulator();
    let case = "a second create under a held name";
    let api_id = create_api(&emulator, case, "model-rename-create").await;
    create_model(&emulator, case, &api_id, "Order").await;

    let (status, refused) = call(
        &emulator,
        "POST",
        &format!("/v2/apis/{api_id}/models"),
        Some(json!({
            "name": "Order",
            "contentType": "application/json",
            "schema": "{}"
        })),
    )
    .await;
    assert_eq!(
        status, 409,
        "case {case:?}: expected 409 from a second CreateModel of the same name, got {status} \
         {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ConflictException",
        "case {case:?}: expected the modelled ConflictException, got {refused}"
    );
}
