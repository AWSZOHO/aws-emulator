// SPDX-License-Identifier: CC0-1.0

//! How long a `SendDataIntegrationEvent$clientToken` goes on replaying the event its first
//! send recorded — driven end to end over the real wire path (a restJson1 request through
//! the multi-service router into the mounted service), so every assertion is about what a
//! client observes.
//!
//! RULE under test: an idempotency token whose member documents an ACTIVE LIFETIME replays
//! the call it recorded only while that lifetime is still running; once the lifetime has run
//! out the token names nothing, so a send presenting it is taken as a fresh send — it
//! records its own event, answers with that event's id, and starts the token's lifetime
//! again from itself.
//!
//! SOURCE of the span these rows are placed around:
//! `SendDataIntegrationEventRequest$clientToken` — "The token is active for 8 hours, and
//! within its lifetime, it ensures the request completes only once upon retry with same
//! client token" (`smithy_query(query="doc", shape="SendDataIntegrationEventRequest",
//! member="clientToken")`), which the crate holds as
//! `state::EVENT_IDEMPOTENCY_TOKEN_LIFETIME`.
//!
//! The published span is hours long, so no case WAITS for it: a case moves the instant the
//! store remembers the token being active until — the stored fact the rule is about — back
//! by the age it is testing, which is exactly what a client presenting that token that long
//! after its send meets. Nothing here is timed, and no case depends on how fast the host
//! runs.

use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::state::{
    event_idempotency_key, service_state, EVENT_IDEMPOTENCY_TOKEN_LIFETIME,
};
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names this service (`scn`), which
/// is how the router picks the service that claims the request. Signature verification is
/// switched off for the test router, so the signature itself is never read.
const SCN_CREDENTIAL: &str = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/scn/aws4_request, SignedHeaders=host, Signature=00";

/// The emulator under test: one engine, one service, driven through the router. The engine
/// is kept beside the router because a case reaches the store the handlers read through
/// (`state::service_state`) to move a remembered token's lifetime into the past.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    /// Send one request and return its HTTP status and JSON body.
    async fn send(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        let body_bytes = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize request body")),
            None => Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://scn.us-east-1.amazonaws.com{path}"))
            .header("host", "scn.us-east-1.amazonaws.com")
            .header("authorization", SCN_CREDENTIAL)
            .header("content-type", "application/json")
            .body(body_bytes)
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "{method} {path}: body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, parsed)
    }

    /// A live instance of this account, returning its `instanceId`.
    async fn given_instance(&self) -> String {
        let (status, body) = self.send("POST", "/api/instance", Some(json!({}))).await;
        assert_eq!(
            status, 200,
            "CreateInstance expected 200, got {status} with {body}"
        );
        body["instance"]["instanceId"]
            .as_str()
            .unwrap_or_else(|| panic!("CreateInstance carried no instanceId: {body}"))
            .to_string()
    }

    /// `SendDataIntegrationEvent` for one instance, asserting the 200 and returning the
    /// `eventId` it answered with.
    async fn send_event(&self, case: &str, instance_id: &str, request: Value) -> String {
        let (status, body) = self
            .send(
                "POST",
                &format!(
                    "/api-data/data-integration/instance/{instance_id}/data-integration-events"
                ),
                Some(request),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: SendDataIntegrationEvent expected 200, got {status} with {body}"
        );
        body["eventId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the send carried no eventId: {body}"))
            .to_string()
    }

    /// The events `ListDataIntegrationEvents` reports for one instance, asserting the 200.
    async fn listed_events(&self, case: &str, instance_id: &str) -> Vec<Value> {
        let (status, body) = self
            .send(
                "GET",
                &format!(
                    "/api-data/data-integration/instance/{instance_id}/data-integration-events\
                     ?maxResults=20"
                ),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListDataIntegrationEvents expected 200, got {status} with {body}"
        );
        body.get("events")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_else(|| panic!("case {case:?}: the page carries no `events` list: {body}"))
    }

    /// Whether `GetDataIntegrationEvent` reports `event_id` for `instance_id`.
    async fn event_exists(&self, instance_id: &str, event_id: &str) -> bool {
        let (status, _) = self
            .send(
                "GET",
                &format!(
                    "/api-data/data-integration/instance/{instance_id}/data-integration-events/\
                     {event_id}"
                ),
                None,
            )
            .await;
        status == 200
    }

    /// Put the remembered token `age` further into the past: the lifetime it was given at
    /// the send is moved back by `age`, so the next call meets the token exactly as a client
    /// presenting it `age` after its send would.
    fn age_token(&self, case: &str, instance_id: &str, token: &str, age: Duration) {
        let state = service_state(&*self.engine).expect("the supplychain store");
        let mut store = state.lock();
        let key = event_idempotency_key(instance_id, token);
        let aged = {
            let record = store.event_idempotency.get_mut(&key).unwrap_or_else(|| {
                panic!("case {case:?}: the send must have remembered the token it carried")
            });
            record.active_until -= age;
            record.active_until
        };
        // The store also names the earliest instant a remembered lifetime runs out, so the
        // clock's own pass has something to look at: move it with the entry.
        store.next_event_token_expiry = Some(
            store
                .next_event_token_expiry
                .map_or(aged, |held| held.min(aged)),
        );
    }

    /// Whether the store still remembers `token` for `instance_id` at all.
    fn remembers_token(&self, instance_id: &str, token: &str) -> bool {
        let state = service_state(&*self.engine).expect("the supplychain store");
        let key = event_idempotency_key(instance_id, token);
        let remembered = state.lock().event_idempotency.contains_key(&key);
        remembered
    }
}

/// A `clientToken` of the modelled `ClientToken` length (33..126).
fn client_token(seed: &str) -> String {
    format!("{seed}{}", "0".repeat(33_usize.saturating_sub(seed.len())))
}

/// One send's body, with the payload distinguishing the attempts.
fn request(token: &str, payload: &str) -> Value {
    json!({
        "eventType": "scn.data.shipment",
        "eventGroupId": "group-one",
        "data": payload,
        "clientToken": token,
    })
}

/// RULE: a `clientToken` replays the event its send recorded for exactly as long as the
/// token is active, and no longer — a send presenting it once that lifetime has run out
/// records an event of its own.
#[tokio::test]
async fn a_client_token_replays_only_while_it_is_still_active() {
    let emulator = Emulator::new();

    // Rows differ along the AGE of the token when it is presented again, spanning the
    // published lifetime: presented at once, in the middle of the lifetime, shortly before
    // it runs out, exactly at it, just past it, and days past it. Each row gets its own
    // instance, so one row's events cannot be mistaken for another's.
    let minute = Duration::from_secs(60);
    let rows: [(&str, Duration, bool); 6] = [
        ("presented straight away", Duration::ZERO, true),
        (
            "halfway through the lifetime",
            EVENT_IDEMPOTENCY_TOKEN_LIFETIME / 2,
            true,
        ),
        (
            "a minute before the lifetime runs out",
            EVENT_IDEMPOTENCY_TOKEN_LIFETIME - minute,
            true,
        ),
        (
            "exactly at the published lifetime",
            EVENT_IDEMPOTENCY_TOKEN_LIFETIME,
            false,
        ),
        (
            "a minute past the lifetime",
            EVENT_IDEMPOTENCY_TOKEN_LIFETIME + minute,
            false,
        ),
        (
            "days past the lifetime",
            EVENT_IDEMPOTENCY_TOKEN_LIFETIME * 9,
            false,
        ),
    ];

    for (case, age, replays) in rows {
        let instance_id = emulator.given_instance().await;
        let token = client_token("lifetime");
        let first = emulator
            .send_event(case, &instance_id, request(&token, "{\"id\": \"one\"}"))
            .await;
        emulator.age_token(case, &instance_id, &token, age);

        let second = emulator
            .send_event(case, &instance_id, request(&token, "{\"id\": \"two\"}"))
            .await;
        let listed = emulator.listed_events(case, &instance_id).await;
        if replays {
            assert_eq!(
                second, first,
                "case {case:?}: a token still active must replay the first event {first:?}, got \
                 {second:?}"
            );
            assert_eq!(
                listed.len(),
                1,
                "case {case:?}: a replay records no second event, got {listed:?}"
            );
            continue;
        }

        assert_ne!(
            second, first,
            "case {case:?}: a token that stopped being active names nothing, so the send must \
             record an event of its own, got {second:?}"
        );
        assert_eq!(
            listed.len(),
            2,
            "case {case:?}: the send past the lifetime must have recorded a second event, got \
             {listed:?}"
        );
        for event_id in [&first, &second] {
            assert!(
                emulator.event_exists(&instance_id, event_id).await,
                "case {case:?}: both recorded events must be readable, {event_id:?} is not"
            );
        }

        // The token the later send carried is active again FROM that send, so an immediate
        // retry replays the second event rather than the first or a third.
        let retried = emulator
            .send_event(case, &instance_id, request(&token, "{\"id\": \"three\"}"))
            .await;
        assert_eq!(
            retried, second,
            "case {case:?}: the token must now replay the event its latest send recorded \
             ({second:?}), got {retried:?}"
        );
        assert_eq!(
            emulator.listed_events(case, &instance_id).await.len(),
            2,
            "case {case:?}: the retry inside the new lifetime records nothing further"
        );
    }
}

/// RULE: a lifetime running out is the clock's work, not a reader's — the store stops
/// remembering a token whose lifetime has passed on the next call it materialises
/// transitions for, whichever operation that call was, and a token whose lifetime is still
/// running is left alone.
#[tokio::test]
async fn a_token_whose_lifetime_has_run_out_is_no_longer_remembered() {
    let emulator = Emulator::new();

    // Rows differ along the operation that next runs, and along whether the token's lifetime
    // has run out by then: a READ of another resource is enough to materialise it, because
    // the span was owed whether or not anybody called.
    for (case, age, still_remembered) in [
        ("a lifetime still running", Duration::ZERO, true),
        (
            "a lifetime that has run out",
            EVENT_IDEMPOTENCY_TOKEN_LIFETIME,
            false,
        ),
    ] {
        let instance_id = emulator.given_instance().await;
        let token = client_token("forgotten");
        let event_id = emulator
            .send_event(case, &instance_id, request(&token, "{\"id\": \"one\"}"))
            .await;
        emulator.age_token(case, &instance_id, &token, age);

        // An unrelated read of this instance: it records nothing of its own, and the events
        // it reports are untouched either way.
        let listed = emulator.listed_events(case, &instance_id).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: the event itself outlives the token's lifetime, got {listed:?}"
        );
        assert!(
            emulator.event_exists(&instance_id, &event_id).await,
            "case {case:?}: the recorded event must still be readable"
        );
        assert_eq!(
            emulator.remembers_token(&instance_id, &token),
            still_remembered,
            "case {case:?}: expected the store to remember the token: {still_remembered}"
        );
    }
}
