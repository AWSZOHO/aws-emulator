// SPDX-License-Identifier: CC0-1.0

//! The customer managed key a `AWS::AppConfig::ConfigurationProfile` declared through Cloud
//! Control API names, and the ARN the resource reports for it.
//!
//! RULE: a property the owning service COMPUTES is computed by that service for a resource
//! created through this API too — a configuration profile's `KmsKeyArn` is the ARN of what its
//! `KmsKeyIdentifier` names ("the identifier can be an KMS key ID, alias, or the Amazon Resource
//! Name (ARN) of the key ID or alias":
//! `smithy_query(query="doc",shape="CreateConfigurationProfileRequest",member="KmsKeyIdentifier")`),
//! resolved when the identifier is written and reported by AWS AppConfig's own read of the
//! profile, and absent for a profile that named no key.
//!
//! The rows differ along the FORM the identifier takes — each of the three the member admits,
//! with both ARN forms apart — and along whether the profile was created under that identifier
//! or re-pointed at it by an update, because the ARN follows the identifier the profile now
//! names.

use serde_json::{json, Value};

use super::emulator::{text, Emulator, SIGNING_REGION};

/// One key the rows name, as a client would: a key id, an alias, and the ARN of each.
///
/// The ARN of a key this emulator's account holds is
/// `arn:aws:kms:<region>:<account>:key/<id>`, and the ARN of an alias
/// `arn:aws:kms:<region>:<account>:alias/<name>` — the account being the one the emulator
/// presents ([`engine::emulator_account_id`]).
fn key_arn(resource: &str) -> String {
    format!(
        "arn:aws:kms:{SIGNING_REGION}:{}:{resource}",
        engine::emulator_account_id()
    )
}

/// The profile every row declares, under the key `identifier` where it names one.
fn desired(application: &str, name: &str, identifier: Option<&str>) -> Value {
    let mut model = json!({
        "ApplicationId": application,
        "Name": name,
        "LocationUri": "hosted",
    });
    if let Some(identifier) = identifier {
        model["KmsKeyIdentifier"] = json!(identifier);
    }
    model
}

/// What AWS AppConfig's own read of the profile reports for the pair: `(KmsKeyIdentifier,
/// KmsKeyArn)`, each as an empty string where the document carries no such member.
fn reported(model: &Value) -> (String, String) {
    (text(model, "KmsKeyIdentifier"), text(model, "KmsKeyArn"))
}

#[tokio::test]
async fn a_profiles_key_arn_is_the_arn_of_what_its_identifier_names() {
    let emulator = Emulator::with_appconfig();
    let application = emulator
        .provision(
            "AWS::AppConfig::Application",
            &json!({ "Name": "cc-profile-keys" }),
        )
        .await;

    let rows: [(&str, Option<&str>, String); 5] = [
        (
            "a bare key id",
            Some("1234abcd-12ab-34cd-56ef-1234567890ab"),
            key_arn("key/1234abcd-12ab-34cd-56ef-1234567890ab"),
        ),
        (
            "an alias",
            Some("alias/app-config"),
            key_arn("alias/app-config"),
        ),
        (
            "the key's own ARN",
            Some("arn:aws:kms:us-west-2:111122223333:key/0e8dc9f1-1234-4a9b-9a1f-6a7b8c9d0e1f"),
            "arn:aws:kms:us-west-2:111122223333:key/0e8dc9f1-1234-4a9b-9a1f-6a7b8c9d0e1f"
                .to_string(),
        ),
        (
            "the alias's own ARN",
            Some("arn:aws:kms:us-west-2:111122223333:alias/app-config"),
            "arn:aws:kms:us-west-2:111122223333:alias/app-config".to_string(),
        ),
        ("no key at all", None, String::new()),
    ];

    for (index, (case, identifier, expected_arn)) in rows.iter().enumerate() {
        let name = format!("cc-profile-keys-{index}");
        let created = desired(&application, &name, *identifier);
        let handle = emulator
            .provision("AWS::AppConfig::ConfigurationProfile", &created)
            .await;
        let (_, profile_id) = handle
            .split_once('|')
            .unwrap_or_else(|| panic!("case {case:?}: expected two joined ids, got {handle:?}"));

        // The OWNING service's own read of the profile: the pair is real state of that
        // service, not a value this one made up for its answer.
        let held = emulator
            .appconfig_ok(
                "GET",
                &format!("/applications/{application}/configurationprofiles/{profile_id}"),
                None,
            )
            .await;
        assert_eq!(
            reported(&held),
            (
                identifier.unwrap_or_default().to_string(),
                expected_arn.clone()
            ),
            "case {case:?}: expected AWS AppConfig to report the ARN of what the identifier \
             names, got {held:?}"
        );
        // ...and this service's model of the resource carries the identifier the create
        // declared: the ARN is the owning service's to report, since the schema declares it
        // read-only.
        let model = emulator
            .properties("AWS::AppConfig::ConfigurationProfile", &handle)
            .await;
        assert_eq!(
            text(&model, "KmsKeyIdentifier"),
            identifier.unwrap_or_default(),
            "case {case:?}: expected the resource model to carry the identifier the create \
             declared, got {model:?}"
        );
    }
}

#[tokio::test]
async fn re_pointing_a_profile_at_another_key_reports_that_keys_arn() {
    let emulator = Emulator::with_appconfig();
    let application = emulator
        .provision(
            "AWS::AppConfig::Application",
            &json!({ "Name": "cc-profile-repointed" }),
        )
        .await;
    let handle = emulator
        .provision(
            "AWS::AppConfig::ConfigurationProfile",
            &desired(&application, "cc-profile-repointed", Some("alias/first")),
        )
        .await;
    let (_, profile_id) = handle
        .split_once('|')
        .expect("the profile's identifier joins the two ids of its schema");

    // The update states the key the profile is to name from now on, so the ARN it reports is
    // that key's — the identifier decides the ARN at every write of it, not only the first.
    emulator
        .update_and_settle(
            "AWS::AppConfig::ConfigurationProfile",
            &handle,
            &json!([{
                "op": "replace",
                "path": "/KmsKeyIdentifier",
                "value": "alias/second",
            }]),
        )
        .await;
    let held = emulator
        .appconfig_ok(
            "GET",
            &format!("/applications/{application}/configurationprofiles/{profile_id}"),
            None,
        )
        .await;
    assert_eq!(
        reported(&held),
        ("alias/second".to_string(), key_arn("alias/second")),
        "expected the re-pointed profile to report the ARN of the key it now names, got {held:?}"
    );
}
