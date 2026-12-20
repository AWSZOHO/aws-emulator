// SPDX-License-Identifier: CC0-1.0

//! What this service's audit records say about the KMS KEYS a call acted on, driven over the
//! wire through the shared [`super::harness`] and read back out of the account's
//! management-event log — the very log CloudTrail's `LookupEvents` reports.
//!
//! Two halves of one rule, both about naming the key by its ARN:
//!
//! * a record names, in its `Resources`, every KMS key the call acted on, as the pair
//!   `(AWS::KMS::Key, <key ARN>)` — so a re-encrypt between two keys names both, and a lookup
//!   by `ResourceName` finds the calls that touched a key whichever of the four identifier
//!   forms the caller addressed it in;
//! * a MUTATING call whose modelled output declares no member (the operations
//!   `smithy_query(query="digest")` reports with the output `Unit`) answered its caller
//!   nothing, so its record is the only place that key appears: its `responseElements` carries
//!   the key's ARN under `keyId`, exactly that one member.
//!
//! The rows span what the rule generalises over rather than the calls that motivated it:
//! which MEMBER of the request names the key (`KeyId`, `TargetKeyId`, `AliasName`, the two
//! halves of a re-encrypt), which FORM it names it in (a raw key id, a key ARN, an alias name,
//! an alias ARN), and whether the call is a read, a write that answers data, or a write that
//! answers nothing at all.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_kms_trentservice::service::acted_on_keys::{
    ALIAS_RESOURCE_TYPE, KEY_RESOURCE_TYPE, RECORDED_KEY_MEMBER,
};

use super::harness::{b64, create_alias, create_key, ok, router_with_engine, text, unb64, REGION};

/// The engine the suite's records are read out of, beside the router that serves the calls.
struct Audited {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Audited {
    fn new() -> Self {
        let (router, engine) = router_with_engine();
        Self { router, engine }
    }

    /// The record of the LAST call to `event_name` the account's log holds, as the JSON
    /// document CloudTrail reports as an event's `CloudTrailEvent`.
    fn record(&self, case: &str, event_name: &str) -> Value {
        let log = service_com_amazonaws_kms_trentservice::service::management_events::management_event_log(
            &*self.engine,
        )
        .unwrap_or_else(|| panic!("case {case:?}: the engine carries a management-event log"));
        let recording = log.lock();
        let found = recording
            .iter()
            .rev()
            .find(|event| event.call.event_name == event_name)
            .map(|event| event.to_cloudtrail_event_json());
        found.unwrap_or_else(|| {
            panic!("case {case:?}: expected a record of {event_name} in the account's log")
        })
    }
}

/// Every key ARN the record `record` names in its `Resources`, sorted.
fn named_keys(case: &str, record: &Value) -> Vec<String> {
    named_resources(case, record, KEY_RESOURCE_TYPE)
}

/// Every alias ARN the record `record` names in its `Resources`, sorted.
fn named_aliases(case: &str, record: &Value) -> Vec<String> {
    named_resources(case, record, ALIAS_RESOURCE_TYPE)
}

/// Every ARN the record `record` names in its `Resources` under `resource_type`, sorted.
fn named_resources(case: &str, record: &Value, resource_type: &str) -> Vec<String> {
    let mut named: Vec<String> = record
        .get("resources")
        .and_then(Value::as_array)
        .map(|resources| {
            resources
                .iter()
                .filter(|resource| resource.get("type") == Some(&json!(resource_type)))
                .filter_map(|resource| resource.get("ARN").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    assert!(
        named.iter().all(|arn| arn.starts_with("arn:")),
        "case {case:?}: a named resource is named by its ARN, got {record}"
    );
    named.sort();
    named
}

/// The four forms a KMS key identifier takes (`KeyIdType`: "a key id, key ARN, alias name or
/// alias ARN"), so a row can address one key the way each of them does.
///
/// Which of them an operation ACCEPTS is the operation's own fact — this service's
/// control-plane operations refuse an alias (`state::aliases_not_supported`), while its
/// cryptographic ones take all four — so a row names the form its operation admits.
#[derive(Debug, Clone, Copy)]
enum AddressedAs {
    KeyId,
    KeyArn,
    AliasName,
    AliasArn,
}

impl AddressedAs {
    /// The identifier this form addresses the key by, given the key's id and ARN and the
    /// alias standing for it.
    fn identifier(self, key_id: &str, key_arn: &str, alias: &str) -> String {
        match self {
            Self::KeyId => key_id.to_string(),
            Self::KeyArn => key_arn.to_string(),
            Self::AliasName => alias.to_string(),
            Self::AliasArn => alias_arn(alias),
        }
    }
}

/// One freshly created key, with an alias standing for it: `(key id, key ARN, alias name)`.
async fn key_with_alias(
    router: &MultiServiceRouter,
    case: &str,
    alias: &str,
) -> (String, String, String) {
    let metadata = create_key(router, &json!({"Description": case})).await;
    let key_id = text(case, &metadata, "KeyId");
    let key_arn = text(case, &metadata, "Arn");
    create_alias(router, case, alias, &key_id).await;
    (key_id, key_arn, alias.to_string())
}

/// RULE: a mutating call of this service whose modelled output declares no member records the
/// ARN of the key it acted on as its `responseElements.keyId`, and names that same key in its
/// `Resources`.
///
/// The rows differ along what the rule generalises over: which operation (and so which
/// request MEMBER) names the key, and which of the four identifier FORMS the request used —
/// including the one call whose request names the key through nothing but an alias it then
/// removes.
#[tokio::test]
async fn a_call_that_answers_nothing_records_the_key_it_acted_on() {
    // (case, the operation, how the key is addressed, the request beside that identifier,
    //  which member carries the identifier)
    let rows: Vec<(&str, &str, AddressedAs, Value, &str)> = vec![
        (
            "a key disabled by its key id",
            "DisableKey",
            AddressedAs::KeyId,
            json!({}),
            "KeyId",
        ),
        (
            "a key enabled by its key ARN",
            "EnableKey",
            AddressedAs::KeyArn,
            json!({}),
            "KeyId",
        ),
        (
            "a description updated by key id",
            "UpdateKeyDescription",
            AddressedAs::KeyId,
            json!({"Description": "re-described"}),
            "KeyId",
        ),
        (
            "a key tagged by its key ARN",
            "TagResource",
            AddressedAs::KeyArn,
            json!({"Tags": [{"TagKey": "tier", "TagValue": "audit"}]}),
            "KeyId",
        ),
        (
            "a tag removed by key id",
            "UntagResource",
            AddressedAs::KeyId,
            json!({"TagKeys": ["tier"]}),
            "KeyId",
        ),
        (
            "rotation enabled by key id",
            "EnableKeyRotation",
            AddressedAs::KeyId,
            json!({}),
            "KeyId",
        ),
        (
            "an alias created for a key named by its ARN",
            "CreateAlias",
            AddressedAs::KeyArn,
            json!({"AliasName": "alias/audited-new"}),
            "TargetKeyId",
        ),
    ];

    for (index, (case, operation, addressed_as, extra, member)) in rows.into_iter().enumerate() {
        let audited = Audited::new();
        let alias = format!("alias/audited-{index}");
        let (key_id, key_arn, alias) = key_with_alias(&audited.router, case, &alias).await;

        let mut request = extra;
        request[member] = json!(addressed_as.identifier(&key_id, &key_arn, &alias));
        let answered = ok(&audited.router, operation, &request).await;
        // The premise of the rule: the caller was answered nothing at all.
        assert!(
            answered.is_null() || answered.as_object().is_some_and(serde_json::Map::is_empty),
            "case {case:?}: expected an empty answer from {operation}, got {answered}"
        );

        let record = audited.record(case, operation);
        assert_eq!(
            record.get("responseElements"),
            Some(&json!({ RECORDED_KEY_MEMBER: key_arn })),
            "case {case:?}: expected the key's ARN as the one recorded response element, got \
             {record}"
        );
        assert_eq!(
            named_keys(case, &record),
            vec![key_arn.clone()],
            "case {case:?}: expected the record to name the key it acted on, got {record}"
        );
    }
}

/// The ARN of the alias `alias_name` in [`REGION`], which is how a record names an alias.
fn alias_arn(alias_name: &str) -> String {
    format!(
        "arn:aws:kms:{REGION}:{account}:{alias_name}",
        account = engine::emulator_account_id()
    )
}

/// The same rule for the call whose request names the key through NOTHING but the alias it
/// removes: once the alias is gone the request identifies no key at all, so the record is the
/// only account of which key the deletion touched. And its twin, the re-pointing of an alias,
/// whose record names the key the alias now points at — the key that call acted on.
///
/// Either call also names the ALIAS it was made on: an alias is a resource of this service in
/// its own right, with an ARN a permission is granted on, so a record of a call on one names
/// both the alias and the key.
#[tokio::test]
async fn an_alias_call_records_the_alias_and_the_keys_it_named() {
    let audited = Audited::new();
    let case = "an alias deleted by name";
    let (_, key_arn, alias) = key_with_alias(&audited.router, case, "alias/audited-deleted").await;

    ok(&audited.router, "DeleteAlias", &json!({"AliasName": &alias})).await;

    let record = audited.record(case, "DeleteAlias");
    assert_eq!(
        record.get("responseElements"),
        Some(&json!({ RECORDED_KEY_MEMBER: key_arn })),
        "case {case:?}: expected the target key's ARN as the one recorded response element, \
         got {record}"
    );
    assert_eq!(
        named_keys(case, &record),
        vec![key_arn.clone()],
        "case {case:?}: expected the record to name the key the alias had named, got {record}"
    );
    assert_eq!(
        named_aliases(case, &record),
        vec![alias_arn(&alias)],
        "case {case:?}: expected the record to name the alias the call was made on, got \
         {record}"
    );

    // Re-pointing an alias touches two keys: the one it now names, which is the key the call
    // acted on, and the one it named before.
    let case = "an alias pointed at another key";
    let (_, first_arn, alias) = key_with_alias(&audited.router, case, "alias/audited-moved").await;
    let second = create_key(&audited.router, &json!({"Description": case})).await;
    let second_id = text(case, &second, "KeyId");
    let second_arn = text(case, &second, "Arn");
    ok(
        &audited.router,
        "UpdateAlias",
        &json!({"AliasName": &alias, "TargetKeyId": &second_id}),
    )
    .await;

    let record = audited.record(case, "UpdateAlias");
    assert_eq!(
        record.get("responseElements"),
        Some(&json!({ RECORDED_KEY_MEMBER: second_arn })),
        "case {case:?}: expected the key the alias now names, got {record}"
    );
    // The key the call acted on is the one the alias now names, and that is the key its
    // record names — the alias no longer names the key it pointed at before, so nothing about
    // the request identifies that one.
    assert_eq!(
        named_keys(case, &record),
        vec![second_arn.clone()],
        "case {case:?}: expected the record to name the key the alias now points at, got \
         {record}"
    );
    assert_eq!(
        named_aliases(case, &record),
        vec![alias_arn(&alias)],
        "case {case:?}: expected the record to name the alias the call was made on, got \
         {record}"
    );
    assert_ne!(
        first_arn, second_arn,
        "case {case:?}: the two keys of this row are distinct by construction"
    );
}

/// RULE's other side: a call that ANSWERED data records that data, and a call that only
/// REPORTED state records no response elements at all — while both still name the key they
/// were about.
#[tokio::test]
async fn a_call_that_answered_data_or_only_reported_state_records_what_it_answered() {
    let audited = Audited::new();
    let case = "a key read and a key scheduled for deletion";
    let metadata = create_key(&audited.router, &json!({"Description": case})).await;
    let key_id = text(case, &metadata, "KeyId");
    let key_arn = text(case, &metadata, "Arn");

    // A READ: `responseElements` is null, as CloudTrail records every read.
    ok(&audited.router, "DescribeKey", &json!({"KeyId": &key_id})).await;
    let read = audited.record(case, "DescribeKey");
    assert_eq!(
        read.get("responseElements"),
        Some(&Value::Null),
        "case {case:?}: expected a read to record no response elements, got {read}"
    );
    assert_eq!(
        named_keys(case, &read),
        vec![key_arn.clone()],
        "case {case:?}: expected the read to name the key it reported on, got {read}"
    );

    // A MUTATING call whose output DOES declare members records those members, not a key
    // member this rule would otherwise have written.
    let scheduled = ok(
        &audited.router,
        "ScheduleKeyDeletion",
        &json!({"KeyId": &key_id}),
    )
    .await;
    let deletion = audited.record(case, "ScheduleKeyDeletion");
    assert_eq!(
        deletion.pointer("/responseElements/keyId"),
        Some(&json!(text(case, &scheduled, "KeyId"))),
        "case {case:?}: expected the members the call answered, got {deletion}"
    );
    assert!(
        deletion
            .pointer("/responseElements/deletionDate")
            .is_some(),
        "case {case:?}: expected every member the call answered, got {deletion}"
    );
}

/// RULE: a record names EVERY key the call acted on — so a re-encrypt, which opens a
/// ciphertext under one key and seals it again under another, names both of them.
///
/// The rows differ along what the rule generalises over: whether the request names the source
/// key at all (a symmetric ciphertext carries metadata naming it, so `SourceKeyId` is
/// optional), how the destination is addressed, and whether the two halves are two keys or
/// one.
#[tokio::test]
async fn a_re_encrypt_names_both_keys_it_moved_the_ciphertext_between() {
    // (case, whether the request states SourceKeyId, how the destination is addressed,
    //  whether the destination is the source key itself)
    let rows: Vec<(&str, bool, AddressedAs, bool)> = vec![
        ("the source key left to the ciphertext's own metadata", false, AddressedAs::KeyId, false),
        ("the source key stated by the request", true, AddressedAs::KeyId, false),
        ("the destination addressed by its ARN", false, AddressedAs::KeyArn, false),
        ("the destination addressed by an alias", false, AddressedAs::AliasName, false),
        ("the destination addressed by an alias ARN", false, AddressedAs::AliasArn, false),
        ("a re-encrypt under the source key itself", true, AddressedAs::KeyId, true),
    ];

    for (index, (case, states_source, addressed_as, to_itself)) in rows.into_iter().enumerate() {
        let audited = Audited::new();
        let source = create_key(&audited.router, &json!({"Description": case})).await;
        let source_id = text(case, &source, "KeyId");
        let source_arn = text(case, &source, "Arn");
        let (destination_id, destination_arn, destination_alias) = if to_itself {
            let alias = format!("alias/audited-source-{index}");
            create_alias(&audited.router, case, &alias, &source_id).await;
            (source_id.clone(), source_arn.clone(), alias)
        } else {
            let alias = format!("alias/audited-destination-{index}");
            key_with_alias(&audited.router, case, &alias).await
        };

        let sealed = ok(
            &audited.router,
            "Encrypt",
            &json!({"KeyId": &source_id, "Plaintext": b64(b"audited re-encryption")}),
        )
        .await;
        let mut request = json!({
            "CiphertextBlob": b64(&unb64(case, &sealed, "CiphertextBlob")),
            "DestinationKeyId": addressed_as.identifier(
                &destination_id,
                &destination_arn,
                &destination_alias,
            ),
        });
        if states_source {
            request["SourceKeyId"] = json!(&source_id);
        }
        ok(&audited.router, "ReEncrypt", &request).await;

        let record = audited.record(case, "ReEncrypt");
        let mut expected = vec![destination_arn.clone()];
        if destination_arn != source_arn {
            expected.push(source_arn.clone());
        }
        expected.sort();
        assert_eq!(
            named_keys(case, &record),
            expected,
            "case {case:?}: expected the record to name {expected:?}, got {record}"
        );
        // A cryptographic call only USES a key, so it records no response elements whichever
        // keys it named.
        assert_eq!(
            record.get("responseElements"),
            Some(&Value::Null),
            "case {case:?}: expected a cryptographic call to record no response elements, got \
             {record}"
        );
    }
}
