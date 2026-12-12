// SPDX-License-Identifier: CC0-1.0

//! The SIZE of a `CreateCodeSigningConfig` request, and the refusal for one past it.
//!
//! RULE: a request to one operation of this service may carry at most the body quota AWS
//! publishes for that operation, measured on the request's own body before it is read as an
//! input at all; a body AT the quota is served and one byte over it is refused `413` with the
//! error code AWS's answer names on the wire (`RequestEntityTooLargeException`, the wire code
//! of the modelled `RequestTooLargeException`, `@error("client")` with `@httpError(413)`),
//! stating that quota and that operation — and nothing is created. For
//! `CreateCodeSigningConfig` that quota is 5120 bytes, the same envelope quota the other
//! control-plane calls of this service are held to.
//!
//! The rows span what the rule generalises over: the size of the body (far under the quota,
//! one byte under it, exactly it, one byte over it and far over it), reached by padding the
//! trailing part of a signing profile ARN — a member the model admits 10000 characters in — so
//! every row is a request whose members are all inside their own constraints and only the
//! BODY's size differs. Each row drives a real HTTP request through the router and reads the
//! account's configurations back, so a configuration minted for a refused request fails here.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// Where `CreateCodeSigningConfig` and `ListCodeSigningConfigs` are bound, from
/// `smithy_query(query="operation", operation="CreateCodeSigningConfig")`
/// (`POST`/`GET /2020-04-22/code-signing-configs`).
const CODE_SIGNING_CONFIGS_URI: &str = "/2020-04-22/code-signing-configs";

/// A SigV4 credential scope naming this service's signing name (`lambda`) in `us-east-1`,
/// which is what routes a request here. Nothing in it is verified: the harness turns request
/// authentication off.
const AUTHORIZATION: &str = "AWS4-HMAC-SHA256 \
     Credential=emulator-test-key/20260101/us-east-1/lambda/aws4_request, \
     SignedHeaders=host, Signature=not-verified";

/// The quota AWS publishes for this operation's request body, in bytes.
const REQUEST_QUOTA_BYTES: usize = 5_120;

/// The error a request past that quota is refused as, and the status that shape declares.
const REFUSAL_CODE: &str = "RequestEntityTooLargeException";
/// See [`REFUSAL_CODE`].
const REFUSAL_STATUS: u16 = 413;

/// The status a served create answers (`smithy_query(query="operation",
/// operation="CreateCodeSigningConfig")`: `code: 201`).
const CREATED_STATUS: u16 = 201;

/// The sentence a request past the quota is refused with: the quota and the operation, the
/// two variable parts of the one sentence this service refuses an over-size request with.
fn too_large_message() -> String {
    format!(
        "Request must be smaller than {REQUEST_QUOTA_BYTES} bytes for the \
         CreateCodeSigningConfig operation"
    )
}

/// What a dispatched request answered.
struct Answer {
    status: u16,
    headers: http::HeaderMap,
    body: bytes::Bytes,
}

impl Answer {
    /// The body as JSON, or `Value::Null` for an empty body.
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or_else(|error| {
            panic!(
                "expected a JSON body, got {error}: {}",
                String::from_utf8_lossy(&self.body)
            )
        })
    }

    /// The wire error class of an error response: its `__type` member, or the header the
    /// protocol carries it in.
    fn error_code(&self) -> String {
        self.json()
            .get("__type")
            .and_then(Value::as_str)
            .map(|value| {
                value
                    .rsplit_once('#')
                    .map_or(value, |(_, name)| name)
                    .to_string()
            })
            .or_else(|| {
                self.headers
                    .get("x-amzn-errortype")
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_string)
            })
            .unwrap_or_default()
    }

    /// The `message` of a wire error, however the protocol spells the member.
    fn message(&self) -> String {
        let body = self.json();
        body.get("message")
            .or_else(|| body.get("Message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// The body text, for a failure message.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }
}

/// One service mounted on its own engine, reached the way the production router reaches it.
fn router_on(engine: &Arc<engine::InMemoryEngine>) -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(engine)));
    router
}

/// Dispatch one request, with `payload` as the body EXACTLY as those bytes — the size of the
/// body is what this suite is about, so nothing re-encodes it.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, payload: Vec<u8>) -> Answer {
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.us-east-1.amazonaws.com{uri}"))
        .header("host", "lambda.us-east-1.amazonaws.com")
        .header("authorization", AUTHORIZATION)
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// A create request whose one signing profile ARN carries `padding` extra characters in the
/// trailing part the model's `Arn` pattern leaves free.
fn request_padded_by(padding: usize) -> Value {
    let arn = format!(
        "arn:aws:signer:us-east-1:000000000000:/signing-profiles/Profile/{}{}",
        "0".repeat(8),
        "p".repeat(padding)
    );
    json!({ "AllowedPublishers": { "SigningProfileVersionArns": [arn] } })
}

/// The bytes of a create request whose BODY is exactly `bytes` long.
///
/// The padding above lands one character per byte in the serialized body, so the length is
/// reached by padding the difference rather than by guessing.
fn request_of(bytes: usize) -> Vec<u8> {
    let unpadded = serde_json::to_vec(&request_padded_by(0))
        .expect("the request body must serialize")
        .len();
    assert!(
        bytes >= unpadded,
        "a request of {bytes} bytes is smaller than the smallest this suite builds ({unpadded})"
    );
    let payload = serde_json::to_vec(&request_padded_by(bytes - unpadded))
        .expect("the request body must serialize");
    assert_eq!(
        payload.len(),
        bytes,
        "the padded request body must be exactly {bytes} bytes"
    );
    payload
}

/// How many code-signing configurations this account holds, read through the listing.
async fn held(router: &MultiServiceRouter) -> usize {
    let listed = call(router, "GET", CODE_SIGNING_CONFIGS_URI, Vec::new()).await;
    assert_eq!(
        listed.status,
        200,
        "the listing must answer 200, got {} {}",
        listed.status,
        listed.text()
    );
    match listed.json().get("CodeSigningConfigs") {
        Some(Value::Array(entries)) => entries.len(),
        other => panic!("expected a CodeSigningConfigs array, got {other:?}"),
    }
}

/// RULE: a `CreateCodeSigningConfig` whose body is at the published quota is served `201` and
/// mints a configuration; one byte over it is refused `413 RequestEntityTooLargeException`
/// naming that quota and this operation, and mints nothing.
#[tokio::test]
async fn a_create_past_the_published_request_quota_is_refused_and_mints_nothing() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    // (case, the body size, whether the quota admits it)
    let rows: &[(&str, usize, bool)] = &[
        ("a small body", 128, true),
        ("one byte under the quota", REQUEST_QUOTA_BYTES - 1, true),
        ("exactly the quota", REQUEST_QUOTA_BYTES, true),
        ("one byte over the quota", REQUEST_QUOTA_BYTES + 1, false),
        ("far over the quota", REQUEST_QUOTA_BYTES * 4, false),
    ];

    let mut minted = 0;
    for (case, bytes, admitted) in rows {
        let answered = call(
            &router,
            "POST",
            CODE_SIGNING_CONFIGS_URI,
            request_of(*bytes),
        )
        .await;
        if *admitted {
            assert_eq!(
                answered.status,
                CREATED_STATUS,
                "case {case:?}: a body inside the quota must be served, got {} {}",
                answered.status,
                answered.text()
            );
            minted += 1;
        } else {
            assert_eq!(
                (answered.status, answered.error_code()),
                (REFUSAL_STATUS, REFUSAL_CODE.to_string()),
                "case {case:?}: expected {REFUSAL_STATUS} {REFUSAL_CODE}, got {} {}",
                answered.status,
                answered.text()
            );
            let expected = too_large_message();
            let reported = answered.message();
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the message {expected:?}, got {reported:?}"
            );
        }
        // Every row checks the account's holdings, so a refusal that minted a configuration
        // anyway fails on the row that caused it.
        let holdings = held(&router).await;
        assert_eq!(
            holdings, minted,
            "case {case:?}: expected this account to hold {minted} configurations, got \
             {holdings}"
        );
    }
}
