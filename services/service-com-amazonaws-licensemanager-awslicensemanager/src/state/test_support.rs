// SPDX-License-Identifier: CC0-1.0

//! The one harness this crate's `#[cfg(test)]` modules drive the emulator through: the
//! router with the shared engine behind it, one awsJson1_1 request, and the wire error
//! code of a failure body.
//!
//! It lives here, beside the state those tests are about, so the modules under `src/`
//! that drive whole operations over the wire share ONE copy of it: a second copy is a
//! second thing to keep in step with the router's own API.

use std::sync::Arc;

use ::serde_json::Value;
use ::smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix: the service shape's name,
/// `com.amazonaws.licensemanager#AWSLicenseManager`.
pub(crate) const TARGET_PREFIX: &str = "AWSLicenseManager";

/// The region the harness signs for.
pub(crate) const SIGNING_REGION: &str = "us-east-1";

/// The canonical account id every emulated ARN carries (`engine::EMULATOR_ACCOUNT_ID`).
pub(crate) const ACCOUNT_ID: &str = "000000000000";

/// One emulator: a single shared engine behind the router, exactly as `core/router`
/// assembles it.
pub(crate) fn emulator() -> MultiServiceRouter {
    let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The harness signs nothing, so authentication is off for this router only.
    router.set_request_authentication(false);
    router.register_service(crate::EmulatedService::new(engine));
    router
}

/// Send one awsJson1_1 request and return its status and body.
pub(crate) async fn call(
    router: &MultiServiceRouter,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDTESTHARNESS/20260101/{SIGNING_REGION}/license-manager/\
                 aws4_request, SignedHeaders=host;x-amz-target, Signature=0"
            ),
        )
        .body(::bytes::Bytes::from(
            ::serde_json::to_vec(body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        ::serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            panic!(
                "{operation}: response body is not JSON ({error}): {}",
                String::from_utf8_lossy(&bytes)
            )
        })
    };
    (status, parsed)
}

/// The wire error code of a failure body: the last segment of awsJson's `__type`.
pub(crate) fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|kind| kind.split('#').next_back().unwrap_or(kind).to_string())
        .unwrap_or_else(|| format!("<no __type in {body}>"))
}
