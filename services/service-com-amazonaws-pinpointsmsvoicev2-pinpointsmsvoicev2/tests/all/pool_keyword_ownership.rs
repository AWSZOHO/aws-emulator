// SPDX-License-Identifier: CC0-1.0

//! A pool owns the keyword configuration addressed through the origination identities in it,
//! end to end over the wire.
//!
//! Every request goes through [`MultiServiceRouter::dispatch`] as `awsJson1_0` — `POST /`
//! with `X-Amz-Target: PinpointSMSVoiceV2.<Op>` — so these tests exercise routing,
//! deserialization, constraint validation, the handler and serialization, exactly as a real
//! SDK client would reach them.
//!
//! The rules under test:
//!
//! * `CreatePool` makes the phone number it names an origination identity OF the new pool and
//!   the pool inherits that identity's messaging configuration — "this includes keywords …"
//!   — so the pool is a keyword holder in its own right, holding the identity's whole keyword
//!   set from the moment it exists, and the number's membership is reported by every later
//!   read;
//! * while a phone number is an origination identity of a pool, the POOL owns the keyword
//!   configuration: a keyword write addressed at the number is refused with the modelled
//!   conflict naming the number, whatever the keyword and whichever form names the number,
//!   and the same identity cannot be taken into a second pool;
//! * a keyword READ that names explicit `Keywords` answers the modelled not-found for the
//!   first one the addressed identity holds no configuration under, naming `keyword` and the
//!   keyword as the request spelled it, and so does a DELETE of a keyword the identity holds
//!   none under — while a delete that does remove one answers the configuration it removed;
//! * deleting a pool disassociates every origination identity it held, so the pool stops
//!   existing and those identities own their keyword configuration again.
//!
//! Its harness is this suite's own: the sibling suites' helpers are private to their
//! modules, and a test target shares nothing it does not export.

use std::sync::Arc;
use std::time::Duration;

use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2 as sms_voice;
use sms_voice::state::{POOL_ACTIVE, POOL_CREATING};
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

    /// Lease one phone number and answer the three forms that name it:
    /// `(PhoneNumberId, PhoneNumberArn, PhoneNumber)`. The number is answered WITHOUT its
    /// leading `+`, which is the form a `PhoneOrPoolIdOrArn` can carry at all (its
    /// `^[A-Za-z0-9_:/-]+$` pattern has no `+` in it).
    async fn lease(&self) -> (String, String, String) {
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
        (
            member(&leased, "PhoneNumberId"),
            member(&leased, "PhoneNumberArn"),
            member(&leased, "PhoneNumber")
                .trim_start_matches('+')
                .to_string(),
        )
    }

    /// Open a pool around one origination identity, answering `(http status, body)` either
    /// way.
    async fn create_pool(
        &self,
        identity: &str,
        message_type: &str,
        client_token: Option<&str>,
    ) -> (u16, serde_json::Value) {
        let mut body = serde_json::json!({
            "OriginationIdentity": identity,
            "MessageType": message_type,
        });
        if let Some(token) = client_token {
            body["ClientToken"] = serde_json::json!(token);
        }
        self.call("CreatePool", body).await
    }

    /// Open a pool and require it to be accepted, answering the response body.
    async fn create_pool_ok(&self, identity: &str) -> serde_json::Value {
        let (status, body) = self.create_pool(identity, MESSAGE_TYPE, None).await;
        assert_eq!(
            status, 200,
            "CreatePool around {identity}: expected HTTP 200, got {status} with {body}"
        );
        body
    }

    /// Open a pool whose deletion protection is ON, answering the response body.
    async fn create_protected_pool_ok(&self, identity: &str) -> serde_json::Value {
        let (status, body) = self
            .call(
                "CreatePool",
                serde_json::json!({
                    "OriginationIdentity": identity,
                    "MessageType": MESSAGE_TYPE,
                    "DeletionProtectionEnabled": true,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreatePool around {identity} under deletion protection: expected HTTP 200, got \
             {status} with {body}"
        );
        body
    }

    /// Put one keyword on an identity, answering `(http status, body)` either way.
    async fn put_keyword(
        &self,
        identity: &str,
        keyword: &str,
        message: &str,
    ) -> (u16, serde_json::Value) {
        self.call(
            "PutKeyword",
            serde_json::json!({
                "OriginationIdentity": identity,
                "Keyword": keyword,
                "KeywordMessage": message,
            }),
        )
        .await
    }

    /// Describe one identity's keywords, answering `(http status, body)` either way.
    async fn describe_keywords(
        &self,
        identity: &str,
        keywords: Option<&[&str]>,
    ) -> (u16, serde_json::Value) {
        let mut body = serde_json::json!({"OriginationIdentity": identity});
        if let Some(named) = keywords {
            body["Keywords"] = serde_json::json!(named);
        }
        self.call("DescribeKeywords", body).await
    }

    /// Delete one keyword from an identity, answering `(http status, body)` either way.
    async fn delete_keyword(&self, identity: &str, keyword: &str) -> (u16, serde_json::Value) {
        self.call(
            "DeleteKeyword",
            serde_json::json!({"OriginationIdentity": identity, "Keyword": keyword}),
        )
        .await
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

    /// The `PoolId` the account's record of `phone_number_id` reports, or `None` while it
    /// reports none.
    async fn reported_pool_of(&self, phone_number_id: &str) -> Option<String> {
        let described = self
            .ok(
                "DescribePhoneNumbers",
                serde_json::json!({"PhoneNumberIds": [phone_number_id]}),
            )
            .await;
        let numbers = described
            .get("PhoneNumbers")
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| panic!("expected a PhoneNumbers list in {described}"));
        assert_eq!(
            numbers.len(),
            1,
            "DescribePhoneNumbers of {phone_number_id} reports exactly that number, got \
             {described}"
        );
        numbers[0]
            .get("PoolId")
            .and_then(serde_json::Value::as_str)
            .map(str::to_string)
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

/// What a read reports for an identity that also holds `own`: the keywords EVERY
/// origination identity is provisioned with, with `own` applied over them, in the stable
/// case-folded order a read walks them in.
///
/// A keyword's identity is its text without regard to case, so a keyword in `own` spelled
/// like a provisioned one replaces it rather than adding a second entry.
fn with_reserved(own: &[&str]) -> Vec<String> {
    let mut held: std::collections::BTreeMap<String, String> = sms_voice::state::RESERVED_KEYWORDS
        .iter()
        .map(|(keyword, _, _)| (keyword.to_uppercase(), (*keyword).to_string()))
        .collect();
    for keyword in own {
        held.insert(keyword.to_uppercase(), (*keyword).to_string());
    }
    held.into_values().collect()
}

/// The `Keyword` of every entry a `DescribeKeywords` response reports, in its order.
fn reported_keywords(body: &serde_json::Value) -> Vec<String> {
    body.get("Keywords")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("expected a Keywords list in {body}"))
        .iter()
        .map(|record| member(record, "Keyword"))
        .collect()
}

/// A pool created around a phone number is an origination identity of its own: it inherits
/// the number's messaging configuration — its keyword set included — the number reports its
/// membership, and the pool reads back through `DescribePools` exactly as the create answered
/// it.
#[tokio::test]
async fn a_pool_inherits_the_configuration_of_the_number_it_is_created_around() {
    let emulator = Emulator::new();
    let (id, _, _) = emulator.lease().await;
    // A keyword the number holds before the pool exists, which the pool therefore holds too.
    let (put_status, put_body) = emulator.put_keyword(&id, "OFFERS", "this week's offers").await;
    assert_eq!(
        put_status, 200,
        "the put on a standalone number is served, got {put_body}"
    );

    let created = emulator.create_pool_ok(&id).await;
    let pool_id = member(&created, "PoolId");
    assert_eq!(
        (
            member(&created, "PoolArn"),
            member(&created, "Status"),
            member(&created, "MessageType"),
            member(&created, "OptOutListName"),
        ),
        (
            format!("arn:aws:sms-voice:{REGION}:{ACCOUNT_ID}:pool/{pool_id}"),
            POOL_CREATING.to_string(),
            MESSAGE_TYPE.to_string(),
            "Default".to_string(),
        ),
        "the create answers the pool it minted around {id}, got {created}"
    );

    // Round trip: the pool reads back through the describe, and its creation finishes
    // without anybody asking for it.
    let described = emulator.described_pool(&pool_id).await;
    assert_eq!(
        (
            member(&described, "PoolArn"),
            member(&described, "MessageType"),
            member(&described, "OptOutListName"),
        ),
        (
            member(&created, "PoolArn"),
            MESSAGE_TYPE.to_string(),
            "Default".to_string(),
        ),
        "the describe reports the record the create wrote, got {described}"
    );
    let active = emulator.pool_at_status(&pool_id, POOL_ACTIVE).await;
    assert_eq!(
        member(&active, "Status"),
        POOL_ACTIVE.to_string(),
        "the pool reaches the status the clock owes it, got {active}"
    );

    // The pool holds the keyword configuration of the identity it was created around — the
    // one the number was given before the pool existed among the provisioned ones — and the
    // number now reports the pool it is an origination identity of.
    let on_pool = emulator.describe_keywords(&pool_id, None).await;
    assert_eq!(
        (on_pool.0, reported_keywords(&on_pool.1)),
        (200, with_reserved(&["OFFERS"])),
        "the pool holds the identity's whole keyword set, got {:?}",
        on_pool.1
    );
    let (named_status, named_body) = emulator
        .describe_keywords(&pool_id, Some(&["offers"]))
        .await;
    assert_eq!(
        (
            named_status,
            member(&named_body["Keywords"][0], "Keyword"),
            member(&named_body["Keywords"][0], "KeywordMessage"),
        ),
        (200, "OFFERS".to_string(), "this week's offers".to_string()),
        "a keyword the identity held before the pool existed is resolved through the pool, got \
         {named_status} with {named_body}"
    );
    // A put addressed at the pool is what configures a further keyword on it.
    let (pool_put_status, pool_put_body) = emulator
        .put_keyword(&pool_id, "HOURS", "the pool opens at nine")
        .await;
    assert_eq!(
        (
            pool_put_status,
            member(&pool_put_body, "OriginationIdentity"),
            member(&pool_put_body, "KeywordMessage"),
        ),
        (
            200,
            pool_id.clone(),
            "the pool opens at nine".to_string(),
        ),
        "a put on the pool is served and reports the pool, got {pool_put_body}"
    );
    let configured = emulator.describe_keywords(&pool_id, None).await;
    assert_eq!(
        (configured.0, reported_keywords(&configured.1)),
        (200, with_reserved(&["OFFERS", "HOURS"])),
        "the pool reports the keyword that was put on it, got {:?}",
        configured.1
    );
    assert_eq!(
        emulator.reported_pool_of(&id).await,
        Some(pool_id.clone()),
        "the number reports the pool it belongs to"
    );
}

/// While a number belongs to a pool, keyword WRITES addressed at the number are refused with
/// the modelled conflict — whatever the keyword, and whichever of the forms that name the
/// number the request uses — and the pool is where the write belongs.
#[tokio::test]
async fn a_keyword_write_on_a_pooled_number_is_refused_in_favour_of_its_pool() {
    let emulator = Emulator::new();
    let (id, arn, number) = emulator.lease().await;
    let pool_id = member(&emulator.create_pool_ok(&id).await, "PoolId");

    // (case, the keyword the put names). The rows differ along the keyword's spelling and
    // along whether the POOL already holds a configuration under it: membership refuses the
    // write on the number either way.
    emulator
        .put_keyword(&pool_id, "OFFERS", "this week's offers")
        .await;
    let keywords: &[(&str, &str)] = &[
        ("a keyword nothing is configured under", "QUIT"),
        ("one the pool holds", "OFFERS"),
        ("one the pool holds, spelled differently", "offers"),
        ("one carrying a space", "CALL ME"),
    ];
    // Each of the three forms `PhoneOrPoolIdOrArn` accepts for one number.
    let named_by: &[(&str, &str)] = &[
        ("its id", id.as_str()),
        ("its ARN", arn.as_str()),
        ("the number itself", number.as_str()),
    ];

    for (keyword_case, keyword) in keywords {
        for (form, identity) in named_by {
            let (status, body) = emulator.put_keyword(identity, keyword, "a message").await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "ConflictException"),
                "case {keyword_case:?} named by {form}: expected the modelled conflict, got \
                 {status} with {body}"
            );
            assert_eq!(
                (
                    member(&body, "Message"),
                    member(&body, "Reason"),
                    member(&body, "ResourceType"),
                    member(&body, "ResourceId"),
                ),
                (
                    format!(
                        "Conflict Occurred - Reason=\"PHONE_NUMBER_ASSOCIATED_TO_POOL\" \
                         ResourceType=\"phone-number\" ResourceId=\"{id}\""
                    ),
                    "PHONE_NUMBER_ASSOCIATED_TO_POOL".to_string(),
                    "phone-number".to_string(),
                    id.clone(),
                ),
                "case {keyword_case:?} named by {form}: the conflict restates its own members, \
                 got {body}"
            );
        }
    }

    // The refusals wrote nothing on the number, while the pool holds what was put on it.
    let on_number = emulator.describe_keywords(&id, None).await;
    assert_eq!(
        (on_number.0, reported_keywords(&on_number.1)),
        (200, with_reserved(&[])),
        "the refused puts left the number's record as it was, got {:?}",
        on_number.1
    );
    let on_pool = emulator.describe_keywords(&pool_id, None).await;
    assert_eq!(
        (on_pool.0, reported_keywords(&on_pool.1)),
        (200, with_reserved(&["OFFERS"])),
        "the pool holds the keyword that was put on it, got {:?}",
        on_pool.1
    );
}

/// A keyword READ that names explicit `Keywords` is the modelled not-found for the first
/// keyword the addressed identity holds no configuration under, naming the keyword as the
/// request spelled it — on a pool, on a pooled number and on a standalone one alike.
#[tokio::test]
async fn an_explicitly_named_keyword_the_identity_does_not_hold_is_not_found() {
    let emulator = Emulator::new();
    let (pooled, pooled_arn, _) = emulator.lease().await;
    let pool_id = member(&emulator.create_pool_ok(&pooled).await, "PoolId");
    // A keyword put on the POOL after the create, so it is the pool's alone: the number was
    // an origination identity of it by then, and inheritance ran at the create.
    emulator.put_keyword(&pool_id, "OFFERS", "this week's offers").await;
    let (standalone, _, _) = emulator.lease().await;
    emulator
        .put_keyword(&standalone, "HOURS", "we open at nine")
        .await;

    // (case, the identity the read names, the keywords it names, the one the refusal names).
    let cases: &[(&str, &str, &[&str], &str)] = &[
        (
            "a keyword nothing is configured under, on a pool",
            pool_id.as_str(),
            &["QUIT"],
            "QUIT",
        ),
        (
            "the second of two named keywords, the first of which the pool holds",
            pool_id.as_str(),
            &["OFFERS", "QUIT"],
            "QUIT",
        ),
        (
            "a keyword the POOL holds, read on the pooled number that does not",
            pooled.as_str(),
            &["OFFERS"],
            "OFFERS",
        ),
        (
            "the same, spelled differently and named by the number's ARN",
            pooled_arn.as_str(),
            &["offers"],
            "offers",
        ),
        (
            "a keyword another identity holds, read on a standalone number",
            standalone.as_str(),
            &["OFFERS"],
            "OFFERS",
        ),
        (
            "the keyword a standalone number holds, spelled with trailing text",
            standalone.as_str(),
            &["HOURSES"],
            "HOURSES",
        ),
    ];

    for (case, identity, named, refused) in cases {
        let (status, body) = emulator.describe_keywords(identity, Some(named)).await;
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
                format!("Resource Not Found - ResourceType=\"keyword\" ResourceId=\"{refused}\""),
                "keyword".to_string(),
                (*refused).to_string(),
            ),
            "case {case:?}: the not-found restates its own members, got {body}"
        );
    }

    // A read that names a keyword the identity DOES hold is still served, so the refusal is
    // about the keyword and not about the identity — whether the keyword was put on it or
    // provisioned with it.
    for (identity, keyword) in [
        (pool_id.as_str(), "OFFERS"),
        (standalone.as_str(), "hours"),
        (pooled.as_str(), "HELP"),
    ] {
        let (status, body) = emulator
            .describe_keywords(identity, Some(&[keyword]))
            .await;
        assert_eq!(
            (status, reported_keywords(&body).len()),
            (200, 1),
            "a keyword {identity} holds is reported, got {status} with {body}"
        );
    }
}

/// A phone number is an origination identity of at most one pool, and a pool cannot be given
/// a message type the identity it is created around does not carry; a create naming an
/// identity the account does not hold is the modelled not-found.
#[tokio::test]
async fn a_pool_create_is_refused_where_the_identity_cannot_be_in_it() {
    let emulator = Emulator::new();
    let (id, arn, number) = emulator.lease().await;
    let pool_id = member(&emulator.create_pool_ok(&id).await, "PoolId");

    // A second pool around the same number, named in each of its forms.
    for form in [id.as_str(), arn.as_str(), number.as_str()] {
        let (status, body) = emulator.create_pool(form, MESSAGE_TYPE, None).await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                member(&body, "Reason").as_str(),
                member(&body, "ResourceId").as_str(),
            ),
            (
                400,
                "ConflictException",
                "PHONE_NUMBER_ASSOCIATED_TO_POOL",
                id.as_str(),
            ),
            "a second pool around the number named by {form} is refused, got {status} with \
             {body}"
        );
    }

    // A message type the identity does not carry.
    let (fresh, _, _) = emulator.lease().await;
    let (status, body) = emulator.create_pool(&fresh, "PROMOTIONAL", None).await;
    assert_eq!(
        (
            status,
            error_code(&body).as_str(),
            member(&body, "Reason").as_str(),
        ),
        (400, "ConflictException", "MESSAGE_TYPE_MISMATCH"),
        "a pool cannot carry a message type its identity does not, got {status} with {body}"
    );

    // An identity the account holds no resource under, in both the forms that name one.
    let absent_number = "phone-ffffffffffffffffffffffffffffffff";
    for (form, identity) in [
        ("a bare id", absent_number.to_string()),
        (
            "an ARN",
            format!("arn:aws:sms-voice:{REGION}:{ACCOUNT_ID}:phone-number/{absent_number}"),
        ),
    ] {
        let (status, body) = emulator.create_pool(&identity, MESSAGE_TYPE, None).await;
        assert_eq!(
            (
                status,
                error_code(&body).as_str(),
                member(&body, "ResourceType").as_str(),
                member(&body, "ResourceId").as_str(),
            ),
            (
                400,
                "ResourceNotFoundException",
                "phone-number",
                absent_number,
            ),
            "a create around an identity named by {form} that the account does not hold is \
             not found, got {status} with {body}"
        );
    }

    // None of the refusals opened a pool: the account still holds exactly the first one.
    let described = emulator.ok("DescribePools", serde_json::json!({})).await;
    let reported: Vec<String> = described
        .get("Pools")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("expected a Pools list in {described}"))
        .iter()
        .map(|pool| member(pool, "PoolId"))
        .collect();
    assert_eq!(
        reported,
        vec![pool_id],
        "the refused creates left the account with the one pool it had, got {described}"
    );
}

/// One `ClientToken` opens one pool: a replay of the same request answers that pool, and the
/// same token on a different request is refused.
#[tokio::test]
async fn a_replayed_client_token_opens_no_second_pool() {
    let emulator = Emulator::new();
    let (first, _, _) = emulator.lease().await;
    let (second, _, _) = emulator.lease().await;

    let (status, created) = emulator
        .create_pool(&first, MESSAGE_TYPE, Some("token-1"))
        .await;
    assert_eq!(status, 200, "the first create is served, got {created}");
    let pool_id = member(&created, "PoolId");

    let (replayed_status, replayed) = emulator
        .create_pool(&first, MESSAGE_TYPE, Some("token-1"))
        .await;
    assert_eq!(
        (replayed_status, member(&replayed, "PoolId")),
        (200, pool_id.clone()),
        "a replay of the same request answers the pool the token opened, got {replayed}"
    );

    let (reused_status, reused) = emulator
        .create_pool(&second, MESSAGE_TYPE, Some("token-1"))
        .await;
    assert_eq!(
        (
            reused_status,
            error_code(&reused).as_str(),
            member(&reused, "Message").as_str(),
        ),
        (400, "ConflictException", "Token used for different request"),
        "the same token on a different request is refused, got {reused_status} with {reused}"
    );

    let described = emulator.ok("DescribePools", serde_json::json!({})).await;
    let reported = described
        .get("Pools")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("expected a Pools list in {described}"))
        .len();
    assert_eq!(
        reported, 1,
        "the token opened exactly one pool, got {described}"
    );
}

/// One keyword's whole life on a pool: a put configures it, a delete removes it and answers
/// what it removed, and a read that names it afterwards is the modelled not-found. A delete
/// addressed at a keyword the identity holds none under, or at a number that belongs to a
/// pool, is refused and removes nothing.
#[tokio::test]
async fn a_deleted_keyword_is_gone_and_a_delete_that_cannot_remove_one_is_refused() {
    let emulator = Emulator::new();
    let (number, _, _) = emulator.lease().await;
    let pool_id = member(&emulator.create_pool_ok(&number).await, "PoolId");

    // (case, the keyword the put configures, the spelling the delete names it by). The rows
    // differ along the spelling, which the keyword's identity does not depend on.
    let cases: &[(&str, &str, &str)] = &[
        ("named exactly as it was put", "OFFERS", "OFFERS"),
        ("named in another case", "HOURS", "hours"),
        ("put in lower case, named in upper", "join", "JOIN"),
    ];

    for (case, put_as, delete_as) in cases {
        let (put_status, put_body) = emulator
            .put_keyword(&pool_id, put_as, "the pool can help")
            .await;
        assert_eq!(
            put_status, 200,
            "case {case:?}: the put on the pool is served, got {put_body}"
        );

        let (deleted_status, deleted) = emulator.delete_keyword(&pool_id, delete_as).await;
        assert_eq!(
            (
                deleted_status,
                member(&deleted, "Keyword"),
                member(&deleted, "KeywordMessage"),
                member(&deleted, "OriginationIdentity"),
            ),
            (
                200,
                (*put_as).to_string(),
                "the pool can help".to_string(),
                pool_id.clone(),
            ),
            "case {case:?}: the delete answers the configuration it removed, got \
             {deleted_status} with {deleted}"
        );

        // The configuration is gone: the read that names it is the not-found, and the
        // identity reports none.
        let (read_status, read_body) = emulator
            .describe_keywords(&pool_id, Some(&[delete_as]))
            .await;
        assert_eq!(
            (read_status, error_code(&read_body).as_str()),
            (400, "ResourceNotFoundException"),
            "case {case:?}: the deleted keyword is not found, got {read_status} with \
             {read_body}"
        );
        let remaining = emulator.describe_keywords(&pool_id, None).await;
        assert_eq!(
            (remaining.0, reported_keywords(&remaining.1)),
            (200, with_reserved(&[])),
            "case {case:?}: the delete left the pool holding what it was provisioned with, got \
             {:?}",
            remaining.1
        );

        // A second delete of the same keyword removes nothing and says so.
        let (again_status, again) = emulator.delete_keyword(&pool_id, delete_as).await;
        assert_eq!(
            (
                again_status,
                error_code(&again).as_str(),
                member(&again, "ResourceType"),
                member(&again, "ResourceId"),
            ),
            (
                400,
                "ResourceNotFoundException",
                "keyword".to_string(),
                (*delete_as).to_string(),
            ),
            "case {case:?}: a delete of a keyword the pool holds none under names that \
             keyword, got {again_status} with {again}"
        );
    }

    // A delete addressed at the pooled NUMBER is the same conflict a put is: the pool is
    // where the keyword lives.
    emulator
        .put_keyword(&pool_id, "OFFERS", "this week's offers")
        .await;
    let (refused_status, refused) = emulator.delete_keyword(&number, "OFFERS").await;
    assert_eq!(
        (
            refused_status,
            error_code(&refused).as_str(),
            member(&refused, "Reason"),
            member(&refused, "ResourceId"),
        ),
        (
            400,
            "ConflictException",
            "PHONE_NUMBER_ASSOCIATED_TO_POOL".to_string(),
            number.clone(),
        ),
        "a delete on the pooled number is refused in favour of the pool, got {refused_status} \
         with {refused}"
    );
    let kept = emulator.describe_keywords(&pool_id, None).await;
    assert_eq!(
        (kept.0, reported_keywords(&kept.1)),
        (200, with_reserved(&["OFFERS"])),
        "the refused delete removed nothing, got {:?}",
        kept.1
    );
}

/// Deleting a pool disassociates every origination identity that was in it: the pool stops
/// existing, the number is a standalone identity again — keywords addressed at it are served
/// once more — and a pool under deletion protection is refused instead.
#[tokio::test]
async fn deleting_a_pool_frees_the_origination_identities_it_held() {
    let emulator = Emulator::new();
    let (number, _, _) = emulator.lease().await;
    let pool_id = member(&emulator.create_pool_ok(&number).await, "PoolId");
    emulator
        .put_keyword(&pool_id, "OFFERS", "this week's offers")
        .await;

    let (deleted_status, deleted) = emulator.delete_pool(&pool_id).await;
    assert_eq!(
        (
            deleted_status,
            member(&deleted, "PoolId"),
            member(&deleted, "MessageType"),
            member(&deleted, "OptOutListName"),
        ),
        (
            200,
            pool_id.clone(),
            MESSAGE_TYPE.to_string(),
            "Default".to_string(),
        ),
        "the delete answers the pool it removed, got {deleted_status} with {deleted}"
    );

    // The pool is gone, so a read of it is the modelled not-found.
    let (read_status, read_body) = emulator.describe_pools(&pool_id).await;
    assert_eq!(
        (
            read_status,
            error_code(&read_body).as_str(),
            member(&read_body, "ResourceType"),
            member(&read_body, "ResourceId"),
        ),
        (
            400,
            "ResourceNotFoundException",
            "pool".to_string(),
            pool_id.clone(),
        ),
        "a read of the deleted pool is not found, got {read_status} with {read_body}"
    );

    // The number is a standalone origination identity again: it reports no pool, and a
    // keyword write addressed at it is served rather than refused.
    assert_eq!(
        emulator.reported_pool_of(&number).await,
        None,
        "the freed number reports no pool"
    );
    let (put_status, put_body) = emulator
        .put_keyword(&number, "HOURS", "the number opens at nine")
        .await;
    assert_eq!(
        (put_status, member(&put_body, "OriginationIdentity")),
        (200, number.clone()),
        "the freed number takes a keyword of its own again, got {put_status} with {put_body}"
    );

    // A pool under deletion protection is refused, and goes on existing.
    let (protected_number, _, _) = emulator.lease().await;
    let protected = member(
        &emulator.create_protected_pool_ok(&protected_number).await,
        "PoolId",
    );
    let (refused_status, refused) = emulator.delete_pool(&protected).await;
    assert_eq!(
        (
            refused_status,
            error_code(&refused).as_str(),
            member(&refused, "Reason"),
            member(&refused, "ResourceId"),
        ),
        (
            400,
            "ConflictException",
            "DELETION_PROTECTION_ENABLED".to_string(),
            protected.clone(),
        ),
        "a protected pool is not deletable, got {refused_status} with {refused}"
    );
    assert_eq!(
        member(&emulator.described_pool(&protected).await, "PoolId"),
        protected,
        "the refused delete left the protected pool where it was"
    );
    assert_eq!(
        emulator.reported_pool_of(&protected_number).await,
        Some(protected),
        "the refused delete left its origination identity in it"
    );
}
