// SPDX-License-Identifier: CC0-1.0

//! An AWS AppConfig configuration profile's customer managed key, through Cloud Control API.
//!
//! RULE: a property this API writes into the owning service's own record is written as that
//! service writes it, so the resource reads back the same through either API. A configuration
//! profile's `KmsKeyIdentifier` is such a property: AWS AppConfig resolves the ARN of what the
//! identifier NAMES when the identifier is written and reports it as the profile's
//! `KmsKeyArn`, so a profile created or updated here reports the ARN of the key it names, and
//! one that names no key reports none.
//!
//! The ARN of each form the identifier admits is the ARN OF THE THING IT NAMES: an identifier
//! already an ARN is reported as given, `alias/<name>` as that alias's own ARN, and a bare key
//! id as the key ARN of the Region the request was signed for and the account this emulator
//! presents.
//!
//! The versions under such a profile are the other half of the same rule: a version's own key
//! is the data key AWS AppConfig DREW for it, which this path draws none of — that is a call
//! to the key service — so a version written here reports no key whether or not its profile
//! names one, rather than a key nothing drew.
//!
//! Rows differ along what the rule generalises over: which form the identifier takes (a bare
//! key id, an alias, a key ARN), whether the key arrives on a create or on an update, whether
//! it is re-pointed or removed, and whether the profile a version is written under names one.
//! The control is the profile naming no key, which reports no ARN.

use serde_json::{json, Value};

use super::emulator::{text, Emulator, SIGNING_REGION, STATUS_SUCCESS};

/// The `TypeName` of the profile these cases create.
const PROFILE: &str = "AWS::AppConfig::ConfigurationProfile";

/// The `TypeName` of a version under one of those profiles.
const HOSTED_VERSION: &str = "AWS::AppConfig::HostedConfigurationVersion";

/// The `TypeName` of the application they are under.
const APPLICATION: &str = "AWS::AppConfig::Application";

/// The `LocationUri` of a profile whose configuration AppConfig itself hosts, which is where a
/// hosted configuration version lives.
const HOSTED: &str = "hosted";

/// The ARN of a key named by `resource`, in the Region the requests here are signed for and
/// under the account this emulator presents.
fn key_arn(resource: &str) -> String {
    ::engine::emulator_arn("kms", SIGNING_REGION, resource)
}

/// The application every case here creates its profiles under.
async fn application(emulator: &Emulator, name: &str) -> String {
    emulator
        .provision(APPLICATION, &json!({ "Name": name }))
        .await
}

/// A profile of `application_id` named `name`, carrying `identifier` as its key when the case
/// names one, and the identifier Cloud Control API reports for it.
async fn profile(
    emulator: &Emulator,
    application_id: &str,
    name: &str,
    identifier: Option<&str>,
) -> String {
    let mut model = json!({
        "ApplicationId": application_id,
        "Name": name,
        "LocationUri": HOSTED,
    });
    if let Some(key) = identifier {
        model["KmsKeyIdentifier"] = json!(key);
    }
    emulator.provision(PROFILE, &model).await
}

/// What the OWNING service reports for the profile the model `reported` describes: the record
/// Cloud Control API wrote, read back through AWS AppConfig's own `GetConfigurationProfile`.
async fn held_profile(emulator: &Emulator, reported: &Value) -> Value {
    let application_id = text(reported, "ApplicationId");
    let profile_id = text(reported, "ConfigurationProfileId");
    emulator
        .appconfig_ok(
            "GET",
            &format!("/applications/{application_id}/configurationprofiles/{profile_id}"),
            None,
        )
        .await
}

#[tokio::test]
async fn a_profile_reports_the_arn_of_the_key_its_model_names() {
    let emulator = Emulator::with_appconfig();
    let application_id = application(&emulator, "keys").await;

    // Every form the identifier admits, with the ARN of what that form NAMES.
    let key_id = "1234abcd-12ab-34cd-56ef-1234567890ab";
    let as_arn = key_arn("key/abcd1234-1111-2222-3333-444455556666");
    let rows: Vec<(&str, String, String)> = vec![
        (
            "a bare key id",
            key_id.to_string(),
            key_arn(&format!("key/{key_id}")),
        ),
        (
            "an alias",
            "alias/app-config".to_string(),
            key_arn("alias/app-config"),
        ),
        ("a key ARN", as_arn.clone(), as_arn.clone()),
    ];

    for (row, (case, identifier, expected)) in rows.iter().enumerate() {
        let name = format!("profile-{row}");
        let created = profile(&emulator, &application_id, &name, Some(identifier)).await;
        let reported = emulator.properties(PROFILE, &created).await;
        let held = held_profile(&emulator, &reported).await;
        assert_eq!(
            text(&held, "KmsKeyIdentifier"),
            *identifier,
            "case {case:?}: the owning service must hold the identifier the model named, got \
             {held:?}"
        );
        assert_eq!(
            text(&held, "KmsKeyArn"),
            *expected,
            "case {case:?}: expected the ARN of what {identifier:?} names, got {held:?}"
        );
    }

    // The control: a profile naming no key reports no ARN, so the rows above report one
    // because of the key they named.
    let unkeyed = profile(&emulator, &application_id, "profile-unkeyed", None).await;
    let reported = emulator.properties(PROFILE, &unkeyed).await;
    let held = held_profile(&emulator, &reported).await;
    assert!(
        held.get("KmsKeyArn").is_none(),
        "case \"a profile naming no key\": expected no KmsKeyArn at all, got {held:?}"
    );

    // And the ARN follows the identifier it is the ARN of: re-pointed at another key, the
    // profile reports that key's ARN, and with the key removed it reports none.
    emulator
        .update_and_settle(
            PROFILE,
            &unkeyed,
            &json!([{ "op": "add", "path": "/KmsKeyIdentifier", "value": key_id }]),
        )
        .await;
    let held = held_profile(&emulator, &reported).await;
    assert_eq!(
        text(&held, "KmsKeyArn"),
        key_arn(&format!("key/{key_id}")),
        "case \"a key added by an update\": expected the ARN of the key now named, got {held:?}"
    );

    emulator
        .update_and_settle(
            PROFILE,
            &unkeyed,
            &json!([{ "op": "remove", "path": "/KmsKeyIdentifier" }]),
        )
        .await;
    let held = held_profile(&emulator, &reported).await;
    assert!(
        held.get("KmsKeyArn").is_none(),
        "case \"the key removed by an update\": expected no KmsKeyArn at all, got {held:?}"
    );
}

/// The version the owning service holds under `profile_id`, through AWS AppConfig's own
/// `ListHostedConfigurationVersions`.
async fn held_versions(emulator: &Emulator, application_id: &str, profile_id: &str) -> Value {
    emulator
        .appconfig_ok(
            "GET",
            &format!(
                "/applications/{application_id}/configurationprofiles/{profile_id}\
                 /hostedconfigurationversions"
            ),
            None,
        )
        .await
}

/// A version of `profile_id` holding `content`, written through Cloud Control API, and the
/// `ProgressEvent` that write terminated with.
async fn version(
    emulator: &Emulator,
    application_id: &str,
    profile_id: &str,
    content: &str,
) -> Value {
    let accepted = emulator
        .create_ok(
            HOSTED_VERSION,
            &json!({
                "ApplicationId": application_id,
                "ConfigurationProfileId": profile_id,
                "Content": content,
                "ContentType": "application/json",
            }),
            None,
        )
        .await;
    emulator.terminal(&text(&accepted, "RequestToken")).await
}

#[tokio::test]
async fn a_hosted_version_reports_the_key_a_data_key_was_drawn_from() {
    let emulator = Emulator::with_appconfig();
    let application_id = application(&emulator, "versions").await;

    // A version written here is held as it was written: drawing the data key its profile's
    // key would encrypt it under is a call to the key service this path makes none of, so the
    // version reports no key rather than one nothing drew — whether or not its profile names
    // one. Both rows are asserted through the OWNING service's own read, which is where such a
    // key would be reported.
    let rows: Vec<(&str, Option<&str>)> = vec![
        (
            "a version of a profile that names a customer managed key",
            Some("alias/app-config"),
        ),
        ("a version of a profile that names no key", None),
    ];

    for (row, (case, identifier)) in rows.iter().enumerate() {
        let name = format!("versioned-{row}");
        let created = profile(&emulator, &application_id, &name, *identifier).await;
        let reported = emulator.properties(PROFILE, &created).await;
        let profile_id = text(&reported, "ConfigurationProfileId");

        let written = version(&emulator, &application_id, &profile_id, "{\"flag\":true}").await;
        assert_eq!(
            text(&written, "OperationStatus"),
            STATUS_SUCCESS,
            "case {case:?}: the write must be stored, got {written:?}"
        );

        let listed = held_versions(&emulator, &application_id, &profile_id).await;
        let held = listed["Items"]
            .as_array()
            .and_then(|items| items.first())
            .cloned()
            .unwrap_or(Value::Null);
        assert_eq!(
            held["VersionNumber"],
            json!(1),
            "case {case:?}: the owning service must report the version this create wrote, got \
             {listed:?}"
        );
        assert!(
            held.get("KmsKeyArn").is_none(),
            "case {case:?}: a version no data key was drawn for must report no key, got {held:?}"
        );
    }
}
