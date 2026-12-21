// SPDX-License-Identifier: CC0-1.0

//! The HTTP status this service puts on a refusal, and the sentence a duplicate space
//! name is refused with.
//!
//! Two rules are pinned here, each over the whole class it holds for:
//!
//! * This service speaks `awsJson1_0`, a protocol that binds nothing of an operation to
//!   the transport, and it reports a modelled error's FAULT rather than the per-shape code
//!   the `@httpError` trait names: every modelled CLIENT error is answered HTTP 400, with
//!   the body's `__type` as the only thing that tells one from another, and a SERVER error
//!   keeps its 5xx so a client's retry classifier still sees a server fault.
//! * A create whose space name is already in use in the account is refused with
//!   `ConflictException` worded `A Space named '<name>' already exists in this account` —
//!   fixed text with the name taken from the request and quoted, naming no Region and
//!   ending in no period.
//!
//! Every case drives the service through the same `MultiServiceRouter` the emulator
//! mounts, so each request takes the production walk (deserialize → validate → handle →
//! serialize) over the awsJson1_0 wire. The expected statuses below are written as
//! literals rather than computed, so a fold with a different boundary fails here.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_opensearchmemory_opensearchmemory::ops::get_space::{
    GetSpaceError, GetSpaceErrorModeled,
};
use service_com_amazonaws_opensearchmemory_opensearchmemory::ops::types::{
    InternalServerException, ResourceNotFoundException,
};
use service_com_amazonaws_opensearchmemory_opensearchmemory::state as osm_state;
use service_com_amazonaws_opensearchmemory_opensearchmemory::EmulatedService;
use smithy_server_runtime::{MultiServiceRouter, OperationError};

/// The region every request below is signed for.
const REGION: &str = "us-west-2";

/// The status every modelled CLIENT fault of this service goes on the wire as.
const CLIENT_FAULT_STATUS: u16 = 400;

/// A `spaceId` of the modelled form `^sp-[a-f0-9]{12}$` that no space in the store holds.
const ABSENT_SPACE_ID: &str = "sp-00000000beef";

/// One emulator with the OpenSearch Memory service mounted on a shared engine.
struct Emulator {
    router: MultiServiceRouter,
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
        router.register_service(EmulatedService::new(engine));
        Self { router }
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
}

/// One refused request: what it asks for, the status the error shape's own `@httpError`
/// declares, and the error class the body must name.
struct Row {
    case: &'static str,
    operation: &'static str,
    body: Value,
    /// The `@httpError` the shape carries in this service's model, which is what the wire
    /// status must NOT be when the two differ.
    modeled_status: u16,
    code: &'static str,
}

/// The table: one row per modelled client error this service answers, over several ways of
/// reaching each, so the rule is checked per FAULT rather than per operation.
///
/// The modelled statuses are the shapes' own
/// (`smithy_query(query="shape", shape="ConflictException,ResourceNotFoundException,ValidationException")`):
/// `ResourceNotFoundException` is `@httpError(404)`, `ConflictException` `@httpError(409)`
/// and `ValidationException` `@httpError(400)`.
fn rows(space_id: &str, space_name: &str, provisioning_id: &str, token: &str) -> Vec<Row> {
    vec![
        Row {
            case: "GetSpace on an id nothing minted",
            operation: "GetSpace",
            body: json!({"spaceId": ABSENT_SPACE_ID}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "DeleteSpace on an id nothing minted",
            operation: "DeleteSpace",
            body: json!({"spaceId": ABSENT_SPACE_ID}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "GetEvent in a space nothing minted",
            operation: "GetEvent",
            body: json!({"spaceId": ABSENT_SPACE_ID, "eventId": "ev-000000000001"}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "GetEvent for an eventId the space never issued",
            operation: "GetEvent",
            body: json!({"spaceId": space_id, "eventId": "ev-ffffffffffff"}),
            modeled_status: 404,
            code: "ResourceNotFoundException",
        },
        Row {
            case: "CreateSpace reusing a name the account already holds",
            operation: "CreateSpace",
            body: json!({"name": space_name}),
            modeled_status: 409,
            code: "ConflictException",
        },
        Row {
            case: "DeleteSpace while the space is still provisioning",
            operation: "DeleteSpace",
            body: json!({"spaceId": provisioning_id}),
            modeled_status: 409,
            code: "ConflictException",
        },
        Row {
            case: "UpdateSpace while the space is still provisioning",
            operation: "UpdateSpace",
            body: json!({"spaceId": provisioning_id, "eventExpiryDays": 30}),
            modeled_status: 409,
            code: "ConflictException",
        },
        Row {
            case: "CreateSpace reusing a client token with other parameters",
            operation: "CreateSpace",
            body: json!({"name": "another name", "clientToken": token}),
            modeled_status: 409,
            code: "ConflictException",
        },
        Row {
            case: "CreateSpace naming an extraction model the doc does not list",
            operation: "CreateSpace",
            body: json!({"name": "badmodel", "extractionModelId": "gpt-not-bedrock"}),
            modeled_status: 400,
            code: "ValidationException",
        },
        Row {
            case: "GetSpace with a spaceId outside the modelled pattern",
            operation: "GetSpace",
            body: json!({"spaceId": "not-a-space-id"}),
            modeled_status: 400,
            code: "ValidationException",
        },
    ]
}

/// Every modelled client error this service answers goes on the wire as HTTP 400, whatever
/// `@httpError` its own shape declares, with the class carried in the body's `__type`.
#[tokio::test]
async fn every_client_fault_is_answered_with_one_status_and_its_own_error_class() {
    let emulator = Emulator::new();

    let space_name = "settled space";
    let token = "4f1c2d90-token";
    let space_id = emulator
        .create_space(
            "setup",
            json!({"name": space_name, "clientToken": token, "eventExpiryDays": 7}),
        )
        .await;
    // A space whose `CREATING` move is deliberately never brought due, so the rows that
    // need a busy space observe the transient status the span exists for.
    let provisioning_id = emulator
        .create_space("setup", json!({"name": "provisioning space"}))
        .await;

    for row in rows(&space_id, space_name, &provisioning_id, token) {
        let answered = emulator.call(row.operation, row.body.clone()).await;
        assert_eq!(
            (answered.status, answered.code().as_str()),
            (CLIENT_FAULT_STATUS, row.code),
            "case {:?}: expected HTTP {CLIENT_FAULT_STATUS} {}, got {} with body {}",
            row.case,
            row.code,
            answered.status,
            answered.body
        );
        // Where the shape declares a status of its own, that status is what must NOT reach
        // the wire — the assertion above would also hold for a front end that simply
        // forwarded it.
        if row.modeled_status != CLIENT_FAULT_STATUS {
            assert_ne!(
                answered.status, row.modeled_status,
                "case {:?}: the per-shape @httpError({}) must not reach the wire, got {}",
                row.case, row.modeled_status, answered.status
            );
        }
    }
}

/// The store is bounded, and the quota refusal — a `@httpError(402)` shape — folds the
/// same way.
#[tokio::test]
async fn the_quota_refusal_is_answered_with_the_same_status() {
    let emulator = Emulator::new();
    for ordinal in 0..osm_state::MAX_SPACES {
        emulator
            .create_space("quota setup", json!({"name": format!("quota{ordinal}")}))
            .await;
    }

    let refused = emulator
        .call("CreateSpace", json!({"name": "one too many"}))
        .await;
    assert_eq!(
        (refused.status, refused.code().as_str()),
        (CLIENT_FAULT_STATUS, "ServiceQuotaExceededException"),
        "case {:?}: expected HTTP {CLIENT_FAULT_STATUS} ServiceQuotaExceededException, got {} \
         with body {}",
        "past the space quota",
        refused.status,
        refused.body
    );
}

/// A SERVER fault keeps the 5xx its shape declares: the fold is about the client class
/// only, so a client's retry classifier still sees a server fault as retryable.
#[test]
fn a_server_fault_keeps_its_own_status() {
    let server: GetSpaceError = GetSpaceErrorModeled::InternalServerException(
        osm_state::store_unreachable("GetSpace"),
    )
    .into();
    assert_eq!(
        server.http_status(),
        500,
        "case {:?}: a modelled server fault keeps its 5xx, got {}",
        "InternalServerException",
        server.http_status()
    );

    let client: GetSpaceError =
        GetSpaceErrorModeled::ResourceNotFoundException(osm_state::space_not_found(ABSENT_SPACE_ID))
            .into();
    assert_eq!(
        client.http_status(),
        CLIENT_FAULT_STATUS,
        "case {:?}: a modelled client fault folds onto {CLIENT_FAULT_STATUS}, got {}",
        "ResourceNotFoundException",
        client.http_status()
    );

    // The same channel, built from the shapes directly rather than through the state
    // module's refusal helpers, so the fold is a property of the channel and not of one
    // caller's payload.
    let bare_client: GetSpaceError =
        GetSpaceErrorModeled::ResourceNotFoundException(ResourceNotFoundException {
            message: "Space not found: sp-0000000000aa".to_string(),
            resource_id: None,
            resource_type: None,
        })
        .into();
    let bare_server: GetSpaceError =
        GetSpaceErrorModeled::InternalServerException(InternalServerException {
            message: "the store could not be reached".to_string(),
        })
        .into();
    assert_eq!(
        (bare_client.http_status(), bare_server.http_status()),
        (CLIENT_FAULT_STATUS, 500),
        "case {:?}: expected ({CLIENT_FAULT_STATUS}, 500), got ({}, {})",
        "the channel itself",
        bare_client.http_status(),
        bare_server.http_status()
    );
}

/// The names the duplicate-name rule is checked over: one row per form `SpaceName`'s
/// modelled `^[a-zA-Z][a-zA-Z0-9 _-]*$` with `length 1..128` admits — the shortest name,
/// a name carrying spaces, one carrying both of the other admitted punctuation marks and a
/// digit, a mixed-case name, and a name of the greatest admitted length.
fn duplicate_name_rows() -> Vec<(&'static str, String)> {
    vec![
        ("the shortest admitted name", "A".to_string()),
        ("a name with spaces", "space with spaces".to_string()),
        ("a name with punctuation and a digit", "a_b-c9".to_string()),
        ("a mixed-case name", "MixedCaseSpace".to_string()),
        ("the longest admitted name", format!("n{}", "a".repeat(127))),
    ]
}

/// A second create of a name the account already holds is refused with `ConflictException`
/// and the one sentence this service words that conflict with: the name taken from the
/// request and quoted, and the id of the space that already holds it.
#[tokio::test]
async fn a_name_already_in_use_is_refused_with_the_name_it_was_given() {
    let emulator = Emulator::new();

    for (index, (case, name)) in duplicate_name_rows().into_iter().enumerate() {
        let first_id = emulator.create_space(case, json!({"name": name})).await;

        // A DIFFERENT client token each time, so the retry is a fresh request rather than
        // an idempotent replay of the create that succeeded; half the rows carry none at
        // all, which is the other way a caller sends it.
        let mut retry = json!({"name": name});
        if index % 2 == 0 {
            retry["clientToken"] = json!(format!("retry-token-{index}"));
        }
        let refused = emulator.call("CreateSpace", retry).await;

        assert_eq!(
            (refused.status, refused.code().as_str()),
            (CLIENT_FAULT_STATUS, "ConflictException"),
            "case {case:?}: expected HTTP {CLIENT_FAULT_STATUS} ConflictException, got {} with \
             body {}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.message(),
            format!("A Space named '{name}' already exists in this account"),
            "case {case:?}: the conflict names the submitted name, got {:?}",
            refused.message()
        );
        assert_eq!(
            refused.body["resourceId"].as_str(),
            Some(first_id.as_str()),
            "case {case:?}: the conflict names the space that already holds the name, got \
             body {}",
            refused.body
        );
    }
}
