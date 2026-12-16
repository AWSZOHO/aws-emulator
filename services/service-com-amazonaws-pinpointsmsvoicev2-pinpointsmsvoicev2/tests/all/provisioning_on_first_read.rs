// SPDX-License-Identifier: CC0-1.0

//! What the read FOLLOWING a create reports, end to end over the wire.
//!
//! Every request goes through [`MultiServiceRouter::dispatch`] as `awsJson1_0` — `POST /`
//! with `X-Amz-Target: PinpointSMSVoiceV2.<Op>` — so these tests exercise routing,
//! deserialization, constraint validation, the handler and serialization, exactly as a real
//! SDK client would reach them.
//!
//! The rule under test: how long a resource stays in the non-terminal status its create is
//! answered with follows from what still has to be provisioned for it. A number this service
//! serves itself has nothing to provision, so the read following the request already reports
//! it `ACTIVE`; a pool, which is a container created around an origination identity that
//! already exists, is as ready as that identity, so a pool built on such a number reads
//! `ACTIVE` on the read following the create. A number a carrier has to provision is still
//! coming up and reaches `ACTIVE` on its own, with the pool on it following.
//!
//! Its harness is this suite's own: the sibling suites' helpers are private to their
//! modules, and a test target shares nothing it does not export.

use std::sync::Arc;
use std::time::Duration;

use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2 as sms_voice;
use sms_voice::state::{NUMBER_ACTIVE, NUMBER_PENDING, POOL_ACTIVE, POOL_CREATING};
use smithy_server_runtime::MultiServiceRouter;

/// The region these tests sign for.
const REGION: &str = "eu-west-1";

/// How long a poll for a clock-owed status waits before giving up. Generous on purpose: the
/// transition is due a few seconds after the create, and the test waits for the CONDITION, so
/// a loaded host only makes it poll more often, never fail.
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
            // The SigV4 credential scope is what routes the request to this service and what
            // names the region its ARNs carry.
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

    /// Request one number as the row describes it, answering the create's own response.
    async fn request_number(&self, row: &Lease) -> serde_json::Value {
        self.ok(
            "RequestPhoneNumber",
            serde_json::json!({
                "IsoCountryCode": row.iso_country_code,
                "MessageType": MESSAGE_TYPE,
                "NumberCapabilities": row.number_capabilities,
                "NumberType": row.number_type,
                "DeletionProtectionEnabled": false,
            }),
        )
        .await
    }

    /// The one number `id` names, as `DescribePhoneNumbers` reports it.
    async fn described_number(&self, id: &str) -> serde_json::Value {
        let described = self
            .ok(
                "DescribePhoneNumbers",
                serde_json::json!({"PhoneNumberIds": [id]}),
            )
            .await;
        one_of(&described, "PhoneNumbers", id)
    }

    /// The one pool `id` names, as `DescribePools` reports it.
    async fn described_pool(&self, id: &str) -> serde_json::Value {
        let described = self
            .ok("DescribePools", serde_json::json!({"PoolIds": [id]}))
            .await;
        one_of(&described, "Pools", id)
    }

    /// Open a pool around one origination identity, answering the create's own response.
    async fn create_pool(&self, identity: &str) -> serde_json::Value {
        self.ok(
            "CreatePool",
            serde_json::json!({
                "OriginationIdentity": identity,
                "IsoCountryCode": "US",
                "MessageType": MESSAGE_TYPE,
            }),
        )
        .await
    }

    /// The number `id` names once its `Status` is `status`, polled for rather than waited
    /// out: the transition is the clock's, so the test looks again until the condition holds
    /// or [`STATUS_DEADLINE`] passes.
    async fn number_at_status(&self, id: &str, status: &str) -> serde_json::Value {
        self.at_status(status, || self.described_number(id)).await
    }

    /// The pool `id` names once its `Status` is `status`, polled for exactly as
    /// [`Self::number_at_status`] polls a number.
    async fn pool_at_status(&self, id: &str, status: &str) -> serde_json::Value {
        self.at_status(status, || self.described_pool(id)).await
    }

    /// Look again until the read reports `status` or [`STATUS_DEADLINE`] passes.
    async fn at_status<F, Fut>(&self, status: &str, read: F) -> serde_json::Value
    where
        F: Fn() -> Fut,
        Fut: std::future::Future<Output = serde_json::Value>,
    {
        let deadline = std::time::Instant::now() + STATUS_DEADLINE;
        loop {
            let resource = read().await;
            if member(&resource, "Status") == status {
                return resource;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the resource never reached Status {status:?}, last read {resource}"
            );
            tokio::time::sleep(STATUS_POLL_INTERVAL).await;
        }
    }
}

/// The `MessageType` every number these tests lease carries, which is therefore the one a
/// pool created around one of them inherits. `RequestPhoneNumber$NumberType` documents it as
/// the one a `SIMULATOR` request must carry.
const MESSAGE_TYPE: &str = "TRANSACTIONAL";

/// One row of the lease table: a kind of number asked for, and the shape it is asked for in.
struct Lease {
    case: &'static str,
    iso_country_code: &'static str,
    number_capabilities: &'static [&'static str],
    number_type: &'static str,
}

/// The leases of a number this service serves ITSELF, rows differing along everything the
/// rule generalises over that is not the number type: the country the number is leased for
/// and the capabilities it holds (`smithy_query(query="shape",shape="NumberCapability")` for
/// the value set).
const SELF_SERVED_LEASES: &[Lease] = &[
    Lease {
        case: "a US simulator number that sends text",
        iso_country_code: "US",
        number_capabilities: &["SMS"],
        number_type: "SIMULATOR",
    },
    Lease {
        case: "a US simulator number that sends text and voice",
        iso_country_code: "US",
        number_capabilities: &["SMS", "VOICE"],
        number_type: "SIMULATOR",
    },
    Lease {
        case: "a simulator number leased for another country",
        iso_country_code: "GB",
        number_capabilities: &["SMS"],
        number_type: "SIMULATOR",
    },
];

/// The leases of a number a CARRIER has to provision: every other `RequestableNumberType`
/// (`smithy_query(query="shape",shape="RequestableNumberType")`).
const CARRIER_LEASES: &[Lease] = &[
    Lease {
        case: "a US long code that sends text",
        iso_country_code: "US",
        number_capabilities: &["SMS"],
        number_type: "LONG_CODE",
    },
    Lease {
        case: "a US toll-free number",
        iso_country_code: "US",
        number_capabilities: &["SMS"],
        number_type: "TOLL_FREE",
    },
    Lease {
        case: "a US 10DLC number that sends text and media",
        iso_country_code: "US",
        number_capabilities: &["SMS", "MMS"],
        number_type: "TEN_DLC",
    },
];

/// A number this service serves itself, and a pool built on it, are reported in their
/// terminal status by the SINGLE read that follows the create — while the create itself is
/// still answered with the status the resource was minted in.
#[tokio::test]
async fn a_self_served_number_and_the_pool_on_it_read_active_on_the_first_read() {
    let emulator = Emulator::new();
    for row in SELF_SERVED_LEASES {
        let case = row.case;
        let requested = emulator.request_number(row).await;
        assert_eq!(
            member(&requested, "Status"),
            NUMBER_PENDING,
            "case {case:?}: the request itself is answered with the lease still coming up, got \
             {requested}"
        );

        // ONE read, with nothing waited out in between.
        let id = member(&requested, "PhoneNumberId");
        let first_read = emulator.described_number(&id).await;
        assert_eq!(
            member(&first_read, "Status"),
            NUMBER_ACTIVE,
            "case {case:?}: a number this service serves itself needs no provisioning, so the \
             read following the request reports it active, got {first_read}"
        );

        let created = emulator.create_pool(&id).await;
        assert_eq!(
            member(&created, "Status"),
            POOL_CREATING,
            "case {case:?}: the create itself is answered with the pool still coming up, got \
             {created}"
        );
        let pool_id = member(&created, "PoolId");
        let first_pool_read = emulator.described_pool(&pool_id).await;
        assert_eq!(
            member(&first_pool_read, "Status"),
            POOL_ACTIVE,
            "case {case:?}: a pool around an identity that needs no provisioning is active on \
             the read following the create, got {first_pool_read}"
        );
    }
}

/// A number a carrier has to provision is answered still coming up and reaches its terminal
/// status without anybody asking, and the pool built on it follows it there.
#[tokio::test]
async fn a_carrier_provisioned_number_and_the_pool_on_it_settle_on_their_own() {
    let emulator = Emulator::new();
    for row in CARRIER_LEASES {
        let case = row.case;
        let requested = emulator.request_number(row).await;
        assert_eq!(
            member(&requested, "Status"),
            NUMBER_PENDING,
            "case {case:?}: the request itself is answered with the lease still coming up, got \
             {requested}"
        );
        let id = member(&requested, "PhoneNumberId");

        // The pool is created in the same breath, around a number that is still coming up.
        let created = emulator.create_pool(&id).await;
        assert_eq!(
            member(&created, "Status"),
            POOL_CREATING,
            "case {case:?}: the create itself is answered with the pool still coming up, got \
             {created}"
        );
        let pool_id = member(&created, "PoolId");

        // Both transitions are owed by the clock, so they arrive without anybody asking.
        let active = emulator.number_at_status(&id, NUMBER_ACTIVE).await;
        assert_eq!(
            member(&active, "NumberType"),
            row.number_type,
            "case {case:?}: the settled read reports the number that was leased, got {active}"
        );
        let active_pool = emulator.pool_at_status(&pool_id, POOL_ACTIVE).await;
        assert_eq!(
            member(&active_pool, "PoolId"),
            pool_id,
            "case {case:?}: the settled read reports the pool that was created, got \
             {active_pool}"
        );
    }
}

/// A string member of a response body.
fn member(body: &serde_json::Value, name: &str) -> String {
    body.get(name)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_else(|| panic!("expected a string member {name} in {body}"))
        .to_string()
}

/// The single element of a describe's list, reported under `list`.
fn one_of(body: &serde_json::Value, list: &str, id: &str) -> serde_json::Value {
    let reported = body
        .get(list)
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("expected a {list} list in {body}"));
    assert_eq!(
        reported.len(),
        1,
        "a describe of {id} reports exactly that resource, got {body}"
    );
    reported[0].clone()
}
