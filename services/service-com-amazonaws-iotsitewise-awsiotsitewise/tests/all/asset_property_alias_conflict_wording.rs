// SPDX-License-Identifier: CC0-1.0

//! What `UpdateAssetProperty` states when the `propertyAlias` a request asks for
//! is already held, driven over HTTP through the same `MultiServiceRouter` the
//! emulator boots with.
//!
//! The rule this suite pins: an alias names ONE data stream, so claiming one
//! another property or data stream already holds is the modelled conflict — HTTP
//! 409 `ConflictingOperationException` — and the sentence it carries is stated
//! over the property the REQUEST is updating: the alias it asked for, and that
//! property's name and id as this account holds them. Nothing of the request is
//! written, so the holder keeps the alias and the refused property stays
//! unaliased.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over:
//! which property is claiming the alias (another property of the same asset, the
//! same property of another asset, a property of another model) and the spelling
//! of the alias itself.
//!
//! The wire harness (`router`, `call`, `create_model`, …) lives in
//! `super::asset_lifecycle`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::asset_lifecycle::{
    call, create_asset, create_model, error_code, property_id, router,
};

/// `UpdateAssetProperty` on `(asset, property)` with `body`.
async fn update_property(
    router: &MultiServiceRouter,
    asset: &str,
    property: &str,
    body: Value,
) -> (u16, Value) {
    call(
        router,
        "PUT",
        &format!("/assets/{asset}/properties/{property}"),
        Some(body),
    )
    .await
}

/// The properties of `asset_id` as `DescribeAsset` reports them.
async fn properties_of(router: &MultiServiceRouter, asset_id: &str) -> Value {
    let (status, body) = call(router, "GET", &format!("/assets/{asset_id}"), None).await;
    assert_eq!(status, 200, "DescribeAsset({asset_id}): got {status} {body}");
    body["assetProperties"].clone()
}

/// The sentence a claim on a held alias is refused with, written out here rather
/// than taken from the service: the alias asked for, and the NAME and ID of the
/// property the request is updating.
fn refusal(alias: &str, property_name: &str, property_id: &str) -> String {
    format!(
        "Given alias {alias} for property {property_name} with ID {property_id} already in use \
         by another property or data stream"
    )
}

/// Two measurement properties, so one asset can hold the alias and the other claim
/// it.
fn two_measurements() -> Value {
    json!([
        {"name": "Level", "dataType": "DOUBLE", "type": {"measurement": {}}},
        {"name": "Flow", "dataType": "DOUBLE", "type": {"measurement": {}}},
    ])
}

#[tokio::test]
async fn claiming_a_held_alias_names_the_property_being_updated() {
    let router = router();
    let model_id = create_model(&router, "Tank", two_measurements()).await;
    let other_model_id = create_model(&router, "Pipe", two_measurements()).await;
    let holder_asset = create_asset(&router, "Tank-1", &model_id).await;
    let second_asset = create_asset(&router, "Tank-2", &model_id).await;
    let other_model_asset = create_asset(&router, "Pipe-1", &other_model_id).await;

    let held = properties_of(&router, &holder_asset).await;
    let holder_property = property_id(&held, "Level");

    // Rows differ along the alias being claimed, so the variable part of the
    // sentence is pinned over more than one spelling.
    let aliases = ["/sim2real/tank-1/level", "/plant/2/shared/stream"];
    for (at, alias) in aliases.iter().enumerate() {
        // A fresh holder property per row: the first row's alias stays bound to
        // `Level`, so the second row binds its alias to `Flow` instead.
        let holder = if at == 0 {
            holder_property.clone()
        } else {
            property_id(&held, "Flow")
        };
        let (status, bound) =
            update_property(&router, &holder_asset, &holder, json!({"propertyAlias": alias})).await;
        assert_eq!(status, 200, "binding {alias}: got {status} {bound}");

        // (case, the asset claiming it, the name of the property claiming it)
        let contenders: [(&str, &str, &str); 3] = [
            ("another property of the holding asset", &holder_asset, "Flow"),
            ("the same property of another asset", &second_asset, "Level"),
            ("a property of another model", &other_model_asset, "Level"),
        ];
        for (case, asset, property_name) in contenders {
            let properties = properties_of(&router, asset).await;
            let claimant = property_id(&properties, property_name);
            if asset == holder_asset && claimant == holder {
                // Re-binding its own alias is not a conflict, so it is no row.
                continue;
            }
            let (status, body) =
                update_property(&router, asset, &claimant, json!({"propertyAlias": alias})).await;
            let case = format!("{case} claiming {alias}");
            assert_eq!(status, 409, "case {case:?}: got {status} {body}");
            assert_eq!(
                error_code(&body),
                "ConflictingOperationException",
                "case {case:?}: expected the modelled conflict, got {body}"
            );
            assert_eq!(
                body["message"],
                Value::String(refusal(alias, property_name, &claimant)),
                "case {case:?}: expected the sentence over the updated property, got {body}"
            );

            // The refusal wrote nothing: the claimant is still unaliased.
            let after = properties_of(&router, asset).await;
            let claimant_now = after
                .as_array()
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .find(|property| property["id"] == Value::String(claimant.clone()))
                .unwrap_or_else(|| panic!("case {case:?}: the property vanished, got {after}"));
            assert!(
                claimant_now.get("alias").is_none_or(Value::is_null),
                "case {case:?}: a refused claim leaves the property unaliased, got {claimant_now}"
            );
        }
    }
}

#[tokio::test]
async fn a_refused_claim_leaves_the_alias_with_its_holder() {
    let router = router();
    let model_id = create_model(&router, "Vessel", two_measurements()).await;
    let asset_id = create_asset(&router, "Vessel-1", &model_id).await;
    let properties = properties_of(&router, &asset_id).await;
    let level = property_id(&properties, "Level");
    let flow = property_id(&properties, "Flow");
    let alias = "/sim2real/vessel-1/level";

    // The alias is held by an asset property; a second property of the same asset
    // claims it and is refused over its own name and id.
    let (status, bound) =
        update_property(&router, &asset_id, &level, json!({"propertyAlias": alias})).await;
    assert_eq!(status, 200, "binding the alias: got {status} {bound}");

    let (status, body) =
        update_property(&router, &asset_id, &flow, json!({"propertyAlias": alias})).await;
    assert_eq!(status, 409, "claiming a held alias: got {status} {body}");
    assert_eq!(
        body["message"],
        Value::String(refusal(alias, "Flow", &flow)),
        "expected the sentence over the updated property, got {body}"
    );

    // The holder kept it: the alias still addresses the property that bound it.
    let (status, latest) = call(
        &router,
        "GET",
        &format!("/properties/latest?propertyAlias={alias}"),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "the holder must keep the alias, got {status} {latest}"
    );
}
