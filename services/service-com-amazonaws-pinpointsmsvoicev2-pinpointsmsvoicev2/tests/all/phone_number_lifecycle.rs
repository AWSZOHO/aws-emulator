// SPDX-License-Identifier: CC0-1.0

//! The phone-number lifecycle, end to end over the wire.
//!
//! Every request goes through [`MultiServiceRouter::dispatch`] as `awsJson1_0` — `POST /`
//! with `X-Amz-Target: PinpointSMSVoiceV2.<Op>` — so these tests exercise routing,
//! deserialization, constraint validation, the handler and serialization, exactly as a real
//! SDK client would reach them.
//!
//! The rules under test:
//!
//! * a requested number is answered in the non-terminal `PENDING` status and reaches
//!   `ACTIVE` without anybody asking, so a client that waits for a usable number has
//!   something to wait for;
//! * what a number reports about itself follows from the KIND of number it is: the monthly
//!   lease price published for its type and country, and one rate limit per capability it
//!   holds;
//! * a number is an origination identity of at most one pool: the membership an associate
//!   records is reported by every later read and cleared by a disassociate, which leaves the
//!   number itself untouched — and a pool keeps at least one phone number, so its last one
//!   cannot be taken out;
//! * while a pool still holds a number, releasing it is refused with the modelled conflict
//!   naming the number; once it is out of the pool the release is served, and it reports the
//!   number in the terminal `DELETED` status.
//!
//! Its harness is this suite's own: the sibling suites' helpers are private to their
//! modules, and a test target shares nothing it does not export.

use std::sync::Arc;
use std::time::Duration;

use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2 as sms_voice;
use sms_voice::state::{NUMBER_ACTIVE, NUMBER_DELETED, NUMBER_PENDING};
use smithy_server_runtime::MultiServiceRouter;

/// The region these tests sign for, so the ARNs under assertion are not the default one.
const REGION: &str = "ap-south-1";

/// The `MessageType` the numbers these tests lease carry, which is therefore the one a pool
/// created around one of them inherits.
const MESSAGE_TYPE: &str = "TRANSACTIONAL";

/// How long a poll for a clock-owed number status waits before giving up. Generous on
/// purpose: the transition is due a few seconds after the request, and the test waits for
/// the CONDITION, so a loaded host only makes it poll more often, never fail.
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

    /// Lease one US simulator number that can send text, the plainest lease there is, and
    /// answer its `PhoneNumberId`.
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

    /// The one number `id` names, as `DescribePhoneNumbers` reports it.
    async fn described(&self, id: &str) -> serde_json::Value {
        let described = self
            .ok(
                "DescribePhoneNumbers",
                serde_json::json!({"PhoneNumberIds": [id]}),
            )
            .await;
        let numbers = described
            .get("PhoneNumbers")
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| panic!("expected a PhoneNumbers list in {described}"));
        assert_eq!(
            numbers.len(),
            1,
            "DescribePhoneNumbers of {id} reports exactly that number, got {described}"
        );
        numbers[0].clone()
    }

    /// The number `id` names once its `Status` is `status`, polled for rather than waited
    /// out: the transition is the clock's, so the test looks again until the condition holds
    /// or [`STATUS_DEADLINE`] passes.
    async fn number_at_status(&self, id: &str, status: &str) -> serde_json::Value {
        let deadline = std::time::Instant::now() + STATUS_DEADLINE;
        loop {
            let number = self.described(id).await;
            if member(&number, "Status") == status {
                return number;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "number {id} never reached Status {status:?}, last read {number}"
            );
            tokio::time::sleep(STATUS_POLL_INTERVAL).await;
        }
    }

    /// Open a pool around one origination identity and answer its `PoolId`.
    async fn create_pool(&self, identity: &str) -> String {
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

    /// Associate one origination identity with one pool, answering `(http status, body)`
    /// either way.
    async fn associate(&self, pool_id: &str, identity: &str) -> (u16, serde_json::Value) {
        self.call(
            "AssociateOriginationIdentity",
            serde_json::json!({"PoolId": pool_id, "OriginationIdentity": identity}),
        )
        .await
    }

    /// Take one origination identity back out of one pool, answering `(http status, body)`
    /// either way.
    async fn disassociate(&self, pool_id: &str, identity: &str) -> (u16, serde_json::Value) {
        self.call(
            "DisassociateOriginationIdentity",
            serde_json::json!({"PoolId": pool_id, "OriginationIdentity": identity}),
        )
        .await
    }

    /// Release one number, answering `(http status, body)` either way.
    async fn release(&self, id: &str) -> (u16, serde_json::Value) {
        self.call("ReleasePhoneNumber", serde_json::json!({"PhoneNumberId": id}))
            .await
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

/// One row of the lease table: what is asked for, and what the kind of number asked for is
/// published to cost and allowed to send.
struct Lease {
    case: &'static str,
    iso_country_code: &'static str,
    message_type: &'static str,
    number_capabilities: &'static [&'static str],
    number_type: &'static str,
    monthly_leasing_price: &'static str,
    rate_limit: i64,
}

/// The lease table: rows differing along everything the rule generalises over — the number
/// type, the country it is leased for, and how many capabilities it holds. The prices and
/// rates are the published United States figures per `NumberType`
/// (`smithy_query(query="shape",shape="NumberType,NumberCapability")` for the value sets).
const LEASES: &[Lease] = &[
    Lease {
        case: "a US simulator number that sends text",
        iso_country_code: "US",
        message_type: "TRANSACTIONAL",
        number_capabilities: &["SMS"],
        number_type: "SIMULATOR",
        monthly_leasing_price: "1.00",
        rate_limit: 1,
    },
    Lease {
        case: "a US long code that sends text and voice",
        iso_country_code: "US",
        message_type: "PROMOTIONAL",
        number_capabilities: &["SMS", "VOICE"],
        number_type: "LONG_CODE",
        monthly_leasing_price: "1.00",
        rate_limit: 1,
    },
    Lease {
        case: "a US toll-free number",
        iso_country_code: "US",
        message_type: "TRANSACTIONAL",
        number_capabilities: &["SMS"],
        number_type: "TOLL_FREE",
        monthly_leasing_price: "2.00",
        rate_limit: 3,
    },
    Lease {
        case: "a US 10DLC number that sends text and media",
        iso_country_code: "US",
        message_type: "PROMOTIONAL",
        number_capabilities: &["SMS", "MMS"],
        number_type: "TEN_DLC",
        monthly_leasing_price: "2.00",
        rate_limit: 1,
    },
    Lease {
        case: "a toll-free number in a country the price list does not carry",
        iso_country_code: "GB",
        message_type: "TRANSACTIONAL",
        number_capabilities: &["SMS"],
        number_type: "TOLL_FREE",
        monthly_leasing_price: "2.00",
        rate_limit: 3,
    },
];

/// Every lease is answered in `PENDING`, reaches `ACTIVE` on its own, and reports the lease
/// price and the per-capability send rates its kind of number is published at — not one
/// figure for all of them.
#[tokio::test]
async fn a_lease_is_pending_then_active_and_reports_its_own_price_and_rates() {
    let emulator = Emulator::new();
    for row in LEASES {
        let requested = emulator
            .ok(
                "RequestPhoneNumber",
                serde_json::json!({
                    "IsoCountryCode": row.iso_country_code,
                    "MessageType": row.message_type,
                    "NumberCapabilities": row.number_capabilities,
                    "NumberType": row.number_type,
                }),
            )
            .await;
        let id = member(&requested, "PhoneNumberId");
        let case = row.case;
        assert_eq!(
            member(&requested, "Status"),
            NUMBER_PENDING,
            "case {case:?}: a fresh lease is still being provisioned, got {requested}"
        );
        assert_eq!(
            member(&requested, "MonthlyLeasingPrice"),
            row.monthly_leasing_price,
            "case {case:?}: expected the published lease price {:?}, got {requested}",
            row.monthly_leasing_price
        );

        // The transition to `ACTIVE` is owed by the clock, so it arrives without anybody
        // asking for it.
        let active = emulator.number_at_status(&id, NUMBER_ACTIVE).await;
        assert_eq!(
            member(&active, "MonthlyLeasingPrice"),
            row.monthly_leasing_price,
            "case {case:?}: a read reports the same lease price, got {active}"
        );
        let expected_rates: serde_json::Value = row
            .number_capabilities
            .iter()
            .map(|capability| ((*capability).to_string(), serde_json::json!(row.rate_limit)))
            .collect::<serde_json::Map<String, serde_json::Value>>()
            .into();
        assert_eq!(
            active.get("MessagingLimits"),
            Some(&serde_json::json!({"RateLimits": expected_rates})),
            "case {case:?}: expected one rate limit per capability at {}/s, got {active}",
            row.rate_limit
        );
    }
}

/// A number joins exactly one pool, every later read reports that membership, and taking it
/// back out leaves the number itself — its status, its price and its rates — as it was.
#[tokio::test]
async fn pool_membership_is_recorded_reported_and_cleared() {
    let emulator = Emulator::new();
    let first = emulator.lease().await;
    let second = emulator.lease().await;
    // The pool is created around the first number, which is what makes that number an
    // origination identity of it.
    let pool_id = emulator.create_pool(&first).await;
    assert_eq!(
        emulator.described(&first).await.get("PoolId"),
        Some(&serde_json::json!(pool_id)),
        "the number a pool is created around reports that pool"
    );
    assert_eq!(
        emulator.described(&second).await.get("PoolId"),
        None,
        "a number no pool holds reports no pool"
    );

    let (status, associated) = emulator.associate(&pool_id, &second).await;
    assert_eq!(
        status, 200,
        "AssociateOriginationIdentity: expected HTTP 200, got {status} with {associated}"
    );
    assert_eq!(
        (
            member(&associated, "PoolId"),
            member(&associated, "OriginationIdentity"),
            member(&associated, "IsoCountryCode"),
        ),
        (pool_id.clone(), second.clone(), "US".to_string()),
        "AssociateOriginationIdentity: expected the two resources it joined, got {associated}"
    );
    let described = emulator.described(&second).await;
    assert_eq!(
        described.get("PoolId"),
        Some(&serde_json::json!(pool_id)),
        "an associated number reports the pool that holds it, got {described}"
    );

    // Out of the pool again: only the linkage goes.
    let before = emulator.number_at_status(&second, NUMBER_ACTIVE).await;
    let (status, freed) = emulator.disassociate(&pool_id, &second).await;
    assert_eq!(
        status, 200,
        "DisassociateOriginationIdentity: expected HTTP 200, got {status} with {freed}"
    );
    assert_eq!(
        (
            member(&freed, "PoolId"),
            member(&freed, "OriginationIdentity"),
        ),
        (pool_id.clone(), second.clone()),
        "DisassociateOriginationIdentity: expected the two resources it separated, got {freed}"
    );
    let after = emulator.described(&second).await;
    assert_eq!(
        after.get("PoolId"),
        None,
        "a disassociated number reports no pool, got {after}"
    );
    for carried in [
        "Status",
        "PhoneNumber",
        "MonthlyLeasingPrice",
        "NumberType",
        "OptOutListName",
    ] {
        assert_eq!(
            after.get(carried),
            before.get(carried),
            "{carried} must survive the disassociation unchanged, got {after}"
        );
    }
    assert_eq!(
        after.get("MessagingLimits"),
        before.get("MessagingLimits"),
        "MessagingLimits must survive the disassociation unchanged, got {after}"
    );
}

/// One refused row: the answer the emulator gave, and the refusal it must be. `reason` is
/// `None` where the refusal carries no `ConflictExceptionReason` — a not-found names the
/// resource instead.
struct Refusal {
    case: &'static str,
    answered: (u16, serde_json::Value),
    status: u16,
    code: &'static str,
    reason: Option<&'static str>,
}

/// An associate that cannot be served is refused with the reason the model names for it, and
/// changes nothing.
#[tokio::test]
async fn an_association_that_cannot_be_served_is_refused_by_its_own_reason() {
    let emulator = Emulator::new();
    let pooled = emulator.lease().await;
    let other = emulator.lease().await;
    let standalone = emulator.lease().await;
    let pool_id = emulator.create_pool(&pooled).await;
    let other_pool_id = emulator.create_pool(&other).await;

    let cases: Vec<Refusal> = vec![
        Refusal {
            case: "a number already in another pool",
            answered: emulator.associate(&other_pool_id, &pooled).await,
            status: 400,
            code: "ConflictException",
            reason: Some("PHONE_NUMBER_ASSOCIATED_TO_POOL"),
        },
        Refusal {
            case: "a number already in this very pool",
            answered: emulator.associate(&pool_id, &pooled).await,
            status: 400,
            code: "ConflictException",
            reason: Some("RESOURCE_ALREADY_ASSOCIATED"),
        },
        Refusal {
            case: "a pool the account does not hold",
            answered: emulator.associate("pool-0123456789abcdef", &standalone).await,
            status: 400,
            code: "ResourceNotFoundException",
            reason: None,
        },
        Refusal {
            case: "an identity the account does not hold",
            answered: emulator.associate(&pool_id, "pn-0123456789abcdef").await,
            status: 400,
            code: "ResourceNotFoundException",
            reason: None,
        },
        Refusal {
            case: "a disassociate of a number the named pool does not hold",
            answered: emulator.disassociate(&pool_id, &standalone).await,
            status: 400,
            code: "ConflictException",
            reason: Some("PHONE_NUMBER_NOT_ASSOCIATED_TO_POOL"),
        },
        Refusal {
            case: "a disassociate naming the pool that does not hold the number",
            answered: emulator.disassociate(&other_pool_id, &pooled).await,
            status: 400,
            code: "ConflictException",
            reason: Some("PHONE_NUMBER_NOT_ASSOCIATED_TO_POOL"),
        },
        Refusal {
            case: "a disassociate of the pool's last phone number",
            answered: emulator.disassociate(&pool_id, &pooled).await,
            status: 400,
            code: "ConflictException",
            reason: Some("LAST_PHONE_NUMBER"),
        },
    ];
    for refusal in cases {
        let case = refusal.case;
        let (status, body) = refusal.answered;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (refusal.status, refusal.code),
            "case {case:?}: expected HTTP {} {}, got {status} with {body}",
            refusal.status,
            refusal.code
        );
        assert_eq!(
            body.get("Reason").and_then(serde_json::Value::as_str),
            refusal.reason,
            "case {case:?}: expected Reason {:?}, got {body}",
            refusal.reason
        );
    }

    // Nothing moved: each number still reports the pool it belonged to before the refusals.
    assert_eq!(
        emulator.described(&pooled).await.get("PoolId"),
        Some(&serde_json::json!(pool_id)),
        "a refused associate leaves the number where it was"
    );
    assert_eq!(
        emulator.described(&standalone).await.get("PoolId"),
        None,
        "a refused associate joins no pool"
    );
}

/// A pool still holding a number refuses its release, with the modelled conflict naming the
/// number; out of the pool, the release is served and reports the number as `DELETED`.
#[tokio::test]
async fn a_pooled_number_cannot_be_released_until_it_leaves_the_pool() {
    let emulator = Emulator::new();
    // Two numbers in the pool, so taking one out is not taking out the pool's last one.
    let kept = emulator.lease().await;
    let id = emulator.lease().await;
    let pool_id = emulator.create_pool(&kept).await;
    let (status, associated) = emulator.associate(&pool_id, &id).await;
    assert_eq!(
        status, 200,
        "AssociateOriginationIdentity: expected HTTP 200, got {status} with {associated}"
    );
    let leased = emulator.number_at_status(&id, NUMBER_ACTIVE).await;

    let (status, refused) = emulator.release(&id).await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ConflictException"),
        "releasing a pooled number must conflict, got {status} with {refused}"
    );
    assert_eq!(
        (
            refused.get("Reason").and_then(serde_json::Value::as_str),
            refused
                .get("ResourceType")
                .and_then(serde_json::Value::as_str),
            refused
                .get("ResourceId")
                .and_then(serde_json::Value::as_str),
        ),
        (
            Some("PHONE_NUMBER_ASSOCIATED_TO_POOL"),
            Some("phone-number"),
            Some(id.as_str()),
        ),
        "the conflict names the reason and the number it is about, got {refused}"
    );
    assert_eq!(
        member(&refused, "Message"),
        format!(
            "Conflict Occurred - Reason=\"PHONE_NUMBER_ASSOCIATED_TO_POOL\" \
             ResourceType=\"phone-number\" ResourceId=\"{id}\""
        ),
        "the message restates the conflict's own members, got {refused}"
    );
    // The refusal kept the lease: the number is still there to read and still in its pool.
    assert_eq!(
        emulator.described(&id).await.get("PoolId"),
        Some(&serde_json::json!(pool_id)),
        "a refused release leaves the number in its pool"
    );

    let (status, freed) = emulator.disassociate(&pool_id, &id).await;
    assert_eq!(
        status, 200,
        "DisassociateOriginationIdentity: expected HTTP 200, got {status} with {freed}"
    );
    let (status, released) = emulator.release(&id).await;
    assert_eq!(
        status, 200,
        "releasing a number no pool holds must be served, got {status} with {released}"
    );
    assert_eq!(
        member(&released, "Status"),
        NUMBER_DELETED,
        "a released number is reported in its terminal status, got {released}"
    );
    // The release answers the record it removed: every member is the leased number's own.
    for carried in [
        "PhoneNumberId",
        "PhoneNumberArn",
        "PhoneNumber",
        "IsoCountryCode",
        "MessageType",
        "NumberType",
        "MonthlyLeasingPrice",
        "OptOutListName",
        "CreatedTimestamp",
    ] {
        assert_eq!(
            released.get(carried),
            leased.get(carried),
            "{carried} must be the released number's own, got {released}"
        );
    }
    assert_eq!(
        released.get("NumberCapabilities"),
        leased.get("NumberCapabilities"),
        "NumberCapabilities must be the released number's own, got {released}"
    );

    // The lease is given back, so the account no longer holds the number.
    let (status, missing) = emulator
        .call(
            "DescribePhoneNumbers",
            serde_json::json!({"PhoneNumberIds": [id]}),
        )
        .await;
    assert_eq!(
        (status, error_code(&missing).as_str()),
        (400, "ResourceNotFoundException"),
        "a released number is one the account no longer holds, got {status} with {missing}"
    );
}
