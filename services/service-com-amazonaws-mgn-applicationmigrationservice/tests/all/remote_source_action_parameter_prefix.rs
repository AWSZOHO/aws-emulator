// SPDX-License-Identifier: CC0-1.0

//! The reserved Parameter Store name prefix a remote source action's script must live
//! under, end to end over HTTP: `CreateRemoteSourceAction` and
//! `UpdateRemoteSourceAction`.
//!
//! The rule under test: a write that points a remote source action at a Systems Manager
//! parameter whose name is not under the prefix the service manages is refused with the
//! modelled 400 `ValidationException` — `reason` `FIELD_VALIDATION_FAILED`, a `fieldList`
//! entry naming `ssmParameterName`, and the sentence that echoes the submitted name — and
//! writes nothing; a name under that prefix is served.
//!
//! The harness (`Mgn`, `error_code`, the account constant) is the one
//! `application_lifecycle.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn};

/// The name prefix a parameter the service manages carries, as Application Migration
/// Service refuses every other name with. Spelled out here rather than read from the
/// crate, so the test states the contract instead of restating the implementation.
pub(crate) const MANAGED_PREFIX: &str = "ManagedByAWSApplicationMigrationService-";

/// The sentence such a refusal carries, and the `fieldList` entry that goes with it.
fn expected_refusal(parameter_name: &str) -> (String, Value) {
    (
        format!(
            "Invalid SSM parameter name '{parameter_name}'. The SSM parameter of a remote \
             source action must have a name that starts with '{MANAGED_PREFIX}'"
        ),
        json!([{
            "name": "ssmParameterName",
            "message": format!("must start with '{MANAGED_PREFIX}'"),
        }]),
    )
}

/// Parameter names NO remote source action may point at: a plain name, a name carrying the
/// prefix somewhere other than at the start, the prefix in another case, the prefix with
/// its trailing separator missing, a name that is a leading slice of the prefix, and a
/// name at the member's modelled maximum length.
///
/// Every row satisfies the member's own modelled constraints
/// (`smithy_query(query="operation",operation="CreateRemoteSourceAction")`:
/// `SsmParameterStoreParameterName` len 1..1011, pattern `^([A-Za-z0-9_\.-])+$`), so each
/// one reaches the service rather than the request boundary.
fn unmanaged_names() -> Vec<(&'static str, String)> {
    vec![
        ("a plain name", "inventory-script".to_string()),
        ("one character", "a".to_string()),
        (
            "the prefix, but not at the start",
            format!("team-{MANAGED_PREFIX}inventory"),
        ),
        (
            "the prefix in another case",
            MANAGED_PREFIX.to_lowercase(),
        ),
        (
            "the prefix without its separator",
            MANAGED_PREFIX.trim_end_matches('-').to_string(),
        ),
        (
            "a leading slice of the prefix",
            MANAGED_PREFIX[..10].to_string(),
        ),
        ("the modelled maximum length", "p".repeat(1011)),
    ]
}

/// Parameter names a remote source action MAY point at: the bare prefix, the prefix with
/// each character class the member's pattern allows, and the prefix filled out to the
/// member's modelled maximum length.
fn managed_names() -> Vec<(&'static str, String)> {
    vec![
        ("the bare prefix", MANAGED_PREFIX.to_string()),
        (
            "the prefix and a name",
            format!("{MANAGED_PREFIX}collect-inventory"),
        ),
        (
            "the prefix and every allowed character class",
            format!("{MANAGED_PREFIX}patch.level_check-4"),
        ),
        (
            "the prefix at the modelled maximum length",
            format!("{MANAGED_PREFIX}{}", "p".repeat(1011 - MANAGED_PREFIX.len())),
        ),
    ]
}

/// A create naming a parameter outside the managed prefix is the modelled
/// `ValidationException` and leaves no action behind.
#[tokio::test]
async fn a_create_outside_the_managed_prefix_is_refused_and_stores_nothing() {
    for (case, parameter_name) in unmanaged_names() {
        let mgn = Mgn::new();
        mgn.initialize().await;

        let (status, answer) = mgn
            .call(
                "CreateRemoteSourceAction",
                &json!({
                    "name": "collect-inventory",
                    "ssmParameterName": parameter_name,
                    "timeoutSeconds": 120,
                    "tags": {"env": "prod"},
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&answer)),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {answer:?}"
        );
        let (message, field_list) = expected_refusal(&parameter_name);
        assert_eq!(
            answer["message"].as_str(),
            Some(message.as_str()),
            "case {case:?}: the refusal states the rule and echoes the submitted name, got {:?}",
            answer["message"]
        );
        assert_eq!(
            answer["reason"].as_str(),
            Some("FIELD_VALIDATION_FAILED"),
            "case {case:?}: the refusal is a field validation, got {:?}",
            answer["reason"]
        );
        assert_eq!(
            answer["fieldList"], field_list,
            "case {case:?}: the fieldList names the member at fault, got {:?}",
            answer["fieldList"]
        );

        let (status, listed) = mgn.call("ListRemoteSourceActions", &json!({})).await;
        assert_eq!(
            (status, listed["items"].as_array().map(Vec::len)),
            (200, Some(0)),
            "case {case:?}: a refused create must store nothing, got {status} with {listed:?}"
        );
    }
}

/// A create naming a parameter under the managed prefix is served, echoes the name and is
/// listable by the id it minted.
#[tokio::test]
async fn a_create_under_the_managed_prefix_is_served() {
    for (case, parameter_name) in managed_names() {
        let mgn = Mgn::new();
        mgn.initialize().await;

        let (status, created) = mgn
            .call(
                "CreateRemoteSourceAction",
                &json!({
                    "name": "collect-inventory",
                    "ssmParameterName": parameter_name,
                    "timeoutSeconds": 120,
                    "tags": {"env": "prod"},
                }),
            )
            .await;
        assert_eq!(
            status, 201,
            "case {case:?}: expected 201, got {status} with {created:?}"
        );
        assert_eq!(
            created["ssmParameterName"].as_str(),
            Some(parameter_name.as_str()),
            "case {case:?}: the created action carries the name the request named, got {:?}",
            created["ssmParameterName"]
        );

        let id = created["remoteSourceActionID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no remoteSourceActionID in {created:?}"))
            .to_string();
        let (status, listed) = mgn
            .call(
                "ListRemoteSourceActions",
                &json!({"filters": {"remoteSourceActionIDs": [id]}}),
            )
            .await;
        assert_eq!(
            (status, listed["items"].as_array().map(Vec::as_slice)),
            (200, Some([created.clone()].as_slice())),
            "case {case:?}: the listing must report the created action by its id, got {status} \
             with {listed:?}"
        );
    }
}

/// The same judgement on an update: re-pointing an action at a parameter outside the
/// managed prefix is refused and leaves the stored parameter name as it was, while a name
/// under the prefix is stored and reported.
#[tokio::test]
async fn an_update_is_held_to_the_managed_prefix_too() {
    let original = format!("{MANAGED_PREFIX}collect-inventory");

    for (case, parameter_name) in unmanaged_names() {
        let mgn = Mgn::new();
        mgn.initialize().await;
        let (_, created) = mgn
            .call(
                "CreateRemoteSourceAction",
                &json!({"name": "collect-inventory", "ssmParameterName": original}),
            )
            .await;
        let id = created["remoteSourceActionID"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no remoteSourceActionID in {created:?}"))
            .to_string();

        let (status, answer) = mgn
            .call(
                "UpdateRemoteSourceAction",
                &json!({
                    "remoteSourceActionID": id,
                    "ssmParameterName": parameter_name,
                }),
            )
            .await;
        assert_eq!(
            (status, error_code(&answer)),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {status} with {answer:?}"
        );
        let (message, field_list) = expected_refusal(&parameter_name);
        assert_eq!(
            (answer["message"].as_str(), answer["fieldList"].clone()),
            (Some(message.as_str()), field_list),
            "case {case:?}: the refusal is worded as the create's is, got {answer:?}"
        );

        let (_, listed) = mgn.call("ListRemoteSourceActions", &json!({})).await;
        assert_eq!(
            listed["items"]
                .as_array()
                .and_then(|items| items.first())
                .map(|item| item["ssmParameterName"].clone()),
            Some(json!(original)),
            "case {case:?}: a refused update must leave the stored parameter name, got {listed:?}"
        );

        // A name under the prefix is accepted on the same action.
        let accepted = format!("{MANAGED_PREFIX}second-script");
        let (status, updated) = mgn
            .call(
                "UpdateRemoteSourceAction",
                &json!({"remoteSourceActionID": id, "ssmParameterName": accepted}),
            )
            .await;
        assert_eq!(
            (status, updated["ssmParameterName"].as_str()),
            (200, Some(accepted.as_str())),
            "case {case:?}: an update under the prefix must be served, got {status} with \
             {updated:?}"
        );
    }
}
