// SPDX-License-Identifier: CC0-1.0

//! Mutations of a pool and of an opt-out list, end to end over the wire.
//!
//! Every request goes through [`MultiServiceRouter::dispatch`] as `awsJson1_0` — `POST /`
//! with `X-Amz-Target: PinpointSMSVoiceV2.<Op>` — so these tests exercise routing,
//! deserialization, constraint validation, the handler and serialization, exactly as a real
//! SDK client would reach them.
//!
//! The rules under test:
//!
//! * a mutation of one of these resources is applied to the STORED record, so every later
//!   read of that resource — and every guard that reads it — answers from the changed record:
//!   `DeleteOptedOutNumber` takes the entry it names off its opt-out list and `UpdatePool`
//!   writes each setting the request carries onto the pool, while a setting the request omits
//!   is left as it was;
//! * a mutation that names a resource the account does not hold is the modelled not-found and
//!   persists nothing;
//! * a resource's own stored flag is what its guard weighs: `DeletePool` refuses a pool whose
//!   deletion protection is on with the modelled conflict and leaves it in place, and serves
//!   the delete once that flag is off, answering the removed pool in its terminal status;
//! * a pool that receives incoming messages — two-way messaging or self-managed opt-outs —
//!   must name a two-way channel for them to reach, so an update that would leave it
//!   receiving into nowhere is refused and writes nothing.
//!
//! Its harness is this suite's own: the sibling suites' helpers are private to their
//! modules, and a test target shares nothing it does not export.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2 as sms_voice;
use sms_voice::state::{POOL_ACTIVE, POOL_DELETING};
use smithy_server_runtime::MultiServiceRouter;

/// The region these tests sign for, so the ARNs under assertion are not the default one.
const REGION: &str = "eu-west-1";

/// The account id every emulated ARN carries.
const ACCOUNT_ID: &str = emulator_server::EMULATOR_ACCOUNT_ID;

/// The `MessageType` the numbers these tests lease carry, which is therefore the one a pool
/// created around one of them inherits.
const MESSAGE_TYPE: &str = "TRANSACTIONAL";

/// How long a poll for a clock-owed pool status waits before giving up. Generous on purpose:
/// the transition is due a few seconds after the create, and the test waits for the
/// CONDITION, so a loaded host only makes it poll more often, never fail.
const STATUS_DEADLINE: Duration = Duration::from_secs(60);

/// How long one poll waits before looking again.
const STATUS_POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The members of a pool both `UpdatePool` and `DescribePools` report, which is what this
/// suite compares a pool by. From the model
/// (`smithy_query(query="operation",operation="UpdatePool")` and
/// `smithy_query(query="shape",shape="PoolInformation")`).
const POOL_MEMBERS: &[&str] = &[
    "PoolArn",
    "PoolId",
    "Status",
    "MessageType",
    "TwoWayEnabled",
    "TwoWayChannelArn",
    "TwoWayChannelRole",
    "SelfManagedOptOutsEnabled",
    "OptOutListName",
    "SharedRoutesEnabled",
    "DeletionProtectionEnabled",
    "CreatedTimestamp",
];

/// One opted-out number as a read reports it:
/// `(OptedOutNumber, OptedOutTimestamp, EndUserOptedOut)`.
type ReportedNumber = (String, i64, bool);

/// One emulator: a router with only this service mounted.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // These tests assert behaviour, not signatures; the emulator verifies signatures
        // itself and a service never checks them.
        router.set_request_authentication(false);
        router.register_service(sms_voice::EmulatedService::new(engine));
        Self { router }
    }

    /// Call one operation and answer `(http status, parsed JSON body)`.
    async fn call(&self, operation: &str, body: serde_json::Value) -> (u16, serde_json::Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("PinpointSMSVoiceV2.{operation}"))
            // The SigV4 credential scope is what routes the request to this service and
            // what names the region its ARNs carry.
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/sms-voice/aws4_request, \
                     SignedHeaders=host;x-amz-date, Signature=0123456789abcdef"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("the request body serializes"),
            ))
            .expect("a valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(serde_json::Value::Null)
        };
        (status, parsed)
    }

    /// Call one operation and require HTTP 200, reporting the body when it is not.
    async fn ok(&self, operation: &str, body: serde_json::Value) -> serde_json::Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "{operation}: expected HTTP 200, got {status} with {parsed}"
        );
        parsed
    }

    /// Lease one phone number and answer its `PhoneNumberId`.
    async fn lease(&self) -> String {
        let leased = self
            .ok(
                "RequestPhoneNumber",
                serde_json::json!({
                    "IsoCountryCode": "US",
                    "MessageType": MESSAGE_TYPE,
                    "NumberCapabilities": ["SMS"],
                    "NumberType": "SIMULATOR",
                }),
            )
            .await;
        member(&leased, "PhoneNumberId")
    }

    /// Open a pool around a freshly leased number and answer its `PoolId`, once the pool has
    /// reached [`POOL_ACTIVE`].
    async fn active_pool(&self) -> String {
        let identity = self.lease().await;
        let created = self
            .ok(
                "CreatePool",
                serde_json::json!({
                    "OriginationIdentity": identity,
                    "MessageType": MESSAGE_TYPE,
                }),
            )
            .await;
        let pool_id = member(&created, "PoolId");
        self.pool_at_status(&pool_id, POOL_ACTIVE).await;
        pool_id
    }

    /// Create one opt-out list and answer its name back.
    async fn create_list(&self, name: &str) -> String {
        let created = self
            .ok(
                "CreateOptOutList",
                serde_json::json!({"OptOutListName": name}),
            )
            .await;
        member(&created, "OptOutListName")
    }

    /// Put one destination number on one opt-out list, answering `(http status, body)`.
    async fn put_number(&self, list: &str, number: &str) -> (u16, serde_json::Value) {
        self.call(
            "PutOptedOutNumber",
            serde_json::json!({"OptOutListName": list, "OptedOutNumber": number}),
        )
        .await
    }

    /// Remove one destination number from one opt-out list, answering `(http status, body)`.
    async fn delete_number(&self, list: &str, number: &str) -> (u16, serde_json::Value) {
        self.call(
            "DeleteOptedOutNumber",
            serde_json::json!({"OptOutListName": list, "OptedOutNumber": number}),
        )
        .await
    }

    /// The whole unpaged `OptedOutNumbers` of one list, as it reports them.
    async fn described_numbers(&self, list: &str) -> Vec<ReportedNumber> {
        let body = self
            .ok(
                "DescribeOptedOutNumbers",
                serde_json::json!({"OptOutListName": list}),
            )
            .await;
        body.get("OptedOutNumbers")
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| panic!("expected an OptedOutNumbers list in {body}"))
            .iter()
            .map(reported_number)
            .collect()
    }

    /// Update one pool, answering `(http status, body)` either way.
    async fn update_pool(
        &self,
        pool_id: &str,
        patch: serde_json::Value,
    ) -> (u16, serde_json::Value) {
        let mut body = serde_json::json!({"PoolId": pool_id});
        for (name, value) in patch
            .as_object()
            .expect("the patch is a JSON object")
            .iter()
        {
            body[name] = value.clone();
        }
        self.call("UpdatePool", body).await
    }

    /// Delete one pool, answering `(http status, body)` either way.
    async fn delete_pool(&self, pool_id: &str) -> (u16, serde_json::Value) {
        self.call("DeletePool", serde_json::json!({"PoolId": pool_id}))
            .await
    }

    /// Describe one pool, answering `(http status, body)` either way, so a test can weigh a
    /// read of a pool the account no longer holds.
    async fn describe_pools(&self, pool_id: &str) -> (u16, serde_json::Value) {
        self.call("DescribePools", serde_json::json!({"PoolIds": [pool_id]}))
            .await
    }

    /// The one pool `pool_id` names, as `DescribePools` reports it.
    async fn described_pool(&self, pool_id: &str) -> serde_json::Value {
        let described = self
            .ok("DescribePools", serde_json::json!({"PoolIds": [pool_id]}))
            .await;
        let pools = described
            .get("Pools")
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| panic!("expected a Pools list in {described}"));
        assert_eq!(
            pools.len(),
            1,
            "DescribePools of {pool_id} reports exactly that pool, got {described}"
        );
        pools[0].clone()
    }

    /// The pool `pool_id` names once its `Status` is `status`, polled for rather than waited
    /// out: the transition is the clock's, so the test looks again until the condition holds
    /// or [`STATUS_DEADLINE`] passes.
    async fn pool_at_status(&self, pool_id: &str, status: &str) -> serde_json::Value {
        let deadline = std::time::Instant::now() + STATUS_DEADLINE;
        loop {
            let pool = self.described_pool(pool_id).await;
            if member(&pool, "Status") == status {
                return pool;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "pool {pool_id} never reached Status {status:?}, last read {pool}"
            );
            tokio::time::sleep(STATUS_POLL_INTERVAL).await;
        }
    }
}

/// A string member of a response body.
fn member(body: &serde_json::Value, name: &str) -> String {
    body.get(name)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("expected a string member {name} in {body}"))
        .to_string()
}

/// The wire error code of a failed call (`__type`, with any namespace prefix dropped).
fn error_code(body: &serde_json::Value) -> String {
    let raw = body
        .get("__type")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("<no __type>");
    raw.rsplit('#').next().unwrap_or(raw).to_string()
}

/// One `OptedOutNumberInformation`-shaped object as this suite compares them.
fn reported_number(record: &serde_json::Value) -> ReportedNumber {
    (
        member(record, "OptedOutNumber"),
        record
            .get("OptedOutTimestamp")
            .and_then(serde_json::Value::as_i64)
            .unwrap_or_else(|| panic!("expected an epoch-second OptedOutTimestamp in {record}")),
        record
            .get("EndUserOptedOut")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or_else(|| panic!("expected a boolean EndUserOptedOut in {record}")),
    )
}

/// The key one opt-out entry is held under: the number without its optional leading `+`,
/// which is also the order a read reports a list's entries in.
fn key_of(number: &str) -> String {
    number.strip_prefix('+').unwrap_or(number).to_string()
}

/// Every pool member of a body that carries them, absent ones read as JSON null, so two
/// reports of one pool compare member by member.
fn pool_snapshot(body: &serde_json::Value) -> BTreeMap<&'static str, serde_json::Value> {
    POOL_MEMBERS
        .iter()
        .map(|name| {
            (
                *name,
                body.get(*name).cloned().unwrap_or(serde_json::Value::Null),
            )
        })
        .collect()
}

/// The destination numbers under test, spanning what `PhoneNumber`
/// (`smithy_query(query="shape",shape="PhoneNumber")`: `len 1..20`,
/// `^\+?[1-9][0-9]{1,18}$`) accepts, each paired with the spelling the DELETE names it by —
/// the same one or the other, since the optional `+` is not part of a number's identity.
const REMOVALS: &[(&str, &str, &str)] = &[
    (
        "put with the plus, removed with the plus",
        "+12065550100",
        "+12065550100",
    ),
    (
        "put with the plus, removed without it",
        "+12065550101",
        "12065550101",
    ),
    (
        "put without the plus, removed with it",
        "447700900123",
        "+447700900123",
    ),
    (
        "the shortest number the pattern allows",
        "12",
        "12",
    ),
    (
        "the longest number the pattern allows",
        "+1234567890123456789",
        "1234567890123456789",
    ),
    (
        "a number of another country code",
        "+5511987654321",
        "+5511987654321",
    ),
];

/// A removal is applied to the stored list: the delete answers the entry it took off,
/// however the request spells the number, every later read of the list reports it no more,
/// and the list left with no entries reports an empty `OptedOutNumbers`.
#[tokio::test]
async fn every_removal_takes_its_entry_off_the_stored_list() {
    let emulator = Emulator::new();
    let list = emulator.create_list("OptOuts").await;
    let arn = format!("arn:aws:sms-voice:{REGION}:{ACCOUNT_ID}:opt-out-list/{list}");

    // Every number under test is on the list to begin with.
    let mut held: Vec<ReportedNumber> = Vec::new();
    for (case, put_as, _) in REMOVALS {
        let (status, body) = emulator.put_number(&list, put_as).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the put is served, got {status} with {body}"
        );
        held.push(reported_number(&body));
    }
    held.sort_by_key(|reported| key_of(&reported.0));
    assert_eq!(
        emulator.described_numbers(&list).await,
        held,
        "the list holds every number that was put on it"
    );

    for (case, _, delete_as) in REMOVALS {
        let (status, body) = emulator.delete_number(&list, delete_as).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the removal is served, got {status} with {body}"
        );
        let removed = held
            .iter()
            .find(|(number, _, _)| key_of(number) == key_of(delete_as))
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the list held an entry for {delete_as:?}"));
        assert_eq!(
            (
                reported_number(&body),
                member(&body, "OptOutListName"),
                member(&body, "OptOutListArn"),
            ),
            (removed.clone(), list.clone(), arn.clone()),
            "case {case:?}: the removal answers the entry it took off, got {body}"
        );

        // The entry is gone from the stored list: the unpaged read drops it, and selecting
        // it by either spelling is the modelled not-found.
        held.retain(|reported| key_of(&reported.0) != key_of(delete_as));
        assert_eq!(
            emulator.described_numbers(&list).await,
            held,
            "case {case:?}: the read reports the removed number no more"
        );
        let (selected_status, selected) = emulator
            .call(
                "DescribeOptedOutNumbers",
                serde_json::json!({"OptOutListName": &list, "OptedOutNumbers": [delete_as]}),
            )
            .await;
        assert_eq!(
            (selected_status, error_code(&selected).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: the removed number is no longer selectable, got {selected_status} \
             with {selected}"
        );
    }

    // A list with no entries left reports an empty list rather than an absent one.
    let body = emulator
        .ok(
            "DescribeOptedOutNumbers",
            serde_json::json!({"OptOutListName": &arn}),
        )
        .await;
    assert_eq!(
        body.get("OptedOutNumbers"),
        Some(&serde_json::json!([])),
        "the emptied list reports an empty OptedOutNumbers, got {body}"
    );
}

/// A removal naming an entry or a list the account does not hold is the modelled not-found,
/// and takes nothing off the list it named.
#[tokio::test]
async fn a_removal_naming_nothing_the_account_holds_removes_nothing() {
    let emulator = Emulator::new();
    let held = emulator.create_list("OptOuts").await;
    let other = emulator.create_list("Promotions").await;
    emulator.put_number(&held, "+12065550130").await;
    emulator.put_number(&other, "+12065550131").await;
    let before = emulator.described_numbers(&held).await;

    // (case, the list the request names, the number it names, the resource type the refusal
    // reports, the id it reports). An `OptOutListNameOrArn` names a list by name or by the
    // ARN built around that name; both name the same list.
    let absent_arn = format!("arn:aws:sms-voice:{REGION}:{ACCOUNT_ID}:opt-out-list/Unused");
    let cases: &[(&str, String, &str, &str, String)] = &[
        (
            "a number no list holds",
            held.clone(),
            "+19995550123",
            "opted-out-number",
            "+19995550123".to_string(),
        ),
        (
            "a number another list of the account holds",
            held.clone(),
            "+12065550131",
            "opted-out-number",
            "+12065550131".to_string(),
        ),
        (
            "a number already removed once",
            other.clone(),
            "+12065550131",
            "opted-out-number",
            "+12065550131".to_string(),
        ),
        (
            "a list the account does not hold, named by name",
            "Unused".to_string(),
            "+12065550130",
            "opt-out-list",
            "Unused".to_string(),
        ),
        (
            "a list the account does not hold, named by ARN",
            absent_arn,
            "+12065550130",
            "opt-out-list",
            "Unused".to_string(),
        ),
    ];

    // The third case removes the entry first, so the second removal of it is the refusal
    // under test rather than the first.
    let (removed_status, removed) = emulator.delete_number(&other, "+12065550131").await;
    assert_eq!(
        removed_status, 200,
        "the first removal is served, got {removed_status} with {removed}"
    );

    for (case, list, number, resource_type, resource_id) in cases {
        let (status, body) = emulator.delete_number(list, number).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: expected the modelled not-found, got {status} with {body}"
        );
        assert_eq!(
            (
                member(&body, "Message"),
                member(&body, "ResourceType"),
                member(&body, "ResourceId"),
            ),
            (
                format!(
                    "Resource Not Found - ResourceType=\"{resource_type}\" \
                     ResourceId=\"{resource_id}\""
                ),
                resource_type.to_string(),
                resource_id.clone(),
            ),
            "case {case:?}: the refusal names the resource the request named, got {body}"
        );
    }

    assert_eq!(
        emulator.described_numbers(&held).await,
        before,
        "the refused removals took nothing off the list they named"
    );
    assert_eq!(
        emulator.described_numbers(&other).await,
        Vec::new(),
        "the one removal that was served is the only one that changed a list"
    );
}

/// Every setting `UpdatePool` carries is written onto the stored pool and every setting it
/// omits is left as it was, so the pool a later read reports is the pool the last update
/// left behind.
#[tokio::test]
async fn every_setting_the_update_names_is_persisted_and_the_rest_are_left_alone() {
    let emulator = Emulator::new();
    let pool_id = emulator.active_pool().await;
    let other_list = emulator.create_list("Promotions").await;

    // One row per member of `UpdatePoolRequest` that configures the pool
    // (`smithy_query(query="operation",operation="UpdatePool")`), each setting ONE of them:
    // the booleans in both directions, the two two-way ARNs, and the opt-out list. The
    // channel comes first, since two-way messaging and self-managed opt-outs both need one.
    // `TwoWayChannelArn` is `len 20..2048, ^\S+$` and `TwoWayChannelRole` `len 20..2048,
    // ^arn:\S+$`, so both rows carry a value of at least twenty characters.
    let channel_arn = format!("arn:aws:sns:{REGION}:{ACCOUNT_ID}:two-way-inbound");
    let channel_role = format!("arn:aws:iam::{ACCOUNT_ID}:role/two-way-inbound");
    let rows: Vec<(&str, serde_json::Value)> = vec![
        ("TwoWayChannelArn", serde_json::json!(channel_arn)),
        ("TwoWayChannelRole", serde_json::json!(channel_role)),
        ("TwoWayEnabled", serde_json::json!(true)),
        ("SelfManagedOptOutsEnabled", serde_json::json!(true)),
        ("SharedRoutesEnabled", serde_json::json!(true)),
        ("DeletionProtectionEnabled", serde_json::json!(true)),
        ("OptOutListName", serde_json::json!(other_list)),
        // A boolean set back to false is written just the same.
        ("TwoWayEnabled", serde_json::json!(false)),
        ("SelfManagedOptOutsEnabled", serde_json::json!(false)),
        ("SharedRoutesEnabled", serde_json::json!(false)),
        ("DeletionProtectionEnabled", serde_json::json!(false)),
    ];

    let mut expected = pool_snapshot(&emulator.described_pool(&pool_id).await);
    for (name, value) in rows {
        let (status, answered) = emulator
            .update_pool(&pool_id, serde_json::json!({name: value.clone()}))
            .await;
        assert_eq!(
            status, 200,
            "setting {name}={value}: the update is served, got {status} with {answered}"
        );
        expected.insert(
            POOL_MEMBERS
                .iter()
                .find(|member| **member == name)
                .unwrap_or_else(|| panic!("{name} is a member this suite compares pools by")),
            value.clone(),
        );
        assert_eq!(
            pool_snapshot(&answered),
            expected,
            "setting {name}={value}: the update answers the record it wrote, got {answered}"
        );
        let described = emulator.described_pool(&pool_id).await;
        assert_eq!(
            pool_snapshot(&described),
            expected,
            "setting {name}={value}: the later read reports the record the update wrote, got \
             {described}"
        );
    }

    // An update that names no setting at all changes nothing and still answers the record.
    let (status, answered) = emulator
        .update_pool(&pool_id, serde_json::json!({}))
        .await;
    assert_eq!(
        (status, pool_snapshot(&answered)),
        (200, expected.clone()),
        "an update naming no setting leaves the pool as it was, got {status} with {answered}"
    );
}

/// The pool's own stored deletion-protection flag is what `DeletePool` weighs: with it on the
/// delete is refused with the modelled conflict and the pool goes on existing, and with it off
/// the delete is served and answers the removed pool in its terminal status.
#[tokio::test]
async fn deletion_protection_decides_whether_the_delete_is_served() {
    let emulator = Emulator::new();
    let pool_id = emulator.active_pool().await;

    // The flag is off on a fresh pool — "deletion protection isn't inherited from the
    // origination identity and defaults to false" (`CreatePool`) — and the update turns it on.
    let (status, enabled) = emulator
        .update_pool(&pool_id, serde_json::json!({"DeletionProtectionEnabled": true}))
        .await;
    assert_eq!(
        (status, enabled.get("DeletionProtectionEnabled")),
        (200, Some(&serde_json::json!(true))),
        "the update reports the protection it enabled, got {status} with {enabled}"
    );
    let protected = emulator.described_pool(&pool_id).await;
    assert_eq!(
        (
            protected.get("DeletionProtectionEnabled"),
            member(&protected, "Status"),
        ),
        (Some(&serde_json::json!(true)), POOL_ACTIVE.to_string()),
        "the later read reports the protected, active pool, got {protected}"
    );

    // The delete is refused, naming the reason, the resource type and the pool it refused.
    let (refused_status, refused) = emulator.delete_pool(&pool_id).await;
    assert_eq!(
        (
            refused_status,
            error_code(&refused).as_str(),
            member(&refused, "Reason"),
            member(&refused, "ResourceType"),
            member(&refused, "ResourceId"),
            member(&refused, "Message"),
        ),
        (
            400,
            "ConflictException",
            "DELETION_PROTECTION_ENABLED".to_string(),
            "pool".to_string(),
            pool_id.clone(),
            format!(
                "Conflict Occurred - Reason=\"DELETION_PROTECTION_ENABLED\" \
                 ResourceType=\"pool\" ResourceId=\"{pool_id}\""
            ),
        ),
        "a protected pool is not deletable, got {refused_status} with {refused}"
    );
    assert!(
        refused.get("PoolArn").is_none() && refused.get("CreatedTimestamp").is_none(),
        "the refusal carries no success body, got {refused}"
    );

    // The pool the delete was refused for is still held, unchanged.
    let still_there = emulator.described_pool(&pool_id).await;
    assert_eq!(
        pool_snapshot(&still_there),
        pool_snapshot(&protected),
        "the refused delete left the pool exactly as it was, got {still_there}"
    );

    // With the protection off, the same delete is served and answers the removed pool in the
    // terminal `DELETING` status rather than the status it held while it was in use.
    emulator
        .update_pool(
            &pool_id,
            serde_json::json!({"DeletionProtectionEnabled": false}),
        )
        .await;
    let (deleted_status, deleted) = emulator.delete_pool(&pool_id).await;
    assert_eq!(
        (
            deleted_status,
            member(&deleted, "PoolId"),
            member(&deleted, "PoolArn"),
            member(&deleted, "Status"),
            member(&deleted, "MessageType"),
            member(&deleted, "OptOutListName"),
        ),
        (
            200,
            pool_id.clone(),
            member(&still_there, "PoolArn"),
            POOL_DELETING.to_string(),
            MESSAGE_TYPE.to_string(),
            member(&still_there, "OptOutListName"),
        ),
        "the served delete answers the removed pool, got {deleted_status} with {deleted}"
    );
    assert_eq!(
        (
            deleted.get("SelfManagedOptOutsEnabled"),
            deleted.get("SharedRoutesEnabled"),
            deleted.get("TwoWayEnabled"),
            deleted.get("CreatedTimestamp"),
        ),
        (
            still_there.get("SelfManagedOptOutsEnabled"),
            still_there.get("SharedRoutesEnabled"),
            still_there.get("TwoWayEnabled"),
            still_there.get("CreatedTimestamp"),
        ),
        "the served delete reports the pool's own stored settings, got {deleted}"
    );

    // The pool is gone, so a read of it is the modelled not-found.
    let (read_status, read_body) = emulator.describe_pools(&pool_id).await;
    assert_eq!(
        (read_status, error_code(&read_body).as_str()),
        (400, "ResourceNotFoundException"),
        "a read of the deleted pool is not found, got {read_status} with {read_body}"
    );
}

/// Two-way messaging and self-managed opt-outs both need a two-way channel for an incoming
/// message to reach, so an update that would leave either of them on while the pool names no
/// channel is refused with the modelled validation reason and writes nothing.
#[tokio::test]
async fn a_pool_that_receives_must_have_a_channel_to_receive_into() {
    let emulator = Emulator::new();
    let pool_id = emulator.active_pool().await;
    let before = pool_snapshot(&emulator.described_pool(&pool_id).await);
    let channel_arn = format!("arn:aws:sns:{REGION}:{ACCOUNT_ID}:two-way-inbound");

    // (case, the patch the request carries). Each one asks for a pool that receives while
    // naming no channel to receive into — on its own, together, and alongside a setting that
    // would otherwise be applied.
    let refused: Vec<(&str, serde_json::Value)> = vec![
        (
            "two-way messaging on with no channel",
            serde_json::json!({"TwoWayEnabled": true}),
        ),
        (
            "self-managed opt-outs on with no channel",
            serde_json::json!({"SelfManagedOptOutsEnabled": true}),
        ),
        (
            "both on with no channel",
            serde_json::json!({"TwoWayEnabled": true, "SelfManagedOptOutsEnabled": true}),
        ),
        (
            "self-managed opt-outs on beside a setting that would be applied",
            serde_json::json!({
                "SelfManagedOptOutsEnabled": true,
                "SharedRoutesEnabled": true,
                "DeletionProtectionEnabled": true,
            }),
        ),
    ];
    for (case, patch) in &refused {
        let (status, body) = emulator.update_pool(&pool_id, patch.clone()).await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                member(&body, "Reason"),
                member(&body, "Message"),
            ),
            (
                400,
                "ValidationException",
                "TWO_WAY_NOT_ENABLED".to_string(),
                "Validation Error Occurred - Reason=\"TWO_WAY_NOT_ENABLED\" \
                 Fields=\"twoWayChannelArn\""
                    .to_string(),
            ),
            "case {case:?}: expected the modelled refusal, got {status} with {body}"
        );
        assert_eq!(
            body.get("Fields")
                .and_then(serde_json::Value::as_array)
                .map(|fields| fields.iter().map(|field| member(field, "Name")).collect()),
            Some(vec!["twoWayChannelArn".to_string()]),
            "case {case:?}: the refusal names the member it is missing, got {body}"
        );
        let after = emulator.described_pool(&pool_id).await;
        assert_eq!(
            pool_snapshot(&after),
            before,
            "case {case:?}: the refused update wrote nothing onto the pool, got {after}"
        );
    }

    // With a channel to receive into, each of them is served — the channel named by the same
    // request or already on the record.
    let (status, with_channel) = emulator
        .update_pool(
            &pool_id,
            serde_json::json!({"TwoWayEnabled": true, "TwoWayChannelArn": channel_arn}),
        )
        .await;
    assert_eq!(
        (
            status,
            with_channel.get("TwoWayEnabled"),
            with_channel.get("TwoWayChannelArn"),
        ),
        (
            200,
            Some(&serde_json::json!(true)),
            Some(&serde_json::json!(channel_arn)),
        ),
        "a channel named by the same request enables two-way messaging, got {status} with \
         {with_channel}"
    );
    let (status, self_managed) = emulator
        .update_pool(
            &pool_id,
            serde_json::json!({"SelfManagedOptOutsEnabled": true}),
        )
        .await;
    assert_eq!(
        (status, self_managed.get("SelfManagedOptOutsEnabled")),
        (200, Some(&serde_json::json!(true))),
        "the channel already on the record enables self-managed opt-outs, got {status} with \
         {self_managed}"
    );
}

/// An update naming a pool or an opt-out list the account does not hold is the modelled
/// not-found, and writes nothing.
#[tokio::test]
async fn an_update_naming_nothing_the_account_holds_writes_nothing() {
    let emulator = Emulator::new();
    let pool_id = emulator.active_pool().await;
    let before = pool_snapshot(&emulator.described_pool(&pool_id).await);

    // (case, the pool the request names, the patch it carries, the resource type the refusal
    // reports, the id it reports). A `PoolIdOrArn` names a pool by id or by ARN.
    let absent_pool = "pool-00000000000000000000000000000000";
    let absent_pool_arn = format!("arn:aws:sms-voice:{REGION}:{ACCOUNT_ID}:pool/{absent_pool}");
    let absent_list_arn = format!("arn:aws:sms-voice:{REGION}:{ACCOUNT_ID}:opt-out-list/Unused");
    let cases: &[(&str, String, serde_json::Value, &str, String)] = &[
        (
            "a pool the account does not hold, named by id",
            absent_pool.to_string(),
            serde_json::json!({"SharedRoutesEnabled": true}),
            "pool",
            absent_pool.to_string(),
        ),
        (
            "a pool the account does not hold, named by ARN",
            absent_pool_arn,
            serde_json::json!({"SharedRoutesEnabled": true}),
            "pool",
            absent_pool.to_string(),
        ),
        (
            "an opt-out list the account does not hold, named by name",
            pool_id.clone(),
            serde_json::json!({"OptOutListName": "Unused"}),
            "opt-out-list",
            "Unused".to_string(),
        ),
        (
            "an opt-out list the account does not hold, named by ARN",
            pool_id.clone(),
            serde_json::json!({"OptOutListName": absent_list_arn, "SharedRoutesEnabled": true}),
            "opt-out-list",
            "Unused".to_string(),
        ),
    ];

    for (case, named, patch, resource_type, resource_id) in cases {
        let (status, body) = emulator.update_pool(named, patch.clone()).await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: expected the modelled not-found, got {status} with {body}"
        );
        assert_eq!(
            (
                member(&body, "Message"),
                member(&body, "ResourceType"),
                member(&body, "ResourceId"),
            ),
            (
                format!(
                    "Resource Not Found - ResourceType=\"{resource_type}\" \
                     ResourceId=\"{resource_id}\""
                ),
                resource_type.to_string(),
                resource_id.clone(),
            ),
            "case {case:?}: the refusal names the resource the request named, got {body}"
        );
    }

    let after = emulator.described_pool(&pool_id).await;
    assert_eq!(
        pool_snapshot(&after),
        before,
        "the refused updates wrote nothing onto the pool, got {after}"
    );
}
