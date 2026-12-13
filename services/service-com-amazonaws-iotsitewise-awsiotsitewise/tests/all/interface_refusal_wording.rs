// SPDX-License-Identifier: CC0-1.0

//! The refusals the interface surface of the asset-model API answers with,
//! driven over HTTP through the same `MultiServiceRouter` the emulator boots
//! with, so every assertion is about the wire behaviour a real client sees.
//!
//! The rules these suites pin:
//!
//! * `ListInterfaceRelationships` enumerates the asset models ONE INTERFACE
//!   asset model was applied to, so an asset model of any other type cannot be
//!   the interface it names: such a request is the modelled
//!   `InvalidRequestException`, in the one wording the type rule is stated in,
//!   rather than a page — an empty page would report an ordinary model as an
//!   interface applied nowhere;
//! * a request that would leave an asset model not implementing every property
//!   of the interface it applies is refused in the one wording that whole-model
//!   rule is stated in, whose only variable parts are the two identifiers the
//!   request carried — the rule is about the MODEL, so no property is named;
//! * no asset is created from an asset model of the `INTERFACE` type, refused in
//!   the one wording that type rule is stated in, which names no model.
//!
//! Each refusal is checked to have related and created NOTHING: the pair still
//! reads back as not enforced, the model reports no interface and no property
//! the refused call would have created.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::asset_lifecycle::{call, error_code, router};
use super::asset_model_interface_relationship::{
    create_model, describe_model, id_of, model_with, property, relationship_uri,
};

/// The one wording this service states the interface TYPE rule in: only an asset
/// model of the `INTERFACE` type can stand on the interface side of a
/// relationship. A rule about the type names no model, so the text is fixed.
const TYPE_REQUIRED: &str = "Interface model must be type Interface";

/// The one wording this service refuses an asset created from an `INTERFACE`
/// asset model with: fixed text, trailing period included.
const ASSET_FROM_INTERFACE: &str = "Creating Asset from Interface type AssetModel is not allowed.";

/// The one wording this service states that an asset model does not implement
/// every property of an interface in. Its only variable parts are the two
/// identifiers the REQUEST carried, in the order the sentence states them.
///
/// Spelled out here rather than reached from the crate, so the handler and this
/// suite cannot agree on one wrong sentence.
fn properties_required(asset_model: &str, interface_asset_model: &str) -> String {
    format!(
        "Enforced AssetModel must implement all properties in the Interface, \
         assetModelId : {asset_model}, interfaceAssetModelId : {interface_asset_model}"
    )
}

/// `ListInterfaceRelationships`'s route for the `CustomID` label `interface`.
fn list_uri(interface: &str) -> String {
    format!("/interface/{interface}/asset-models")
}

/// Apply the interface asset model `interface` to the asset model `asset_model`,
/// pairing the properties both declare by name.
async fn apply_by_name(router: &MultiServiceRouter, case: &str, asset_model: &str, interface: &str) {
    let (status, applied) = call(
        router,
        "PUT",
        &relationship_uri(asset_model, interface),
        Some(json!({"propertyMappingConfiguration": {"matchByPropertyName": true}})),
    )
    .await;
    assert_eq!(
        status, 202,
        "case {case}: applying {interface} to {asset_model} got {status} {applied}"
    );
}

/// Create an asset from the asset model `label` names, as `(status, body)`.
async fn create_asset_from(router: &MultiServiceRouter, name: &str, label: &str) -> (u16, Value) {
    call(
        router,
        "POST",
        "/assets",
        Some(json!({ "assetName": name, "assetModelId": label })),
    )
    .await
}

#[tokio::test]
async fn listing_the_applications_of_a_model_that_is_no_interface_is_refused() {
    let case = "the list's interface type rule";
    let router = router();
    // Rows span every `AssetModelType` value that is not `INTERFACE` — from
    // `smithy_query(query="shape", shape="AssetModelType")`, which declares
    // ASSET_MODEL, COMPONENT_MODEL and INTERFACE — plus a model created with no
    // type at all (an `ASSET_MODEL`), each addressed in both `CustomID` forms.
    let component = model_with(
        &router,
        case,
        "Component",
        "COMPONENT_MODEL",
        &["Temperature"],
    )
    .await;
    let plain = model_with(&router, case, "Plain", "ASSET_MODEL", &["Temperature"]).await;
    let defaulted = create_model(
        &router,
        case,
        json!({
            "assetModelName": "Defaulted",
            "assetModelExternalId": "wording.defaulted",
            "assetModelProperties": [property("Temperature")],
        }),
    )
    .await;
    let applied_interface =
        model_with(&router, case, "Applied", "INTERFACE", &["Temperature"]).await;
    let unused_interface = model_with(&router, case, "Unused", "INTERFACE", &["Pressure"]).await;

    // `plain` now stands on the ASSET-MODEL side of a relationship: taking part
    // in one is not being an interface, so it is still refused below.
    apply_by_name(&router, case, &plain, &applied_interface).await;

    let refused: [(&str, String); 4] = [
        ("a component model", component.clone()),
        (
            "an ordinary asset model that carries an application",
            plain.clone(),
        ),
        ("a model created without a type", defaulted.clone()),
        (
            "the externalId label of a model that is no interface",
            "externalId:wording.defaulted".to_string(),
        ),
    ];
    for (row, label) in refused {
        let (status, body) = call(&router, "GET", &list_uri(&label), None).await;
        assert_eq!(
            status, 400,
            "case {row:?}: expected HTTP 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidRequestException",
            "case {row:?}: expected InvalidRequestException, got {:?} in {body}",
            error_code(&body)
        );
        assert_eq!(
            body["message"].as_str(),
            Some(TYPE_REQUIRED),
            "case {row:?}: unexpected message in {body}"
        );
        assert_eq!(
            body["interfaceRelationshipSummaries"],
            Value::Null,
            "case {row:?}: a refusal carries no page, got {body}"
        );
    }

    // An INTERFACE model is listed either way: with an application and without
    // one, so the refusal above is about the TYPE and not about emptiness.
    let listed: [(&str, String, usize); 2] = [
        ("an interface applied to one model", applied_interface, 1),
        ("an interface applied to nothing", unused_interface, 0),
    ];
    for (row, label, expected) in listed {
        let (status, body) = call(&router, "GET", &list_uri(&label), None).await;
        assert_eq!(
            status, 200,
            "case {row:?}: expected HTTP 200, got {status} {body}"
        );
        let summaries = body["interfaceRelationshipSummaries"]
            .as_array()
            .unwrap_or_else(|| panic!("case {row:?}: no interfaceRelationshipSummaries in {body}"));
        assert_eq!(
            summaries.len(),
            expected,
            "case {row:?}: expected {expected} summaries, got {body}"
        );
    }
}

/// One row of the unmapped-property table: a `PutAssetModelInterfaceRelationship`
/// whose configuration leaves at least one interface property mapped to no
/// property of the model it is applied to.
#[derive(Debug)]
struct Unmapped {
    name: &'static str,
    /// The properties the INTERFACE asset model declares.
    interface_properties: &'static [&'static str],
    /// The properties the applied-to asset model declares.
    model_properties: &'static [&'static str],
    match_by_property_name: bool,
    create_missing_property: bool,
    /// `(interface property name, applied-to property name)` pairs the request
    /// overrides the mapping with.
    overrides: &'static [(&'static str, &'static str)],
    /// Address both models by the `externalId:` form rather than by their ids,
    /// so the sentence's variable parts are read off the REQUEST.
    by_external_id: bool,
}

/// The table: every shape of request that leaves the model not implementing the
/// whole interface — one property short, several short, short only after the
/// overrides are applied, and short because the property to create would
/// duplicate a name the model already declares.
const UNMAPPED: &[Unmapped] = &[
    Unmapped {
        name: "one property neither overridden, matched nor created",
        interface_properties: &["Temperature"],
        model_properties: &["Temperature"],
        match_by_property_name: false,
        create_missing_property: false,
        overrides: &[],
        by_external_id: false,
    },
    Unmapped {
        name: "every property of a three-property interface left unmapped",
        interface_properties: &["Temperature", "Pressure", "Vibration"],
        model_properties: &["Temperature", "Pressure", "Vibration"],
        match_by_property_name: false,
        create_missing_property: false,
        overrides: &[],
        by_external_id: false,
    },
    Unmapped {
        name: "one property left over once the overrides are applied",
        interface_properties: &["Temperature", "Pressure"],
        model_properties: &["Temperature", "Pressure"],
        match_by_property_name: false,
        create_missing_property: false,
        overrides: &[("Temperature", "Temperature")],
        by_external_id: false,
    },
    Unmapped {
        name: "a property whose creation would duplicate a name the model declares",
        interface_properties: &["Temperature"],
        model_properties: &["Temperature"],
        match_by_property_name: false,
        create_missing_property: true,
        overrides: &[],
        by_external_id: false,
    },
    Unmapped {
        name: "both models addressed by their external ids",
        interface_properties: &["Pressure"],
        model_properties: &["Serial"],
        match_by_property_name: false,
        create_missing_property: false,
        overrides: &[],
        by_external_id: true,
    },
];

#[tokio::test]
async fn an_application_that_leaves_a_property_unmapped_states_the_whole_model_rule() {
    for row in UNMAPPED {
        let case = row.name;
        let router = router();
        let interface = create_model(
            &router,
            case,
            json!({
                "assetModelName": "InterfaceModel",
                "assetModelType": "INTERFACE",
                "assetModelExternalId": "wording.interface",
                "assetModelProperties": row
                    .interface_properties
                    .iter()
                    .map(|name| property(name))
                    .collect::<Vec<Value>>(),
            }),
        )
        .await;
        let asset_model = create_model(
            &router,
            case,
            json!({
                "assetModelName": "AppliedTo",
                "assetModelExternalId": "wording.applied",
                "assetModelProperties": row
                    .model_properties
                    .iter()
                    .map(|name| property(name))
                    .collect::<Vec<Value>>(),
            }),
        )
        .await;

        let interface_properties = describe_model(&router, case, &interface).await
            ["assetModelProperties"]
            .clone();
        let model_properties = describe_model(&router, case, &asset_model).await
            ["assetModelProperties"]
            .clone();
        let overrides: Vec<Value> = row
            .overrides
            .iter()
            .map(|(interface_property, model_property)| {
                json!({
                    "interfaceAssetModelPropertyId":
                        id_of(&interface_properties, case, interface_property),
                    "assetModelPropertyId": id_of(&model_properties, case, model_property),
                })
            })
            .collect();

        // The labels the REQUEST carries: the sentence's two variable parts are
        // read off them, whichever `CustomID` form the caller used.
        let (asset_model_label, interface_label) = if row.by_external_id {
            (
                "externalId:wording.applied".to_string(),
                "externalId:wording.interface".to_string(),
            )
        } else {
            (asset_model.clone(), interface.clone())
        };

        let (status, body) = call(
            &router,
            "PUT",
            &relationship_uri(&asset_model_label, &interface_label),
            Some(json!({
                "propertyMappingConfiguration": {
                    "matchByPropertyName": row.match_by_property_name,
                    "createMissingProperty": row.create_missing_property,
                    "overrides": overrides,
                }
            })),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "InvalidRequestException",
            "case {case:?}: expected InvalidRequestException, got {:?} in {body}",
            error_code(&body)
        );
        assert_eq!(
            body["message"].as_str(),
            Some(properties_required(&asset_model_label, &interface_label).as_str()),
            "case {case:?}: unexpected message in {body}"
        );

        // The refused call related nothing and created nothing: the pair reads
        // back as not enforced, the model reports no interface, and its property
        // list is the one it was created with.
        let (status, read) = call(
            &router,
            "GET",
            &relationship_uri(&asset_model, &interface),
            None,
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: a refused application relates nothing, got {status} {read}"
        );
        let described = describe_model(&router, case, &asset_model).await;
        assert_eq!(
            described["interfaceDetails"],
            Value::Null,
            "case {case:?}: a refused application is not reported, got {described}"
        );
        assert_eq!(
            described["assetModelProperties"]
                .as_array()
                .map(Vec::len)
                .unwrap_or_default(),
            row.model_properties.len(),
            "case {case:?}: a refused application creates no property, got {described}"
        );
    }
}

#[tokio::test]
async fn no_asset_is_created_from_an_interface_asset_model() {
    let case = "the create's interface type rule";
    let router = router();
    let interface = create_model(
        &router,
        case,
        json!({
            "assetModelName": "InterfaceModel",
            "assetModelType": "INTERFACE",
            "assetModelExternalId": "wording.create.interface",
            "assetModelProperties": [property("Temperature")],
        }),
    )
    .await;
    let plain = model_with(&router, case, "Plain", "ASSET_MODEL", &["Temperature"]).await;
    let component = model_with(
        &router,
        case,
        "Component",
        "COMPONENT_MODEL",
        &["Temperature"],
    )
    .await;

    // Rows: the interface addressed by its id and by its external id, before and
    // after it has been applied to a model — an interface is never instantiated,
    // whatever it is applied to and however the request names it.
    for step in ["before the application", "after the application"] {
        if step == "after the application" {
            apply_by_name(&router, case, &plain, &interface).await;
        }
        for (row, label) in [
            ("by id", interface.clone()),
            (
                "by external id",
                "externalId:wording.create.interface".to_string(),
            ),
        ] {
            let (status, body) = create_asset_from(&router, "FromInterface", &label).await;
            assert_eq!(
                status, 400,
                "case {case}/{step}/{row}: expected HTTP 400, got {status} {body}"
            );
            assert_eq!(
                error_code(&body),
                "InvalidRequestException",
                "case {case}/{step}/{row}: expected InvalidRequestException, got {:?} in {body}",
                error_code(&body)
            );
            assert_eq!(
                body["message"].as_str(),
                Some(ASSET_FROM_INTERFACE),
                "case {case}/{step}/{row}: unexpected message in {body}"
            );
        }
    }

    // The refusal is about the INTERFACE type: an ordinary asset model is still
    // instantiated, and the type that is refused for its own reason does not
    // borrow the interface sentence.
    let (status, created) = create_asset_from(&router, "FromPlain", &plain).await;
    assert_eq!(
        status, 202,
        "case {case}: an ordinary asset model is instantiated, got {status} {created}"
    );
    let (status, refused) = create_asset_from(&router, "FromComponent", &component).await;
    assert_eq!(
        status, 400,
        "case {case}: a component model is refused, got {status} {refused}"
    );
    assert_ne!(
        refused["message"].as_str(),
        Some(ASSET_FROM_INTERFACE),
        "case {case}: the interface sentence states the INTERFACE rule only, got {refused}"
    );
}
