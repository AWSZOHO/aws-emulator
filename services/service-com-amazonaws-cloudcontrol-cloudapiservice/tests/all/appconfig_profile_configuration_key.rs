// SPDX-License-Identifier: CC0-1.0

//! The customer managed key an `AWS::AppConfig::ConfigurationProfile` created through Cloud
//! Control API names.
//!
//! RULE: a resource this emulator provisions through another service's records is held by
//! that OWNING service exactly as its own create would have held it, so a profile created
//! here with `KmsKeyIdentifier` carries, in AppConfig's own record, the ARN of the thing that
//! identifier names — the identifier itself where it already is an ARN, the alias's own ARN
//! for `alias/<name>`, and the key ARN of the request's Region and this emulator's account
//! for a bare key id — and a profile naming no key carries none. AppConfig's own
//! `GetConfigurationProfile` is what the rule is read through: a record Cloud Control
//! reported as created exists only if the owning service serves it. The model THIS API
//! reports for the same profile carries that computed ARN too, because the type's schema
//! declares `KmsKeyArn` read-only and a read-only property is part of the model every read
//! reports.
//!
//! The rows differ along the FORM the identifier takes — the three the member admits ("the
//! identifier can be an KMS key ID, alias, or the Amazon Resource Name (ARN) of the key ID or
//! alias", `smithy_query(query="doc",shape="CreateConfigurationProfileRequest",
//! member="KmsKeyIdentifier")`) and an alias ARN beside a key ARN — plus the contrast row that
//! names no key at all, and along whether the pair was settled by the create or by a later
//! patch.
//!
//! Every call goes through the shared wire harness `emulator` owns, the same front door a
//! client uses.

use serde_json::{json, Value};

use super::emulator::{text, Emulator, SIGNING_REGION, STATUS_SUCCESS};

/// The ARN namespace of the key service, which every key ARN names.
const KMS_NAMESPACE: &str = "kms";

/// Where a hosted configuration lives, which every profile below declares because a profile
/// cannot be created without a location.
const HOSTED_LOCATION: &str = "hosted";

/// The type whose profiles these cases provision.
const PROFILE: &str = "AWS::AppConfig::ConfigurationProfile";

/// The type whose versions the hosted-store case writes.
const HOSTED_VERSION: &str = "AWS::AppConfig::HostedConfigurationVersion";

/// The ARN of a key or alias this emulator presents in `region`, built from the resource
/// portion an identifier of that form names.
fn key_service_arn(region: &str, resource: &str) -> String {
    ::engine::emulator_arn(KMS_NAMESPACE, region, resource)
}

/// The halves of a profile's compound primary identifier.
fn ids(identifier: &str) -> (&str, &str) {
    identifier
        .split_once('|')
        .unwrap_or_else(|| panic!("expected an application and a profile id, got {identifier:?}"))
}

/// RULE: the key ARN AppConfig holds for a profile Cloud Control API created is the ARN of
/// what the model's `KmsKeyIdentifier` named, in every form that member admits.
#[tokio::test]
async fn a_profile_created_here_carries_the_arn_of_the_key_its_model_named() {
    let emulator = Emulator::with_appconfig();
    let application = emulator
        .provision(
            "AWS::AppConfig::Application",
            &json!({ "Name": "cc-profile-key-host" }),
        )
        .await;

    // Rows: the identifier the model names the key by, and the ARN AppConfig must report for
    // it. `None` is the contrast case — a profile resting on an AWS owned key, which has no
    // customer managed key to report.
    let key_arn = key_service_arn(
        SIGNING_REGION,
        "key/2f1c4a90-9ad4-4c0e-8b2e-1f2c3d4e5f60",
    );
    let alias_arn = key_service_arn(SIGNING_REGION, "alias/cc-profile-key");
    let rows: Vec<(&str, Option<String>, Option<String>)> = vec![
        ("no key named at all", None, None),
        (
            "a bare key id",
            Some("2f1c4a90-9ad4-4c0e-8b2e-1f2c3d4e5f60".to_string()),
            Some(key_arn.clone()),
        ),
        (
            "an alias",
            Some("alias/cc-profile-key".to_string()),
            Some(alias_arn.clone()),
        ),
        (
            "a key ARN",
            Some(key_arn.clone()),
            Some(key_arn.clone()),
        ),
        (
            "an alias ARN",
            Some(alias_arn.clone()),
            Some(alias_arn.clone()),
        ),
    ];

    for (index, (case, identifier, expected)) in rows.iter().enumerate() {
        let mut desired = json!({
            "ApplicationId": application.clone(),
            "Name": format!("cc-profile-key-{index}"),
            "LocationUri": HOSTED_LOCATION,
        });
        if let Some(identifier) = identifier {
            desired["KmsKeyIdentifier"] = json!(identifier);
        }

        let reported = emulator
            .provision("AWS::AppConfig::ConfigurationProfile", &desired)
            .await;
        let (held_application, profile) = reported.split_once('|').unwrap_or_else(|| {
            panic!("case {case:?}: expected an application|profile identifier, got {reported:?}")
        });

        // The owning service's OWN read is what the rule is about: the record Cloud Control
        // reported as created is the one AppConfig serves.
        let held = emulator
            .appconfig_ok(
                "GET",
                &format!("/applications/{held_application}/configurationprofiles/{profile}"),
                None,
            )
            .await;
        assert_eq!(
            held["KmsKeyIdentifier"].as_str(),
            identifier.as_deref(),
            "case {case:?}: expected AppConfig to hold the identifier {identifier:?}, got {held:?}"
        );
        assert_eq!(
            held["KmsKeyArn"].as_str(),
            expected.as_deref(),
            "case {case:?}: expected AppConfig to report the key ARN {expected:?}, got {:?}",
            held["KmsKeyArn"]
        );

        // And the model THIS API reports carries the same pair: `KmsKeyArn` is a read-only
        // property of the type, so every read of the resource reports it.
        let model = emulator
            .properties("AWS::AppConfig::ConfigurationProfile", &reported)
            .await;
        assert_eq!(
            model.get("KmsKeyIdentifier").and_then(Value::as_str),
            identifier.as_deref(),
            "case {case:?}: expected the reported model to carry the identifier \
             {identifier:?}, got {model:?}"
        );
        assert_eq!(
            model.get("KmsKeyArn").and_then(Value::as_str),
            expected.as_deref(),
            "case {case:?}: expected the reported model to carry the key ARN {expected:?}, got \
             {model:?}"
        );
    }
}

/// RULE: that ARN is the record's, not the answer of one call — a second read of the same
/// profile reports the same ARN, and a profile created through AppConfig's OWN API with the
/// same identifier reports the same one, so neither path invents a value of its own.
#[tokio::test]
async fn both_creation_paths_report_one_key_arn_for_one_identifier() {
    let emulator = Emulator::with_appconfig();
    let application = emulator
        .provision(
            "AWS::AppConfig::Application",
            &json!({ "Name": "cc-profile-key-agreement" }),
        )
        .await;
    let identifier = "alias/cc-profile-key-agreement";

    let reported = emulator
        .provision(
            "AWS::AppConfig::ConfigurationProfile",
            &json!({
                "ApplicationId": application.clone(),
                "Name": "cc-profile-through-cloud-control",
                "LocationUri": HOSTED_LOCATION,
                "KmsKeyIdentifier": identifier,
            }),
        )
        .await;
    let (held_application, profile) = reported
        .split_once('|')
        .unwrap_or_else(|| panic!("expected an application|profile identifier, got {reported:?}"));
    let path = format!("/applications/{held_application}/configurationprofiles/{profile}");
    let first = emulator.appconfig_ok("GET", &path, None).await;
    let second = emulator.appconfig_ok("GET", &path, None).await;
    assert_eq!(
        text(&first, "KmsKeyArn"),
        text(&second, "KmsKeyArn"),
        "expected two reads of one profile to report one key ARN, got {first:?} then {second:?}"
    );

    // The same identifier, through the owning service's own create.
    let native: Value = emulator
        .appconfig_ok(
            "POST",
            &format!("/applications/{held_application}/configurationprofiles"),
            Some(&json!({
                "Name": "cc-profile-through-appconfig",
                "LocationUri": HOSTED_LOCATION,
                "KmsKeyIdentifier": identifier,
            })),
        )
        .await;
    assert_eq!(
        text(&native, "KmsKeyArn"),
        text(&first, "KmsKeyArn"),
        "expected both creation paths to report one key ARN for {identifier:?}, got {native:?} \
         against {first:?}"
    );
    assert_eq!(
        text(&first, "KmsKeyArn"),
        key_service_arn(SIGNING_REGION, "alias/cc-profile-key-agreement"),
        "expected the alias's own ARN, got {:?}",
        first["KmsKeyArn"]
    );
}

/// RULE, one level on from the create: the ARN follows the identifier the profile NOW names,
/// so a patch that re-points the profile at another key reports that key's ARN and one that
/// leaves it naming no key reports none — in the model this API reports and in AppConfig's own
/// read alike.
#[tokio::test]
async fn a_patched_key_identifier_re_points_the_arn_the_profile_reports() {
    let emulator = Emulator::with_appconfig();
    let application = emulator
        .provision(
            "AWS::AppConfig::Application",
            &json!({ "Name": "cc-key-patched" }),
        )
        .await;
    let provisioned = emulator
        .provision(
            PROFILE,
            &json!({
                "ApplicationId": application.clone(),
                "Name": "cc-profile-patched",
                "LocationUri": HOSTED_LOCATION,
                "KmsKeyIdentifier": "alias/first-key",
            }),
        )
        .await;
    let (application_id, profile_id) = {
        let (left, right) = ids(&provisioned);
        (left.to_string(), right.to_string())
    };

    // The rows differ along what the patch leaves the profile naming: another alias, a bare key
    // id, a key ARN of another Region, and no key at all.
    let rows: Vec<(&str, Value, Option<&str>, Option<String>)> = vec![
        (
            "another alias",
            json!([{ "op": "replace", "path": "/KmsKeyIdentifier", "value": "alias/second-key" }]),
            Some("alias/second-key"),
            Some(key_service_arn(SIGNING_REGION, "alias/second-key")),
        ),
        (
            "a bare key id",
            json!([{
                "op": "replace",
                "path": "/KmsKeyIdentifier",
                "value": "0f4d2b6e-9c31-4a7d-8f55-2b9e7a1c6d38",
            }]),
            Some("0f4d2b6e-9c31-4a7d-8f55-2b9e7a1c6d38"),
            Some(key_service_arn(
                SIGNING_REGION,
                "key/0f4d2b6e-9c31-4a7d-8f55-2b9e7a1c6d38",
            )),
        ),
        (
            "a key ARN of another Region",
            json!([{
                "op": "replace",
                "path": "/KmsKeyIdentifier",
                "value": "arn:aws:kms:ap-south-1:000000000000:key/3e8c5a92-71bd-4c06-9a44-5d2f8e0b7c61",
            }]),
            Some("arn:aws:kms:ap-south-1:000000000000:key/3e8c5a92-71bd-4c06-9a44-5d2f8e0b7c61"),
            Some(
                "arn:aws:kms:ap-south-1:000000000000:key/3e8c5a92-71bd-4c06-9a44-5d2f8e0b7c61"
                    .to_string(),
            ),
        ),
        (
            "no key at all",
            json!([{ "op": "remove", "path": "/KmsKeyIdentifier" }]),
            None,
            None,
        ),
    ];

    for (case, patch, identifier, expected) in rows {
        let settled = emulator
            .update_and_settle(PROFILE, &provisioned, &patch)
            .await;
        assert_eq!(
            text(&settled, "OperationStatus"),
            STATUS_SUCCESS,
            "case {case:?}: expected the patch to be applied, got {settled:?}"
        );
        let model = emulator.properties(PROFILE, &provisioned).await;
        assert_eq!(
            model.get("KmsKeyIdentifier").and_then(Value::as_str),
            identifier,
            "case {case:?}: expected the patched identifier, got {model:?}"
        );
        assert_eq!(
            model
                .get("KmsKeyArn")
                .and_then(Value::as_str)
                .map(str::to_string),
            expected,
            "case {case:?}: expected the ARN to follow the patched identifier, got {model:?}"
        );
        let held = emulator
            .appconfig_ok(
                "GET",
                &format!("/applications/{application_id}/configurationprofiles/{profile_id}"),
                None,
            )
            .await;
        assert_eq!(
            held.get("KmsKeyArn")
                .and_then(Value::as_str)
                .map(str::to_string),
            expected,
            "case {case:?}: expected AWS AppConfig to report the same ARN, got {held:?}"
        );
    }
}

/// RULE, the same one level down: a hosted configuration version this API writes into a profile
/// is held by AWS AppConfig itself, whichever key that profile names — its own read serves the
/// bytes Cloud Control API stored.
#[tokio::test]
async fn a_hosted_version_written_here_is_one_the_owning_service_serves() {
    let emulator = Emulator::with_appconfig();
    let application = emulator
        .provision(
            "AWS::AppConfig::Application",
            &json!({ "Name": "cc-version-host" }),
        )
        .await;

    let rows = [
        ("a profile that names no key", None),
        (
            "a profile that names a customer managed key",
            Some("alias/configuration-data"),
        ),
    ];

    for (index, (case, key)) in rows.into_iter().enumerate() {
        let mut desired = json!({
            "ApplicationId": application.clone(),
            "Name": format!("cc-version-profile-{index}"),
            "LocationUri": HOSTED_LOCATION,
        });
        if let Some(named) = key {
            desired["KmsKeyIdentifier"] = Value::from(named);
        }
        let profile = emulator.provision(PROFILE, &desired).await;
        let profile_id = ids(&profile).1.to_string();

        let content = json!({ "feature": case });
        let version = emulator
            .provision(
                HOSTED_VERSION,
                &json!({
                    "ApplicationId": application.clone(),
                    "ConfigurationProfileId": profile_id.clone(),
                    "Content": content.to_string(),
                    "ContentType": "application/json",
                }),
            )
            .await;
        let number = version
            .rsplit('|')
            .next()
            .unwrap_or_default()
            .to_string();

        // The owning service serves the bytes this API stored, under the version number it
        // reported.
        let served = emulator
            .appconfig_ok(
                "GET",
                &format!(
                    "/applications/{application}/configurationprofiles/{profile_id}\
                     /hostedconfigurationversions/{number}"
                ),
                None,
            )
            .await;
        assert_eq!(
            served, content,
            "case {case:?}: expected AWS AppConfig to serve the content this API stored, got \
             {served:?}"
        );
    }
}
