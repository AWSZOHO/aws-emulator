// SPDX-License-Identifier: CC0-1.0

//! `UpdateSpace`: which members a change reaches, when the space moves to `UPDATING`, and
//! what `GetSpace` reports while it does.
//!
//! Every case drives the service through the same `MultiServiceRouter` the emulator
//! mounts, so each request takes the production walk (deserialize → validate → handle →
//! serialize) over the awsJson1_0 wire.
//!
//! The rule under test: an update carries only the members to change, each absent member
//! keeping the value the space stores and each kept strategy keeping every configuration
//! member the request omits for it; a resolved configuration that differs from the stored
//! one in the strategy set, a strategy's configuration, a retention setting or the
//! extraction model is reported `UPDATING` and takes effect only once the move back to
//! `ACTIVE` the clock owes comes due, while any other resolved configuration (a
//! description, or a repeat of what the space already stores) takes effect at once and
//! leaves the status alone.
//!
//! Each row of the table below is one input that rule covers; the recorded case is the
//! `retention-changed` row. Only the last case waits on the clock, and it polls for the
//! condition rather than for a span: every other case brings the pending move due through
//! the store itself, so the settled state is observed without any waiting.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::scaffolded::wire_http_status;
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// How long the one polling case waits for the move the clock owes
/// (`osm_state::TRANSITION_SPAN`) before giving up. Deliberately far larger than the span,
/// so a loaded machine cannot fail it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long that poll loop pauses between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// A `spaceId` of the modelled form `^sp-[a-f0-9]{12}$` that no space in the store holds.
const ABSENT_SPACE_ID: &str = "sp-ffffffffffff";

/// One emulator with the OpenSearch Memory service mounted on a shared engine.
struct Emulator {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
}

/// One answered request.
struct Call {
    status: u16,
    body: Value,
    error_type_header: Option<String>,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Signatures are not under test here; the request still carries a SigV4
        // credential scope, because that is what routes it and names its region.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        Self { router, engine }
    }

    async fn call(&self, operation: &str, body: Value) -> Call {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("OpenSearchMemory.{operation}"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDTESTOPENSEARCHMEMORY/20261127/{REGION}/osm/aws4_request, \
                     SignedHeaders=host;x-amz-target, Signature=0000"
                ),
            )
            .body(bytes::Bytes::from(
                serde_json::to_vec(&body).expect("serialize the request body"),
            ))
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_type_header = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let payload = response.body();
        let body = if payload.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(payload).unwrap_or(Value::Null)
        };
        Call {
            status,
            body,
            error_type_header,
        }
    }

    /// Bring every status move the clock owes due, the way the passage of time would.
    ///
    /// The due instant lives on the record, so moving it into the past is exactly what the
    /// clock reaching it does: the next operation materialises the move. This is what keeps
    /// the cases that are not ABOUT the span free of any waiting.
    fn bring_pending_due(&self) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            if let Some(pending) = space.pending.as_mut() {
                pending.due = SystemTime::UNIX_EPOCH;
            }
        }
    }

    /// `CreateSpace` that must succeed, settled to `ACTIVE` without waiting; answers the
    /// new space's `spaceId`.
    async fn active_space(&self, case: &str, request: Value) -> String {
        let created = self.call("CreateSpace", request).await;
        let space_id = created.ok(case)["spaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        self.bring_pending_due();
        space_id
    }

    async fn get_space(&self, space_id: &str) -> Call {
        self.call("GetSpace", json!({"spaceId": space_id})).await
    }

    async fn update_space(&self, space_id: &str, change: &Value) -> Call {
        let mut request = change.clone();
        request["spaceId"] = json!(space_id);
        self.call("UpdateSpace", request).await
    }
}

impl Call {
    fn ok(&self, case: &str) -> &Value {
        assert_eq!(
            self.status, 200,
            "case {case:?}: expected HTTP 200, got {} with body {}",
            self.status, self.body
        );
        &self.body
    }

    /// The wire error code, from the body's `__type` or the error-type header.
    fn code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .or(self.error_type_header.as_deref())
            .map(|wire| wire.split('#').next_back().unwrap_or(wire).to_string())
            .unwrap_or_default()
    }

    fn assert_error(&self, case: &str, status: u16, code: &str) {
        assert_eq!(
            (self.status, self.code().as_str()),
            (status, code),
            "case {case:?}: expected HTTP {status} {code}, got HTTP {} {:?} with body {}",
            self.status,
            self.code(),
            self.body
        );
    }
}

/// Assert that `described` reports every member `expected` names, with an absent member
/// read as JSON null so a row can require that a space still sets nothing.
fn assert_reports(case: &str, moment: &str, described: &Value, expected: &Value) {
    let members = expected
        .as_object()
        .expect("the row's expectations are a JSON object");
    for (member, want) in members {
        let got = described.get(member).unwrap_or(&Value::Null);
        assert_eq!(
            got, want,
            "case {case:?} ({moment}): GetSpace must report {member} as {want}, got {got}; \
             whole answer {described}"
        );
    }
}

/// One update: the space it is made against, the change it carries, the status it must
/// answer, and what `GetSpace` must report before and after the move the clock owes.
struct Row {
    case: &'static str,
    /// The `CreateSpace` request, minus its `name`.
    create: Value,
    /// The `UpdateSpace` request, minus its `spaceId`.
    update: Value,
    /// The `status` `UpdateSpace` itself must answer.
    answered_status: &'static str,
    /// What `GetSpace` must report straight after the update.
    before_settle: Value,
    /// What `GetSpace` must report once the pending move has come due.
    after_settle: Value,
}

/// The table: one row per kind of input the rule generalises over — which member the
/// change reaches, whether it repeats what the space stores, and whether the space ever
/// set it.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "retention-changed",
            create: json!({
                "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}],
                "memoryExpiryDays": 30,
            }),
            update: json!({"memoryExpiryDays": 60}),
            answered_status: "UPDATING",
            // "While the space is UPDATING, GetSpace returns the previous configuration."
            before_settle: json!({"status": "UPDATING", "memoryExpiryDays": 30}),
            after_settle: json!({"status": "ACTIVE", "memoryExpiryDays": 60}),
        },
        Row {
            case: "event-retention-first-set-to-default-value",
            create: json!({"memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}]}),
            // "Sending a retention value that the space never set also moves the space to
            // UPDATING, even one that matches the behavior without it, such as 90 for
            // eventExpiryDays."
            update: json!({"eventExpiryDays": 90}),
            answered_status: "UPDATING",
            before_settle: json!({"status": "UPDATING", "eventExpiryDays": null}),
            after_settle: json!({"status": "ACTIVE", "eventExpiryDays": 90}),
        },
        Row {
            case: "memory-retention-first-set-to-zero",
            create: json!({"memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}]}),
            // "... or 0 for memoryExpiryDays."
            update: json!({"memoryExpiryDays": 0}),
            answered_status: "UPDATING",
            before_settle: json!({"status": "UPDATING", "memoryExpiryDays": null}),
            after_settle: json!({"status": "ACTIVE", "memoryExpiryDays": 0}),
        },
        Row {
            case: "retention-repeated",
            create: json!({
                "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}],
                "eventExpiryDays": 45,
            }),
            update: json!({"eventExpiryDays": 45}),
            answered_status: "ACTIVE",
            before_settle: json!({"status": "ACTIVE", "eventExpiryDays": 45}),
            after_settle: json!({"status": "ACTIVE", "eventExpiryDays": 45}),
        },
        Row {
            case: "nothing-supplied",
            create: json!({
                "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}],
                "memoryExpiryDays": 10,
            }),
            update: json!({}),
            answered_status: "ACTIVE",
            before_settle: json!({
                "status": "ACTIVE",
                "memoryExpiryDays": 10,
                "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}],
            }),
            after_settle: json!({"status": "ACTIVE", "memoryExpiryDays": 10}),
        },
        Row {
            case: "extraction-model-changed",
            create: json!({
                "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}],
                "extractionModelId": "anthropic.claude-haiku-5-5",
            }),
            update: json!({"extractionModelId": "anthropic.claude-opus-5-5"}),
            answered_status: "UPDATING",
            before_settle: json!({
                "status": "UPDATING",
                "extractionModelId": "anthropic.claude-haiku-5-5",
            }),
            after_settle: json!({
                "status": "ACTIVE",
                "extractionModelId": "anthropic.claude-opus-5-5",
            }),
        },
        Row {
            case: "extraction-model-first-set",
            create: json!({"memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}]}),
            update: json!({"extractionModelId": "anthropic.claude-haiku-5-5"}),
            answered_status: "UPDATING",
            before_settle: json!({"status": "UPDATING", "extractionModelId": null}),
            after_settle: json!({
                "status": "ACTIVE",
                "extractionModelId": "anthropic.claude-haiku-5-5",
            }),
        },
        Row {
            case: "extraction-model-repeated",
            create: json!({
                "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}],
                "extractionModelId": "anthropic.claude-haiku-5-5",
            }),
            update: json!({"extractionModelId": "anthropic.claude-haiku-5-5"}),
            answered_status: "ACTIVE",
            before_settle: json!({
                "status": "ACTIVE",
                "extractionModelId": "anthropic.claude-haiku-5-5",
            }),
            after_settle: json!({
                "status": "ACTIVE",
                "extractionModelId": "anthropic.claude-haiku-5-5",
            }),
        },
        Row {
            case: "strategy-added",
            create: json!({"memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}]}),
            update: json!({"memoryStrategies": [
                {"type": "SEMANTIC", "name": "facts"},
                {"type": "SUMMARY", "name": "weekly"},
            ]}),
            answered_status: "UPDATING",
            before_settle: json!({
                "status": "UPDATING",
                "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}],
            }),
            after_settle: json!({
                "status": "ACTIVE",
                "memoryStrategies": [
                    {"type": "SEMANTIC", "name": "facts"},
                    {"type": "SUMMARY", "name": "weekly"},
                ],
            }),
        },
        Row {
            case: "strategy-removed",
            create: json!({"memoryStrategies": [
                {"type": "SEMANTIC", "name": "facts"},
                {"type": "SUMMARY", "name": "weekly"},
            ]}),
            // "The service removes strategies that aren't in the list from the space."
            update: json!({"memoryStrategies": [{"type": "SUMMARY", "name": "weekly"}]}),
            answered_status: "UPDATING",
            before_settle: json!({
                "status": "UPDATING",
                "memoryStrategies": [
                    {"type": "SEMANTIC", "name": "facts"},
                    {"type": "SUMMARY", "name": "weekly"},
                ],
            }),
            after_settle: json!({
                "status": "ACTIVE",
                "memoryStrategies": [{"type": "SUMMARY", "name": "weekly"}],
            }),
        },
        Row {
            case: "strategy-set-reordered",
            create: json!({"memoryStrategies": [
                {"type": "SEMANTIC", "name": "facts"},
                {"type": "SUMMARY", "name": "weekly"},
            ]}),
            // The same SET of strategies, so nothing extraction depends on changed.
            update: json!({"memoryStrategies": [
                {"type": "SUMMARY", "name": "weekly"},
                {"type": "SEMANTIC", "name": "facts"},
            ]}),
            answered_status: "ACTIVE",
            before_settle: json!({"status": "ACTIVE"}),
            after_settle: json!({"status": "ACTIVE"}),
        },
        Row {
            case: "strategy-description-only",
            create: json!({"memoryStrategies": [
                {"type": "SEMANTIC", "name": "facts", "description": "what the agent learned"},
            ]}),
            // "A request that only changes strategy descriptions ... is applied immediately
            // and doesn't change the status."
            update: json!({"memoryStrategies": [
                {"type": "SEMANTIC", "name": "facts", "description": "facts worth keeping"},
            ]}),
            answered_status: "ACTIVE",
            before_settle: json!({
                "status": "ACTIVE",
                "memoryStrategies": [
                    {"type": "SEMANTIC", "name": "facts", "description": "facts worth keeping"},
                ],
            }),
            after_settle: json!({
                "status": "ACTIVE",
                "memoryStrategies": [
                    {"type": "SEMANTIC", "name": "facts", "description": "facts worth keeping"},
                ],
            }),
        },
        Row {
            case: "kept-strategy-keeps-omitted-configuration-members",
            create: json!({"memoryStrategies": [{
                "type": "SEMANTIC",
                "name": "facts",
                "configuration": {"extractEveryNMessages": 5, "idleTimeoutSeconds": 30},
            }]}),
            // "For a kept strategy, any configuration member you omit keeps its current
            // value."
            update: json!({"memoryStrategies": [{
                "type": "SEMANTIC",
                "name": "facts",
                "configuration": {"extractEveryNMessages": 9},
            }]}),
            answered_status: "UPDATING",
            before_settle: json!({
                "status": "UPDATING",
                "memoryStrategies": [{
                    "type": "SEMANTIC",
                    "name": "facts",
                    "configuration": {"extractEveryNMessages": 5, "idleTimeoutSeconds": 30},
                }],
            }),
            after_settle: json!({
                "status": "ACTIVE",
                "memoryStrategies": [{
                    "type": "SEMANTIC",
                    "name": "facts",
                    "configuration": {"extractEveryNMessages": 9, "idleTimeoutSeconds": 30},
                }],
            }),
        },
        Row {
            case: "kept-custom-strategy-keeps-its-prompt",
            create: json!({"memoryStrategies": [{
                "type": "CUSTOM",
                "name": "runbooks",
                "configuration": {"extractionPrompt": "Note every runbook step."},
            }]}),
            update: json!({"memoryStrategies": [
                {"type": "CUSTOM", "name": "runbooks", "description": "ops notes"},
            ]}),
            answered_status: "ACTIVE",
            before_settle: json!({
                "status": "ACTIVE",
                "memoryStrategies": [{
                    "type": "CUSTOM",
                    "name": "runbooks",
                    "description": "ops notes",
                    "configuration": {"extractionPrompt": "Note every runbook step."},
                }],
            }),
            after_settle: json!({"status": "ACTIVE"}),
        },
        Row {
            case: "kept-strategy-named-by-the-generated-name",
            // The space stores a name the SERVICE generated from the type, so keeping the
            // strategy means naming it the way GetSpace returns it.
            create: json!({"memoryStrategies": [{"type": "SEMANTIC"}]}),
            update: json!({"memoryStrategies": [
                {"type": "SEMANTIC", "name": "semantic_1", "description": "generated name"},
            ]}),
            answered_status: "ACTIVE",
            before_settle: json!({
                "status": "ACTIVE",
                "memoryStrategies": [
                    {"type": "SEMANTIC", "name": "semantic_1", "description": "generated name"},
                ],
            }),
            after_settle: json!({"status": "ACTIVE"}),
        },
    ]
}

/// Each row of the table, driven end to end: create, update, read back before the pending
/// move comes due, and read back after it.
#[tokio::test]
async fn update_space_resolves_the_change_against_the_stored_configuration() {
    for row in rows() {
        let emulator = Emulator::new();
        let mut create = row.create.clone();
        // `SpaceName`'s modelled pattern `^[a-zA-Z][a-zA-Z0-9 _-]*$` accepts the case name
        // as written, which keeps the stored space named for the row that created it.
        let name = format!("space for {}", row.case);
        create["name"] = json!(name);
        let space_id = emulator.active_space(row.case, create).await;

        let updated = emulator.update_space(&space_id, &row.update).await;
        let body = updated.ok(row.case);
        assert_eq!(
            body["spaceId"].as_str(),
            Some(space_id.as_str()),
            "case {:?}: UpdateSpace must answer the space it updated, got {body}",
            row.case
        );
        assert_eq!(
            body["status"].as_str(),
            Some(row.answered_status),
            "case {:?}: UpdateSpace must answer status {}, got {body}",
            row.case,
            row.answered_status
        );

        let described = emulator.get_space(&space_id).await;
        assert_reports(
            row.case,
            "before the pending move came due",
            described.ok(row.case),
            &row.before_settle,
        );

        emulator.bring_pending_due();
        let described = emulator.get_space(&space_id).await;
        assert_reports(
            row.case,
            "after the pending move came due",
            described.ok(row.case),
            &row.after_settle,
        );
    }
}

/// What an update is refused for: a space that does not exist, a space busy with another
/// change, and a request the resolved configuration cannot come out of.
#[tokio::test]
async fn update_space_refuses_what_the_model_declares_a_refusal_for() {
    let emulator = Emulator::new();

    // A space that this store holds no record of.
    emulator
        .update_space(ABSENT_SPACE_ID, &json!({"eventExpiryDays": 30}))
        .await
        .assert_error(
            "absent space",
            wire_http_status(404),
            "ResourceNotFoundException",
        );

    // "A space that is CREATING ... can't be updated." The space is left unsettled, so it
    // is still provisioning.
    let creating = emulator
        .call("CreateSpace", json!({"name": "still provisioning"}))
        .await;
    let creating_id = creating.ok("creating space")["spaceId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    emulator
        .update_space(&creating_id, &json!({"eventExpiryDays": 30}))
        .await
        .assert_error("creating space", wire_http_status(409), "ConflictException");

    // "A space that is ... UPDATING ... can't be updated": the second change arrives while
    // the first one is still being applied.
    let space_id = emulator
        .active_space(
            "updating space",
            json!({
                "name": "busy space",
                "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}],
            }),
        )
        .await;
    emulator
        .update_space(&space_id, &json!({"memoryExpiryDays": 7}))
        .await
        .ok("updating space");
    emulator
        .update_space(&space_id, &json!({"memoryExpiryDays": 8}))
        .await
        .assert_error("updating space", wire_http_status(409), "ConflictException");

    // "A space that is ... DELETING can't be updated."
    emulator.bring_pending_due();
    let deleting_id = emulator
        .active_space(
            "deleting space",
            json!({
                "name": "doomed space",
                "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}],
            }),
        )
        .await;
    emulator
        .call("DeleteSpace", json!({"spaceId": deleting_id}))
        .await
        .ok("deleting space");
    emulator
        .update_space(&deleting_id, &json!({"eventExpiryDays": 30}))
        .await
        .assert_error("deleting space", wire_http_status(409), "ConflictException");

    // Everything a resolved configuration can be refused for, against one settled space.
    emulator.bring_pending_due();
    let space_id = emulator
        .active_space(
            "refusals",
            json!({
                "name": "refusal space",
                "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}],
            }),
        )
        .await;

    let refused: Vec<(&str, Value)> = vec![
        // "The list must name at least one strategy. You can't remove every strategy from
        // a space with UpdateSpace."
        ("empty strategy list", json!({"memoryStrategies": []})),
        // The supported ids are the ones the member's own doc names.
        (
            "unsupported extraction model",
            json!({"extractionModelId": "anthropic.claude-sonnet-9-9"}),
        ),
        // "A CUSTOM strategy must set extractionPrompt" — and this one is new to the
        // space, so there is no stored prompt to keep.
        (
            "new CUSTOM strategy without a prompt",
            json!({"memoryStrategies": [
                {"type": "SEMANTIC", "name": "facts"},
                {"type": "CUSTOM", "name": "runbooks"},
            ]}),
        ),
        // "A name for the strategy, unique within the space."
        (
            "two strategies with one name",
            json!({"memoryStrategies": [
                {"type": "SEMANTIC", "name": "facts"},
                {"type": "SUMMARY", "name": "facts"},
            ]}),
        ),
    ];
    for (case, change) in refused {
        emulator
            .update_space(&space_id, &change)
            .await
            .assert_error(case, 400, "ValidationException");
        let described = emulator.get_space(&space_id).await;
        assert_reports(
            case,
            "after a refused update",
            described.ok(case),
            &json!({
                "status": "ACTIVE",
                "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}],
            }),
        );
    }
}

/// The move back to `ACTIVE` is owed by the CLOCK: nothing but the passage of time brings
/// it about, and the new configuration arrives with it.
#[tokio::test]
async fn update_space_settles_back_to_active_on_its_own() {
    let case = "clock-owed settle";
    let emulator = Emulator::new();
    let space_id = emulator
        .active_space(
            case,
            json!({
                "name": "settling space",
                "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}],
                "memoryExpiryDays": 30,
            }),
        )
        .await;

    let updated = emulator
        .update_space(&space_id, &json!({"memoryExpiryDays": 90}))
        .await;
    assert_eq!(
        updated.ok(case)["status"].as_str(),
        Some("UPDATING"),
        "case {case:?}: a retention change must be reported UPDATING, got {}",
        updated.body
    );

    // Look again until the move holds, or until a deadline far larger than the span.
    let started = Instant::now();
    loop {
        let described = emulator.get_space(&space_id).await;
        if described.status == 200 && described.body["status"].as_str() == Some("ACTIVE") {
            assert_eq!(
                described.body["memoryExpiryDays"].as_i64(),
                Some(90),
                "case {case:?}: the settled space must report the new retention, got {}",
                described.body
            );
            return;
        }
        assert!(
            started.elapsed() < SETTLE_DEADLINE,
            "case {case:?}: GetSpace never reported ACTIVE again; last answer was HTTP {} \
             with body {}",
            described.status,
            described.body
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}
