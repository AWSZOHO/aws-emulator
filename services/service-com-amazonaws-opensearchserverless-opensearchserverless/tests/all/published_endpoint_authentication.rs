// SPDX-License-Identifier: CC0-1.0

//! Who the listener a collection PUBLISHES answers at all: the credential a request has to
//! present to reach that socket, and whether this emulator accepts it.
//!
//! The address a collection publishes is a listener this service owns
//! (`state::collection_plane`, which hands every request to
//! `service::collection_rest::serve_published`), not the emulator's front door — nothing
//! between the socket and the handler verifies a caller there. So the rule under test:
//!
//! * a request to a published endpoint that presents NO SigV4 credential — neither the
//!   `Authorization` header nor the credential a presigned request carries in its query — is
//!   refused before any record of the collection is read, with the status and the fixed
//!   sentence an unauthenticated call to an AWS endpoint carries, and writes nothing;
//! * where the emulator serving the request verifies signatures, credential material it does
//!   not accept is refused on that listener too, with the class its own front door states,
//!   rather than read as the principal its access key id names;
//! * a credential it accepts is served, whichever presentation carried it; what that caller may
//!   then DO is the collection's `network` and `data` policies' question, which the sibling
//!   suites `network_boundary_refusal` and `collection_endpoint_authorization` pin.
//!
//! The rows span the routes the listener serves — the cluster banner, an index create, an index
//! read, a document write, a search, a count and a mapping read — so the refusal is the
//! listener's and not one route's.

use serde_json::{json, Value};
use service_com_amazonaws_opensearchserverless_opensearchserverless::service::collection_rest::serve_published;
use service_com_amazonaws_opensearchserverless_opensearchserverless::state::service_state;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::announced_collection_endpoints::{
    admit_network_access, authority_of, await_active, call_at, data_plane_authorization,
    emulator_served_at, published,
};
use crate::collection_lifecycle::text;

/// The status an unauthenticated call to an AWS endpoint is refused with, and the fixed
/// sentence it carries.
const MISSING_CREDENTIAL_STATUS: u16 = 403;
const MISSING_CREDENTIAL_MESSAGE: &str = "Missing Authentication Token";

/// How AWS words a credential that resolves to nothing, which is the class credential material
/// this emulator never minted earns (`service_common::authentication_refusal`).
const UNRESOLVED_CREDENTIAL_MESSAGE: &str =
    service_common::authentication_refusal::UNRESOLVED_CREDENTIAL_MESSAGE;

/// The host every control-plane call of this suite is addressed to.
const CONTROL_HOST: &str = "aoss.us-east-1.amazonaws.com";

/// The index the rows address.
const INDEX: &str = "authenticated-index";

/// How a presigned request presents its credential: the same SigV4 scope the header carries,
/// in the query string, with its separators percent-encoded — the second presentation this
/// surface reads (`emulator_server::service_from_sigv4_query`).
const PRESIGNED_QUERY: &str =
    "X-Amz-Algorithm=AWS4-HMAC-SHA256&X-Amz-Credential=AKIDPRESIGNED%2F20260101%2Fus-east-1%2Faoss%2Faws4_request";

/// One request this suite dials the published listener with.
struct Dial<'d> {
    method: &'d str,
    path: String,
    body: Option<Value>,
    /// The `Authorization` header it presents, `None` for a request presenting none.
    authorization: Option<String>,
    /// The handle onto the emulator serving the request, `None` for a caller holding none —
    /// the position every row but the verification ones is in.
    served_through: Option<&'d EmbeddedEmulator>,
}

/// A collection of a fresh emulator with its endpoints admitted: the engine its records live
/// in, its id, and the address it published.
struct Published {
    engine: std::sync::Arc<engine::InMemoryEngine>,
    id: String,
    endpoint: String,
}

impl Published {
    /// One OpenSearch REST request on the listener this collection published, answered by the
    /// one function the listener hands every request to.
    fn dial(&self, dial: &Dial<'_>) -> (u16, Value) {
        let state = service_state(&*self.engine).expect("the service store is reachable");
        let mut request = http::Request::builder()
            .method(dial.method)
            .uri(format!("{}{}", self.endpoint, dial.path))
            .header("host", authority_of(&self.endpoint))
            .header("content-type", "application/json");
        if let Some(authorization) = &dial.authorization {
            request = request.header("authorization", authorization);
        }
        let request = request
            .body(
                dial.body
                    .as_ref()
                    .map(|body| body.to_string().into_bytes())
                    .unwrap_or_default(),
            )
            .expect("a well-formed request to a collection endpoint");
        let response = serve_published(
            &*self.engine,
            &state,
            &self.id,
            &request,
            dial.served_through,
        );
        let status = response.status().as_u16();
        let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }

    /// The same request presenting the credential a client of a collection endpoint sends.
    fn signed(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        self.dial(&Dial {
            method,
            path: path.to_string(),
            body,
            authorization: Some(data_plane_authorization()),
            served_through: None,
        })
    }

    /// The same request presenting no credential at all.
    fn unsigned(&self, method: &str, path: &str, body: Option<Value>) -> (u16, Value) {
        self.dial(&Dial {
            method,
            path: path.to_string(),
            body,
            authorization: None,
            served_through: None,
        })
    }
}

/// A collection of a fresh emulator, published and reachable.
async fn published_collection(name: &str) -> Published {
    let (router, engine) = emulator_served_at(None);
    admit_network_access(&router, CONTROL_HOST).await;
    let (status, created) = call_at(
        &router,
        CONTROL_HOST,
        "CreateCollection",
        json!({ "name": name, "encryptionConfig": { "aWSOwnedKey": true } }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case CreateCollection({name}): expected 200, got {status} with {created}"
    );
    let id = text(&created, "createCollectionDetail.id");
    let detail = await_active(&router, CONTROL_HOST, &id).await;
    let endpoint = published(&detail)
        .into_iter()
        .find_map(|(member, value)| (member == "collectionEndpoint").then_some(value))
        .unwrap_or_else(|| panic!("case {name}: the collection publishes a collection endpoint"));
    Published {
        engine,
        id,
        endpoint,
    }
}

/// (case, method, path, body) — one row per route this surface serves, so the rule is the
/// listener's rather than one route's.
fn routes() -> Vec<(&'static str, &'static str, String, Option<Value>)> {
    vec![
        ("the cluster banner", "GET", "/".to_string(), None),
        (
            "an index create",
            "PUT",
            format!("/{INDEX}"),
            Some(json!({ "mappings": { "properties": { "title": { "type": "text" } } } })),
        ),
        ("an index read", "GET", format!("/{INDEX}"), None),
        (
            "a document write",
            "PUT",
            format!("/{INDEX}/_doc/one"),
            Some(json!({ "title": "a document" })),
        ),
        (
            "a search",
            "POST",
            format!("/{INDEX}/_search"),
            Some(json!({ "query": { "match_all": {} } })),
        ),
        ("a count", "GET", format!("/{INDEX}/_count"), None),
        ("a mapping read", "GET", format!("/{INDEX}/_mapping"), None),
    ]
}

/// The listener refuses a request presenting no credential at all, on every route it serves,
/// and serves the same request once a credential is presented.
#[tokio::test]
async fn the_published_listener_refuses_a_request_that_presents_no_credential() {
    let collection = published_collection("unauthenticated-reads").await;

    for (case, method, path, body) in routes() {
        let (status, answer) = collection.unsigned(method, &path, body.clone());
        assert_eq!(
            status, MISSING_CREDENTIAL_STATUS,
            "case {case} ({method} {path}, no credential): expected \
             {MISSING_CREDENTIAL_STATUS}, got {status} with {answer}"
        );
        let message = answer
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            message, MISSING_CREDENTIAL_MESSAGE,
            "case {case} ({method} {path}, no credential): expected \
             {MISSING_CREDENTIAL_MESSAGE:?}, got {answer}"
        );

        // The same request presenting a credential is served: the refusal is about the
        // credential, not about the route.
        let (status, answer) = collection.signed(method, &path, body);
        assert_ne!(
            status, MISSING_CREDENTIAL_STATUS,
            "case {case} ({method} {path}, with a credential): a presented credential must be \
             served, got {status} with {answer}"
        );
    }
}

/// The refused request writes nothing: the index its create addressed is still absent, and it
/// is created once the same call presents a credential.
#[tokio::test]
async fn a_request_refused_for_its_credential_leaves_the_collection_untouched() {
    let collection = published_collection("unauthenticated-writes").await;
    let schema = json!({ "mappings": { "properties": { "title": { "type": "text" } } } });

    let (status, answer) = collection.unsigned("PUT", &format!("/{INDEX}"), Some(schema.clone()));
    assert_eq!(
        status, MISSING_CREDENTIAL_STATUS,
        "case PUT /{INDEX} (no credential): expected {MISSING_CREDENTIAL_STATUS}, got {status} \
         with {answer}"
    );

    let (status, answer) = collection.signed("HEAD", &format!("/{INDEX}"), None);
    assert_eq!(
        status, 404,
        "case HEAD /{INDEX} (after the refused create): a refused request creates nothing, got \
         {status} with {answer}"
    );

    let (status, answer) = collection.signed("PUT", &format!("/{INDEX}"), Some(schema));
    assert_eq!(
        status, 200,
        "case PUT /{INDEX} (with a credential): expected 200, got {status} with {answer}"
    );
    let (status, answer) = collection.signed("HEAD", &format!("/{INDEX}"), None);
    assert_eq!(
        status, 200,
        "case HEAD /{INDEX} (after the accepted create): expected 200, got {status} with {answer}"
    );
}

/// The credential a PRESIGNED request carries in its query string is a presented credential
/// too: the listener serves it, where the same request with neither presentation is refused.
#[tokio::test]
async fn a_presigned_requests_query_credential_is_a_presented_credential() {
    let collection = published_collection("presigned-reads").await;

    let (status, answer) = collection.unsigned("GET", &format!("/?{PRESIGNED_QUERY}"), None);
    assert_eq!(
        status, 200,
        "case GET /?<presigned credential>: expected the query credential to be served, got \
         {status} with {answer}"
    );

    let (status, answer) = collection.unsigned("GET", "/?pretty=true", None);
    assert_eq!(
        status, MISSING_CREDENTIAL_STATUS,
        "case GET /?pretty=true (no credential in either presentation): expected \
         {MISSING_CREDENTIAL_STATUS}, got {status} with {answer}"
    );
}

/// Where the emulator serving the request VERIFIES signatures, credential material it does not
/// accept is refused on this listener rather than read as the principal its access key id
/// names, and the refusal states the class the emulator's own front door states.
#[tokio::test]
async fn a_credential_the_emulator_does_not_accept_is_refused_on_the_listener() {
    let collection = published_collection("verified-credentials").await;
    // A handle onto an emulator that DOES verify signatures, which is what a served emulator
    // is: the rows below are decided by that verification rather than by a check nothing makes.
    let mut verifying = MultiServiceRouter::new();
    verifying.set_request_authentication(true);
    let verifying = EmbeddedEmulator::from_router(verifying);

    // (case, the Authorization header the request presents) — credential material naming a key
    // this emulator never minted, in this service's scope and in another's.
    let rows = [
        (
            "an access key id this emulator never minted",
            "AWS4-HMAC-SHA256 Credential=AKIDNEVERMINTED/20260101/us-east-1/aoss/aws4_request, \
             SignedHeaders=host, Signature=0",
        ),
        (
            "a credential scoped to another service",
            "AWS4-HMAC-SHA256 Credential=AKIDNEVERMINTED/20260101/us-east-1/s3/aws4_request, \
             SignedHeaders=host, Signature=0",
        ),
    ];
    for (case, authorization) in rows {
        let (status, answer) = collection.dial(&Dial {
            method: "PUT",
            path: format!("/{INDEX}"),
            body: Some(json!({ "mappings": { "properties": {} } })),
            authorization: Some(authorization.to_string()),
            served_through: Some(&verifying),
        });
        assert_eq!(
            status, MISSING_CREDENTIAL_STATUS,
            "case {case} (verified): expected {MISSING_CREDENTIAL_STATUS}, got {status} with \
             {answer}"
        );
        let message = answer
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert_eq!(
            message, UNRESOLVED_CREDENTIAL_MESSAGE,
            "case {case} (verified): expected the unknown-credential sentence, got {answer}"
        );
    }

    // And nothing the refused requests named reached the store.
    let (status, answer) = collection.signed("HEAD", &format!("/{INDEX}"), None);
    assert_eq!(
        status, 404,
        "case HEAD /{INDEX} (after the refused creates): a refused credential creates nothing, \
         got {status} with {answer}"
    );
}
