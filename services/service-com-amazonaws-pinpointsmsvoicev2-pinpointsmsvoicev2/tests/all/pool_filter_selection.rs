// SPDX-License-Identifier: CC0-1.0

//! Which pools `DescribePools` selects once `UpdatePool` has written to one, end to end over
//! the wire.
//!
//! Every request goes through [`MultiServiceRouter::dispatch`] as `awsJson1_0` — `POST /`
//! with `X-Amz-Target: PinpointSMSVoiceV2.<Op>` — so these tests exercise routing,
//! deserialization, constraint validation, the handler and serialization, exactly as a real
//! SDK client would reach them.
//!
//! The rule under test: a `PoolFilter` is weighed against the pool's OWN stored attribute, so
//! the pools a filtered read selects are exactly the pools whose attribute carries the value
//! the filter names — which, for a setting `UpdatePool` wrote, is the value that update left
//! behind and no longer the one the pool held before it. Entries combine as AND and one
//! entry's `Values` as OR, and an attribute a pool carries no value for matches no value at
//! all.
//!
//! Its harness is this suite's own: the sibling suites' helpers are private to their
//! modules, and a test target shares nothing it does not export.

use std::sync::Arc;

use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2 as sms_voice;
use sms_voice::ops::types::POOL_FILTER_NAME_VALUES;
use sms_voice::state::POOL_ACTIVE;
use smithy_server_runtime::MultiServiceRouter;
use std::time::Duration;

/// The region these tests sign for, so the ARNs under assertion are not the default one.
const REGION: &str = "eu-west-1";

/// The account id every emulated ARN carries.
const ACCOUNT_ID: &str = emulator_server::EMULATOR_ACCOUNT_ID;

/// The `MessageType` the numbers these tests lease carry, which is therefore the one a pool
/// created around one of them inherits.
const MESSAGE_TYPE: &str = "TRANSACTIONAL";

/// The other `MessageType` the model names, which no pool here holds
/// (`smithy_query(query="shape",shape="MessageType")`: `PROMOTIONAL | TRANSACTIONAL`).
const OTHER_MESSAGE_TYPE: &str = "PROMOTIONAL";

/// The `PoolStatus` a pool leaves once its creation settles, which therefore selects none of
/// these pools (`smithy_query(query="shape",shape="PoolStatus")`: `ACTIVE | CREATING |
/// DELETING`).
const POOL_CREATING: &str = "CREATING";

/// How long a poll for a clock-owed pool status waits before giving up. Generous on purpose:
/// the transition is due a few seconds after the create, and the test waits for the
/// CONDITION, so a loaded host only makes it poll more often, never fail.
const STATUS_DEADLINE: Duration = Duration::from_secs(60);

/// How long one poll waits before looking again.
const STATUS_POLL_INTERVAL: Duration = Duration::from_millis(50);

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
            serde_json::from_slice(response.body()).unwrap_or_else(|error| {
                panic!(
                    "{operation} answered a body that is not JSON ({error}): {}",
                    String::from_utf8_lossy(response.body())
                )
            })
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

    /// Open a pool around a freshly leased number and answer its `PoolId`, without waiting for
    /// the status transition the clock owes it.
    async fn open_pool(&self) -> String {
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
        member(&created, "PoolId")
    }

    /// Create one opt-out list and answer its name back.
    async fn create_list(&self, name: &str) -> String {
        let created = self
            .ok("CreateOptOutList", serde_json::json!({"OptOutListName": name}))
            .await;
        member(&created, "OptOutListName")
    }

    /// Write one patch onto one pool, requiring the update to be served.
    async fn update_pool(&self, pool_id: &str, patch: serde_json::Value) {
        let mut body = serde_json::json!({"PoolId": pool_id});
        for (name, value) in patch.as_object().expect("the patch is a JSON object") {
            body[name] = value.clone();
        }
        self.ok("UpdatePool", body).await;
    }

    /// The pools one read reports, in the order it reports them.
    async fn pools(&self, request: serde_json::Value) -> Vec<serde_json::Value> {
        let described = self.ok("DescribePools", request).await;
        described
            .get("Pools")
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| panic!("expected a Pools list in {described}"))
            .clone()
    }

    /// The `PoolId`s a filtered read selects, in the order it reports them.
    async fn filtered_ids(&self, filters: serde_json::Value) -> Vec<String> {
        self.pools(serde_json::json!({"Filters": filters}))
            .await
            .iter()
            .map(|pool| member(pool, "PoolId"))
            .collect()
    }

    /// The `PoolId`s of every pool the account holds whose `member_name` carries `value`, in
    /// the order an unfiltered read reports them — what a filter on that attribute and that
    /// value has to select.
    async fn ids_carrying(&self, member_name: &str, value: &str) -> Vec<String> {
        self.pools(serde_json::json!({}))
            .await
            .iter()
            .filter(|pool| filter_value(pool, member_name).as_deref() == Some(value))
            .map(|pool| member(pool, "PoolId"))
            .collect()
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

    /// The one pool `pool_id` names, as `DescribePools` reports it.
    async fn described_pool(&self, pool_id: &str) -> serde_json::Value {
        let pools = self
            .pools(serde_json::json!({"PoolIds": [pool_id]}))
            .await;
        assert_eq!(
            pools.len(),
            1,
            "DescribePools of {pool_id} reports exactly that pool, got {pools:?}"
        );
        pools[0].clone()
    }
}

/// A string member of a response body.
fn member(body: &serde_json::Value, name: &str) -> String {
    body.get(name)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("expected a string member {name} in {body}"))
        .to_string()
}

/// The value a filter on one reported pool member is weighed against: a boolean member as
/// `"true"` / `"false"` and a string member as it stands, and `None` for a member the pool
/// carries no value for.
fn filter_value(pool: &serde_json::Value, member_name: &str) -> Option<String> {
    match pool.get(member_name) {
        Some(serde_json::Value::Bool(flag)) => Some(flag.to_string()),
        Some(serde_json::Value::String(text)) => Some(text.clone()),
        _ => None,
    }
}

/// One row of the table: a `PoolFilterName`, the `PoolInformation` member that attribute is
/// reported as, the `UpdatePool` member that writes it, and the value to write.
struct Row {
    case: &'static str,
    filter_name: &'static str,
    pool_member: &'static str,
    update_member: &'static str,
    value: serde_json::Value,
}

/// Every setting `UpdatePool` writes that a `PoolFilter` can be weighed against, each written
/// in turn onto one pool while a second pool of the account keeps what it was created with:
/// after each write, a filter on that attribute selects exactly the pools whose attribute
/// carries the value it names — the updated pool under its new value, and no longer under the
/// value it held before.
#[tokio::test]
async fn every_filter_follows_the_setting_the_update_wrote() {
    let emulator = Emulator::new();
    // Both pools are opened before either is waited on, so the two clock-owed transitions run
    // together rather than one after the other.
    let updated = emulator.open_pool().await;
    let untouched = emulator.open_pool().await;
    emulator.pool_at_status(&updated, POOL_ACTIVE).await;
    emulator.pool_at_status(&untouched, POOL_ACTIVE).await;
    let other_list = emulator.create_list("Promotions").await;

    // `TwoWayChannelArn` is `len 20..2048, ^\S+$`, so the channel this pool receives into is
    // at least twenty characters long.
    let channel_arn = format!("arn:aws:sns:{REGION}:{ACCOUNT_ID}:two-way-inbound");
    // One row per filterable setting `UpdatePool` carries, the booleans in both directions.
    // The channel comes first: two-way messaging and self-managed opt-outs both need one.
    let rows = vec![
        Row {
            case: "the two-way channel a pool receives into",
            filter_name: "two-way-channel-arn",
            pool_member: "TwoWayChannelArn",
            update_member: "TwoWayChannelArn",
            value: serde_json::json!(channel_arn),
        },
        Row {
            case: "two-way messaging turned on",
            filter_name: "two-way-enabled",
            pool_member: "TwoWayEnabled",
            update_member: "TwoWayEnabled",
            value: serde_json::json!(true),
        },
        Row {
            case: "self-managed opt-outs turned on",
            filter_name: "self-managed-opt-outs-enabled",
            pool_member: "SelfManagedOptOutsEnabled",
            update_member: "SelfManagedOptOutsEnabled",
            value: serde_json::json!(true),
        },
        Row {
            case: "shared routes turned on",
            filter_name: "shared-routes-enabled",
            pool_member: "SharedRoutesEnabled",
            update_member: "SharedRoutesEnabled",
            value: serde_json::json!(true),
        },
        Row {
            case: "deletion protection turned on",
            filter_name: "deletion-protection-enabled",
            pool_member: "DeletionProtectionEnabled",
            update_member: "DeletionProtectionEnabled",
            value: serde_json::json!(true),
        },
        Row {
            case: "another opt-out list of the account",
            filter_name: "opt-out-list-name",
            pool_member: "OptOutListName",
            update_member: "OptOutListName",
            value: serde_json::json!(other_list),
        },
        Row {
            case: "two-way messaging turned back off",
            filter_name: "two-way-enabled",
            pool_member: "TwoWayEnabled",
            update_member: "TwoWayEnabled",
            value: serde_json::json!(false),
        },
        Row {
            case: "deletion protection turned back off",
            filter_name: "deletion-protection-enabled",
            pool_member: "DeletionProtectionEnabled",
            update_member: "DeletionProtectionEnabled",
            value: serde_json::json!(false),
        },
    ];

    for row in rows {
        let case = row.case;
        assert!(
            POOL_FILTER_NAME_VALUES.contains(&row.filter_name),
            "case {case:?}: {} is a modelled PoolFilterName, got {POOL_FILTER_NAME_VALUES:?}",
            row.filter_name
        );
        let before = filter_value(&emulator.described_pool(&updated).await, row.pool_member);
        let mut patch = serde_json::Map::new();
        patch.insert(row.update_member.to_string(), row.value.clone());
        emulator
            .update_pool(&updated, serde_json::Value::Object(patch))
            .await;

        let written = filter_value(&emulator.described_pool(&updated).await, row.pool_member);
        let wanted = match &row.value {
            serde_json::Value::Bool(flag) => flag.to_string(),
            serde_json::Value::String(text) => text.clone(),
            other => panic!("case {case:?}: the row writes a boolean or a string, not {other}"),
        };
        assert_eq!(
            written.as_deref(),
            Some(wanted.as_str()),
            "case {case:?}: the update wrote {wanted:?} onto {}, got {written:?}",
            row.pool_member
        );

        // The filtered read selects exactly the pools whose attribute carries that value,
        // which after this write includes the pool it was written to.
        let expected = emulator.ids_carrying(row.pool_member, &wanted).await;
        let selected = emulator
            .filtered_ids(serde_json::json!([{"Name": row.filter_name, "Values": [wanted]}]))
            .await;
        assert_eq!(
            selected, expected,
            "case {case:?}: filtering {} on {wanted:?} selects the pools carrying it, got \
             {selected:?}",
            row.filter_name
        );
        assert!(
            selected.contains(&updated),
            "case {case:?}: filtering {} on {wanted:?} selects the updated pool {updated}, got \
             {selected:?}",
            row.filter_name
        );

        // And no longer under the value the pool carried before the write.
        if let Some(before) = before.filter(|before| *before != wanted) {
            let expected = emulator.ids_carrying(row.pool_member, &before).await;
            let selected = emulator
                .filtered_ids(
                    serde_json::json!([{"Name": row.filter_name, "Values": [before.clone()]}]),
                )
                .await;
            assert_eq!(
                selected, expected,
                "case {case:?}: filtering {} on the superseded {before:?} selects the pools \
                 still carrying it, got {selected:?}",
                row.filter_name
            );
            assert!(
                !selected.contains(&updated),
                "case {case:?}: filtering {} on the superseded {before:?} no longer selects \
                 {updated}, got {selected:?}",
                row.filter_name
            );
        }
    }

    // The pool nobody updated is still selected by every attribute it was created with, so a
    // write to one pool moves only that pool between the filters' answers.
    let created_with = emulator.described_pool(&untouched).await;
    for filter_name in POOL_FILTER_NAME_VALUES {
        let pool_member = reported_member(filter_name);
        let Some(value) = filter_value(&created_with, pool_member) else {
            // An attribute the pool carries no value for is weighed in its own case below.
            continue;
        };
        let selected = emulator
            .filtered_ids(serde_json::json!([{"Name": filter_name, "Values": [value.clone()]}]))
            .await;
        assert!(
            selected.contains(&untouched),
            "filtering {filter_name} on {value:?} still selects the untouched pool {untouched}, \
             got {selected:?}"
        );
    }
}

/// The `PoolInformation` member one `PoolFilterName` is weighed against. The names are the
/// model's `PoolFilterName` enum (`smithy_query(query="shape",shape="PoolFilterName")`),
/// re-exported as `POOL_FILTER_NAME_VALUES`, each the kebab-case spelling of the member
/// `PoolInformation` reports it as (`smithy_query(query="shape",shape="PoolInformation")`).
fn reported_member(filter_name: &str) -> &'static str {
    match filter_name {
        "status" => "Status",
        "message-type" => "MessageType",
        "two-way-enabled" => "TwoWayEnabled",
        "self-managed-opt-outs-enabled" => "SelfManagedOptOutsEnabled",
        "opt-out-list-name" => "OptOutListName",
        "shared-routes-enabled" => "SharedRoutesEnabled",
        "deletion-protection-enabled" => "DeletionProtectionEnabled",
        "two-way-channel-arn" => "TwoWayChannelArn",
        other => panic!("{other} is not a modelled PoolFilterName"),
    }
}

/// Filter entries narrow TOGETHER and one entry's values narrow apart: a read carrying two
/// entries selects the pools matching both, and a read carrying one entry with two values
/// selects the pools matching either. A value no pool carries selects none, and an attribute a
/// pool carries no value for is matched by no value at all.
#[tokio::test]
async fn filters_combine_as_and_across_entries_and_or_within_one_entry() {
    let emulator = Emulator::new();
    let receiving = emulator.open_pool().await;
    let plain = emulator.open_pool().await;
    emulator.pool_at_status(&receiving, POOL_ACTIVE).await;
    emulator.pool_at_status(&plain, POOL_ACTIVE).await;

    let channel_arn = format!("arn:aws:sns:{REGION}:{ACCOUNT_ID}:two-way-inbound");
    let absent_arn = format!("arn:aws:sns:{REGION}:{ACCOUNT_ID}:nothing-receives-here");
    emulator
        .update_pool(
            &receiving,
            serde_json::json!({
                "TwoWayChannelArn": channel_arn,
                "TwoWayEnabled": true,
                "SharedRoutesEnabled": true,
            }),
        )
        .await;

    let both = emulator.pools(serde_json::json!({})).await;
    let both: Vec<String> = both.iter().map(|pool| member(pool, "PoolId")).collect();
    let only_receiving = vec![receiving.clone()];
    let none: Vec<String> = Vec::new();

    let cases: Vec<(&str, serde_json::Value, Vec<String>)> = vec![
        (
            "both entries match one pool",
            serde_json::json!([
                {"Name": "two-way-enabled", "Values": ["true"]},
                {"Name": "shared-routes-enabled", "Values": ["true"]},
            ]),
            only_receiving.clone(),
        ),
        (
            "two entries no one pool matches at once",
            serde_json::json!([
                {"Name": "two-way-enabled", "Values": ["true"]},
                {"Name": "shared-routes-enabled", "Values": ["false"]},
            ]),
            none.clone(),
        ),
        (
            "one entry naming both values of the attribute",
            serde_json::json!([{"Name": "two-way-enabled", "Values": ["true", "false"]}]),
            both.clone(),
        ),
        (
            "the status every settled pool holds",
            serde_json::json!([{"Name": "status", "Values": [POOL_ACTIVE]}]),
            both.clone(),
        ),
        (
            "a status no pool of the account holds",
            serde_json::json!([{"Name": "status", "Values": [POOL_CREATING]}]),
            none.clone(),
        ),
        (
            "the message type both pools inherited",
            serde_json::json!([{"Name": "message-type", "Values": [MESSAGE_TYPE]}]),
            both.clone(),
        ),
        (
            "the other modelled message type",
            serde_json::json!([{"Name": "message-type", "Values": [OTHER_MESSAGE_TYPE]}]),
            none.clone(),
        ),
        (
            "the channel one pool receives into",
            serde_json::json!([{"Name": "two-way-channel-arn", "Values": [channel_arn.clone()]}]),
            only_receiving.clone(),
        ),
        (
            "a channel no pool receives into",
            serde_json::json!([{"Name": "two-way-channel-arn", "Values": [absent_arn]}]),
            none.clone(),
        ),
        (
            "either the channel or one nothing receives into",
            serde_json::json!([{
                "Name": "two-way-channel-arn",
                "Values": [channel_arn, "arn:aws:sns:eu-west-1:000000000000:elsewhere"],
            }]),
            only_receiving.clone(),
        ),
        (
            "no entry at all",
            serde_json::json!([]),
            both.clone(),
        ),
    ];

    assert_eq!(
        both.len(),
        2,
        "the account holds the two pools these cases are weighed against, got {both:?}"
    );
    for (case, filters, wanted) in cases {
        let selected = emulator.filtered_ids(filters.clone()).await;
        assert_eq!(
            selected, wanted,
            "case {case:?}: filtering on {filters} expected {wanted:?}, got {selected:?}"
        );
    }

    // The pool that receives into nothing carries no `TwoWayChannelArn` at all, so no value of
    // that attribute selects it.
    let plain_pool = emulator.described_pool(&plain).await;
    assert_eq!(
        filter_value(&plain_pool, "TwoWayChannelArn"),
        None,
        "the pool nobody gave a channel carries none, got {plain_pool}"
    );
}
