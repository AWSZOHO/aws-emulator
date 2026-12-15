// SPDX-License-Identifier: CC0-1.0

//! Which SigV4 credential SCOPE reaches the address a collection PUBLISHES, and in which
//! words that address refuses one that names another signing service.
//!
//! A client of a `collectionEndpoint` signs its OpenSearch REST requests with this service's
//! own signing name, and a credential minted for one service is no credential for another: the
//! signing name is part of the scope the signature is computed over. So the rule under test,
//! over a request that is SIGNED for real — the sibling suite
//! `collection_endpoint_authorization` pins the same rule at the front door, where no signature
//! is checked:
//!
//! * a request whose credential scope names this endpoint's own signing name is served, and
//!   what it writes is read back through the same endpoint;
//! * a request whose scope names ANY other signing service is refused 403 with the error
//!   document this endpoint's own authorization layer answers a denial with — `error.type` and
//!   `error.reason` and the status the document repeats — and writes nothing. That document is
//!   the DISCRIMINATOR a client branches on, so the refusal carries no bare-sentence payload
//!   instead of it, and no `error.type` of OpenSearch's own permission layer;
//! * which service the scope names is not a question about the secret half of the credential:
//!   every row below presents the SAME accepted credential, signed correctly, and differs only
//!   in the scope it declares.
//!
//! The rows span what the rule generalises over — the signing name the scope declares: this
//! endpoint's own, the managed OpenSearch service's, another AWS service's, the FIPS host label
//! of this service (the same service at another host, and so no signing name of its own) and a
//! name no service answers.

use std::sync::Arc;

use emulator_server::SigV4Authenticator;
use serde_json::{json, Value};
use service_common::in_process_sigv4::sign_in_process_request_as;
use service_com_amazonaws_opensearchserverless_opensearchserverless::service::collection_rest::serve_published;
use service_com_amazonaws_opensearchserverless_opensearchserverless::state::service_state;
use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::announced_collection_endpoints::{
    admit_network_access, authority_of, await_active, call_at, emulator_served_at, REGION,
    SIGNING_NAME,
};
use crate::collection_lifecycle::text;

/// The host every control-plane call of this suite is addressed to.
const CONTROL_HOST: &str = "aoss.us-east-1.amazonaws.com";

/// The index the rows write their documents into.
const INDEX: &str = "scoped-index";

/// The refusal this endpoint's own authorization layer answers a denial with: the status, the
/// fixed error type and reason of its OpenSearch error document, and the status that document
/// repeats.
fn forbidden_parts() -> (u16, String, String, Option<u64>) {
    (
        403,
        "forbidden".to_string(),
        "403 Forbidden".to_string(),
        Some(403),
    )
}

/// The same parts read off an answer, as [`forbidden_parts`] states them.
fn refusal_parts(status: u16, answer: &Value) -> (u16, String, String, Option<u64>) {
    (
        status,
        text(answer, "error.type"),
        text(answer, "error.reason"),
        answer["status"].as_u64(),
    )
}

/// A collection of a fresh emulator with its endpoints admitted: the engine its records live
/// in, its id, and the address it published.
struct Published {
    engine: Arc<engine::InMemoryEngine>,
    id: String,
    endpoint: String,
}

/// A collection of a fresh emulator, published, ACTIVE and reachable.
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
    let endpoint = text(&detail, "collectionEndpoint");
    assert!(
        endpoint.starts_with("https://"),
        "case {name}: expected a published collection endpoint, got {endpoint:?}"
    );
    Published {
        engine,
        id,
        endpoint,
    }
}

impl Published {
    /// One OpenSearch REST request on this collection's published listener, SIGNED for
    /// `signing_name` with a credential this emulator accepts, and answered by the one
    /// function the listener hands every request to.
    ///
    /// `served_through` is a handle onto an emulator that verifies signatures, which is what a
    /// served emulator is: the credential each row presents is therefore checked rather than
    /// read off the header.
    async fn dial(
        &self,
        served_through: &EmbeddedEmulator,
        signing_name: &str,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> (u16, Value) {
        let keys = SigV4Authenticator::for_this_process();
        let url = format!("{}{path}", self.endpoint);
        let mut request = ::http::Request::builder()
            .method(method)
            .uri(&url)
            .header("host", authority_of(&self.endpoint))
            .header("content-type", "application/json")
            .body(
                body.map(|body| body.to_string().into_bytes())
                    .unwrap_or_default(),
            )
            .expect("a well-formed request to a collection endpoint");
        sign_in_process_request_as(
            &mut request,
            signing_name,
            REGION,
            &keys.access_key_id,
            &keys.secret_access_key,
        )
        .await
        .unwrap_or_else(|error| panic!("case {method} {path} scoped to {signing_name}: the request signs: {error}"));
        let state = service_state(&*self.engine).expect("the service store is reachable");
        let response = serve_published(
            &*self.engine,
            &state,
            &self.id,
            &request,
            Some(served_through),
        );
        let status = response.status().as_u16();
        let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
        (status, parsed)
    }
}

/// A handle onto an emulator that VERIFIES signatures, as a served emulator does.
fn verifying_emulator() -> EmbeddedEmulator {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    EmbeddedEmulator::from_router(router)
}

/// One case: the signing name the request's credential scope declares, whether this endpoint
/// serves it, and the document id its write addresses.
struct Row {
    case: &'static str,
    signing_name: &'static str,
    admitted: bool,
    document: &'static str,
}

/// The signing names a row declares. A client of a collection endpoint signs with this
/// service's own (`smithy_query(query="service_info")` -> `sigv4Name`); `es` is the MANAGED
/// OpenSearch service's, and `aoss-fips` is a host label of this service's FIPS endpoint, which
/// is the same service reached at another host and so is signed for under the same name —
/// neither is a signing name of this endpoint.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "this endpoint's own signing name",
            signing_name: SIGNING_NAME,
            admitted: true,
            document: "signed-with-aoss",
        },
        Row {
            case: "the managed OpenSearch service's signing name",
            signing_name: "es",
            admitted: false,
            document: "scoped-es",
        },
        Row {
            case: "another AWS service's signing name",
            signing_name: "s3",
            admitted: false,
            document: "scoped-s3",
        },
        Row {
            case: "the FIPS host label, which is no signing name of its own",
            signing_name: "aoss-fips",
            admitted: false,
            document: "scoped-fips",
        },
        Row {
            case: "a signing name no service answers",
            signing_name: "not-a-service",
            admitted: false,
            document: "scoped-nothing",
        },
    ]
}

/// RULE: a correctly signed request reaches a collection's published data plane only under a
/// credential scope naming this service's own signing name; one naming any other signing
/// service is refused 403 with the error document this endpoint's authorization layer answers a
/// denial with, and lands nothing.
#[tokio::test]
async fn a_credential_scoped_to_another_signing_service_is_refused_with_the_endpoints_own_document()
{
    let collection = published_collection("scoped-credentials").await;
    let verifying = verifying_emulator();

    // Created under this endpoint's own signing name, so no row is refused for a missing index.
    let (status, answer) = collection
        .dial(
            &verifying,
            SIGNING_NAME,
            "PUT",
            &format!("/{INDEX}"),
            Some(&json!({ "mappings": { "properties": { "field": { "type": "text" } } } })),
        )
        .await;
    assert_eq!(
        status, 200,
        "case setup (the index create): expected 200, got {status} with {answer}"
    );

    for Row {
        case,
        signing_name,
        admitted,
        document,
    } in rows()
    {
        let path = format!("/{INDEX}/_doc/{document}");
        let body = json!({ "field": format!("signed-with-{signing_name}") });
        let (status, answer) = collection
            .dial(&verifying, signing_name, "PUT", &path, Some(&body))
            .await;
        if admitted {
            assert_eq!(
                status, 201,
                "case {case}: a write scoped to this endpoint's own signing name must be served, \
                 got {status} with {answer}"
            );
            // And it landed: the document reads back through the same endpoint.
            let (status, read) = collection
                .dial(&verifying, signing_name, "GET", &path, None)
                .await;
            assert_eq!(
                (status, text(&read, "_source.field")),
                (200, format!("signed-with-{signing_name}")),
                "case {case}: expected the stored document read back, got {status} with {read}"
            );
            continue;
        }
        assert_eq!(
            refusal_parts(status, &answer),
            forbidden_parts(),
            "case {case}: expected the write refused with this endpoint's own forbidden \
             document, got {status} with {answer}"
        );
        // The refusal is told apart from every other by the error document it carries, so it
        // carries no bare sentence in place of one.
        assert!(
            answer.get("message").is_none(),
            "case {case}: the refusal must carry the endpoint's error document rather than a \
             bare message, got {answer}"
        );
        // Nothing the refused write asked for landed: a correctly scoped read finds no
        // document under the id it addressed.
        let (held, read) = collection
            .dial(&verifying, SIGNING_NAME, "GET", &path, None)
            .await;
        assert_eq!(
            held, 404,
            "case {case}: the refused write must have landed nothing, got {held} with {read}"
        );
    }
}
