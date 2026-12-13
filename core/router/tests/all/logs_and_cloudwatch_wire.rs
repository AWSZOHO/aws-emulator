// SPDX-License-Identifier: CC0-1.0

//! The ONE wire the suites that drive CloudWatch Logs BESIDE CloudWatch reach both services
//! through: the router both are mounted on, the SigV4 header each request carries, and the two
//! per-service calls over their awsJson wires.
//!
//! It is a module of helpers rather than a suite: every test that used to carry its own copy of
//! these calls now calls these, so one definition of "a request this emulator answers" serves
//! them all. That is not only tidiness — the router's test target links every suite into ONE
//! binary, and a copy of an async call per suite is a copy of its whole state machine in that
//! binary, which has a release LINK CEILING to stay inside.
//!
//! The two services are mounted on ONE engine exactly as `core/router/src/lib.rs` mounts them,
//! and request authentication is off, so a suite states the signing name it means in the
//! credential scope and the router routes on that.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

/// The region every request through this wire is signed for.
pub(crate) const REGION: &str = "us-east-1";

/// CloudWatch Logs' `X-Amz-Target` prefix and the signing name its credential scope carries.
pub(crate) const LOGS_TARGET_PREFIX: &str = "Logs_20140328";
pub(crate) const LOGS_SIGNING_NAME: &str = "logs";

/// CloudWatch's `X-Amz-Target` prefix and signing name (`sigv4Name: monitoring`).
pub(crate) const CLOUDWATCH_TARGET_PREFIX: &str = "GraniteServiceVersion20100801";
pub(crate) const CLOUDWATCH_SIGNING_NAME: &str = "monitoring";

/// The content type each service's awsJson protocol names: CloudWatch Logs is `awsJson1_1` and
/// CloudWatch `awsJson1_0`.
pub(crate) const LOGS_CONTENT_TYPE: &str = "application/x-amz-json-1.1";
pub(crate) const CLOUDWATCH_CONTENT_TYPE: &str = "application/x-amz-json-1.0";

/// The emulator with the two services these suites exercise, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
pub(crate) fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(
            engine,
        ),
    );
    router
}

/// The SigV4 header a request carries, naming the signing name the router routes on.
pub(crate) fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/aws4_request, \
         SignedHeaders=host;x-amz-target, Signature=0123456789abcdef"
    )
}

/// Call one operation of either service over its awsJson wire.
pub(crate) async fn call(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    content_type: &str,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let http_request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", content_type)
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(
            serde_json::to_vec(request).expect("the request serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let parsed = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// Call one CloudWatch Logs operation, answering the status and the body as answered.
pub(crate) async fn logs_call(
    router: &MultiServiceRouter,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    call(
        router,
        LOGS_SIGNING_NAME,
        LOGS_TARGET_PREFIX,
        LOGS_CONTENT_TYPE,
        operation,
        request,
    )
    .await
}

/// Call one CloudWatch Logs operation, requiring it to succeed.
pub(crate) async fn logs(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
) -> Value {
    let (status, parsed) = logs_call(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from logs {operation}, got {status} with body {parsed}"
    );
    parsed
}

/// Call one CloudWatch operation, answering the status and the body as answered.
pub(crate) async fn cloudwatch_call(
    router: &MultiServiceRouter,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    call(
        router,
        CLOUDWATCH_SIGNING_NAME,
        CLOUDWATCH_TARGET_PREFIX,
        CLOUDWATCH_CONTENT_TYPE,
        operation,
        request,
    )
    .await
}

/// Call one CloudWatch operation, requiring it to succeed.
pub(crate) async fn cloudwatch(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: &Value,
) -> Value {
    let (status, parsed) = cloudwatch_call(router, operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CloudWatch {operation}, got {status} with body \
         {parsed}"
    );
    parsed
}
