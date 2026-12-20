// SPDX-License-Identifier: CC0-1.0

//! How this service words "there is no such space", and that a space it has just minted is
//! readable straight away.
//!
//! Two rules are pinned here, each over the whole class of operations it holds for:
//!
//! * An operation on a SPACE — reading it, changing it, deleting it — refuses an absent
//!   space naming the `spaceId` the request carried. An operation on the CONTENTS of a
//!   space — its events, its memories — refuses the same condition with one fixed sentence
//!   that names neither the id nor which of the two conditions it covers (no such space, or
//!   a space whose collection is not serving yet), because from the data plane the two look
//!   alike.
//! * From the instant `CreateSpace` answers, `GetSpace` reports the space it minted — first
//!   the transient status, then the settled one — and never refuses it as absent.
//!
//! The HTTP status of a refusal is deliberately NOT asserted as one number here: these
//! cases are about the error class and its wording, so each only requires a client-error
//! status, leaving the status mapping to the cases that are about it.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// How long a poll loop waits for a move the clock owes (`osm_state::TRANSITION_SPAN`)
/// before giving up. Deliberately far larger than the span, so a loaded machine cannot
/// fail it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How long that poll loop pauses between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The error class every refusal below belongs to.
const NOT_FOUND: &str = "ResourceNotFoundException";

/// The WHOLE sentence an operation on the contents of a space is refused with when the
/// space cannot serve them: fixed text that names no space and does not say which of the
/// two conditions it covers.
const CONTENTS_NOT_FOUND: &str =
    "Space not found: it does not exist, or its collection is not provisioned yet.";

/// A `spaceId` of the modelled form `^sp-[a-f0-9]{12}$` that no space in the store holds:
/// this store mints ids from 1 upwards, so nothing reaches this one.
const ABSENT_SPACE_ID: &str = "sp-0000000000ff";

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

    /// Bring every status move the clock owes due, the way the passage of time would: the
    /// due instant lives on the record, so moving it into the past is exactly what the
    /// clock reaching it does, and the next operation materialises the move.
    fn bring_pending_due(&self) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            if let Some(pending) = space.pending.as_mut() {
                pending.due = SystemTime::UNIX_EPOCH;
            }
        }
    }

    /// `CreateSpace` that must succeed, answering the `spaceId` it minted.
    async fn create_space(&self, case: &str, request: Value) -> String {
        let created = self.call("CreateSpace", request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected CreateSpace to answer HTTP 200, got {} with body {}",
            created.status, created.body
        );
        created.body["spaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    async fn get_space(&self, space_id: &str) -> Call {
        self.call("GetSpace", json!({"spaceId": space_id})).await
    }

    /// Look at `GetSpace` until it reports `want`, or until [`SETTLE_DEADLINE`] passes.
    /// Waits for the CONDITION, never for a span of the wall clock.
    async fn poll_until_status(&self, case: &str, space_id: &str, want: &str) {
        let started = Instant::now();
        loop {
            let got = self.get_space(space_id).await;
            if got.status == 200 && got.body["status"].as_str() == Some(want) {
                return;
            }
            assert!(
                started.elapsed() < SETTLE_DEADLINE,
                "case {case:?}: GetSpace never reported status {want}; last answer was \
                 HTTP {} with body {}",
                got.status,
                got.body
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

impl Call {
    /// The wire error code, from the body's `__type` or the error-type header.
    fn code(&self) -> String {
        self.body
            .get("__type")
            .and_then(Value::as_str)
            .or(self.error_type_header.as_deref())
            .map(|wire| wire.split('#').next_back().unwrap_or(wire).to_string())
            .unwrap_or_default()
    }

    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// Assert this answer is the not-found class, worded exactly as `message`.
    fn assert_not_found(&self, case: &str, message: &str) {
        assert!(
            (400..500).contains(&self.status),
            "case {case:?}: expected a client-error status, got HTTP {} with body {}",
            self.status,
            self.body
        );
        assert_eq!(
            (self.code().as_str(), self.message().as_str()),
            (NOT_FOUND, message),
            "case {case:?}: expected {NOT_FOUND} {message:?}, got {:?} {:?}",
            self.code(),
            self.message()
        );
    }
}

/// Which plane answered a refusal, and therefore how it words it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plane {
    /// An operation on the space itself.
    Space,
    /// An operation on the events or the memories a space holds.
    Contents,
}

/// One refused request: the operation, the body it carries, and the plane that answers it.
struct Row {
    case: &'static str,
    operation: &'static str,
    plane: Plane,
    body: Value,
}

/// The table: one row per operation that resolves a space, over both conditions the
/// refusal covers — a space that was never created and a space the clock has purged for
/// the space plane, and those plus a space whose collection has not finished provisioning
/// for the contents plane.
///
/// The operation set is this service's whole space-resolving surface as `OPERATIONS.md`
/// lists it, minus the ones still scaffolded; `absent` is an id no space holds, `purged`
/// one whose space was deleted, and `creating` one whose space is still `CREATING`.
fn rows(absent: &str, purged: &str, creating: &str, event_id: &str, memory_id: &str) -> Vec<Row> {
    vec![
        Row {
            case: "GetSpace, never created",
            operation: "GetSpace",
            plane: Plane::Space,
            body: json!({"spaceId": absent}),
        },
        Row {
            case: "GetSpace, deleted",
            operation: "GetSpace",
            plane: Plane::Space,
            body: json!({"spaceId": purged}),
        },
        Row {
            case: "UpdateSpace, deleted",
            operation: "UpdateSpace",
            plane: Plane::Space,
            body: json!({"spaceId": purged, "eventExpiryDays": 30}),
        },
        Row {
            case: "UpdateSpace, never created",
            operation: "UpdateSpace",
            plane: Plane::Space,
            body: json!({"spaceId": absent, "memoryExpiryDays": 7}),
        },
        Row {
            case: "DeleteSpace, deleted",
            operation: "DeleteSpace",
            plane: Plane::Space,
            body: json!({"spaceId": purged}),
        },
        Row {
            case: "DeleteSpace, never created",
            operation: "DeleteSpace",
            plane: Plane::Space,
            body: json!({"spaceId": absent}),
        },
        Row {
            case: "GetEvent, deleted space",
            operation: "GetEvent",
            plane: Plane::Contents,
            body: json!({"spaceId": purged, "eventId": event_id}),
        },
        Row {
            case: "GetEvent, space still provisioning",
            operation: "GetEvent",
            plane: Plane::Contents,
            body: json!({"spaceId": creating, "eventId": event_id}),
        },
        Row {
            case: "CreateEvent, deleted space",
            operation: "CreateEvent",
            plane: Plane::Contents,
            body: json!({
                "spaceId": purged,
                "actorId": "actor-1",
                "payload": {"structuredData": {"source": {"json": {"note": "n"}}}},
            }),
        },
        Row {
            case: "ListEvents, deleted space",
            operation: "ListEvents",
            plane: Plane::Contents,
            body: json!({"spaceId": purged, "actorId": "actor-1", "sessionId": "session-1"}),
        },
        Row {
            case: "ListEvents, space still provisioning",
            operation: "ListEvents",
            plane: Plane::Contents,
            body: json!({"spaceId": creating, "actorId": "actor-1", "sessionId": "session-1"}),
        },
        Row {
            case: "DeleteEvent, deleted space",
            operation: "DeleteEvent",
            plane: Plane::Contents,
            body: json!({"spaceId": purged, "eventId": event_id}),
        },
        Row {
            case: "SearchEvents, deleted space",
            operation: "SearchEvents",
            plane: Plane::Contents,
            body: json!({"spaceId": purged, "actorId": "actor-1", "query": {"match_all": {}}}),
        },
        Row {
            case: "SearchEvents, space still provisioning",
            operation: "SearchEvents",
            plane: Plane::Contents,
            body: json!({"spaceId": creating, "actorId": "actor-1", "query": {"match_all": {}}}),
        },
        Row {
            case: "GetMemory, deleted space",
            operation: "GetMemory",
            plane: Plane::Contents,
            body: json!({"spaceId": purged, "memoryId": memory_id}),
        },
        Row {
            case: "GetMemory, space still provisioning",
            operation: "GetMemory",
            plane: Plane::Contents,
            body: json!({"spaceId": creating, "memoryId": memory_id}),
        },
        Row {
            case: "CreateMemory, deleted space",
            operation: "CreateMemory",
            plane: Plane::Contents,
            body: json!({
                "spaceId": purged,
                "name": "semantic",
                "content": "the caller prefers aisle seats",
                "actorId": "actor-1",
            }),
        },
        Row {
            case: "DeleteMemory, deleted space",
            operation: "DeleteMemory",
            plane: Plane::Contents,
            body: json!({"spaceId": purged, "memoryId": memory_id}),
        },
    ]
}

/// Every operation that resolves a space words the refusal of its own plane: the space
/// plane names the id it was given, the contents plane names nothing at all.
#[tokio::test]
async fn a_space_that_cannot_be_resolved_is_refused_by_the_plane_that_answered() {
    let emulator = Emulator::new();

    // A space that lived and was then deleted: created, settled, given an event, deleted,
    // and then purged by the clock.
    let purged = emulator
        .create_space("setup", json!({"name": "deleted space"}))
        .await;
    emulator.bring_pending_due();
    emulator.poll_until_status("setup", &purged, "ACTIVE").await;
    let created_event = emulator
        .call(
            "CreateEvent",
            json!({
                "spaceId": purged,
                "actorId": "actor-1",
                "sessionId": "session-1",
                "payload": {"structuredData": {"source": {"json": {"note": "n"}}}},
            }),
        )
        .await;
    assert_eq!(
        created_event.status, 200,
        "setup: expected CreateEvent to answer HTTP 200, got {} with body {}",
        created_event.status, created_event.body
    );
    let event_id = created_event.body["event"]["eventId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let deleted = emulator
        .call("DeleteSpace", json!({"spaceId": purged}))
        .await;
    assert_eq!(
        deleted.status, 200,
        "setup: expected DeleteSpace to answer HTTP 200, got {} with body {}",
        deleted.status, deleted.body
    );
    emulator.bring_pending_due();
    // The purge is what the clock owes the delete; the next read is what materialises it.
    emulator.get_space(&purged).await;

    // A space that exists but has not finished provisioning: nothing brings its move due.
    let creating = emulator
        .create_space("setup", json!({"name": "provisioning space"}))
        .await;
    let creating_read = emulator.get_space(&creating).await;
    assert_eq!(
        creating_read.body["status"].as_str(),
        Some("CREATING"),
        "setup: a space nothing has settled must still report CREATING, got body {}",
        creating_read.body
    );

    // A memory id of this service's own form that no space holds.
    let memory_id = "mem-000000000001";

    for row in rows(ABSENT_SPACE_ID, &purged, &creating, &event_id, memory_id) {
        let answered = emulator.call(row.operation, row.body.clone()).await;
        let space_id = row.body["spaceId"].as_str().unwrap_or_default().to_string();
        match row.plane {
            Plane::Space => {
                answered.assert_not_found(row.case, &format!("Space not found: {space_id}"));
                assert_eq!(
                    answered.body["resourceId"].as_str(),
                    Some(space_id.as_str()),
                    "case {:?}: the space plane names the id it was given, got body {}",
                    row.case,
                    answered.body
                );
            }
            Plane::Contents => {
                answered.assert_not_found(row.case, CONTENTS_NOT_FOUND);
                assert!(
                    !answered.message().contains(&space_id),
                    "case {:?}: the contents plane must not disclose the spaceId, got {:?}",
                    row.case,
                    answered.message()
                );
                assert!(
                    answered.body.get("resourceId").is_none_or(Value::is_null),
                    "case {:?}: the contents plane withholds the id it was asked about, \
                     got body {}",
                    row.case,
                    answered.body
                );
            }
        }
    }
}

/// The create requests the readability rule is checked over: one row per kind of input
/// `CreateSpace` takes beside the required name — nothing, tags, an idempotency token,
/// both, and the whole configuration surface.
fn create_requests() -> Vec<(&'static str, Value)> {
    vec![
        ("name only", json!({"name": "plain space"})),
        (
            "tags",
            json!({"name": "tagged space", "tags": [{"key": "team", "value": "agents"}]}),
        ),
        (
            "client token",
            json!({"name": "token space", "clientToken": "cfb0a3e4-token"}),
        ),
        (
            "tags and client token",
            json!({
                "name": "tagged token space",
                "tags": [{"key": "team", "value": "agents"}, {"key": "env", "value": "test"}],
                "clientToken": "0f2b7c91-token",
            }),
        ),
        (
            "whole configuration",
            json!({
                "name": "configured space",
                "memoryStrategies": [{"type": "SEMANTIC"}, {"type": "SUMMARY", "name": "weekly"}],
                "eventExpiryDays": 30,
                "memoryExpiryDays": 180,
                "extractionModelId": "anthropic.claude-haiku-5-5",
                "tags": [{"key": "team", "value": "agents"}],
                "clientToken": "4d1e6a77-token",
            }),
        ),
    ]
}

/// A space `CreateSpace` has minted is readable from the moment the create answers: the
/// first `GetSpace` reports it as `CREATING`, a later one as `ACTIVE`, and no read of a
/// space that was created and not deleted is ever refused as absent.
///
/// Every row is created against ONE store, so the rule is also checked for the second and
/// later spaces an account holds, not only the first id this service mints.
#[tokio::test]
async fn a_created_space_is_readable_as_soon_as_its_create_answers() {
    let emulator = Emulator::new();

    let mut minted: Vec<(&'static str, String)> = Vec::new();
    for (case, request) in create_requests() {
        let space_id = emulator.create_space(case, request).await;
        assert!(
            is_space_id(&space_id),
            "case {case:?}: CreateSpace must answer an id of the modelled form \
             ^sp-[a-f0-9]{{12}}$, got {space_id:?}"
        );

        // The very next read sees the space, in the transient status the create reports.
        let read = emulator.get_space(&space_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: GetSpace of a just-created space must answer HTTP 200, \
             got {} with body {}",
            read.status, read.body
        );
        assert_eq!(
            read.body["status"].as_str(),
            Some("CREATING"),
            "case {case:?}: the first read of a just-created space reports CREATING, \
             got body {}",
            read.body
        );
        assert_eq!(
            read.body["spaceId"].as_str(),
            Some(space_id.as_str()),
            "case {case:?}: GetSpace must answer for the id it was given, got body {}",
            read.body
        );
        minted.push((case, space_id));
    }

    // Every space the account holds settles on its own, and each is still readable once it
    // has: the store keeps every record it minted, not only the newest.
    for (case, space_id) in &minted {
        emulator.poll_until_status(case, space_id, "ACTIVE").await;
        let read = emulator.get_space(space_id).await;
        assert_eq!(
            read.status, 200,
            "case {case:?}: an ACTIVE space stays readable, got HTTP {} with body {}",
            read.status, read.body
        );
    }
}

/// Whether `candidate` satisfies `SpaceId`'s modelled `^sp-[a-f0-9]{12}$`.
fn is_space_id(candidate: &str) -> bool {
    let Some(hex) = candidate.strip_prefix("sp-") else {
        return false;
    };
    hex.len() == 12
        && hex
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
}
