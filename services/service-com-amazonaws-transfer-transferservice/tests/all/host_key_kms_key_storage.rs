// SPDX-License-Identifier: CC0-1.0

//! Pairing `KmsKey` with a host key's STORAGE, over the whole wire path.
//!
//! RULE under test: `KmsKey` names the KMS key that encrypts the Secrets Manager secret
//! storing a host key's private material, so it is meaningful only where that key's
//! EFFECTIVE `StorageType` — the one the request names, else the one the stored record
//! already holds, else the import default — is `SECRETS_MANAGER`. A host-key write that
//! names `KmsKey` for any other storage is refused with HTTP 400
//! `InvalidRequestException` and the service's fixed text for that condition, and writes
//! nothing; a write whose storage is `SECRETS_MANAGER` is served and stores what it
//! names. Both writes of a host key take the pair
//! (`smithy_query(query="operation",operation="ImportHostKey,UpdateHostKey")`), so both
//! answer this way.
//!
//! The rows span what the rule generalises over: which write is called, whether the
//! request names `StorageType` at all, which value it names, which storage the stored
//! record already had, and which form and length of `KmsKey` ARN travels with it.

use serde_json::{json, Value};

use crate::harness::{generated_host_key, member_of, Answer, Emulator};

/// `HostKeyStorageType`'s whole modelled value set (`smithy_query(query="shape",
/// shape="HostKeyStorageType")` reports `[SERVICE_MANAGED, SECRETS_MANAGER]`).
const STORAGE_SERVICE_MANAGED: &str = "SERVICE_MANAGED";
const STORAGE_SECRETS_MANAGER: &str = "SECRETS_MANAGER";

/// The service's fixed refusal text for `KmsKey` named against storage that keeps no
/// Secrets Manager secret. It interpolates nothing: no server id, no key id, no key ARN
/// and no member path.
const KMS_KEY_NEEDS_SECRETS_MANAGER: &str =
    "KmsKey is only supported for host keys with SECRETS_MANAGER storage type";

/// `KmsKey` values spanning its modelled `len 20..1600` and pattern `^arn:\S+$`
/// (`smithy_query(query="operation",operation="UpdateHostKey")`): a key ARN, an alias
/// ARN, a multi-Region key, the shortest ARN the length bound admits (exactly 20
/// characters) and a long one.
const KMS_KEYS: [&str; 5] = [
    "arn:aws:kms:us-east-1:000000000000:key/00000000-0000-0000-0000-000000000000",
    "arn:aws:kms:us-east-1:000000000000:alias/transfer-host-keys",
    "arn:aws:kms:us-west-2:000000000000:key/mrk-0123456789abcdef0123456789abcdef",
    "arn:aws:kms:::key/kk",
    "arn:aws-us-gov:kms:us-gov-west-1:000000000000:key/11111111-2222-3333-4444-555555555555",
];

/// Import a freshly generated host key and hand back its `HostKeyId`, with the optional
/// members a row wants.
async fn import_ok(
    emulator: &Emulator,
    case: &str,
    server_id: &str,
    storage_type: Option<&str>,
    description: Option<&str>,
) -> String {
    let answer = import(emulator, server_id, storage_type, description, None).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ImportHostKey 200, got {} with body {}",
        answer.status, answer.body
    );
    answer
        .get("HostKeyId")
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a HostKeyId, got {}", answer.body))
        .to_string()
}

/// Send one `ImportHostKey` with freshly generated material and whichever optional
/// members a row names.
async fn import(
    emulator: &Emulator,
    server_id: &str,
    storage_type: Option<&str>,
    description: Option<&str>,
    kms_key: Option<&str>,
) -> Answer {
    let (material, _fingerprint) = generated_host_key();
    let mut request = serde_json::Map::new();
    request.insert("ServerId".to_string(), json!(server_id));
    request.insert("HostKeyBody".to_string(), json!(material));
    if let Some(storage_type) = storage_type {
        request.insert("StorageType".to_string(), json!(storage_type));
    }
    if let Some(description) = description {
        request.insert("Description".to_string(), json!(description));
    }
    if let Some(kms_key) = kms_key {
        request.insert("KmsKey".to_string(), json!(kms_key));
    }
    emulator
        .call("ImportHostKey", Value::Object(request))
        .await
}

/// Send one `UpdateHostKey` carrying whichever optional members a row names.
async fn update(
    emulator: &Emulator,
    server_id: &str,
    host_key_id: &str,
    storage_type: Option<&str>,
    description: Option<&str>,
    kms_key: Option<&str>,
) -> Answer {
    let mut request = serde_json::Map::new();
    request.insert("ServerId".to_string(), json!(server_id));
    request.insert("HostKeyId".to_string(), json!(host_key_id));
    if let Some(storage_type) = storage_type {
        request.insert("StorageType".to_string(), json!(storage_type));
    }
    if let Some(description) = description {
        request.insert("Description".to_string(), json!(description));
    }
    if let Some(kms_key) = kms_key {
        request.insert("KmsKey".to_string(), json!(kms_key));
    }
    emulator
        .call("UpdateHostKey", Value::Object(request))
        .await
}

/// The `DescribedHostKey` a reader reports for a stored key.
async fn described(emulator: &Emulator, case: &str, server_id: &str, host_key_id: &str) -> Value {
    let answer = emulator
        .call(
            "DescribeHostKey",
            json!({"ServerId": server_id, "HostKeyId": host_key_id}),
        )
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected DescribeHostKey 200, got {} with body {}",
        answer.status, answer.body
    );
    answer.get("HostKey").clone()
}

/// Assert one answer is the modelled refusal this rule owes, worded as the service words
/// it.
fn assert_refused(case: &str, answer: &Answer) {
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, "InvalidRequestException"),
        "case {case:?}: expected 400 InvalidRequestException, got {} with body {}",
        answer.status,
        answer.body
    );
    let message = member_of(&answer.body, "Message").as_str().unwrap_or_default();
    assert_eq!(
        message, KMS_KEY_NEEDS_SECRETS_MANAGER,
        "case {case:?}: expected the fixed refusal text, got {message:?}"
    );
}

// ---------------------------------------------------------------------------
// UpdateHostKey: the effective storage decides whether `KmsKey` is accepted
// ---------------------------------------------------------------------------

/// One update row: the storage the stored key was imported with, the `StorageType` the
/// update names (if any), and whether the pair is served.
struct UpdateRow {
    name: &'static str,
    imported_storage: Option<&'static str>,
    sent_storage: Option<&'static str>,
    served: bool,
}

/// RULE: `UpdateHostKey` accepts `KmsKey` exactly when the key's effective storage —
/// the `StorageType` the request names, else the stored one — is `SECRETS_MANAGER`, and
/// otherwise refuses with the fixed text and rewrites nothing.
#[tokio::test]
async fn update_takes_a_kms_key_only_for_secrets_manager_storage() {
    let emulator = Emulator::new();
    let server_id = emulator.create_server(json!({})).await;

    let rows: [UpdateRow; 6] = [
        UpdateRow {
            name: "a service-managed key, the update naming no storage",
            imported_storage: None,
            sent_storage: None,
            served: false,
        },
        UpdateRow {
            name: "a service-managed key, the update naming service-managed again",
            imported_storage: Some(STORAGE_SERVICE_MANAGED),
            sent_storage: Some(STORAGE_SERVICE_MANAGED),
            served: false,
        },
        UpdateRow {
            name: "a secrets-manager key the update moves back to service-managed",
            imported_storage: Some(STORAGE_SECRETS_MANAGER),
            sent_storage: Some(STORAGE_SERVICE_MANAGED),
            served: false,
        },
        UpdateRow {
            name: "a service-managed key the update moves to secrets manager",
            imported_storage: Some(STORAGE_SERVICE_MANAGED),
            sent_storage: Some(STORAGE_SECRETS_MANAGER),
            served: true,
        },
        UpdateRow {
            name: "a secrets-manager key, the update naming no storage",
            imported_storage: Some(STORAGE_SECRETS_MANAGER),
            sent_storage: None,
            served: true,
        },
        UpdateRow {
            name: "a secrets-manager key, the update naming secrets manager again",
            imported_storage: Some(STORAGE_SECRETS_MANAGER),
            sent_storage: Some(STORAGE_SECRETS_MANAGER),
            served: true,
        },
    ];

    // Each row sends a different `KmsKey` form, so the decision cannot depend on which
    // ARN travelled.
    for (row, kms_key) in rows.iter().zip(KMS_KEYS.iter().cycle()) {
        let case = row.name;
        let imported_description = "before the update";
        let host_key_id = import_ok(
            &emulator,
            case,
            &server_id,
            row.imported_storage,
            Some(imported_description),
        )
        .await;
        let before = described(&emulator, case, &server_id, &host_key_id).await;

        let answer = update(
            &emulator,
            &server_id,
            &host_key_id,
            row.sent_storage,
            Some("after the update"),
            Some(kms_key),
        )
        .await;
        let after = described(&emulator, case, &server_id, &host_key_id).await;

        if row.served {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected UpdateHostKey 200, got {} with body {}",
                answer.status, answer.body
            );
            assert_eq!(
                (
                    member_of(&after, "Description").as_str(),
                    member_of(&after, "StorageType").as_str(),
                ),
                (
                    Some("after the update"),
                    Some(row.sent_storage.unwrap_or(STORAGE_SECRETS_MANAGER)),
                ),
                "case {case:?}: expected the served update to land, got {after}"
            );
        } else {
            assert_refused(case, &answer);
            // A refused update writes nothing: the record reads exactly as before.
            assert_eq!(
                after, before,
                "case {case:?}: expected the refused update to leave the record {before}, \
                 got {after}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// ImportHostKey: the same pairing, on the other write of the same resource
// ---------------------------------------------------------------------------

/// RULE: `ImportHostKey` answers the same way — `KmsKey` is accepted only where the
/// storage the import resolves (the `StorageType` it names, else the `SERVICE_MANAGED`
/// default) is `SECRETS_MANAGER` — and a refused import stores no key at all.
#[tokio::test]
async fn import_takes_a_kms_key_only_for_secrets_manager_storage() {
    let emulator = Emulator::new();
    let server_id = emulator.create_server(json!({})).await;

    // The rows differ along the `StorageType` the import names and the `KmsKey` form
    // beside it; `served` is whether the resolved storage keeps a Secrets Manager secret.
    let rows: [(&str, Option<&str>, &str, bool); 4] = [
        ("an import naming no storage at all", None, KMS_KEYS[0], false),
        (
            "an import naming service-managed storage",
            Some(STORAGE_SERVICE_MANAGED),
            KMS_KEYS[1],
            false,
        ),
        (
            "an import naming secrets-manager storage",
            Some(STORAGE_SECRETS_MANAGER),
            KMS_KEYS[2],
            true,
        ),
        (
            "an import naming secrets-manager storage with the shortest key ARN",
            Some(STORAGE_SECRETS_MANAGER),
            KMS_KEYS[3],
            true,
        ),
    ];

    for (case, storage_type, kms_key, served) in rows {
        let listed_before = listed_key_ids(&emulator, case, &server_id).await;
        let answer = import(
            &emulator,
            &server_id,
            storage_type,
            Some("imported with a KmsKey"),
            Some(kms_key),
        )
        .await;
        let listed_after = listed_key_ids(&emulator, case, &server_id).await;

        if served {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected ImportHostKey 200, got {} with body {}",
                answer.status, answer.body
            );
            let host_key_id = answer.get("HostKeyId").as_str().unwrap_or_default().to_string();
            let record = described(&emulator, case, &server_id, &host_key_id).await;
            assert_eq!(
                member_of(&record, "StorageType").as_str(),
                Some(STORAGE_SECRETS_MANAGER),
                "case {case:?}: expected the stored StorageType the import named, got {record}"
            );
        } else {
            assert_refused(case, &answer);
            // A refused import stores no key: the server holds exactly what it held.
            assert_eq!(
                listed_after, listed_before,
                "case {case:?}: expected the refused import to store no key, got \
                 {listed_after:?} where the server held {listed_before:?}"
            );
        }
    }
}

/// The `HostKeyId`s one server holds, as `ListHostKeys` reports them.
async fn listed_key_ids(emulator: &Emulator, case: &str, server_id: &str) -> Vec<String> {
    let answer = emulator
        .call("ListHostKeys", json!({"ServerId": server_id}))
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ListHostKeys 200, got {} with body {}",
        answer.status, answer.body
    );
    answer
        .get("HostKeys")
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| member_of(entry, "HostKeyId").as_str().map(str::to_string))
        .collect()
}
