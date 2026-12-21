// SPDX-License-Identifier: CC0-1.0

//! `DeleteEvent`: the event a caller removes from a space, and what the space serves
//! afterwards.
//!
//! Every case drives the service through the same `MultiServiceRouter` the emulator
//! mounts, so each request takes the production walk (deserialize → validate → handle →
//! serialize) over the awsJson1_0 wire. Nothing here waits on the clock: the `CREATING`
//! -> `ACTIVE` move the store owes is brought due through the store itself, which is
//! exactly what the clock reaching the stored due instant does.
//!
//! The rule under test: a delete that reaches the stored event removes that one record
//! and answers its id, so no later read of the space serves it and a second delete of it
//! is refused; a delete whose optional `actorId`/`sessionId` scope does not match the
//! stored event, or that names an event or a space the store does not serve, is refused
//! with `ResourceNotFoundException` and changes nothing. Each table row below is one
//! input that rule covers; the recorded cases are the mismatched-actor rows.

use std::sync::Arc;
use std::time::SystemTime;

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::scaffolded::wire_http_status;
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The actor that owns the event each case deletes.
const ACTOR: &str = "agent-a";

/// Another actor of the same space. A delete scoped to this one must never reach
/// [`ACTOR`]'s event.
const OTHER_ACTOR: &str = "agent-b";

/// The session the event each case deletes belongs to.
const SESSION: &str = "session-one";

/// Another session of the same space.
const OTHER_SESSION: &str = "session-two";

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

    /// Bring the space status move the clock owes due, the way the passage of time would:
    /// the due instant lives on the record, so moving it into the past is exactly what the
    /// clock reaching it does.
    fn bring_pending_due(&self) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            if let Some(pending) = space.pending.as_mut() {
                pending.due = SystemTime::UNIX_EPOCH;
            }
        }
    }

    /// Put the space into `status` without waiting, so a delete against a space that is
    /// not ready can be observed.
    fn force_status(&self, space_id: &str, status: osm_state::SpaceStatus) {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let mut store = state.lock();
        if let Some(space) = store.spaces.get_mut(space_id) {
            space.status = status;
            space.pending = None;
        }
    }

    /// How many events the store holds for a space, which is what a refused delete must
    /// leave untouched.
    fn stored_event_count(&self, space_id: &str) -> usize {
        let state = osm_state::service_state(&*self.engine).expect("the service state");
        let store = state.lock();
        store
            .spaces
            .get(space_id)
            .map(|space| space.events.len())
            .unwrap_or_default()
    }

    /// A fresh `ACTIVE` space named for the case.
    async fn active_space(&self, case: &str, request: Value) -> String {
        let created = self.call("CreateSpace", request).await;
        let space_id = created.ok(case)["spaceId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        self.bring_pending_due();
        space_id
    }

    /// Store one event of `actor_id`/`session_id` carrying `text`, and answer its id.
    async fn create_event(
        &self,
        case: &str,
        space_id: &str,
        actor_id: &str,
        session_id: &str,
        text: &str,
    ) -> String {
        let created = self
            .call(
                "CreateEvent",
                json!({
                    "spaceId": space_id,
                    "actorId": actor_id,
                    "sessionId": session_id,
                    "payload": conversational_payload(text),
                }),
            )
            .await;
        created.ok(case)["event"]["eventId"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    async fn delete_event(&self, request: Value) -> Call {
        self.call("DeleteEvent", request).await
    }

    async fn get_event(&self, space_id: &str, event_id: &str) -> Call {
        self.call("GetEvent", json!({"spaceId": space_id, "eventId": event_id}))
            .await
    }

    /// The ids `SearchEvents` serves for `actor_id`, which is where "the event stops
    /// appearing in SearchEvents results" is observed.
    async fn searchable_ids(&self, case: &str, space_id: &str, actor_id: &str) -> Vec<String> {
        let found = self
            .call(
                "SearchEvents",
                json!({
                    "spaceId": space_id,
                    "actorId": actor_id,
                    "query": {"match_all": {}},
                    "maxResults": 100,
                }),
            )
            .await;
        let mut ids: Vec<String> = found.ok(case)["events"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: events must be a list, got {}", found.body))
            .iter()
            .map(|hit| hit["eventId"].as_str().unwrap_or_default().to_string())
            .collect();
        ids.sort();
        ids.dedup();
        ids
    }

    /// The ids `ListEvents` serves for one actor and session.
    async fn listed_ids(
        &self,
        case: &str,
        space_id: &str,
        actor_id: &str,
        session_id: &str,
    ) -> Vec<String> {
        let listed = self
            .call(
                "ListEvents",
                json!({
                    "spaceId": space_id,
                    "actorId": actor_id,
                    "sessionId": session_id,
                    "maxResults": 100,
                }),
            )
            .await;
        listed.ok(case)["events"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: events must be a list, got {}", listed.body))
            .iter()
            .map(|summary| summary["eventId"].as_str().unwrap_or_default().to_string())
            .collect()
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

    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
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

/// `message` with the space and event ids it carries replaced by placeholders, so two
/// refusals about different ids can be compared template to template.
fn masked(message: &str, space_id: &str, event_id: &str) -> String {
    message
        .replace(space_id, "<spaceId>")
        .replace(event_id, "<eventId>")
}

/// A space name for `case` that satisfies `SpaceName`'s modelled pattern
/// `^[a-zA-Z][a-zA-Z0-9 _-]*$`: every other character of the case label is dropped.
fn space_name(case: &str) -> String {
    let tail: String = case
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-'))
        .collect();
    format!("space for {tail}")
}

/// A `conversational` payload carrying one turn of `text`.
fn conversational_payload(text: &str) -> Value {
    json!({"conversational": {"unified": {"source": {"object": {
        "messages": [{"role": "USER", "content": {"text": text}}]
    }}}}})
}

/// The optional scope members a delete may carry, as the table rows name them.
#[derive(Clone, Copy)]
struct Scope {
    actor_id: Option<&'static str>,
    session_id: Option<&'static str>,
}

impl Scope {
    fn request(self, space_id: &str, event_id: &str) -> Value {
        let mut request = json!({"spaceId": space_id, "eventId": event_id});
        if let Some(actor_id) = self.actor_id {
            request["actorId"] = json!(actor_id);
        }
        if let Some(session_id) = self.session_id {
            request["sessionId"] = json!(session_id);
        }
        request
    }
}

/// One row of the scope table: the members the delete carries, and whether they reach the
/// stored event.
struct ScopeRow {
    case: &'static str,
    scope: Scope,
    reaches: bool,
}

/// A delete reaches the stored event only when every scope member it carries matches that
/// event; otherwise it is refused as if the event did not exist, and the event stays.
///
/// The rows differ along what the rule generalises over: which of the two optional members
/// the request carries (neither, each alone, both) and, for each, whether the value
/// matches the stored event. A reached event leaves the store, so neither `GetEvent`,
/// `ListEvents` nor `SearchEvents` serves it and a second delete of it is refused; a
/// refused delete leaves every one of them answering exactly as before.
#[tokio::test]
async fn delete_event_reaches_only_the_event_its_scope_names() {
    let rows = [
        ScopeRow {
            case: "no scope",
            scope: Scope {
                actor_id: None,
                session_id: None,
            },
            reaches: true,
        },
        ScopeRow {
            case: "matching actor",
            scope: Scope {
                actor_id: Some(ACTOR),
                session_id: None,
            },
            reaches: true,
        },
        ScopeRow {
            case: "matching session",
            scope: Scope {
                actor_id: None,
                session_id: Some(SESSION),
            },
            reaches: true,
        },
        ScopeRow {
            case: "matching actor and session",
            scope: Scope {
                actor_id: Some(ACTOR),
                session_id: Some(SESSION),
            },
            reaches: true,
        },
        ScopeRow {
            case: "another actor",
            scope: Scope {
                actor_id: Some(OTHER_ACTOR),
                session_id: None,
            },
            reaches: false,
        },
        ScopeRow {
            case: "another session",
            scope: Scope {
                actor_id: None,
                session_id: Some(OTHER_SESSION),
            },
            reaches: false,
        },
        ScopeRow {
            case: "matching actor, another session",
            scope: Scope {
                actor_id: Some(ACTOR),
                session_id: Some(OTHER_SESSION),
            },
            reaches: false,
        },
        ScopeRow {
            case: "another actor, matching session",
            scope: Scope {
                actor_id: Some(OTHER_ACTOR),
                session_id: Some(SESSION),
            },
            reaches: false,
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = Emulator::new();
        let space_id = emulator
            .active_space(case, json!({"name": space_name(case)}))
            .await;
        let event_id = emulator
            .create_event(
                case,
                &space_id,
                ACTOR,
                SESSION,
                "the customer asked for a refund on the March invoice",
            )
            .await;
        // A second event of the SAME actor and session, so every assertion below is about
        // the one record the delete names rather than about an emptied space.
        let kept_id = emulator
            .create_event(
                case,
                &space_id,
                ACTOR,
                SESSION,
                "the customer confirmed the new delivery address",
            )
            .await;

        let deleted = emulator
            .delete_event(row.scope.request(&space_id, &event_id))
            .await;

        if row.reaches {
            assert_eq!(
                deleted.ok(case)["eventId"],
                json!(event_id),
                "case {case:?}: DeleteEvent must answer the id of the event it removed, \
                 got {}",
                deleted.body
            );
            assert_eq!(
                emulator.stored_event_count(&space_id),
                1,
                "case {case:?}: exactly the named event must leave the store"
            );
            emulator
                .get_event(&space_id, &event_id)
                .await
                .assert_error(case, wire_http_status(404), "ResourceNotFoundException");
            assert_eq!(
                emulator.listed_ids(case, &space_id, ACTOR, SESSION).await,
                vec![kept_id.clone()],
                "case {case:?}: ListEvents must stop serving the deleted event"
            );
            assert_eq!(
                emulator.searchable_ids(case, &space_id, ACTOR).await,
                vec![kept_id.clone()],
                "case {case:?}: the deleted event must stop appearing in SearchEvents \
                 results"
            );
            // "Deletion can't be undone": the record is gone, so the next delete of it is
            // a delete of an event that doesn't exist.
            let again = emulator
                .delete_event(row.scope.request(&space_id, &event_id))
                .await;
            again.assert_error(case, wire_http_status(404), "ResourceNotFoundException");
        } else {
            deleted.assert_error(case, wire_http_status(404), "ResourceNotFoundException");
            assert_eq!(
                deleted.message(),
                format!("Event not found: spaceId={space_id}, eventId={event_id}"),
                "case {case:?}: a scope that misses the event is answered as if the event \
                 did not exist, got {}",
                deleted.body
            );
            assert_eq!(
                deleted.body["resourceType"],
                json!("Event"),
                "case {case:?}: the refusal must name the resource it is about, got {}",
                deleted.body
            );
            assert_eq!(
                deleted.body["resourceId"],
                json!(event_id),
                "case {case:?}: the refusal must name the event asked for, got {}",
                deleted.body
            );
            assert_eq!(
                emulator.stored_event_count(&space_id),
                2,
                "case {case:?}: a refused delete must leave the store untouched"
            );
            // "as if the event did not exist": the refusal must be the one an event this
            // space never held earns, down to its template.
            let never = "ev-ffffffffffff";
            let absent = emulator
                .delete_event(json!({"spaceId": space_id, "eventId": never}))
                .await;
            absent.assert_error(case, wire_http_status(404), "ResourceNotFoundException");
            assert_eq!(
                masked(&deleted.message(), &space_id, &event_id),
                masked(&absent.message(), &space_id, never),
                "case {case:?}: a scope that misses the event must be answered exactly as \
                 an event that was never stored, got {:?} against {:?}",
                deleted.message(),
                absent.message()
            );
            let read = emulator.get_event(&space_id, &event_id).await;
            assert_eq!(
                read.ok(case)["event"]["eventId"],
                json!(event_id),
                "case {case:?}: a refused delete must leave the event readable, got {}",
                read.body
            );
            let mut both = vec![event_id.clone(), kept_id.clone()];
            both.sort();
            assert_eq!(
                emulator.searchable_ids(case, &space_id, ACTOR).await,
                both,
                "case {case:?}: a refused delete must leave the event searchable"
            );
        }
    }
}

/// One row of the unreachable-target table: a delete the store serves no record for.
struct MissingRow {
    case: &'static str,
    /// What the row deletes, given the space it was prepared in and the event stored in
    /// it.
    request: fn(&str, &str) -> Value,
    /// The status the space is forced into before the delete, if any.
    status: Option<osm_state::SpaceStatus>,
    resource_type: &'static str,
}

/// A delete that names an event or a space this store does not serve is refused with
/// `ResourceNotFoundException`, and the space keeps every event it held.
///
/// The rows differ in WHICH part of the target is missing: the event id, the space id, and
/// a space whose status serves no events at all — `CREATING`, because "the operation
/// returns before provisioning finishes", and `DELETING`, because "after you delete the
/// space, you can't retrieve its events".
#[tokio::test]
async fn delete_event_refuses_a_target_the_store_does_not_serve() {
    let rows = [
        MissingRow {
            case: "unknown event",
            request: |space_id, _| json!({"spaceId": space_id, "eventId": "ev-ffffffffffff"}),
            status: None,
            resource_type: "Event",
        },
        MissingRow {
            case: "unknown space",
            request: |_, event_id| {
                json!({"spaceId": "sp-ffffffffffff", "eventId": event_id})
            },
            status: None,
            resource_type: "space",
        },
        MissingRow {
            case: "space still creating",
            request: |space_id, event_id| json!({"spaceId": space_id, "eventId": event_id}),
            status: Some(osm_state::SpaceStatus::Creating),
            resource_type: "space",
        },
        MissingRow {
            case: "space being deleted",
            request: |space_id, event_id| json!({"spaceId": space_id, "eventId": event_id}),
            status: Some(osm_state::SpaceStatus::Deleting),
            resource_type: "space",
        },
    ];

    for row in rows {
        let case = row.case;
        let emulator = Emulator::new();
        let space_id = emulator
            .active_space(case, json!({"name": space_name(case)}))
            .await;
        let event_id = emulator
            .create_event(case, &space_id, ACTOR, SESSION, "the invoice was reissued")
            .await;
        if let Some(status) = row.status {
            emulator.force_status(&space_id, status);
        }

        let refused = emulator.delete_event((row.request)(&space_id, &event_id)).await;
        refused.assert_error(case, wire_http_status(404), "ResourceNotFoundException");
        assert_eq!(
            refused.body["resourceType"],
            json!(row.resource_type),
            "case {case:?}: the refusal must name the resource it is about, got {}",
            refused.body
        );
        assert_eq!(
            emulator.stored_event_count(&space_id),
            1,
            "case {case:?}: a refused delete must leave the store untouched"
        );
    }
}

/// Deleting an event leaves the memories of its space alone: "Deleting an event doesn't
/// delete the memories derived from it, because a memory can combine content from several
/// events."
#[tokio::test]
async fn delete_event_leaves_the_spaces_memories_alone() {
    let case = "memories survive";
    let emulator = Emulator::new();
    let space_id = emulator
        .active_space(
            case,
            json!({
                "name": space_name(case),
                "memoryStrategies": [{"type": "SEMANTIC", "name": "facts"}],
            }),
        )
        .await;
    let event_id = emulator
        .create_event(
            case,
            &space_id,
            ACTOR,
            SESSION,
            "the customer renews the lease every March",
        )
        .await;

    let written = emulator
        .call(
            "CreateMemory",
            json!({
                "spaceId": space_id,
                "name": "facts",
                "actorId": ACTOR,
                "sessionId": SESSION,
                "content": "The customer renews the lease every March.",
            }),
        )
        .await;
    let memory_id = written.ok(case)["memory"]["memoryId"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    // A memory is readable only once its indexing is due; the due instant lives on the
    // record, so bringing it into the past is what the clock reaching it does.
    {
        let state = osm_state::service_state(&*emulator.engine).expect("the service state");
        let mut store = state.lock();
        for space in store.spaces.values_mut() {
            for memory in space.memories.values_mut() {
                memory.pending_index = Some(SystemTime::UNIX_EPOCH);
            }
        }
    }

    let deleted = emulator
        .delete_event(json!({"spaceId": space_id, "eventId": event_id}))
        .await;
    assert_eq!(
        deleted.ok(case)["eventId"],
        json!(event_id),
        "case {case:?}: DeleteEvent must answer the id of the event it removed, got {}",
        deleted.body
    );

    let read = emulator
        .call(
            "GetMemory",
            json!({"spaceId": space_id, "memoryId": memory_id}),
        )
        .await;
    assert_eq!(
        read.ok(case)["memory"]["memoryId"],
        json!(memory_id),
        "case {case:?}: a memory of the space must survive the delete of an event, got {}",
        read.body
    );
}
