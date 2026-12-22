// SPDX-License-Identifier: CC0-1.0

//! The ONE thing the identities CREDENTIAL surface decides before it reads anything else of a
//! request: whether the call named the credential provider to speak for at all.
//!
//! Three operations exchange a workload identity token for a credential a provider holds —
//! `GetResourceApiKey`, `GetResourceOauth2Token` and `GetResourcePaymentToken`, each binding
//! `resourceCredentialProviderName` beside the token (source: `smithy_query(query="operation",
//! operation="GetResourceApiKey")` and the same for the other two) — and each models
//! `UnauthorizedException` (HTTP 401) as well as `ValidationException` (HTTP 400).
//!
//! THE RULE: the provider name is part of WHO the call speaks for, not a value to be judged
//! against a constraint, so a request that provides none — no member, a null one, or an empty
//! string — is refused as UNAUTHORIZED (401) naming that requirement, ahead of the length and
//! pattern the member's own shape declares. A request that DOES provide one is served
//! normally, and a value that breaks the member's modelled constraints is the input-constraint
//! refusal it has always been.
//!
//! That ordering is why this lives on a routing seam rather than in a handler: the request
//! walk refuses a modelled constraint BEFORE any handler runs, so an empty value would never
//! reach the operation to be judged as an authorization failure. The route below is handed
//! only the requests of these three paths that provide no name; every other request of them
//! resolves through the generated routing table exactly as before — a body the service cannot
//! parse at all included, which is refused for being unparseable rather than for the member
//! nobody could read out of it.
//!
//! # The FORM this refusal names its error shape in
//!
//! This refusal is NOT the request walk's: it is answered ahead of it, in the envelope this
//! surface words itself — the capitalised `Message` key below among its marks. The shape it
//! names is marked the way every other answer of this service marks one: the BARE shape name on
//! `x-amzn-errortype`, and the same bare shape in the body's `__type` discriminator. That header
//! value is what an SDK resolves the modelled error class from, so a value carrying anything
//! after the shape name resolves to no modelled shape and a typed catch block never fires.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use aws_smithy_types::body::SdkBody;
use serde_json::Value;
use service_common::error_type_locator::{ERROR_TYPE_HEADER, SHAPE_DISCRIMINATOR};
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The modelled URIs of the three operations of this surface (source:
/// `smithy_query(query="operation", operation="GetResourceApiKey,GetResourceOauth2Token,\
/// GetResourcePaymentToken")`, each a `POST` with no label in its URI).
const CREDENTIAL_SURFACE_PATHS: [&str; 3] = [
    "/identities/api-key",
    "/identities/oauth2/token",
    "/identities/payment/token",
];

/// The member each of them names the credential provider to speak for in.
const PROVIDER_NAME_MEMBER: &str = "resourceCredentialProviderName";

/// How that surface words a call that provides no credential provider to speak for: entirely
/// fixed text, naming the requirement and no value of the request.
const PROVIDER_NAME_REQUIRED_MESSAGE: &str = "CredentialProviderName must be provided";

/// The modelled error such a call earns, and the status its `@httpError` gives it.
const UNAUTHORIZED_EXCEPTION: &str = "UnauthorizedException";

/// See [`UNAUTHORIZED_EXCEPTION`].
const UNAUTHORIZED_STATUS: u16 = 401;

/// The key this refusal carries its sentence under. RECORDED: the member the model declares
/// is lowercase `message` (source: `smithy_query(query="shape", shape="UnauthorizedException")`),
/// and this surface answers the capitalised spelling, which is what a client reads the
/// sentence from. AWS SDKs accept either spelling, so the recorded one is served.
const MESSAGE_KEY: &str = "Message";

/// The media type this service's error envelope is served as.
const JSON_MEDIA_TYPE: &str = "application/json";

/// The method all three of them bind, so a request of any other method on one of these paths
/// is left to the routing table to answer as it answers an unbound route.
const CREDENTIAL_SURFACE_METHOD: &str = "POST";

/// Whether `req` is a call of this surface that provides no credential provider to speak for,
/// and so the one request the route below serves.
///
/// Read off the request as it arrived, because the refusal has to be made ahead of the walk
/// that would otherwise judge the member against its modelled constraints. Everything else —
/// another path, another method, a body this emulator cannot read as bytes, and a body that
/// is no JSON the service can parse — is left to the generated routing table and the walk
/// behind it.
pub fn refuses_for_a_missing_provider_name(req: &RtRequest) -> bool {
    let path = service_common::request_path(req.uri());
    if req.method() != CREDENTIAL_SURFACE_METHOD || !CREDENTIAL_SURFACE_PATHS.contains(&path) {
        return false;
    }
    // A body this emulator cannot read as bytes is not one to decide anything from: the
    // request walk reads it and answers whatever it finds.
    let Some(body) = req.body().bytes() else {
        return false;
    };
    !provides_a_provider_name(body)
}

/// Whether the `body` of such a call provides a credential provider name.
///
/// A name is provided when the member carries a non-empty string. A member the body does not
/// carry at all, and one carrying `null`, provide none — and neither does a body that carries
/// no member because there is nothing in it at all. A member carrying some OTHER kind of
/// value does provide one as far as this decision goes: what is wrong with it is its type,
/// which the request walk reports. So does a body that is no JSON at all: a body the service
/// cannot parse is refused for THAT, by the walk, rather than for the member nobody could
/// read out of it.
fn provides_a_provider_name(body: &[u8]) -> bool {
    if body.is_empty() {
        return false;
    }
    let Ok(document) = serde_json::from_slice::<Value>(body) else {
        return true;
    };
    match document.get(PROVIDER_NAME_MEMBER) {
        None | Some(Value::Null) => false,
        Some(Value::String(name)) => !name.is_empty(),
        Some(_) => true,
    }
}

/// The route that answers a call of this surface which provides no credential provider name.
///
/// It holds no state: the answer is the same fixed refusal for every such call, and nothing of
/// the request is read into it.
pub struct CredentialProviderNameRequired;

impl ErasedOperation for CredentialProviderNameRequired {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // Nothing of the request is read: the refusal names the requirement and no value.
        let _ = (svc, req, ctx);
        Box::pin(async move { unauthorized_response() })
    }

    // No override: `None` defers to the auth schemes the model gives the operation the
    // request's routing key names, which is the operation this route stands in front of — so
    // the emulator's own front door verifies the caller before this refusal is reached.
}

/// The whole answer: the modelled 401, the error type on the header `restJson1` resolves an
/// error shape from — the bare shape name, the only form an SDK resolves a modelled shape from
/// (see the module docs) — and the sentence in the body, which names the same bare shape in its
/// discriminator.
fn unauthorized_response() -> RtResponse {
    let mut body = serde_json::Map::new();
    body.insert(
        SHAPE_DISCRIMINATOR.to_string(),
        Value::from(UNAUTHORIZED_EXCEPTION),
    );
    body.insert(
        MESSAGE_KEY.to_string(),
        Value::from(PROVIDER_NAME_REQUIRED_MESSAGE),
    );
    let mut response = RtResponse::new(
        // The status is the one the model gives `UnauthorizedException`, a constant, so this
        // conversion cannot fail.
        StatusCode::try_from(UNAUTHORIZED_STATUS).expect("401 is a valid status code"),
        SdkBody::from(Value::Object(body).to_string()),
    );
    let headers = response.headers_mut();
    headers.insert("content-type", JSON_MEDIA_TYPE);
    headers.insert(ERROR_TYPE_HEADER, UNAUTHORIZED_EXCEPTION);
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a body provides a credential provider name only when the member carries a
    /// non-empty string.
    #[test]
    fn only_a_non_empty_name_is_a_provided_one() {
        // (case, the request body as it arrived, whether it provides a name)
        let rows: [(&str, &str, bool); 9] = [
            (
                "a named provider",
                r#"{"workloadIdentityToken":"t","resourceCredentialProviderName":"github"}"#,
                true,
            ),
            (
                "a name of one character",
                r#"{"resourceCredentialProviderName":"a"}"#,
                true,
            ),
            (
                "an empty name",
                r#"{"workloadIdentityToken":"t","resourceCredentialProviderName":""}"#,
                false,
            ),
            (
                "a null name",
                r#"{"resourceCredentialProviderName":null}"#,
                false,
            ),
            ("no such member at all", r#"{"workloadIdentityToken":"t"}"#, false),
            ("an empty object", "{}", false),
            ("no body at all", "", false),
            (
                "a body the service cannot parse, which the walk refuses for that",
                "{not json at all",
                true,
            ),
            (
                "a member of another type, which the walk judges",
                r#"{"resourceCredentialProviderName":7}"#,
                true,
            ),
        ];
        for (case, body, expected) in rows {
            let provided = provides_a_provider_name(body.as_bytes());
            assert_eq!(
                provided, expected,
                "case {case:?}: expected provided={expected}, got {provided}"
            );
        }
    }

    /// RULE: the refusal is the modelled 401 of this surface, naming the requirement, with its
    /// error shape named BARE both on the header and in the body — the one form an SDK resolves
    /// a modelled error class from.
    #[test]
    fn the_refusal_is_the_modelled_unauthorized_answer() {
        let response = unauthorized_response();
        assert_eq!(
            response.status().as_u16(),
            UNAUTHORIZED_STATUS,
            "case \"a call providing no provider name\": expected HTTP {UNAUTHORIZED_STATUS}, \
             got {}",
            response.status().as_u16()
        );
        assert_eq!(
            response.headers().get(ERROR_TYPE_HEADER),
            Some(UNAUTHORIZED_EXCEPTION),
            "case \"a call providing no provider name\": expected the bare error shape \
             {UNAUTHORIZED_EXCEPTION:?}, got {:?}",
            response.headers().get(ERROR_TYPE_HEADER)
        );
        let body: Value = serde_json::from_slice(
            response.body().bytes().expect("an in-memory body"),
        )
        .expect("the refusal body is JSON");
        assert_eq!(
            body.get(SHAPE_DISCRIMINATOR).and_then(Value::as_str),
            Some(UNAUTHORIZED_EXCEPTION),
            "case \"a call providing no provider name\": the body names the bare shape, got \
             {body:?}"
        );
        assert_eq!(
            body.get(MESSAGE_KEY).and_then(Value::as_str),
            Some(PROVIDER_NAME_REQUIRED_MESSAGE),
            "case \"a call providing no provider name\": expected the requirement under \
             {MESSAGE_KEY:?}, got {body:?}"
        );
    }
}
