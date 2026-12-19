// SPDX-License-Identifier: CC0-1.0

//! The crate's shared-engine entry point builds the SAME service as the generic constructor.
//!
//! `EmulatedService` is generic over the engine, so the body behind every one of this
//! service's operations is compiled by whichever crate first names a concrete engine for it.
//! Every crate that mounts this service names the one shared in-memory engine, so this crate
//! names it itself in [`service::emulated_service`]: that puts one compiled copy of the
//! operation set in this library and leaves each mounting crate linking it.
//!
//! The rule that function has to keep is that it is the same service, not merely a service:
//! whatever is mounted through it answers each request exactly as the service the generic
//! constructor builds does. So each case below drives the REAL wire path
//! (`MultiServiceRouter::dispatch`, restJson1) through both constructions and compares what
//! an SDK client would see — the status of every call, and the record read back — over a set
//! of requests that spans a served write, a served read of what that write stored, a read of
//! a report no write ever minted, and a submission the service refuses.
//!
//! Nothing here reads the clock or waits: the assertions are on statuses and on the
//! identifier a write minted and a read reported, none of which a lifecycle step moves.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_abusesignal_abusereportapi::{service, EmulatedService};
use smithy_server_runtime::MultiServiceRouter;

/// The region the caller's credential scope names.
const REGION: &str = "eu-west-2";

/// How this service is constructed for the shared engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Construction {
    /// The generic constructor, named with the shared engine by the mounting crate — what
    /// the assembled router wrote before this crate compiled the specialisation itself.
    GenericConstructor,
    /// This crate's own shared-engine entry point, compiled into this library.
    SharedEngineEntryPoint,
}

impl Construction {
    /// Mount this service on a router of its own, built the way this row names.
    fn mount(self) -> MultiServiceRouter {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        match self {
            Self::GenericConstructor => {
                router.register_service(EmulatedService::new(engine));
            }
            Self::SharedEngineEntryPoint => {
                router.register_service(service::emulated_service(engine));
            }
        }
        router
    }
}

/// Drive one restJson1 request through `router` and answer its status and JSON body.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .map(|value| serde_json::to_vec(&value).expect("a serializable request body"))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://abuse.{REGION}.amazonaws.com{path}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260112/{REGION}/abuse/aws4_request, \
                 SignedHeaders=host, Signature=abc"
            ),
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let raw = response.into_body();
    let parsed = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw).unwrap_or_else(|error| {
            panic!(
                "{method} {path} answered {status} with a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&raw)
            )
        })
    };
    (status, parsed)
}

/// A report that is well-formed under every submission requirement.
fn admitted_report() -> Value {
    json!({ "report": { "xarf": { "category": "content", "type": "phishing" } } })
}

/// What one construction answered over the whole request set: the status of each call, and
/// the identifier the write minted and the read reported back.
#[derive(Debug, PartialEq, Eq)]
struct Answered {
    create: u16,
    read_back: u16,
    absent: u16,
    refused: u16,
    /// Whether the read reported the identifier the write minted. The identifier itself is
    /// minted per report, so the fact that it round-trips is the part two constructions of
    /// one service have to agree on, not its value.
    read_back_reports_the_minted_id: bool,
}

/// Exercise the whole request set against one construction.
async fn answers_of(construction: Construction) -> Answered {
    let router = construction.mount();

    let (create, created) = call(&router, "POST", "/v1/abuse", Some(admitted_report())).await;
    let minted = created
        .get("reportId")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(
        !minted.is_empty(),
        "case {construction:?}: CreateAbuseReport must mint a reportId, got {create} with \
         {created}"
    );

    let (read_back, record) = call(&router, "GET", &format!("/v1/abuse/{minted}"), None).await;
    let read_back_reports_the_minted_id =
        record.get("reportId").and_then(Value::as_str) == Some(minted.as_str());

    // A report no submission ever minted, spelled inside the modelled form of a `reportId`
    // so the refusal is the service's own and not the framework's constraint check.
    let (absent, _) = call(
        &router,
        "GET",
        "/v1/abuse/neverMintedReportIdentifier0001",
        None,
    )
    .await;

    // Well-formed JSON that no submission requirement admits: the XARF document names no
    // category at all.
    let (refused, _) = call(
        &router,
        "POST",
        "/v1/abuse",
        Some(json!({ "report": { "xarf": { "type": "phishing" } } })),
    )
    .await;

    Answered {
        create,
        read_back,
        absent,
        refused,
        read_back_reports_the_minted_id,
    }
}

#[tokio::test]
async fn the_shared_engine_entry_point_serves_what_the_generic_constructor_serves() {
    let generic = answers_of(Construction::GenericConstructor).await;

    // The write is served and the read reports what it stored: without this the comparison
    // below could be two services agreeing on a refusal.
    assert_eq!(
        (generic.create, generic.read_back),
        (202, 200),
        "case {:?}: the submission must be accepted and read back, got {generic:?}",
        Construction::GenericConstructor
    );
    assert!(
        generic.read_back_reports_the_minted_id,
        "case {:?}: the read must report the reportId the write minted, got {generic:?}",
        Construction::GenericConstructor
    );

    let shared = answers_of(Construction::SharedEngineEntryPoint).await;
    assert_eq!(
        shared,
        generic,
        "case {:?}: this crate's shared-engine entry point must answer every request exactly \
         as {:?} does, got {shared:?} against {generic:?}",
        Construction::SharedEngineEntryPoint,
        Construction::GenericConstructor
    );
}
