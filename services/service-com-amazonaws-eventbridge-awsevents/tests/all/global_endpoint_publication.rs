// SPDX-License-Identifier: CC0-1.0

//! A publication addressed through a GLOBAL ENDPOINT, end to end over the wire
//! (`awsJson1_1`, `POST /` with `X-Amz-Target: AWSEvents.PutEvents`) through the real
//! `MultiServiceRouter`.
//!
//! The RULE asserted here: a request this service's wire protocol addresses — `POST /` naming
//! one of this model's operations in `X-Amz-Target` — is served by this service even when it
//! carries no credential scope the router can read it by, which is the form a call through a
//! global endpoint takes (such a call is signed with the SigV4A algorithm, whose
//! `Authorization` header the router's scope reader does not parse, and is addressed to the
//! endpoint's own host rather than to this service's). The request is then answered from this
//! service's own request validation: `PutEvents$EndpointId` is held to the bounds and the
//! expression the member declares, and a publication whose endpoint id the member admits is
//! served.
//!
//! What this is NOT: a routing rule keyed on a host or on an endpoint that exists. Nothing
//! about the endpoint id is resolved against stored state here — the member names which global
//! endpoint the publication is for, and what the request is held to is the member's own
//! modelled shape.
//!
//! The rows span the class rather than one case: they differ along the signing form (a
//! readable SigV4 scope, a scope the reader cannot parse, and no `Authorization` at all),
//! along the host the request is addressed to (this service's own and a global endpoint's),
//! along the endpoint id (one with no dot, one with two, one past the modelled maximum, an
//! empty one, and two the member admits) and along the operation the target names, so the
//! claim is not about `PutEvents` alone.
//!
//! The bounds and the expression the rows expect are the MODEL's
//! (`smithy_query(query="operation", operation="PutEvents")`: `EndpointId` is `@length 1..50`
//! with `@pattern ^[A-Za-z0-9\-]+[\.][A-Za-z0-9\-]+$`), written out here rather than imported.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_eventbridge_awsevents::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for.
const REGION: &str = "us-west-2";

/// The error code every refused input member of this service answers under.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// `EndpointId`'s modelled bounds and expression, as the model spells them.
const ENDPOINT_ID_MAX: usize = 50;
const ENDPOINT_ID_MIN: usize = 1;
const ENDPOINT_ID_PATTERN: &str = r"^[A-Za-z0-9\-]+[\.][A-Za-z0-9\-]+$";

/// The one entry every publication below carries, so nothing about these rows turns on the
/// entries.
fn entries() -> Value {
    json!([{ "Source": "com.demo.orders", "DetailType": "Thing", "Detail": "{}" }])
}

/// How a request below is signed.
#[derive(Debug, Clone, Copy)]
enum Signing {
    /// A SigV4 `Authorization` header, whose credential scope the router reads this service's
    /// signing name out of.
    ReadableSigV4Scope,
    /// The algorithm a call through a global endpoint is signed with, whose header the
    /// router's SigV4 scope reader does not parse — so the request routes by the operation
    /// prefix its `X-Amz-Target` carries.
    ScopeTheReaderCannotParse,
    /// No `Authorization` at all, which routes the same way.
    NoAuthorizationAtAll,
}

fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// The same service behind the router's own authentication, which is where a signature is
/// verified: claiming decides WHICH service answers a request, never whether one is served
/// without a verified signature.
fn authenticating_emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(true);
    router.register_service(EmulatedService::new(engine));
    router
}

/// One `awsJson1_1` call to this service, signed as `signing` says and addressed to `host`.
async fn events(
    router: &MultiServiceRouter,
    operation: &str,
    host: &str,
    signing: Signing,
    body: &Value,
) -> (u16, Value) {
    let scope = format!(
        "AKIDTESTTESTTEST/20260101/{REGION}/events/aws4_request, SignedHeaders=host, \
         Signature=0000"
    );
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host)
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("AWSEvents.{operation}"));
    request = match signing {
        Signing::ReadableSigV4Scope => {
            request.header("authorization", format!("AWS4-HMAC-SHA256 Credential={scope}"))
        }
        // The SigV4A form: a different algorithm token, and a credential scope with no Region
        // in it, which is why the router's reader cannot name the service from it.
        Signing::ScopeTheReaderCannotParse => request.header(
            "authorization",
            "AWS4-ECDSA-P256-SHA256 Credential=AKIDTESTTESTTEST/20260101/events/aws4_request, \
             SignedHeaders=host, Signature=0000",
        ),
        Signing::NoAuthorizationAtAll => request,
    };
    let request = request
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice::<Value>(&payload).unwrap_or_else(|error| {
            panic!(
                "{operation} answered a body that is not JSON ({error}): {:?}",
                String::from_utf8_lossy(&payload)
            )
        })
    };
    (status, parsed)
}

/// The wire error code of a failure body (`__type` on awsJson), without its namespace.
fn error_code(body: &Value) -> String {
    body.get("__type")
        .and_then(Value::as_str)
        .map(|name| name.rsplit('#').next().unwrap_or(name).to_string())
        .unwrap_or_default()
}

/// The `message` a failure body carries.
fn error_message(body: &Value) -> String {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// This service's own host.
fn service_host() -> String {
    format!("events.{REGION}.amazonaws.com")
}

/// The host a global endpoint publishes: the endpoint's own id as the leading labels of a
/// name of its own, which is not this service's host.
fn endpoint_host(endpoint_id: &str) -> String {
    format!("{endpoint_id}.endpoint.events.amazonaws.com")
}

/// One clause of a refusal: the value that was rejected, the member path it sat at and the
/// requirement it failed.
fn clause(value: &str, requirement: &str) -> String {
    format!("Value '{value}' at 'endpointId' failed to satisfy constraint: {requirement}")
}

/// The whole message over `clauses`, in the order they are given.
fn envelope(clauses: &[String]) -> String {
    match clauses {
        [only] => format!("1 validation error detected: {only}"),
        many => format!(
            "{} validation errors detected: {}",
            many.len(),
            many.join("; ")
        ),
    }
}

/// The expression requirement, quoting `EndpointId`'s expression as this service publishes it
/// — the model's own text, the whole-value pair included
/// (`tests/all/published_pattern_expression.rs` is that rule's own suite).
fn matching_the_expression() -> String {
    format!("Member must satisfy regular expression pattern: {ENDPOINT_ID_PATTERN}")
}

/// RULE: a publication that carries no credential scope the router can read is still served by
/// this service, and its `EndpointId` is answered from this service's own request validation.
#[tokio::test]
async fn an_endpoint_id_is_judged_by_its_member_however_the_request_is_signed() {
    let router = emulator();
    let no_dot = "probeaaaaprobebbbb";
    let two_dots = "one.two.three";
    // 25 characters, a dot and 25 more: inside the expression and one past the maximum.
    let over_long = format!("{}.{}", "a".repeat(25), "b".repeat(ENDPOINT_ID_MAX - 25));
    let admitted = "abcde.veo";

    // (case, the signing form, the host, the endpoint id, the whole refusal or `None` when the
    //  publication is served)
    let rows: [(&str, Signing, String, &str, Option<String>); 9] = [
        (
            "no dot between the label parts, signed for a global endpoint",
            Signing::ScopeTheReaderCannotParse,
            endpoint_host(no_dot),
            no_dot,
            Some(envelope(&[clause(no_dot, &matching_the_expression())])),
        ),
        (
            "no dot between the label parts, with no Authorization at all",
            Signing::NoAuthorizationAtAll,
            endpoint_host(no_dot),
            no_dot,
            Some(envelope(&[clause(no_dot, &matching_the_expression())])),
        ),
        (
            "no dot between the label parts, signed for this service",
            Signing::ReadableSigV4Scope,
            service_host(),
            no_dot,
            Some(envelope(&[clause(no_dot, &matching_the_expression())])),
        ),
        (
            "two dots, signed for a global endpoint",
            Signing::ScopeTheReaderCannotParse,
            endpoint_host(two_dots),
            two_dots,
            Some(envelope(&[clause(two_dots, &matching_the_expression())])),
        ),
        (
            "one character past the maximum, inside the expression",
            Signing::ScopeTheReaderCannotParse,
            endpoint_host(&over_long),
            &over_long,
            Some(envelope(&[clause(
                &over_long,
                &format!("Member must have length less than or equal to {ENDPOINT_ID_MAX}"),
            )])),
        ),
        (
            "an empty endpoint id, which breaks the expression and the floor",
            Signing::ScopeTheReaderCannotParse,
            service_host(),
            "",
            Some(envelope(&[
                clause("", &matching_the_expression()),
                clause(
                    "",
                    &format!("Member must have length greater than or equal to {ENDPOINT_ID_MIN}"),
                ),
            ])),
        ),
        (
            "an endpoint id the member admits, signed for a global endpoint",
            Signing::ScopeTheReaderCannotParse,
            endpoint_host(admitted),
            admitted,
            None,
        ),
        (
            "the same endpoint id with no Authorization at all",
            Signing::NoAuthorizationAtAll,
            endpoint_host(admitted),
            admitted,
            None,
        ),
        (
            "an endpoint id of exactly the maximum",
            Signing::ScopeTheReaderCannotParse,
            endpoint_host(admitted),
            &format!("{}.{}", "a".repeat(24), "b".repeat(ENDPOINT_ID_MAX - 25)),
            None,
        ),
    ];

    for (case, signing, host, endpoint_id, expected) in &rows {
        let body = json!({ "EndpointId": endpoint_id, "Entries": entries() });
        let (status, answered) = events(&router, "PutEvents", host, *signing, &body).await;
        match expected {
            Some(expected) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} {answered}"
                );
                let code = error_code(&answered);
                assert_eq!(
                    code, VALIDATION_EXCEPTION,
                    "case {case:?}: expected {VALIDATION_EXCEPTION}, got {code:?} in {answered}"
                );
                let actual = error_message(&answered);
                assert_eq!(
                    &actual, expected,
                    "case {case:?}: expected {expected:?}, got {actual:?}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the publication to be served, got {status} \
                     {answered}"
                );
                assert_eq!(
                    answered["FailedEntryCount"],
                    json!(0),
                    "case {case:?}: expected FailedEntryCount 0, got {answered}"
                );
                let published = answered["Entries"][0]["EventId"].as_str();
                assert!(
                    published.is_some_and(|id| !id.is_empty()),
                    "case {case:?}: expected the published entry to carry an EventId, got \
                     {answered}"
                );
            }
        }
    }
}

/// The claim is about this service's whole request space and not about one operation: a
/// request carrying no readable credential scope reaches every operation the target names.
#[tokio::test]
async fn every_operation_is_reached_without_a_readable_credential_scope() {
    let router = emulator();
    // (case, operation, request, the status it answers)
    let rows: [(&str, &str, Value, u16); 4] = [
        (
            "a listing of the account's event buses",
            "ListEventBuses",
            json!({}),
            200,
        ),
        (
            "a read of the default bus",
            "DescribeEventBus",
            json!({ "Name": "default" }),
            200,
        ),
        (
            "a rule write, which is served and read back below",
            "PutRule",
            json!({ "Name": "reached-without-a-scope", "EventPattern": r#"{"source":["s"]}"# }),
            200,
        ),
        (
            "a read of a rule that does not exist, refused by the handler",
            "DescribeRule",
            json!({ "Name": "no-such-rule-at-all" }),
            400,
        ),
    ];

    for (case, operation, body, expected) in &rows {
        let (status, answered) = events(
            &router,
            operation,
            &endpoint_host("abcde.veo"),
            Signing::ScopeTheReaderCannotParse,
            body,
        )
        .await;
        assert_eq!(
            status, *expected,
            "case {case:?}: expected HTTP {expected}, got {status} {answered}"
        );
    }

    // The rule the write above installed is there to be read, so the request was SERVED by
    // this service rather than answered by anything in front of it.
    let (status, described) = events(
        &router,
        "DescribeRule",
        &endpoint_host("abcde.veo"),
        Signing::ScopeTheReaderCannotParse,
        &json!({ "Name": "reached-without-a-scope" }),
    )
    .await;
    assert_eq!(
        status, 200,
        "the rule written without a readable scope is readable: {described}"
    );
    assert_eq!(
        described["Name"].as_str(),
        Some("reached-without-a-scope"),
        "the rule written without a readable scope reads back: {described}"
    );
}

/// What the claim above does NOT do: serve a request whose signature nothing verified.
///
/// Claiming decides which service's model, protocol and envelope answer a request; the router
/// authenticates the request it selected afterwards. So behind authentication the same
/// publication is refused for its SIGNATURE and no endpoint id is judged at all — which is
/// also the state of this emulator's global-endpoint surface: a publication addressed through
/// one is signed with the SigV4A algorithm, and the authenticator this emulator registers
/// recognises only the SigV4 one, so no such request reaches a handler. The rows pin that
/// refusal, so this suite fails loudly — rather than silently serving a new surface — the day
/// an authenticator for that algorithm is registered.
#[tokio::test]
async fn behind_authentication_an_unverifiable_signature_is_refused_before_any_member_is_judged() {
    let router = authenticating_emulator();
    let body = json!({ "EndpointId": "probeaaaaprobebbbb", "Entries": entries() });
    // (case, how the request is signed)
    let rows: [(&str, Signing); 2] = [
        (
            "the algorithm a global-endpoint publication is signed with",
            Signing::ScopeTheReaderCannotParse,
        ),
        ("no Authorization at all", Signing::NoAuthorizationAtAll),
    ];

    for (case, signing) in rows {
        let (status, answered) = events(
            &router,
            "PutEvents",
            &endpoint_host("abcde.veo"),
            signing,
            &body,
        )
        .await;
        assert_eq!(
            status, 403,
            "case {case:?}: expected the signature to be refused, got {status} {answered}"
        );
        let code = error_code(&answered);
        assert_eq!(
            code, "AccessDenied",
            "case {case:?}: expected AccessDenied, got {code:?} in {answered}"
        );
        // The endpoint id was never judged: the refusal is about the signature, so it carries
        // no constraint clause of this service's own.
        let message = error_message(&answered);
        assert!(
            !message.contains("validation error"),
            "case {case:?}: an authentication refusal states no constraint clause, got \
             {message:?}"
        );
    }
}
