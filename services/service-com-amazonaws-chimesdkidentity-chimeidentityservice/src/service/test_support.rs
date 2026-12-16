// SPDX-License-Identifier: CC0-1.0

//! This service mounted behind the production router, for the crate's own unit tests.
//!
//! One module because a test that drives an operation END TO END needs the same three
//! things every time — this service mounted on one shared engine behind a
//! `MultiServiceRouter`, one buffered request in and the parsed answer out, and a caller
//! value escaped into the single URI component it occupies — and a copy of that wiring in
//! each operation's own test module would have to be changed in as many places as there are
//! copies whenever the front door's wiring changes.
//!
//! Compiled only under `cfg(test)`: it is test scaffolding, not part of the served service.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request below signs for, and so the region a minted ARN is scoped to.
pub const REGION: &str = "us-west-2";

/// This service mounted on `engine`, behind the production router.
///
/// Request authentication is switched off, so the signature itself is never checked; the
/// `Authorization` header still names the service and the region, which is how a request
/// reaches this service at all.
///
/// Takes the engine rather than building one, so a test can reach the same stores the
/// handlers write — the family's shared directories among them.
pub fn emulator_on(engine: &Arc<::engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(Arc::clone(engine)));
    router
}

/// [`emulator_on`] over an engine of its own, for a test that only drives the wire.
pub fn emulator() -> MultiServiceRouter {
    emulator_on(&Arc::new(::engine::InMemoryEngine::new()))
}

/// One caller value as the single URI component it occupies, through the maintained coder
/// for that encoding: an ARN carries `:` and `/`, which a path or query value escapes.
pub fn uri_component(value: &str) -> String {
    ::percent_encoding::utf8_percent_encode(value, ::percent_encoding::NON_ALPHANUMERIC).to_string()
}

/// One buffered request in, the status and the parsed body out.
pub async fn call(
    router: &MultiServiceRouter,
    method: &str,
    path_and_query: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body
        .map(|body| Bytes::from(serde_json::to_vec(&body).expect("a serializable body")))
        .unwrap_or_default();
    let host = format!("identity-chime.{REGION}.amazonaws.com");
    let request = ::http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path_and_query}"))
        .header("host", host.clone())
        .header("content-type", "application/json")
        // A SigV4 `Authorization` header is how a request names the service it is for and the
        // region it addressed.
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/chime/aws4_request, \
                 SignedHeaders=host, Signature=00"
            ),
        )
        .body(payload)
        .expect("a well-formed request");
    let answer = router.dispatch(request).await;
    let status = answer.status().as_u16();
    let raw = answer.into_body();
    if raw.is_empty() {
        return (status, Value::Null);
    }
    let parsed = serde_json::from_slice(&raw).unwrap_or_else(|_| {
        panic!(
            "{method} {path_and_query} answered {status} with a non-JSON body: {:?}",
            String::from_utf8_lossy(&raw)
        )
    });
    (status, parsed)
}
