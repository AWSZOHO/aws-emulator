// SPDX-License-Identifier: CC0-1.0

//! Updating one of a server's HOST KEYS, over the whole wire path.
//!
//! Four rules about `UpdateHostKey`:
//!
//! 1. An update rewrites ONLY the mutable members the request names — `Description` and
//!    `StorageType` — on the key the `(ServerId, HostKeyId)` pair addresses, and answers
//!    that pair back. A member the request leaves out keeps its stored value, so
//!    updating one never resets another.
//! 2. The key's IDENTITY survives every update: its `HostKeyId`, ARN, fingerprint,
//!    algorithm `Type` and `DateImported` are properties of the material the import
//!    read, so no update can change them and `DescribeHostKey` keeps reporting them.
//! 3. An update is addressed: a server no `CreateServer` minted, a key id no import
//!    minted, a key minted on ANOTHER server and a key already deleted are each refused
//!    with `ResourceNotFoundException`, and a refused update rewrites nothing. The
//!    update also reaches exactly one key, leaving the server's other keys alone.
//! 4. A `Description` outside its modelled `len 0..200` is refused by the boundary with
//!    HTTP 400 `ValidationException` and leaves the stored description as it was.
//!
//! Every call goes over the real wire path through the shared [`crate::harness`], so
//! what is asserted is what an SDK sees.

use serde_json::{json, Value};

use crate::harness::{
    assert_members, generated_host_key, host_key_algorithm, member_of, Answer, Emulator, ACCOUNT,
    REGION,
};

/// `HostKeyStorageType`'s two values, from the model's enum (`smithy_query(query="shape",
/// shape="HostKeyStorageType")` -> `[SERVICE_MANAGED, SECRETS_MANAGER]`).
const STORAGE_SERVICE_MANAGED: &str = "SERVICE_MANAGED";
const STORAGE_SECRETS_MANAGER: &str = "SECRETS_MANAGER";

/// `HostKeyDescription`'s modelled maximum length (`len 0..200`, per the
/// `UpdateHostKey` input's `Description` member).
const MAX_DESCRIPTION: usize = 200;

/// A syntactically valid `ServerId` (`^s-([0-9a-f]{17})$`, `len 19..19`) that no
/// `CreateServer` minted.
const NEVER_MINTED_SERVER: &str = "s-0000000000000f00d";

/// Syntactically valid `HostKeyId`s (`^hostkey-[0-9a-f]{17}$`, `len 25..25`) that no
/// import ever minted: the low end of the id space, a mid value and the high end.
const NEVER_MINTED_KEYS: [&str; 3] = [
    "hostkey-00000000000000000",
    "hostkey-0000000000000cafe",
    "hostkey-fffffffffffffffff",
];

/// A `KmsKey` satisfying its modelled `len 20..1600` and `^arn:\S+$`.
const KMS_KEY: &str = "arn:aws:kms:us-east-1:000000000000:key/00000000-0000-0000-0000-000000000000";

/// Import a freshly generated host key into `server_id`, with the optional members a
/// row wants, and hand back `(HostKeyId, fingerprint, algorithm)`.
async fn import_key(
    emulator: &Emulator,
    case: &str,
    server_id: &str,
    description: Option<&str>,
    storage_type: Option<&str>,
) -> (String, String, String) {
    let (material, fingerprint) = generated_host_key();
    let algorithm = host_key_algorithm(&material);
    let mut request = serde_json::Map::new();
    request.insert("ServerId".to_string(), json!(server_id));
    request.insert("HostKeyBody".to_string(), json!(material));
    if let Some(description) = description {
        request.insert("Description".to_string(), json!(description));
    }
    if let Some(storage_type) = storage_type {
        request.insert("StorageType".to_string(), json!(storage_type));
    }
    let answer = emulator
        .call("ImportHostKey", Value::Object(request))
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected ImportHostKey 200, got {} with body {}",
        answer.status, answer.body
    );
    let host_key_id = answer
        .get("HostKeyId")
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a HostKeyId, got {}", answer.body))
        .to_string();
    (host_key_id, fingerprint, algorithm)
}

/// The `DescribedHostKey` the reader reports for a stored key.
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

/// Send one `UpdateHostKey` request.
async fn update(emulator: &Emulator, request: Value) -> Answer {
    emulator.call("UpdateHostKey", request).await
}

/// Send one `UpdateHostKey` request and assert it answered 200 with the pair it
/// addressed.
async fn update_ok(emulator: &Emulator, case: &str, server_id: &str, host_key_id: &str, request: Value) {
    let answer = update(emulator, request).await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: expected UpdateHostKey 200, got {} with body {}",
        answer.status, answer.body
    );
    assert_members(
        case,
        &answer.body,
        &json!({"ServerId": server_id, "HostKeyId": host_key_id}),
    );
}

/// Assert one call answers the `ResourceNotFoundException` for `resource_type` /
/// `resource`.
async fn assert_not_found(
    emulator: &Emulator,
    case: &str,
    request: Value,
    resource_type: &str,
    resource: &str,
) {
    let answer = update(emulator, request).await;
    assert_eq!(
        (answer.status, answer.error_code().as_str()),
        (400, "ResourceNotFoundException"),
        "case {case:?}: expected 400 ResourceNotFoundException, got {} with body {}",
        answer.status,
        answer.body
    );
    assert_eq!(
        member_of(&answer.body, "ResourceType").as_str(),
        Some(resource_type),
        "case {case:?}: expected ResourceType {resource_type:?}, got {}",
        answer.body
    );
    assert_eq!(
        member_of(&answer.body, "Resource").as_str(),
        Some(resource),
        "case {case:?}: expected the requested identifier {resource:?} in Resource, got {}",
        answer.body
    );
}

/// One row of the update table: what the key was imported with, what the update names,
/// and what the reader must report afterwards.
struct UpdateCase {
    name: &'static str,
    imported_description: Option<&'static str>,
    imported_storage: Option<&'static str>,
    /// The `Description` the update sends, when it sends one.
    sent_description: Option<String>,
    /// The `StorageType` the update sends, when it sends one.
    sent_storage: Option<&'static str>,
    /// Whether the update also sends a `KmsKey`.
    sent_kms_key: bool,
    /// The `Description` `DescribeHostKey` must report afterwards (`None` = absent).
    expected_description: Option<String>,
    expected_storage: &'static str,
}

/// The update table. The rows differ along which members the update names (description
/// only, storage only, both, neither), the SIZE of the description (the empty string its
/// `len 0..200` admits, a sentence, the 200-character maximum), the characters in it
/// (`^[\p{Print}]*$` admits punctuation and digits), which `StorageType` it moves the key
/// to and from, and whether the request also carries a `KmsKey`.
fn update_cases() -> Vec<UpdateCase> {
    vec![
        UpdateCase {
            name: "a description onto a key imported without one",
            imported_description: None,
            imported_storage: None,
            sent_description: Some("primary key".to_string()),
            sent_storage: None,
            sent_kms_key: false,
            expected_description: Some("primary key".to_string()),
            expected_storage: STORAGE_SERVICE_MANAGED,
        },
        UpdateCase {
            name: "a new description over an imported one",
            imported_description: Some("imported description"),
            imported_storage: None,
            sent_description: Some("rotated 2024".to_string()),
            sent_storage: None,
            sent_kms_key: false,
            expected_description: Some("rotated 2024".to_string()),
            expected_storage: STORAGE_SERVICE_MANAGED,
        },
        UpdateCase {
            name: "the empty description its modelled length admits",
            imported_description: Some("imported description"),
            imported_storage: None,
            sent_description: Some(String::new()),
            sent_storage: None,
            sent_kms_key: false,
            expected_description: Some(String::new()),
            expected_storage: STORAGE_SERVICE_MANAGED,
        },
        UpdateCase {
            name: "a description at the modelled maximum length",
            imported_description: Some("short"),
            imported_storage: None,
            sent_description: Some("d".repeat(MAX_DESCRIPTION)),
            sent_storage: None,
            sent_kms_key: false,
            expected_description: Some("d".repeat(MAX_DESCRIPTION)),
            expected_storage: STORAGE_SERVICE_MANAGED,
        },
        UpdateCase {
            name: "punctuation and digits in the description",
            imported_description: Some("plain"),
            imported_storage: Some(STORAGE_SERVICE_MANAGED),
            sent_description: Some("key #2 (standby) 100% ascii".to_string()),
            sent_storage: None,
            sent_kms_key: false,
            expected_description: Some("key #2 (standby) 100% ascii".to_string()),
            expected_storage: STORAGE_SERVICE_MANAGED,
        },
        UpdateCase {
            name: "storage alone, onto secrets manager, keeping the description",
            imported_description: Some("kept description"),
            imported_storage: None,
            sent_description: None,
            sent_storage: Some(STORAGE_SECRETS_MANAGER),
            sent_kms_key: false,
            expected_description: Some("kept description".to_string()),
            expected_storage: STORAGE_SECRETS_MANAGER,
        },
        UpdateCase {
            name: "storage alone, back to service managed",
            imported_description: None,
            imported_storage: Some(STORAGE_SECRETS_MANAGER),
            sent_description: None,
            sent_storage: Some(STORAGE_SERVICE_MANAGED),
            sent_kms_key: false,
            expected_description: None,
            expected_storage: STORAGE_SERVICE_MANAGED,
        },
        UpdateCase {
            name: "description and storage together, with a KmsKey",
            imported_description: Some("imported"),
            imported_storage: Some(STORAGE_SERVICE_MANAGED),
            sent_description: Some("moved to secrets manager".to_string()),
            sent_storage: Some(STORAGE_SECRETS_MANAGER),
            sent_kms_key: true,
            expected_description: Some("moved to secrets manager".to_string()),
            expected_storage: STORAGE_SECRETS_MANAGER,
        },
        UpdateCase {
            name: "neither member, on a key with both resolved",
            imported_description: Some("untouched"),
            imported_storage: Some(STORAGE_SECRETS_MANAGER),
            sent_description: None,
            sent_storage: None,
            sent_kms_key: false,
            expected_description: Some("untouched".to_string()),
            expected_storage: STORAGE_SECRETS_MANAGER,
        },
    ]
}

// ---------------------------------------------------------------------------
// Rules 1 and 2: what an update rewrites, and what it leaves alone.
// ---------------------------------------------------------------------------

/// RULE: `UpdateHostKey` rewrites only the mutable members the request names on the key
/// the pair addresses and leaves every other member of the stored record — the ones the
/// request omitted and the ones derived from the key's own material — as they were, so
/// `DescribeHostKey` reports the updated record and the key keeps its identity.
#[tokio::test]
async fn an_update_rewrites_the_named_members_and_keeps_the_keys_identity() {
    let emulator = Emulator::new();
    let server_id = emulator.create_server(json!({})).await;

    for case in update_cases() {
        let name = case.name;
        let (host_key_id, fingerprint, algorithm) = import_key(
            &emulator,
            name,
            &server_id,
            case.imported_description,
            case.imported_storage,
        )
        .await;
        let before = described(&emulator, name, &server_id, &host_key_id).await;

        let mut request = serde_json::Map::new();
        request.insert("ServerId".to_string(), json!(&server_id));
        request.insert("HostKeyId".to_string(), json!(&host_key_id));
        if let Some(description) = &case.sent_description {
            request.insert("Description".to_string(), json!(description));
        }
        if let Some(storage_type) = case.sent_storage {
            request.insert("StorageType".to_string(), json!(storage_type));
        }
        if case.sent_kms_key {
            request.insert("KmsKey".to_string(), json!(KMS_KEY));
        }
        update_ok(
            &emulator,
            name,
            &server_id,
            &host_key_id,
            Value::Object(request),
        )
        .await;

        let after = described(&emulator, name, &server_id, &host_key_id).await;
        assert_members(
            name,
            &after,
            &json!({
                "Description": case
                    .expected_description
                    .clone()
                    .map_or(Value::Null, Value::from),
                "StorageType": case.expected_storage,
                // The key's identity: unchanged by any update, because every one of
                // these is a property of the material the import read.
                "HostKeyId": &host_key_id,
                "Arn": format!(
                    "arn:aws:transfer:{REGION}:{ACCOUNT}:host-key/{server_id}/{host_key_id}"
                ),
                "HostKeyFingerprint": &fingerprint,
                "Type": &algorithm,
                "DateImported": member_of(&before, "DateImported").clone(),
                // No Secrets Manager secret is stored for a key, whatever StorageType
                // it is moved to, so no SecretId is reported for one.
                "SecretId": Value::Null,
            }),
        );
        assert_eq!(
            member_of(&after, "Tags"),
            member_of(&before, "Tags"),
            "case {name:?}: expected the update to leave Tags as {} , got {}",
            member_of(&before, "Tags"),
            member_of(&after, "Tags")
        );

        // A read changes nothing, so the record the update wrote is reported again.
        let again = described(&emulator, name, &server_id, &host_key_id).await;
        assert_eq!(
            again, after,
            "case {name:?}: expected a second read to report the same record {after}, \
             got {again}"
        );
    }
}

/// One step of the repeated-update walk: the case name, the `Description` and the
/// `StorageType` the step sends (`None` sends neither), and what the reader must report
/// for each of the two afterwards.
type UpdateStep<'a> = (&'a str, Option<&'a str>, Option<&'a str>, &'a str, &'a str);

/// RULE: each update is applied on top of the record the last one left, so a key's
/// description and storage can be rewritten repeatedly and the reader reports the latest
/// values.
#[tokio::test]
async fn repeated_updates_each_apply_to_the_record_the_last_one_left() {
    let emulator = Emulator::new();
    let server_id = emulator.create_server(json!({})).await;
    let (host_key_id, _, _) = import_key(
        &emulator,
        "repeated updates",
        &server_id,
        Some("first"),
        None,
    )
    .await;

    // (case, the Description to send, the StorageType to send, what both must read as)
    let steps: Vec<UpdateStep<'_>> = vec![
        (
            "a second description",
            Some("second"),
            None,
            "second",
            STORAGE_SERVICE_MANAGED,
        ),
        (
            "storage alone keeps the second description",
            None,
            Some(STORAGE_SECRETS_MANAGER),
            "second",
            STORAGE_SECRETS_MANAGER,
        ),
        (
            "a third description keeps the storage",
            Some("third"),
            None,
            "third",
            STORAGE_SECRETS_MANAGER,
        ),
        (
            "both at once",
            Some("fourth"),
            Some(STORAGE_SERVICE_MANAGED),
            "fourth",
            STORAGE_SERVICE_MANAGED,
        ),
    ];

    for (case, description, storage_type, expected_description, expected_storage) in steps {
        let mut request = serde_json::Map::new();
        request.insert("ServerId".to_string(), json!(&server_id));
        request.insert("HostKeyId".to_string(), json!(&host_key_id));
        if let Some(description) = description {
            request.insert("Description".to_string(), json!(description));
        }
        if let Some(storage_type) = storage_type {
            request.insert("StorageType".to_string(), json!(storage_type));
        }
        update_ok(
            &emulator,
            case,
            &server_id,
            &host_key_id,
            Value::Object(request),
        )
        .await;

        let record = described(&emulator, case, &server_id, &host_key_id).await;
        assert_members(
            case,
            &record,
            &json!({
                "Description": expected_description,
                "StorageType": expected_storage,
            }),
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 3: the update is addressed, and reaches exactly one key.
// ---------------------------------------------------------------------------

/// RULE: an update addresses one key by `(ServerId, HostKeyId)`: an unminted server, an
/// id no import minted, an id minted on another server and an id already deleted are
/// each a not-found refusal naming the identifier that did not resolve, and none of them
/// rewrites anything.
#[tokio::test]
async fn an_update_of_a_key_the_pair_does_not_resolve_is_refused_and_writes_nothing() {
    let emulator = Emulator::new();
    let server_id = emulator.create_server(json!({})).await;
    let other_server = emulator.create_server(json!({"Domain": "EFS"})).await;

    let (held, _, _) = import_key(&emulator, "held key", &server_id, Some("held"), None).await;
    let (on_other, _, _) = import_key(
        &emulator,
        "key on the other server",
        &other_server,
        Some("elsewhere"),
        None,
    )
    .await;
    let (deleted, _, _) =
        import_key(&emulator, "key to delete", &server_id, Some("doomed"), None).await;
    let delete = emulator
        .call(
            "DeleteHostKey",
            json!({"ServerId": &server_id, "HostKeyId": &deleted}),
        )
        .await;
    assert_eq!(
        delete.status, 200,
        "expected DeleteHostKey 200, got {} with body {}",
        delete.status, delete.body
    );

    let before = described(&emulator, "before the refusals", &server_id, &held).await;

    // An unminted server: the server is what did not resolve, whatever key id is named.
    for key_id in NEVER_MINTED_KEYS {
        assert_not_found(
            &emulator,
            "an unminted server",
            json!({"ServerId": NEVER_MINTED_SERVER, "HostKeyId": key_id, "Description": "x"}),
            "Server",
            NEVER_MINTED_SERVER,
        )
        .await;
    }
    assert_not_found(
        &emulator,
        "an unminted server named beside a key it does not hold",
        json!({"ServerId": NEVER_MINTED_SERVER, "HostKeyId": &held, "Description": "x"}),
        "Server",
        NEVER_MINTED_SERVER,
    )
    .await;

    // A resolved server and a key id it does not hold: the KEY is what did not resolve.
    for key_id in NEVER_MINTED_KEYS {
        assert_not_found(
            &emulator,
            "a key id no import minted",
            json!({"ServerId": &server_id, "HostKeyId": key_id, "Description": "x"}),
            "HostKey",
            key_id,
        )
        .await;
    }
    assert_not_found(
        &emulator,
        "a key minted on another server",
        json!({"ServerId": &server_id, "HostKeyId": &on_other, "Description": "x"}),
        "HostKey",
        &on_other,
    )
    .await;
    assert_not_found(
        &emulator,
        "a key already deleted",
        json!({"ServerId": &server_id, "HostKeyId": &deleted, "Description": "x"}),
        "HostKey",
        &deleted,
    )
    .await;

    let after = described(&emulator, "after the refusals", &server_id, &held).await;
    assert_eq!(
        after, before,
        "expected the refused updates to leave the held key as {before}, got {after}"
    );
    let elsewhere = described(
        &emulator,
        "the other server's key after the refusals",
        &other_server,
        &on_other,
    )
    .await;
    assert_eq!(
        member_of(&elsewhere, "Description").as_str(),
        Some("elsewhere"),
        "expected the other server's key to keep its own description, got {elsewhere}"
    );
}

/// RULE: an update reaches exactly the key its `HostKeyId` names — the server's other
/// keys, and the same material's key on another server, keep their own records.
#[tokio::test]
async fn an_update_reaches_exactly_the_key_it_names() {
    let emulator = Emulator::new();
    let server_id = emulator.create_server(json!({})).await;

    let mut keys = Vec::new();
    for (index, description) in ["alpha", "beta", "gamma"].into_iter().enumerate() {
        let case = format!("key {index}");
        let (host_key_id, _, _) =
            import_key(&emulator, &case, &server_id, Some(description), None).await;
        keys.push((host_key_id, description));
    }

    let (target, _) = keys[1].clone();
    update_ok(
        &emulator,
        "the middle key",
        &server_id,
        &target,
        json!({
            "ServerId": &server_id,
            "HostKeyId": &target,
            "Description": "beta, updated",
            "StorageType": STORAGE_SECRETS_MANAGER,
        }),
    )
    .await;

    for (host_key_id, imported_description) in &keys {
        let record = described(&emulator, "after one update", &server_id, host_key_id).await;
        let (expected_description, expected_storage) = if host_key_id == &target {
            ("beta, updated", STORAGE_SECRETS_MANAGER)
        } else {
            (*imported_description, STORAGE_SERVICE_MANAGED)
        };
        assert_members(
            host_key_id,
            &record,
            &json!({
                "Description": expected_description,
                "StorageType": expected_storage,
            }),
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 4: a description outside its modelled length is refused at the boundary.
// ---------------------------------------------------------------------------

/// RULE: a `Description` longer than its modelled maximum is refused with HTTP 400
/// `ValidationException` whose message states the member path and the length ceiling,
/// and the stored description is left as it was; a description AT the maximum is stored.
#[tokio::test]
async fn a_description_past_its_modelled_length_is_refused_and_stores_nothing() {
    let emulator = Emulator::new();
    let server_id = emulator.create_server(json!({})).await;
    let (host_key_id, _, _) = import_key(
        &emulator,
        "length boundary",
        &server_id,
        Some("imported description"),
        None,
    )
    .await;

    // The ceiling, and the first length past it, then well past it: the value AT the
    // bound is stored and everything over it is refused.
    let accepted = "a".repeat(MAX_DESCRIPTION);
    update_ok(
        &emulator,
        "a description at the maximum",
        &server_id,
        &host_key_id,
        json!({
            "ServerId": &server_id,
            "HostKeyId": &host_key_id,
            "Description": &accepted,
        }),
    )
    .await;
    let stored = described(&emulator, "at the maximum", &server_id, &host_key_id).await;
    assert_eq!(
        member_of(&stored, "Description").as_str(),
        Some(accepted.as_str()),
        "case \"a description at the maximum\": expected the description stored, got {stored}"
    );

    let expected_message = format!(
        "1 validation error detected: Value at 'description' failed to satisfy constraint: \
         Member must have length less than or equal to {MAX_DESCRIPTION}"
    );
    for over in [MAX_DESCRIPTION + 1, MAX_DESCRIPTION + 50, MAX_DESCRIPTION * 2] {
        let case = format!("a description of {over} characters");
        let answer = update(
            &emulator,
            json!({
                "ServerId": &server_id,
                "HostKeyId": &host_key_id,
                "Description": "b".repeat(over),
            }),
        )
        .await;
        assert_eq!(
            (answer.status, answer.error_code().as_str()),
            (400, "ValidationException"),
            "case {case:?}: expected 400 ValidationException, got {} with body {}",
            answer.status,
            answer.body
        );
        let message = member_of(&answer.body, "message")
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            message, expected_message,
            "case {case:?}: expected {expected_message:?}, got {message:?}"
        );

        let after = described(&emulator, &case, &server_id, &host_key_id).await;
        assert_eq!(
            after, stored,
            "case {case:?}: expected the refused update to leave the record as {stored}, \
             got {after}"
        );
    }
}
