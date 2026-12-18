// SPDX-License-Identifier: CC0-1.0

//! Deploying configuration data that a CUSTOMER MANAGED KEY seals.
//!
//! RULE: putting a hosted configuration version in service takes a data key drawn from a
//! customer managed key when that version is encrypted with one ("AppConfig uses this ID to
//! encrypt the configuration data using a customer managed key",
//! `smithy_query(query="doc",shape="StartDeploymentRequest",member="KmsKeyIdentifier")`), and
//! the request's own `KmsKeyIdentifier` is the only thing that names a key for it — so
//! `StartDeployment` of a sealed version that names none is refused with the operation's
//! `BadRequestException` (HTTP 400) and leaves no deployment behind, while a version no
//! customer managed key sealed deploys with no key named at all.
//!
//! The tables span what the rule generalises over: which of the forms `KmsKeyIdentifier`
//! admits sealed the version (a key ARN, a bare key id, an alias name), whether the
//! deployment names a key (and whether what it names is a key at all), and WHEN the version
//! was written relative to the profile naming a key — the seal belongs to the version, so a
//! version written before the profile named a key deploys without one and the next version
//! does not.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::appconfig_workflow::{
    create_application, create_environment, create_profile_from, host_version,
    instant_deployment_strategy, json_call, router, Answer,
};

/// The error code every refusal in this suite carries: the class `StartDeployment` models for
/// a request that cannot be served as sent.
const REFUSAL_CODE: &str = "BadRequestException";

/// A key ARN of the shape `KmsKeyIdentifier` admits, naming a key by its full ARN.
const KEY_ARN: &str = "arn:aws:kms:us-east-1:000000000000:key/11111111-2222-3333-4444-555555555555";

/// The same key named by its bare key id.
const KEY_ID: &str = "11111111-2222-3333-4444-555555555555";

/// An alias name, the third form the member admits.
const KEY_ALIAS: &str = "alias/appconfig-configuration";

/// Create an application, an environment and a hosted configuration profile that names
/// `key` as the key its configuration data is encrypted under, answering the three ids.
async fn deployable(
    router: &MultiServiceRouter,
    case: &str,
    key: Option<&str>,
) -> (String, String, String) {
    let application = create_application(router, &format!("app-{case}")).await;
    let environment = create_environment(router, &application, &format!("env-{case}")).await;
    let mut body = json!({"Name": format!("profile-{case}"), "LocationUri": "hosted"});
    if let Some(key) = key {
        body["KmsKeyIdentifier"] = Value::from(key);
    }
    let profile = create_profile_from(router, &application, case, &body)
        .await
        .string("Id")
        .unwrap_or_else(|| panic!("case {case:?}: the created profile carries an Id"));
    (application, environment, profile)
}

/// Ask for a deployment of `version`, naming `key` when the row names one.
async fn start_deployment(
    router: &MultiServiceRouter,
    application: &str,
    environment: &str,
    profile: &str,
    strategy: &str,
    version: &str,
    key: Option<&str>,
) -> Answer {
    let mut body = json!({
        "DeploymentStrategyId": strategy,
        "ConfigurationProfileId": profile,
        "ConfigurationVersion": version,
    });
    if let Some(key) = key {
        body["KmsKeyIdentifier"] = Value::from(key);
    }
    json_call(
        router,
        "POST",
        &format!("/applications/{application}/environments/{environment}/deployments"),
        &body,
    )
    .await
}

/// The deployment numbers the environment holds, which is what tells a refused deployment
/// from one that was recorded.
async fn deployment_numbers(
    router: &MultiServiceRouter,
    application: &str,
    environment: &str,
) -> Vec<i64> {
    let listed = json_call(
        router,
        "GET",
        &format!("/applications/{application}/environments/{environment}/deployments"),
        &Value::Null,
    )
    .await;
    listed.json()["Items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["DeploymentNumber"].as_i64())
                .collect()
        })
        .unwrap_or_default()
}

/// One row of the table: the key the profile sealed its versions under, the key the
/// deployment names, and whether the deployment is served.
struct Row {
    /// What the row is about, named in every assertion.
    case: &'static str,
    /// The key the configuration profile names, so every version written under it is sealed;
    /// `None` for a profile on no customer managed key.
    profile_key: Option<&'static str>,
    /// The `KmsKeyIdentifier` the deployment carries, if any.
    deployment_key: Option<&'static str>,
    /// Whether the deployment is admitted.
    served: bool,
}

#[tokio::test]
async fn a_deployment_of_sealed_configuration_data_is_refused_without_a_key() {
    let rows = [
        Row {
            case: "sealed-by-key-arn-naming-no-key",
            profile_key: Some(KEY_ARN),
            deployment_key: None,
            served: false,
        },
        Row {
            case: "sealed-by-key-arn-naming-the-key",
            profile_key: Some(KEY_ARN),
            deployment_key: Some(KEY_ARN),
            served: true,
        },
        Row {
            case: "sealed-by-key-id-naming-no-key",
            profile_key: Some(KEY_ID),
            deployment_key: None,
            served: false,
        },
        Row {
            case: "sealed-by-alias-naming-no-key",
            profile_key: Some(KEY_ALIAS),
            deployment_key: None,
            served: false,
        },
        Row {
            case: "sealed-by-alias-naming-the-alias",
            profile_key: Some(KEY_ALIAS),
            deployment_key: Some(KEY_ALIAS),
            served: true,
        },
        // A value the member's length admits that names no key at all: blank is how this
        // service reads "no key named" wherever a key identifier is read.
        Row {
            case: "sealed-naming-a-blank-key",
            profile_key: Some(KEY_ARN),
            deployment_key: Some("   "),
            served: false,
        },
        // Configuration data no customer managed key sealed takes no key to deploy.
        Row {
            case: "unsealed-naming-no-key",
            profile_key: None,
            deployment_key: None,
            served: true,
        },
        Row {
            case: "unsealed-naming-a-key",
            profile_key: None,
            deployment_key: Some(KEY_ARN),
            served: true,
        },
    ];

    let router = router();
    let strategy = instant_deployment_strategy(&router, "sealed-configuration-strategy").await;
    for row in &rows {
        let case = row.case;
        let (application, environment, profile) = deployable(&router, case, row.profile_key).await;
        host_version(
            &router,
            &application,
            &profile,
            case,
            br#"{"limit":25}"#,
            None,
        )
        .await;

        let answer = start_deployment(
            &router,
            &application,
            &environment,
            &profile,
            &strategy,
            "1",
            row.deployment_key,
        )
        .await;
        let numbers = deployment_numbers(&router, &application, &environment).await;

        if row.served {
            assert_eq!(
                answer.status,
                201,
                "case {case:?}: the deployment must be accepted, got {} / {}",
                answer.status,
                String::from_utf8_lossy(&answer.body)
            );
            assert_eq!(
                answer.json()["DeploymentNumber"].as_i64(),
                Some(1),
                "case {case:?}: expected deployment number 1, got {}",
                answer.json()
            );
            assert_eq!(
                numbers,
                vec![1],
                "case {case:?}: the accepted deployment must be listed, got {numbers:?}"
            );
            continue;
        }

        assert_eq!(
            answer.status,
            400,
            "case {case:?}: the deployment must be refused, got {} / {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        );
        assert_eq!(
            answer.error_code(),
            REFUSAL_CODE,
            "case {case:?}: expected {REFUSAL_CODE}, got {}",
            answer.error_code()
        );
        assert_eq!(
            answer.string("Message").as_deref(),
            Some(expected_message()),
            "case {case:?}: expected {:?}, got {:?}",
            expected_message(),
            answer.string("Message")
        );
        assert!(
            numbers.is_empty(),
            "case {case:?}: the refused deployment must leave none behind, got {numbers:?}"
        );
    }
}

/// The sentence the refusal carries, which is fixed text: it states the member the request
/// must carry and the condition that makes it required, and substitutes nothing from the
/// request or from state.
fn expected_message() -> &'static str {
    "KmsKeyIdentifier required when deploying a hosted configuration version that is \
     encrypted with a customer managed key (CMK)"
}

/// The seal belongs to the VERSION: a version written while its profile named no key is not
/// encrypted with a customer managed key, so it deploys with no key named even after the
/// profile is re-pointed at one — and the version written after that is refused without one.
#[tokio::test]
async fn only_the_versions_written_under_a_key_need_one_to_deploy() {
    let case = "key-added-after-the-first-version";
    let router = router();
    let strategy = instant_deployment_strategy(&router, "sealed-configuration-late-key").await;
    let (application, environment, profile) = deployable(&router, case, None).await;
    host_version(
        &router,
        &application,
        &profile,
        case,
        br#"{"limit":25}"#,
        None,
    )
    .await;

    let patched = json_call(
        &router,
        "PATCH",
        &format!("/applications/{application}/configurationprofiles/{profile}"),
        &json!({"KmsKeyIdentifier": KEY_ARN}),
    )
    .await;
    assert_eq!(
        patched.status,
        200,
        "case {case:?}: naming a key on the profile must succeed, got {} / {}",
        patched.status,
        String::from_utf8_lossy(&patched.body)
    );
    host_version(
        &router,
        &application,
        &profile,
        case,
        br#"{"limit":50}"#,
        None,
    )
    .await;

    // The version written BEFORE the key was named carries no seal, so it deploys as it
    // always did. Each version is deployed into an environment of its own, so neither
    // deployment waits on the other.
    let unsealed = start_deployment(
        &router,
        &application,
        &environment,
        &profile,
        &strategy,
        "1",
        None,
    )
    .await;
    assert_eq!(
        unsealed.status,
        201,
        "case {case:?}: the version written before the key must deploy without one, got {} / {}",
        unsealed.status,
        String::from_utf8_lossy(&unsealed.body)
    );

    let other_environment = create_environment(&router, &application, "env-late-key-second").await;
    let sealed = start_deployment(
        &router,
        &application,
        &other_environment,
        &profile,
        &strategy,
        "2",
        None,
    )
    .await;
    assert_eq!(
        sealed.status,
        400,
        "case {case:?}: the version written under the key must be refused without one, got {} / {}",
        sealed.status,
        String::from_utf8_lossy(&sealed.body)
    );
    assert_eq!(
        sealed.string("Message").as_deref(),
        Some(expected_message()),
        "case {case:?}: expected {:?}, got {:?}",
        expected_message(),
        sealed.string("Message")
    );
    let numbers = deployment_numbers(&router, &application, &other_environment).await;
    assert!(
        numbers.is_empty(),
        "case {case:?}: the refused deployment must leave none behind, got {numbers:?}"
    );

    // Naming the key serves it, which is what makes the refusal above about the key and not
    // about the version.
    let named = start_deployment(
        &router,
        &application,
        &other_environment,
        &profile,
        &strategy,
        "2",
        Some(KEY_ARN),
    )
    .await;
    assert_eq!(
        named.status,
        201,
        "case {case:?}: the same deployment naming the key must be accepted, got {} / {}",
        named.status,
        String::from_utf8_lossy(&named.body)
    );
    assert_eq!(
        named.json()["KmsKeyArn"].as_str(),
        Some(KEY_ARN),
        "case {case:?}: the deployment must report the key it named, got {}",
        named.json()
    );
}
