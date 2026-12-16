// SPDX-License-Identifier: CC0-1.0

//! The FORM the identities CREDENTIAL surface names an error shape in, on the one refusal it
//! words ahead of the request walk.
//!
//! THE RULE under test: that refusal — a call of a credential route that provides no credential
//! provider to speak for, answered in the envelope this surface words itself — marks its
//! `x-amzn-errortype` with the QUALIFIED form of its error shape: the shape name, a ':' and the
//! locator of the namespace that declares it, which is what a client reading the whole header
//! value sees. The shape a client resolves is still the text before the separator, and the
//! body keeps naming the BARE shape in its `__type` discriminator. A refusal the request WALK
//! renders instead keeps the bare name the framework's renderers write, so the form belongs to
//! the refusal path rather than to the surface's every answer.
//!
//! The rows span what the rule generalises over: which of the three credential operations was
//! called, and which form of "no name provided" the request carried (an absent member, a null
//! one, an empty string, and a body carrying nothing at all) — the recorded case is one row of
//! the first column.
//!
//! Every case drives real HTTP through the same `MultiServiceRouter` the emulator serves with,
//! so the header a client dispatches its exception class on is what is asserted.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;
use std::sync::Arc;

use service_com_amazonaws_bedrockagentcore_amazonbedrockagentcore as agentcore;

/// The region every case signs for.
const REGION: &str = "us-east-1";

/// The error shape the model binds to HTTP 401 on all three credential operations (source:
/// `smithy_query(query="operation", operation="GetResourceApiKey")`, errors
/// `UnauthorizedException` 401).
const UNAUTHORIZED_EXCEPTION: &str = "UnauthorizedException";

/// The error shape the request WALK refuses a value outside a modelled constraint with — HTTP
/// 400 on the same three operations (same source).
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The namespace this service's WIRE declares its error shapes under, which the locator a
/// qualified header value carries is built from — not the namespace its Smithy model carries.
/// Spelled out here rather than read from the production constant, so a change to it fails a
/// test instead of silently changing what this suite accepts.
const WIRE_SHAPE_NAMESPACE: &str = "com.amazon.bedrock.agentcore.common";

/// The header a `restJson1` client resolves a failure's error shape from.
const ERROR_TYPE_HEADER: &str = service_common::error_type_locator::ERROR_TYPE_HEADER;

/// The three operations of this surface, by the URI each binds (source:
/// `smithy_query(query="operation", operation="GetResourceApiKey,GetResourceOauth2Token,\
/// GetResourcePaymentToken")`).
const CREDENTIAL_ROUTES: [(&str, &str); 3] = [
    ("GetResourceApiKey", "/identities/api-key"),
    ("GetResourceOauth2Token", "/identities/oauth2/token"),
    ("GetResourcePaymentToken", "/identities/payment/token"),
];

/// The emulator, with request authentication off so a test signs nothing.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(agentcore::EmulatedService::new(engine));
    router
}

/// One HTTP exchange: the status, the `x-amzn-errortype` header as received, and the body.
struct Call {
    status: u16,
    error_type: Option<String>,
    body: Value,
}

/// Send one request to this service's endpoint. The SigV4 credential scope and the host are
/// what route the request here.
async fn call(router: &MultiServiceRouter, path: &str, body: Value) -> Call {
    let host = format!("bedrock-agentcore.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{host}{path}"))
        .header("host", host)
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/bedrock-agentcore/\
                 aws4_request, SignedHeaders=host, Signature=0"
            ),
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("build the request");
    let response = router.dispatch(request).await;
    let (parts, payload) = response.into_parts();
    Call {
        status: parts.status.as_u16(),
        error_type: parts
            .headers
            .get(ERROR_TYPE_HEADER)
            .and_then(|value| value.to_str().ok())
            .map(ToString::to_string),
        body: serde_json::from_slice(&payload).unwrap_or(Value::Null),
    }
}

/// The unauthorized refusal of a credential call names its error shape in the qualified form on
/// the header, and in the bare form in the body.
#[tokio::test]
async fn the_unauthorized_credential_refusal_qualifies_its_error_type() {
    let router = emulator();
    // The locator this service's wire qualifies an error shape with, so the expectation states
    // the FORM and composes the namespace rather than restating one whole chosen string.
    let locator = service_common::error_type_locator::namespace_locator(WIRE_SHAPE_NAMESPACE);
    let expected = format!("{UNAUTHORIZED_EXCEPTION}{locator}");
    // (case, the body the call carried) — the forms a request provides no name in.
    let without_a_name: [(&str, Value); 4] = [
        (
            "no provider name member at all",
            json!({"workloadIdentityToken": "a-token"}),
        ),
        (
            "a null provider name",
            json!({"workloadIdentityToken": "a-token", "resourceCredentialProviderName": null}),
        ),
        (
            "an empty provider name",
            json!({"workloadIdentityToken": "a-token", "resourceCredentialProviderName": ""}),
        ),
        ("a request carrying nothing at all", json!({})),
    ];
    for (operation, path) in CREDENTIAL_ROUTES {
        for (form, body) in &without_a_name {
            let case = format!("{operation} with {form}");
            let refused = call(&router, path, body.clone()).await;
            assert_eq!(
                refused.status, 401,
                "case {case:?}: expected HTTP 401, got {} with {:?}",
                refused.status, refused.body
            );
            assert_eq!(
                refused.error_type.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {ERROR_TYPE_HEADER} {expected:?}, got {:?}",
                refused.error_type
            );
            // The shape every SDK resolves out of that value is still the error class itself.
            assert_eq!(
                refused
                    .error_type
                    .as_deref()
                    .map(service_common::error_type_locator::header_shape_named),
                Some(UNAUTHORIZED_EXCEPTION),
                "case {case:?}: expected the header to resolve to {UNAUTHORIZED_EXCEPTION}, got \
                 {:?}",
                refused.error_type
            );
            // The body is untouched by the form: it names the bare shape.
            assert_eq!(
                refused.body.get("__type").and_then(Value::as_str),
                Some(UNAUTHORIZED_EXCEPTION),
                "case {case:?}: expected the bare shape in the body, got {:?}",
                refused.body
            );
        }
    }
}

/// The other half of the rule: a refusal the request WALK renders for the same operations keeps
/// the bare shape name the framework's renderers write, so the qualified form is the marking of
/// one refusal path and not of every answer of this surface.
#[tokio::test]
async fn a_walk_refusal_of_the_same_surface_keeps_the_bare_error_type() {
    let router = emulator();
    // A provider name that IS provided and breaks the member's modelled pattern
    // (`CredentialProviderName`, len 1..128, pattern `^[a-zA-Z0-9\-_]+$`), so the call is served
    // past the unauthorized refusal and judged by the walk instead.
    let outside_the_pattern = "not/a/valid/name";
    for (operation, path) in CREDENTIAL_ROUTES {
        let case = format!("{operation} with a name outside its modelled pattern");
        let refused = call(
            &router,
            path,
            json!({
                "workloadIdentityToken": "a-token",
                "resourceCredentialProviderName": outside_the_pattern,
            }),
        )
        .await;
        assert_eq!(
            refused.status, 400,
            "case {case:?}: expected HTTP 400, got {} with {:?}",
            refused.status, refused.body
        );
        let named = refused
            .error_type
            .clone()
            .unwrap_or_else(|| {
                refused
                    .body
                    .get("__type")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            });
        assert_eq!(
            service_common::error_type_locator::header_shape_named(&named),
            VALIDATION_EXCEPTION,
            "case {case:?}: expected {VALIDATION_EXCEPTION}, got {named:?} with {:?}",
            refused.body
        );
        assert_eq!(
            named, VALIDATION_EXCEPTION,
            "case {case:?}: a walk refusal names the bare shape, got {named:?}"
        );
    }
}
