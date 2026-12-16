// SPDX-License-Identifier: CC0-1.0

//! What a `ClientToken` is worth on a lease that searches the available-number inventory,
//! end to end over the wire.
//!
//! Every request goes through [`MultiServiceRouter::dispatch`] as `awsJson1_0` — `POST /`
//! with `X-Amz-Target: PinpointSMSVoiceV2.<Op>` — so these tests exercise routing,
//! deserialization, constraint validation, the handler and serialization, exactly as a real
//! SDK client would reach them.
//!
//! The rule this suite owns: a `NumberPreference` decides WHICH number a lease is handed, so
//! it is part of the request its `ClientToken` is scoped to. A replay of the same request
//! answers the number that token already leased and leases no second one; the same token
//! with a different preference is a different request and is refused; and a fresh token
//! takes the next number the preference matches, never the one already leased.
//!
//! Which numbers the inventory holds and how a preference selects within it is the
//! `available_number_inventory` suite's rule, not this one's.
//!
//! Its harness is this suite's own: the sibling suites' helpers are private to their
//! modules, and a test target shares nothing it does not export.

use std::sync::Arc;

use service_com_amazonaws_pinpointsmsvoicev2_pinpointsmsvoicev2 as sms_voice;
use sms_voice::state::CLIENT_TOKEN_CONFLICT_MESSAGE;
use smithy_server_runtime::MultiServiceRouter;

/// The region these tests sign for.
const REGION: &str = "us-east-1";

/// The country and number type the inventory holds, read from the service rather than
/// restated.
const COUNTRY: &str = sms_voice::state::INVENTORY_ISO_COUNTRY_CODE;
/// See [`COUNTRY`].
const NUMBER_TYPE: &str = sms_voice::state::INVENTORY_NUMBER_TYPE;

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
    async fn ok(&self, operation: &str, body: serde_json::Value, case: &str) -> serde_json::Value {
        let (status, parsed) = self.call(operation, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {operation} to answer 200, got {status} with {parsed}"
        );
        parsed
    }

    /// How many phone numbers this account holds, as `DescribePhoneNumbers` reports them.
    async fn held_numbers(&self, case: &str) -> Vec<String> {
        let described = self
            .ok("DescribePhoneNumbers", serde_json::json!({}), case)
            .await;
        described
            .get("PhoneNumbers")
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected a PhoneNumbers list in {described}"))
            .iter()
            .map(|entry| member(entry, "PhoneNumber"))
            .collect()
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

/// The digits of a number: the leading `+` is not one of them.
fn digits(value: &str) -> &str {
    value.strip_prefix('+').unwrap_or(value)
}

/// A lease of one `SMS` number of the kind the inventory holds, under `token`, asking for a
/// number beginning with `prefix`.
fn lease(token: &str, prefix: &str) -> serde_json::Value {
    serde_json::json!({
        "IsoCountryCode": COUNTRY,
        "MessageType": "TRANSACTIONAL",
        "NumberCapabilities": ["SMS"],
        "NumberType": NUMBER_TYPE,
        "ClientToken": token,
        "NumberPreference": [{"PreferenceType": ["StartsWith"], "Filter": [prefix]}],
    })
}

/// A replay of a lease that named a preference answers the number that token already leased;
/// the same token with another preference is another request; a fresh token takes the next
/// matching number.
#[tokio::test]
async fn a_client_token_is_scoped_to_the_preference_the_lease_named() {
    let emulator = Emulator::new();
    // Two prefixes the inventory holds numbers under, so "a different preference" is a
    // preference that could also have been served.
    let prefix = "+1202";
    let other_prefix = "+1206";

    let first = emulator
        .ok("RequestPhoneNumber", lease("token-1", prefix), "first lease")
        .await;
    let leased = member(&first, "PhoneNumber");
    assert!(
        digits(&leased).starts_with(digits(prefix)),
        "case \"first lease\": expected a number beginning with {prefix}, got {first}"
    );

    // The replay leases nothing further: it answers the very number the token minted.
    let replayed = emulator
        .ok("RequestPhoneNumber", lease("token-1", prefix), "replay")
        .await;
    assert_eq!(
        member(&replayed, "PhoneNumber"),
        leased,
        "case \"replay\": expected the number the token already leased, got {replayed}"
    );
    assert_eq!(
        member(&replayed, "PhoneNumberId"),
        member(&first, "PhoneNumberId"),
        "case \"replay\": expected the lease the token already made, got {replayed}"
    );
    assert_eq!(
        emulator.held_numbers("replay").await,
        vec![leased.clone()],
        "case \"replay\": the account holds exactly the one leased number"
    );

    // The same token asking for a DIFFERENT number is a different request, so it is
    // refused rather than answered with the number above.
    let (status, refused) = emulator
        .call("RequestPhoneNumber", lease("token-1", other_prefix))
        .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ConflictException"),
        "case \"one token, another preference\": expected the modelled conflict, got {status} \
         with {refused}"
    );
    assert_eq!(
        member(&refused, "Message"),
        CLIENT_TOKEN_CONFLICT_MESSAGE,
        "case \"one token, another preference\": expected the replayed-token message, got \
         {refused}"
    );
    assert_eq!(
        emulator.held_numbers("one token, another preference").await,
        vec![leased.clone()],
        "case \"one token, another preference\": a refused lease mints no number"
    );

    // A fresh token under the same preference is a new request: the number already leased
    // is out of the inventory, so it takes the next one the preference matches.
    let second = emulator
        .ok(
            "RequestPhoneNumber",
            lease("token-2", prefix),
            "a fresh token",
        )
        .await;
    let next = member(&second, "PhoneNumber");
    assert!(
        digits(&next).starts_with(digits(prefix)),
        "case \"a fresh token\": expected a number beginning with {prefix}, got {second}"
    );
    assert_ne!(
        next, leased,
        "case \"a fresh token\": expected a number the first lease did not take, got {second}"
    );
    let mut held = emulator.held_numbers("a fresh token").await;
    held.sort();
    let mut expected = vec![leased, next];
    expected.sort();
    assert_eq!(
        held, expected,
        "case \"a fresh token\": the account holds exactly the two numbers it leased"
    );
}
