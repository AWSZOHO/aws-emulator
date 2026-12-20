// SPDX-License-Identifier: CC0-1.0

//! How mgn WORDS a `ResourceNotFoundException` about the remote-source-action family, end
//! to end over HTTP.
//!
//! The rule under test: a refusal names the resource KIND with the one spelling
//! Application Migration Service uses for it — for this family the kind written out in
//! words, `Remote source action` and `Remote source action job`, never the modelled shape
//! name — and carries that same spelling in the `resourceType` member and in the
//! sentence's noun phrase; the source action's own refusal also states the ACCOUNT the
//! lookup was served for, which is the request's `accountID` when it names one and the
//! account it is signed for otherwise.
//!
//! The rows span the class the rule generalises over: both operations that address a
//! source action by id (`UpdateRemoteSourceAction`, `DeleteRemoteSourceAction`), both ways
//! an id comes to name nothing (never minted, and deleted earlier in the same run), both
//! ways the served account is decided (signed-for, and named by `accountID`), and the
//! sibling kind of the same family (`ListRemoteSourceActionInvocations`' job id).
//!
//! The harness (`Mgn`, `error_code`, the account constants) is the one
//! `application_lifecycle.rs` defines.

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn, EMULATOR_ACCOUNT, OTHER_ACCOUNT};
use crate::remote_source_action_parameter_prefix::MANAGED_PREFIX;

/// How this service spells the source-action kind wherever a refusal names it.
const ACTION_KIND: &str = "Remote source action";

/// How it spells the source-action-job kind, likewise.
const JOB_KIND: &str = "Remote source action job";

/// `CreateRemoteSourceAction` for `account`, answering the minted
/// `remoteSourceActionID`.
async fn create_action(mgn: &Mgn, case: &str, name: &str, account: &str) -> String {
    let (status, created) = mgn
        .call(
            "CreateRemoteSourceAction",
            &json!({
                "name": name,
                "ssmParameterName": format!("{MANAGED_PREFIX}mgn-inventory"),
                "accountID": account,
            }),
        )
        .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateRemoteSourceAction expected 201, got {status} with {created:?}"
    );
    created["remoteSourceActionID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no remoteSourceActionID in {created:?}"))
        .to_string()
}

/// `DeleteRemoteSourceAction` for `account`, asserting the 204 that removes the record.
async fn delete_action(mgn: &Mgn, case: &str, action_id: &str, account: &str) {
    let (status, answer) = mgn
        .call(
            "DeleteRemoteSourceAction",
            &json!({"remoteSourceActionID": action_id, "accountID": account}),
        )
        .await;
    assert_eq!(
        status, 204,
        "case {case:?}: DeleteRemoteSourceAction expected 204, got {status} with {answer:?}"
    );
}

/// Assert the whole refusal payload: the status, the shape the body and the header name
/// it, the reported kind, the reported id and the sentence.
fn assert_not_found(
    case: &str,
    status: u16,
    error_type: Option<&str>,
    body: &Value,
    kind: &str,
    requested_id: &str,
    expected_message: &str,
) {
    assert_eq!(
        (status, error_code(body)),
        (404, "ResourceNotFoundException"),
        "case {case:?}: expected 404 ResourceNotFoundException, got {status} with {body:?}"
    );
    assert_eq!(
        error_type,
        Some("ResourceNotFoundException"),
        "case {case:?}: the answer names the error shape in x-amzn-errortype, got {error_type:?}"
    );
    assert_eq!(
        body["resourceType"].as_str(),
        Some(kind),
        "case {case:?}: expected resourceType {kind:?}, got {:?}",
        body["resourceType"]
    );
    assert_eq!(
        body["resourceId"].as_str(),
        Some(requested_id),
        "case {case:?}: the refusal reports the requested id, got {:?}",
        body["resourceId"]
    );
    assert_eq!(
        body["message"].as_str(),
        Some(expected_message),
        "case {case:?}: expected message {expected_message:?}, got {:?}",
        body["message"]
    );
}

/// Every refusal about a source action names the kind in words and the account the lookup
/// was served for, on both operations that address one by id.
#[tokio::test]
async fn a_source_action_refusal_names_the_kind_in_words_and_the_served_account() {
    let mgn = Mgn::new();
    mgn.initialize().await;
    // The other account is onboarded straight into the store: `InitializeService` only
    // onboards the account its caller is signed for, so a cross-account row has no call
    // that reaches it.
    assert!(
        mgn.store().lock().initialize_account(OTHER_ACCOUNT),
        "the second account must be onboarded for the cross-account rows"
    );

    // An id deleted earlier in this run, for each account the request may be served for.
    let own_deleted = create_action(&mgn, "own deleted", "own-action", EMULATOR_ACCOUNT).await;
    delete_action(&mgn, "own deleted", &own_deleted, EMULATOR_ACCOUNT).await;
    let other_deleted =
        create_action(&mgn, "other deleted", "other-action", OTHER_ACCOUNT).await;
    delete_action(&mgn, "other deleted", &other_deleted, OTHER_ACCOUNT).await;

    // (case, the id the request names, the account it is served for, whether `accountID`
    // is on the request). Hand-written ids differ in their body characters inside the
    // modelled `^rsa-[0-9a-zA-Z]{17}$` (length 21..21).
    let rows: Vec<(&str, String, &str, bool)> = vec![
        (
            "an id nothing minted, signed-for account",
            "rsa-00000000000000000".to_string(),
            EMULATOR_ACCOUNT,
            false,
        ),
        (
            "an all-z id, signed-for account",
            "rsa-zzzzzzzzzzzzzzzzz".to_string(),
            EMULATOR_ACCOUNT,
            false,
        ),
        (
            "a mixed-case id, signed-for account",
            "rsa-A1b2C3d4E5f6G7h8I".to_string(),
            EMULATOR_ACCOUNT,
            false,
        ),
        (
            "an id deleted earlier in this run, signed-for account",
            own_deleted.clone(),
            EMULATOR_ACCOUNT,
            false,
        ),
        (
            "the same id, the caller's own account named explicitly",
            own_deleted.clone(),
            EMULATOR_ACCOUNT,
            true,
        ),
        (
            "an id deleted earlier in this run, another account",
            other_deleted.clone(),
            OTHER_ACCOUNT,
            true,
        ),
        (
            "an id nothing minted, another account",
            "rsa-00000000000000001".to_string(),
            OTHER_ACCOUNT,
            true,
        ),
        (
            "the own account's id, looked up in the other account",
            own_deleted.clone(),
            OTHER_ACCOUNT,
            true,
        ),
    ];

    for (case, action_id, account, names_account) in rows {
        for operation in ["UpdateRemoteSourceAction", "DeleteRemoteSourceAction"] {
            let mut request = json!({"remoteSourceActionID": action_id.clone()});
            if names_account {
                request["accountID"] = json!(account);
            }
            let (status, error_type, body) = mgn
                .call_http("POST", &format!("/{operation}"), Some(&request))
                .await;
            let expected =
                format!("{ACTION_KIND} with Id: '{action_id}' was not found in account {account}");
            assert_not_found(
                &format!("{case} on {operation}"),
                status,
                error_type.as_deref(),
                &body,
                ACTION_KIND,
                &action_id,
                &expected,
            );
        }
    }
}

/// A refusal about a source action JOB names that kind in words, in `resourceType` and in
/// the sentence alike.
#[tokio::test]
async fn a_source_action_job_refusal_names_the_kind_in_words() {
    let mgn = Mgn::new();
    mgn.initialize().await;

    // Ids differing in their body characters, inside the modelled
    // `^rsajob-[0-9a-zA-Z]{17}$` (length 24..24).
    for job_id in [
        "rsajob-00000000000000000",
        "rsajob-zzzzzzzzzzzzzzzzz",
        "rsajob-A1b2C3d4E5f6G7h8I",
    ] {
        let (status, error_type, body) = mgn
            .call_http(
                "POST",
                "/ListRemoteSourceActionInvocations",
                Some(&json!({"remoteSourceActionJobID": job_id})),
            )
            .await;
        assert_not_found(
            job_id,
            status,
            error_type.as_deref(),
            &body,
            JOB_KIND,
            job_id,
            &format!("{JOB_KIND} with Id: '{job_id}' was not found"),
        );
    }
}
