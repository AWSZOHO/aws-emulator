// SPDX-License-Identifier: CC0-1.0

//! Which extensions a deployment's `DynamicExtensionParameters` may name, end to end.
//!
//! RULE: the values that member carries are "passed to associated extensions with
//! `PRE_START_DEPLOYMENT` actions"
//! (`smithy_query(query="doc",shape="StartDeploymentRequest",member="DynamicExtensionParameters")`),
//! so a key naming an extension that is not one of those — one bound at another action
//! point, one associated to nothing, or a spelling this account holds no extension for —
//! names nothing the deployment could hand it to and the call is refused as a bad request
//! (HTTP 400), with nothing deployed. The refusal names that extension by its ID, whichever
//! of its spellings the key used.
//!
//! The table over the rule itself — every spelling of a key, and every reason a named
//! extension is not one the point would reach — is a unit test of the gate
//! (`state::extension_actions`); this suite is the WIRE half: the status, the code, the
//! message and the fact that a refused start leaves the environment with no deployment at
//! all.

use serde_json::{json, Value};

use crate::appconfig_workflow::{
    create_application, create_environment, create_profile, host_version,
    instant_deployment_strategy, json_call, router,
};

/// The action point a dynamic extension parameter's value is passed at.
const PRE_START_DEPLOYMENT: &str = "PRE_START_DEPLOYMENT";

/// An action point of the same model that is NOT the one those values are passed at.
const ON_DEPLOYMENT_COMPLETE: &str = "ON_DEPLOYMENT_COMPLETE";

/// A start whose dynamic parameters name an extension the action point would not reach is
/// refused, names that extension by its id, and deploys nothing.
#[tokio::test]
async fn a_dynamic_parameter_naming_an_unreached_extension_refuses_the_start() {
    let router = router();
    let application = create_application(&router, "dynamic-parameters").await;
    let profile = create_profile(&router, &application, "config").await;
    host_version(
        &router,
        &application,
        &profile,
        "dynamic-parameters",
        br#"{"flag": true}"#,
        None,
    )
    .await;
    let strategy = instant_deployment_strategy(&router, "dynamic-parameters").await;

    // One extension bound at ANOTHER action point and associated to the profile, and one
    // bound at the right point and associated to nothing: the two ways an extension a key
    // names is not one this deployment would hand a value to.
    let bound_elsewhere = extension(&router, "bound-elsewhere", ON_DEPLOYMENT_COMPLETE).await;
    let unassociated = extension(&router, "associated-to-nothing", PRE_START_DEPLOYMENT).await;
    associate(&router, &bound_elsewhere, &application, &profile).await;

    // (case, the key's extension half, the extension the message must name)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "an extension associated at another action point, named by its name",
            "bound-elsewhere".to_string(),
            bound_elsewhere.clone(),
        ),
        (
            "the same extension, named by its id",
            bound_elsewhere.clone(),
            bound_elsewhere.clone(),
        ),
        (
            "an extension associated to nothing",
            "associated-to-nothing".to_string(),
            unassociated,
        ),
        (
            "a spelling this account holds no extension for",
            "no-such-extension".to_string(),
            "no-such-extension".to_string(),
        ),
    ];

    for (index, (case, named, expected_extension)) in rows.iter().enumerate() {
        // Each row deploys into an environment of its own, so a refusal is never the
        // environment being busy with another row's deployment.
        let environment = create_environment(&router, &application, &format!("env-{index}")).await;
        let answer = json_call(
            &router,
            "POST",
            &format!("/applications/{application}/environments/{environment}/deployments"),
            &json!({
                "DeploymentStrategyId": strategy,
                "ConfigurationProfileId": profile,
                "ConfigurationVersion": "1",
                "DynamicExtensionParameters": { format!("{named}#limit"): "99" },
            }),
        )
        .await;
        assert_eq!(
            answer.status,
            400,
            "case {case:?}: expected the modelled refusal's 400, got {} / {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            answer.error_code(),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {:?}",
            answer.error_code()
        );
        let expected = format!(
            "The extension {expected_extension} is not associated with action \
             {PRE_START_DEPLOYMENT}"
        );
        let actual = answer
            .string("Message")
            .unwrap_or_else(|| panic!("case {case:?}: no message in {}", answer.json()));
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the message {expected:?}, got {actual:?}"
        );

        // Nothing was deployed: the refusal happens before the deployment is created, so
        // the environment still holds none.
        let listed = json_call(
            &router,
            "GET",
            &format!("/applications/{application}/environments/{environment}/deployments"),
            &Value::Null,
        )
        .await;
        assert_eq!(
            listed.json().get("Items"),
            Some(&json!([])),
            "case {case:?}: a refused start must deploy nothing, got {}",
            listed.json()
        );
    }
}

/// A start whose dynamic parameters name an extension the action point DOES reach — one
/// associated to a resource this deployment runs on and bound at `PRE_START_DEPLOYMENT` —
/// is not refused by this gate.
#[tokio::test]
async fn a_dynamic_parameter_naming_a_bound_extension_is_not_refused_here() {
    let router = router();
    let application = create_application(&router, "dynamic-parameters-served").await;
    let environment = create_environment(&router, &application, "prod").await;
    let profile = create_profile(&router, &application, "config").await;
    host_version(
        &router,
        &application,
        &profile,
        "dynamic-parameters-served",
        br#"{"flag": true}"#,
        None,
    )
    .await;
    let strategy = instant_deployment_strategy(&router, "dynamic-parameters-served").await;
    let bound = extension(&router, "bound-at-the-point", PRE_START_DEPLOYMENT).await;
    associate(&router, &bound, &application, &profile).await;

    let answer = json_call(
        &router,
        "POST",
        &format!("/applications/{application}/environments/{environment}/deployments"),
        &json!({
            "DeploymentStrategyId": strategy,
            "ConfigurationProfileId": profile,
            "ConfigurationVersion": "1",
            "DynamicExtensionParameters": { format!("{bound}#limit"): "99" },
        }),
    )
    .await;
    let said = answer.string("Message").unwrap_or_default();
    assert!(
        !said.contains("is not associated with action"),
        "an extension bound at the point must not be refused by the gate, got {} / {said:?}",
        answer.status
    );
}

/// An extension binding one action at `action_point` and declaring the parameter a dynamic
/// value is supplied for. Answers its minted id.
///
/// The action's `Uri` names a queue of this account: an action point whose target cannot be
/// reached is not what these rows are about, so the row that is SERVED past the gate asserts
/// only that the gate did not refuse it.
async fn extension(
    router: &smithy_server_runtime::MultiServiceRouter,
    name: &str,
    action_point: &str,
) -> String {
    let created = json_call(
        router,
        "POST",
        "/extensions",
        &json!({
            "Name": name,
            "Actions": {
                action_point: [{
                    "Name": format!("{name}-action"),
                    "Uri": "arn:aws:sqs:us-east-1:000000000000:dynamic-parameters",
                }],
            },
            "Parameters": { "limit": { "Required": false, "Dynamic": true } },
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {name:?}: CreateExtension must answer 201, got {} / {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
    created
        .string("Id")
        .unwrap_or_else(|| panic!("case {name:?}: CreateExtension answered no Id"))
}

/// Associate `extension` to one application's configuration profile, which is one of the
/// three resources a deployment's workflow runs on.
async fn associate(
    router: &smithy_server_runtime::MultiServiceRouter,
    extension: &str,
    application: &str,
    profile: &str,
) {
    let created = json_call(
        router,
        "POST",
        "/extensionassociations",
        &json!({
            "ExtensionIdentifier": extension,
            "ResourceIdentifier": engine::emulator_arn(
                "appconfig",
                "us-east-1",
                &format!("application/{application}/configurationprofile/{profile}"),
            ),
        }),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "case {extension:?}: CreateExtensionAssociation must answer 201, got {} / {}",
        created.status,
        String::from_utf8_lossy(&created.body)
    );
}
