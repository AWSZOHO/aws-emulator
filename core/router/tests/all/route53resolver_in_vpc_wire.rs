// SPDX-License-Identifier: CC0-1.0

//! The ONE wire harness the in-VPC Route 53 Resolver suites of this crate drive the assembled
//! emulator through.
//!
//! Each of those suites stands a VPC, a private hosted zone, a DNS Firewall estate and a
//! querier up and then reads what a query asked INSIDE the VPC is answered with, so each one
//! needs the same few calls: the assembled router, the credential scope that routes a request,
//! one form-encoded (`ec2Query` / `awsQuery`) call, Amazon EC2, CloudFormation, Route 53,
//! Route 53 Resolver and AWS Lambda. They are stated here ONCE rather than copied per suite:
//! this crate's one integration-test target links every service crate, so a helper copied per
//! suite is compiled per suite, and its code has to stay inside the link budget.
//!
//! The Region is the one those suites sign for; a suite that signs for another keeps its own
//! copy until it is migrated here too.

use bytes::Bytes;
use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::query_wire::form_encode;

/// The Region every call made through this harness is signed for.
pub(crate) const REGION: &str = "us-west-2";

/// The EC2 API version an `ec2Query` form body names.
pub(crate) const EC2_API_VERSION: &str = "2016-11-15";

/// The emulator as it is ASSEMBLED, on one engine: every service a suite drives is the one the
/// router mounts, so the firewall the resolver consults is the one Route 53 Resolver registered
/// when it was mounted.
pub(crate) fn build_router() -> MultiServiceRouter {
    let engine = std::sync::Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // The signature is never checked here, as in every other suite of this crate; the credential
    // scope is what routes a request.
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes
/// the request.
pub(crate) fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One form-encoded (`ec2Query` / `awsQuery`) call, as its status and its XML body.
pub(crate) async fn form_call(
    router: &MultiServiceRouter,
    service: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let host = format!("{service}.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header(http::header::HOST, host)
        .header(http::header::AUTHORIZATION, authorization(service))
        .header(
            http::header::CONTENT_TYPE,
            "application/x-www-form-urlencoded",
        )
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).into_owned(),
    )
}

/// One Amazon EC2 action that must be served, as its XML body.
pub(crate) async fn ec2(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let (status, body) = form_call(router, "ec2", EC2_API_VERSION, action, members).await;
    assert_eq!(
        status, 200,
        "setup: Amazon EC2 {action} must be served, got {status} with {body}"
    );
    body
}

/// One CloudFormation action, as its status and its XML body.
pub(crate) async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    form_call(router, "cloudformation", "2010-05-15", action, members).await
}

/// One Route 53 call over its `restXml` wire, as its status and its body.
pub(crate) async fn route53(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: &str,
) -> (u16, String) {
    let host = "route53.amazonaws.com";
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header(http::header::HOST, host)
        .header(http::header::AUTHORIZATION, authorization("route53"))
        .header(http::header::CONTENT_TYPE, "application/xml")
        .body(Bytes::from(body.to_owned()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).into_owned(),
    )
}

/// One Route 53 Resolver operation over its `awsJson1_1` wire, as its status and its parsed body.
pub(crate) async fn resolver(
    router: &MultiServiceRouter,
    operation: &str,
    request: &Value,
) -> (u16, Value) {
    let host = format!("route53resolver.{REGION}.amazonaws.com");
    let http_request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}/"))
        .header(http::header::HOST, host)
        .header(http::header::AUTHORIZATION, authorization("route53resolver"))
        .header(http::header::CONTENT_TYPE, "application/x-amz-json-1.1")
        .header("x-amz-target", format!("Route53Resolver.{operation}"))
        .body(Bytes::from(request.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(http_request).await;
    let status = response.status().as_u16();
    let parsed: Value = serde_json::from_slice(response.body()).unwrap_or(Value::Null);
    (status, parsed)
}

/// One Route 53 Resolver operation that must be served, as its parsed body.
pub(crate) async fn resolver_ok(
    router: &MultiServiceRouter,
    operation: &str,
    request: &Value,
) -> Value {
    let (status, answered) = resolver(router, operation, request).await;
    assert_eq!(
        status, 200,
        "setup: Route53Resolver.{operation} must be served for {request}, got {status} with \
         {answered}"
    );
    answered
}

/// One AWS Lambda `restJson1` call, as its status, its headers and its parsed body.
pub(crate) async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<&Value>,
) -> (u16, http::HeaderMap, Value) {
    let host = format!("lambda.{REGION}.amazonaws.com");
    let payload = body.map_or_else(Vec::new, |document| document.to_string().into_bytes());
    let request = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header(http::header::HOST, host)
        .header(http::header::AUTHORIZATION, authorization("lambda"))
        .header(http::header::CONTENT_TYPE, "application/json")
        .body(Bytes::from(payload))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    let parsed = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned()))
    };
    (parts.status.as_u16(), parts.headers, parsed)
}

/// The string member `member` of `document`.
pub(crate) fn string_of(document: &Value, member: &str) -> String {
    document
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("setup: {document} must report {member}"))
        .to_string()
}
