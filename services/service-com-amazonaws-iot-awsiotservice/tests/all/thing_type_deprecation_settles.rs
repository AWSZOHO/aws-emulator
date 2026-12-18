// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP coverage of the transition `DeprecateThingType` starts: the deprecation
//! SETTLING, which is what makes the type deletable.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over a restJson1
//! request signed for the `iot` signing name — so what is asserted is what an AWS SDK client
//! would see, not an internal function's return value. Nothing here reaches into the store:
//! the stored deprecation instant is left exactly where `DeprecateThingType` put it, so what
//! the cases observe is the service's own clock-owed transition rather than a fixture.
//!
//! The rule under test: a wait this service owes after a call that starts a transition is
//! due at the service's own span, measured from the recorded instant against the clock and
//! never slept for — so the documented `DeprecateThingType` → `DeleteThingType` procedure
//! completes in bounded time for a caller that simply retries, while a caller that deletes
//! straight after the deprecation still observes the transient refusal (the span is never
//! zero) with AWS IoT's own fixed sentence for it.
//!
//! The table spans what the rule generalises over — the form and length of a thing type name
//! within the modelled `length 1..128, pattern ^[a-zA-Z0-9:_-]+$`, and how many things were
//! associated with the type and detached before the delete (none, one, three) — rather than
//! one recorded request. Every case waits for the CONDITION (the delete going through) in a
//! poll loop with a generous deadline, and no case asserts on elapsed time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request in this suite is signed for.
const REGION: &str = "us-east-1";

/// How long a case keeps retrying the delete before it gives up. Generous on purpose: the
/// service's own settle span is a small multiple of a second, so a deadline this far out
/// cannot be reached on a loaded host unless the delete never becomes possible at all.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a case waits between two attempts of the poll loop. Short enough that the loop
/// observes the transition soon after it falls due, and long enough not to spin.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The `x-amzn-errortype` this service names its legacy bad-request shape with.
const INVALID_REQUEST: &str = "InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/";

/// A SigV4 `Authorization` header whose credential scope names the `iot` signing name: the
/// scope is how the router picks the claiming service. The signature itself is never checked
/// here — the harness turns request authentication off, exactly as an unauthenticated
/// emulator runs.
fn signed_for_iot() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDTESTIOT/20260101/{REGION}/iot/aws4_request, \
         SignedHeaders=host;x-amz-date, Signature=0000"
    )
}

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    /// The `message` member a modelled error carries.
    fn message(&self) -> Option<String> {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .map(str::to_string)
    }
}

/// The emulator under test: ONE shared engine with the IoT service mounted on it, reached the
/// way the production router reaches it.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://iot.{REGION}.amazonaws.com{path}"))
            .header("authorization", signed_for_iot())
            .header("content-type", "application/json")
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let body = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// `CreateThingType`, bound to `POST /thing-types/{thingTypeName}`.
    async fn create_type(&self, thing_type_name: &str) -> Reply {
        self.call(
            "POST",
            &format!("/thing-types/{thing_type_name}"),
            Some(&json!({})),
        )
        .await
    }

    /// `DeprecateThingType`, bound to `POST /thing-types/{thingTypeName}/deprecate`.
    async fn deprecate_type(&self, thing_type_name: &str) -> Reply {
        self.call(
            "POST",
            &format!("/thing-types/{thing_type_name}/deprecate"),
            Some(&json!({})),
        )
        .await
    }

    /// `DeleteThingType`, bound to `DELETE /thing-types/{thingTypeName}`.
    async fn delete_type(&self, thing_type_name: &str) -> Reply {
        self.call("DELETE", &format!("/thing-types/{thing_type_name}"), None)
            .await
    }

    /// `DescribeThingType`, bound to `GET /thing-types/{thingTypeName}`.
    async fn describe_type(&self, thing_type_name: &str) -> Reply {
        self.call("GET", &format!("/thing-types/{thing_type_name}"), None)
            .await
    }

    /// `CreateThing` naming `thing_type_name`, bound to `POST /things/{thingName}`.
    async fn create_thing(&self, thing_name: &str, thing_type_name: &str) -> Reply {
        self.call(
            "POST",
            &format!("/things/{thing_name}"),
            Some(&json!({ "thingTypeName": thing_type_name })),
        )
        .await
    }

    /// `UpdateThing` with `removeThingType`, which ends a thing's association with its type.
    async fn remove_thing_type(&self, thing_name: &str) -> Reply {
        self.call(
            "PATCH",
            &format!("/things/{thing_name}"),
            Some(&json!({ "removeThingType": true })),
        )
        .await
    }
}

/// AWS IoT's fixed sentence for a delete made before the deprecation has settled; its only
/// variable part is the name the request addressed.
fn within_wait_message(thing_type_name: &str) -> String {
    format!(
        "Cannot delete thing type : {thing_type_name}. Please wait for 5 minutes after \
         deprecation and then retry"
    )
}

/// One row: the thing type name, and the things associated with it before the delete.
struct Case {
    label: &'static str,
    thing_type_name: String,
    things: Vec<String>,
}

/// The table every case below is built from. The rows differ along what the rule generalises
/// over: the form and length of the name within the modelled `length 1..128, pattern
/// ^[a-zA-Z0-9:_-]+$`, and how many things were associated with the type and detached before
/// the delete.
fn cases() -> Vec<Case> {
    vec![
        Case {
            label: "a single-character name, no thing ever associated",
            thing_type_name: "t".to_string(),
            things: Vec::new(),
        },
        Case {
            label: "a name carrying every admitted character class, one thing detached",
            thing_type_name: "Sensor:Type_9-x".to_string(),
            things: vec!["sensor-a".to_string()],
        },
        Case {
            label: "a name at the modelled maximum length, three things detached",
            thing_type_name: "n".repeat(128),
            things: vec![
                "sensor-b".to_string(),
                "sensor-c".to_string(),
                "sensor-d".to_string(),
            ],
        },
    ]
}

/// RULE: the deprecation a `DeprecateThingType` records settles on the service's own clock,
/// so the documented deprecate-then-delete procedure completes in bounded time for a caller
/// that retries — while a delete made straight after the deprecation still observes the
/// transient refusal with AWS IoT's fixed sentence, and the type survives it.
#[tokio::test]
async fn a_deprecated_thing_type_becomes_deletable_without_waiting_out_the_clock() {
    let emulator = Emulator::new();
    let cases = cases();

    // Every row is created, populated and deprecated FIRST, so the rows' transitions are
    // owed from about the same instant and the suite spends one settle span rather than one
    // per row.
    for case in &cases {
        let Case {
            label,
            thing_type_name,
            things,
        } = case;
        let created = emulator.create_type(thing_type_name).await;
        assert_eq!(
            created.status, 200,
            "case {label:?}: CreateThingType must succeed, got {created:?}"
        );
        for thing_name in things {
            let thing = emulator.create_thing(thing_name, thing_type_name).await;
            assert_eq!(
                thing.status, 200,
                "case {label:?}: CreateThing {thing_name} must succeed, got {thing:?}"
            );
        }
        let deprecated = emulator.deprecate_type(thing_type_name).await;
        assert_eq!(
            deprecated.status, 200,
            "case {label:?}: DeprecateThingType must succeed, got {deprecated:?}"
        );

        // The span is never zero: a caller acting straight after the deprecation still
        // observes the transient refusal, in AWS IoT's own wording for it.
        let too_soon = emulator.delete_type(thing_type_name).await;
        assert_eq!(
            too_soon.status, 400,
            "case {label:?}: a delete straight after the deprecation must be refused 400, got \
             {too_soon:?}"
        );
        assert_eq!(
            too_soon.error_code.as_deref(),
            Some(INVALID_REQUEST),
            "case {label:?}: expected {INVALID_REQUEST}, got {too_soon:?}"
        );
        assert_eq!(
            too_soon.message(),
            Some(within_wait_message(thing_type_name)),
            "case {label:?}: expected {:?}, got {too_soon:?}",
            within_wait_message(thing_type_name)
        );

        // Every thing stops naming the type, which is the other step of the documented
        // procedure: what is left to settle is the deprecation alone.
        for thing_name in things {
            let detached = emulator.remove_thing_type(thing_name).await;
            assert_eq!(
                detached.status, 200,
                "case {label:?}: detaching {thing_name} must succeed, got {detached:?}"
            );
        }
    }

    // Each row's delete is then retried until it goes through, exactly as a caller following
    // the documented procedure does. The loop waits for the CONDITION — the delete being
    // accepted — not for an interval, and the deadline is generous, so what the assertion
    // reports is that the transition fell due at all.
    for case in &cases {
        let Case {
            label,
            thing_type_name,
            ..
        } = case;
        let deadline = Instant::now() + SETTLE_DEADLINE;
        let mut last = emulator.delete_type(thing_type_name).await;
        while last.status != 200 && Instant::now() < deadline {
            tokio::time::sleep(POLL_INTERVAL).await;
            last = emulator.delete_type(thing_type_name).await;
        }
        assert_eq!(
            last.status, 200,
            "case {label:?}: the deprecate-then-delete procedure must complete, got {last:?}"
        );

        // The accepted delete is observable: the type stops existing, so its reader answers
        // the modelled not-found.
        let gone = emulator.describe_type(thing_type_name).await;
        assert_eq!(
            gone.status, 404,
            "case {label:?}: a deleted type must read 404, got {gone:?}"
        );
    }
}
