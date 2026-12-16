// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the STAGES a request of this service passes before a handler
//! runs, and for the words each stage refuses it in.
//!
//! The rules under test:
//!
//! * the CALLER is decided before the call is read: a request whose credentials this
//!   emulator does not accept is refused HTTP 401, `x-amzn-errortype: UnauthorizedException`
//!   and the one fixed sentence `Unauthorized`, whatever its body carries — so a body that
//!   would ALSO have been refused is never reported back to a caller that was not verified.
//!   Every body below names a resource for the search it makes to be authorized against, so
//!   what each row shows is THAT stage: a search naming none is refused ahead of the body as
//!   well, whoever the caller is (`searched_resources`);
//! * a required property the request left out of its body is stated by the body's own schema
//!   validator, about the OBJECT that lacks it and naming every property of that object the
//!   request omitted, rather than member by member;
//! * that validator also reports on ITSELF: a `format` attribute a property the request
//!   CARRIED declares and it implements no check for is one more finding in the same
//!   bracketed list, stated after every finding about what is wrong with the request.
//!
//! The rows span the class rather than one request: several operations, bodies that carry
//! the unchecked-`format` property and bodies that do not, and one, several and nested
//! absent properties.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use crate::farm_queue_job::{error_code, string_at, Emulator};
use crate::fleet::create_fleet;
use crate::worker::{get_worker_path, started_worker, worker_capabilities};

/// The status, wire code and sentence the stage AHEAD of this service refuses a caller it
/// could not verify with. No model of this service declares that code: the layer that states
/// the refusal is not the service, which is what tells a client which stage answered.
const UNAUTHORIZED_STATUS: u16 = 401;
const UNAUTHORIZED_CODE: &str = "UnauthorizedException";
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";

/// The finding this service's body-schema validator states about ITSELF for the `float`
/// `format` it implements no check for.
const FLOAT_NOT_SUPPORTED: &str = "format attribute \"float\" not supported";

/// One emulator whose router VERIFIES request signatures, which is what lets a suite reach
/// the stage ahead of the service at all.
///
/// Built here rather than on the shared harness because every other suite of this target
/// asserts behaviour rather than signatures and therefore mounts the service with
/// verification off; this one is about the stage that verification drives.
struct VerifyingEmulator {
    router: MultiServiceRouter,
}

impl VerifyingEmulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(true);
        router.register_service(
            service_com_amazonaws_deadline_deadline::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// Dispatch `method` `path` with `body`, signed the way an SDK signs — except that the
    /// signature is not one this emulator accepts. Answers the status, the
    /// `x-amzn-errortype` header and the parsed body.
    async fn call(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (u16, Option<String>, Value) {
        let mut builder = http::Request::builder()
            .method(method)
            .uri(format!("https://deadline.us-east-1.amazonaws.com{path}"))
            // A credential scope naming this service, so the request REACHES this service's
            // own refusal rather than the router's unknown-service answer — and a signature
            // this emulator never issued, so the caller is one it cannot verify.
            .header(
                "authorization",
                "AWS4-HMAC-SHA256 \
                 Credential=AKIAIOSFODNN7EXAMPLE/20231012/us-east-1/deadline/aws4_request, \
                 SignedHeaders=host, Signature=0000",
            )
            .header("host", "deadline.us-east-1.amazonaws.com");
        let payload = match &body {
            Some(value) => {
                builder = builder.header("content-type", "application/json");
                Bytes::from(serde_json::to_vec(value).expect("serializable body"))
            }
            None => Bytes::new(),
        };
        let request = builder.body(payload).expect("valid request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let bytes = response.into_body();
        let parsed: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(Value::Null)
        };
        (status, code, parsed)
    }
}

/// A `farmId` of the modelled `^farm-[0-9a-f]{32}$` form naming nothing: what the request
/// addresses cannot decide the outcome of a call whose CALLER was refused.
fn any_farm_id() -> String {
    format!("farm-{}", "a".repeat(32))
}

#[tokio::test]
async fn a_caller_this_emulator_cannot_verify_is_refused_before_its_body_is_read() {
    let emulator = VerifyingEmulator::new();
    let farm_id = any_farm_id();

    // The rows differ along what the request carries, because the rule is that NONE of it
    // decides the answer: a body outside a modelled constraint (`sortExpressions` is `@length
    // min 1`, so the empty list breaks it), a body that satisfies every constraint, a body
    // missing a required property, and a read that carries no body at all. Each would be
    // answered differently by the stages behind this one; all four are the same refusal here.
    let rows: Vec<(&str, &str, String, Option<Value>)> = vec![
        (
            "a search whose body breaks a modelled constraint",
            "POST",
            format!("/2023-10-12/farms/{farm_id}/search/workers"),
            Some(json!({
                "itemOffset": 0,
                "fleetIds": [format!("fleet-{}", "b".repeat(32))],
                "sortExpressions": [],
            })),
        ),
        (
            "a search whose body satisfies every constraint",
            "POST",
            format!("/2023-10-12/farms/{farm_id}/search/workers"),
            Some(json!({"itemOffset": 0, "fleetIds": [format!("fleet-{}", "b".repeat(32))]})),
        ),
        (
            "a create whose body leaves a required property out",
            "POST",
            "/2023-10-12/farms".to_string(),
            Some(json!({})),
        ),
        (
            "a read that carries no body at all",
            "GET",
            format!("/2023-10-12/farms/{farm_id}"),
            None,
        ),
    ];

    for (case, method, path, body) in rows {
        let (status, code, answered) = emulator.call(method, &path, body).await;
        assert_eq!(
            (status, code.as_deref(), string_at(&answered, "message")),
            (
                UNAUTHORIZED_STATUS,
                Some(UNAUTHORIZED_CODE),
                UNAUTHORIZED_MESSAGE.to_string()
            ),
            "case {case:?}: expected the caller stage's own refusal, got {status} with \
             {answered}"
        );
        assert_eq!(
            answered,
            json!({ "message": UNAUTHORIZED_MESSAGE }),
            "case {case:?}: expected nothing of the request in the refusal, got {answered}"
        );
    }
}

#[tokio::test]
async fn the_body_stage_answers_the_same_requests_once_the_caller_is_accepted() {
    // The other half of the rule above: with the caller accepted, the very body the refused
    // calls carried is what decides the answer — so the 401 was the CALLER stage and not this
    // service's opinion of the body.
    let emulator = Emulator::new();
    let farm_id = emulator.farm("stages").await;

    let (status, refused) = emulator
        .post(
            &format!("/2023-10-12/farms/{farm_id}/search/workers"),
            json!({
                "itemOffset": 0,
                "fleetIds": [format!("fleet-{}", "b".repeat(32))],
                "sortExpressions": [],
            }),
        )
        .await;
    assert_eq!(
        (status, error_code(&refused), string_at(&refused, "message")),
        (
            400,
            "ValidationException".to_string(),
            "[array is too short: must have at least 1 elements but instance has 0 elements]"
                .to_string()
        ),
        "an accepted caller's empty sortExpressions: expected the body stage's finding, got \
         {status} with {refused}"
    );
}

#[tokio::test]
async fn an_absent_required_body_property_is_stated_about_the_object_that_lacks_it() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("absent properties").await;
    let queue_id = emulator.queue(&farm_id, "absent properties").await;
    // A principal id of the modelled form, so the value the URI carries is not what is at
    // fault: what is under test is the BODY.
    let principal_id = "b3f0c1d2-4e5a-6b7c-8d9e-0f1a2b3c4d5e";
    let members_path =
        format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/members/{principal_id}");

    // The rows differ along WHICH required property the body leaves out — each of the three
    // the model declares for this body, so the finding names the property the request omitted
    // rather than a fixed one. The codec reports absence as it READS the body, one property
    // at a time, so a body missing several is stated about the first of them; that the
    // finding lists every property an object lacks when the walk reports several is pinned in
    // `src/service/constraint_refusal.rs`, where the violations can be handed over directly.
    let rows: Vec<(&str, Value, &str)> = vec![
        (
            "the identity store absent",
            json!({
                "principalType": "USER",
                "membershipLevel": "VIEWER",
            }),
            "[object has missing required properties ([\"identityStoreId\"])]",
        ),
        (
            "the principal type absent",
            json!({
                "identityStoreId": "d-0123456789",
                "membershipLevel": "VIEWER",
            }),
            "[object has missing required properties ([\"principalType\"])]",
        ),
        (
            "the membership level absent",
            json!({
                "principalType": "GROUP",
                "identityStoreId": "d-0123456789",
            }),
            "[object has missing required properties ([\"membershipLevel\"])]",
        ),
    ];

    for (case, body, expected) in rows {
        let (status, answered) = emulator
            .call("PUT", &members_path, Some(body), None)
            .await;
        assert_eq!(
            (
                status,
                error_code(&answered),
                string_at(&answered, "message")
            ),
            (
                400,
                "ValidationException".to_string(),
                expected.to_string()
            ),
            "case {case:?}: expected the schema layer's object finding, got {status} with \
             {answered}"
        );
    }
}

#[tokio::test]
async fn the_validator_reports_the_format_it_does_not_implement_for_what_the_body_carried() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("unchecked formats").await;
    let queue_id = emulator.queue(&farm_id, "unchecked formats").await;
    let fleet_id = create_fleet(&emulator, &farm_id, "unchecked formats").await;
    let worker_id = started_worker(&emulator, &farm_id, &fleet_id).await;
    let budget_id = budget_of(&emulator, &farm_id, &queue_id).await;

    // The expression the model declares for a worker's host name
    // (`smithy_query(query="shape", shape="HostName")`), which the body below does not match.
    let host_name_pattern = r"^[a-zA-Z0-9_\.\-]{0,255}$";
    let bad_host_name = "render node 01";
    let pattern_finding = format!(
        "ECMA 262 regex \"{host_name_pattern}\" does not match input string \"{bad_host_name}\""
    );
    let bad_host_properties = json!({"hostName": bad_host_name});
    // A budget's `displayName` is `ResourceName, len 1..100`, so the empty string breaks it.
    let short_finding = "string \"\" is too short (length: 0, required minimum: 1)";

    // The rows differ along whether the body CARRIES a property whose schema declares the
    // `float` format, over two operations that bind one — `UpdateWorker.capabilities` carries
    // `WorkerAmountCapability{value: Float}` and `UpdateBudget.actionsToAdd` carries
    // `BudgetActionToAdd{thresholdPercentage: float}` — and over the clause class the
    // validator found wrong. The statement about the validator always comes after the finding
    // about what is wrong with the request, whatever position the carried property holds
    // among the body's own.
    let rows: Vec<(&str, String, Value, String)> = vec![
        (
            "a worker update carrying no property whose schema declares a float",
            get_worker_path(&farm_id, &fleet_id, &worker_id),
            json!({"hostProperties": bad_host_properties}),
            format!("[{pattern_finding}]"),
        ),
        (
            "a worker update carrying one",
            get_worker_path(&farm_id, &fleet_id, &worker_id),
            json!({
                "hostProperties": bad_host_properties,
                "capabilities": worker_capabilities(),
            }),
            format!("[{pattern_finding}, {FLOAT_NOT_SUPPORTED}]"),
        ),
        (
            "a budget update carrying no such property",
            format!("/2023-10-12/farms/{farm_id}/budgets/{budget_id}"),
            json!({"displayName": ""}),
            format!("[{short_finding}]"),
        ),
        (
            "a budget update carrying one ahead of the property at fault",
            format!("/2023-10-12/farms/{farm_id}/budgets/{budget_id}"),
            json!({"actionsToAdd": [], "displayName": ""}),
            format!("[{short_finding}, {FLOAT_NOT_SUPPORTED}]"),
        ),
    ];

    for (case, path, body, expected) in rows {
        let (status, answered) = emulator.call("PATCH", &path, Some(body), None).await;
        assert_eq!(
            (
                status,
                error_code(&answered),
                string_at(&answered, "message")
            ),
            (400, "ValidationException".to_string(), expected.clone()),
            "case {case:?}: expected {expected:?}, got {status} with {answered}"
        );
    }
}

/// A budget of `queue_id`'s usage, for the rows that refuse a budget update.
async fn budget_of(emulator: &Emulator, farm_id: &str, queue_id: &str) -> String {
    let (status, created) = emulator
        .post(
            &format!("/2023-10-12/farms/{farm_id}/budgets"),
            json!({
                "displayName": "unchecked formats",
                "description": "a budget",
                "usageTrackingResource": {"queueId": queue_id},
                "approximateDollarLimit": 10.0,
                "actions": [],
                "schedule": {
                    "fixed": {
                        "startTime": "2026-01-01T00:00:00Z",
                        "endTime": "2026-02-01T00:00:00Z",
                    },
                },
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "CreateBudget: expected 200, got {status} with {created}"
    );
    string_at(&created, "budgetId")
}
