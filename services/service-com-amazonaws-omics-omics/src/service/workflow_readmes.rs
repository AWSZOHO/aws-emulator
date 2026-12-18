// SPDX-License-Identifier: CC0-1.0

//! Serves the README content behind the address `GetWorkflow` and `GetWorkflowVersion` report
//! for a README export.
//!
//! It is NOT a modelled operation — AWS serves an exported README from a presigned S3 URL, and
//! this emulator serves it at the path it published IN that URL, on its own endpoint, because
//! a URL this service announces has to be one a caller can reach
//! ([`crate::state::workflow_readme`] states the address and reads it back). It only READS:
//! the content is whatever `readmeMarkdown` last handed this service for the record the
//! address names, so a fetch after an update reads the updated content and no fetch changes
//! anything a later caller sees.
//!
//! The plane declares the SIGNATURE SCHEME the emulator verifies ([`README_AUTH_SCHEMES`]), so
//! the front door holds a fetch to the credential the announced URL carries: the address is
//! PRESIGNED, a presigned request carries its SigV4 credential in the QUERY rather than in an
//! `Authorization` header, and the emulator verifies every request signature itself — so the
//! signature, its expiry and the method and path it was minted for are checked before any
//! content is served.

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use aws_smithy_types::body::SdkBody;
use smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};
use std::sync::Arc;

/// The name this plane's calls are recorded under in this service's access log.
///
/// Not a modelled operation name — the fetch names none — so it reads as what it is: the
/// serving of the README address a read of a workflow announced.
const AUDIT_NAME: &str = "GetWorkflowReadmeContent";

/// The signature scheme a fetch of this address is verified under: the one this emulator's
/// front door verifies, which is the scheme every modelled operation of this model declares
/// (`smithy_query(query="service_info")` reports `authSchemes: [sigv4]`).
const README_AUTH_SCHEMES: &[&str] = &["aws.auth#sigv4"];

/// What this plane answers for an address no README content is held for.
///
/// The address is laid out as a path-style object URL, and this is the wording an object store
/// answers a fetch of a key it holds nothing at with.
const NO_SUCH_KEY_CODE: &str = "NoSuchKey";

/// The message that refusal carries.
const NO_SUCH_KEY_MESSAGE: &str = "The specified key does not exist.";

/// What it answers for a method a README fetch does not serve.
const METHOD_NOT_ALLOWED_CODE: &str = "MethodNotAllowed";

/// The message that refusal carries.
const METHOD_NOT_ALLOWED_MESSAGE: &str =
    "The specified method is not allowed against this resource.";

/// Serves the README content of one workflow, or of one of its versions, from the store this
/// service's operations read and write.
pub(crate) struct WorkflowReadmes<Eng> {
    /// The SAME shared engine the generated entry threads into every operation — not a second
    /// copy of the store.
    engine: Arc<Eng>,
}

impl<Eng> WorkflowReadmes<Eng> {
    /// Mount this plane on the shared engine.
    pub(crate) fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for WorkflowReadmes<Eng> {
    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // A request to this address names no modelled operation, so the router has none to
        // read the schemes from and falls back to this one. Naming it is what makes the
        // router verify the signature the announced URL carries in its query before this
        // plane serves anything: an unsigned fetch of the address is refused by the front
        // door, not served.
        Some(README_AUTH_SCHEMES)
    }

    fn run<'r>(
        &'r self,
        _svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The content is READ, so `GET` carries it and `HEAD` reports its length without
            // the bytes; anything else is refused as the method it is.
            let with_body = match req.method() {
                "GET" => true,
                "HEAD" => false,
                _ => {
                    crate::state::audit(
                        AUDIT_NAME,
                        ctx,
                        crate::state::AuditOutcome::ValidationRefused,
                        None,
                    );
                    return readme_error(
                        405,
                        METHOD_NOT_ALLOWED_CODE,
                        METHOD_NOT_ALLOWED_MESSAGE,
                    );
                }
            };
            let target = crate::state::parse_readme_target(service_common::request_path(
                req.uri(),
            ));
            let held = target.as_ref().and_then(|target| {
                let state = crate::state::service_state(&*self.engine)?;
                let store = state.lock();
                let workflow = store.workflow(&target.workflow_id)?;
                match &target.version_name {
                    Some(version_name) => workflow
                        .versions
                        .get(version_name)
                        .and_then(|version| version.readme_markdown.clone()),
                    None => workflow.readme_markdown.clone(),
                }
            });
            // An address whose record this store holds no README content for — a workflow or
            // version that is gone, or one no `readmeMarkdown` was ever given — names no
            // content, and so does a path that is none of this store's addresses.
            let Some(content) = held else {
                crate::state::audit(
                    AUDIT_NAME,
                    ctx,
                    crate::state::AuditOutcome::NotFound,
                    target.as_ref().map(|target| target.workflow_id.as_str()),
                );
                return readme_error(404, NO_SUCH_KEY_CODE, NO_SUCH_KEY_MESSAGE);
            };
            crate::state::audit(
                AUDIT_NAME,
                ctx,
                crate::state::AuditOutcome::Reported,
                target.as_ref().map(|target| target.workflow_id.as_str()),
            );
            readme_response(&content, with_body)
        })
    }
}

/// Serve one README's content: its own bytes, under its own length and media type.
///
/// `with_body` is false for a `HEAD`, which reports that metadata without the content.
fn readme_response(content: &str, with_body: bool) -> RtResponse {
    let body = if with_body {
        SdkBody::from(content.to_string())
    } else {
        SdkBody::empty()
    };
    let mut response = RtResponse::new(readme_status(200), body);
    response
        .headers_mut()
        .insert("content-type", crate::state::README_MEDIA_TYPE);
    response
        .headers_mut()
        .insert("content-length", content.len().to_string());
    response
}

/// One refusal of a README fetch, in this service's own JSON error envelope: the path is not a
/// modelled operation, so there is no modelled error to render.
fn readme_error(code: u16, error_code: &str, message: &str) -> RtResponse {
    let body = ::serde_json::json!({ "__type": error_code, "message": message }).to_string();
    let mut response = RtResponse::new(readme_status(code), SdkBody::from(body));
    response
        .headers_mut()
        .insert("content-type", "application/json");
    response
        .headers_mut()
        .insert("x-amzn-errortype", error_code.to_string());
    response
}

/// A status this plane answers with. Every call site passes a constant, so the conversion
/// cannot fail.
fn readme_status(code: u16) -> StatusCode {
    StatusCode::try_from(code).expect("the readme plane's statuses are valid constants")
}

/// Whether the request addresses README content this plane serves.
///
/// The STORE the path opens with is what makes a request this plane's: an address this service
/// announced is addressed to its own endpoint, which every modelled operation is addressed to
/// as well. The record under it is not part of that reading, so an address naming a record
/// this store holds no content for is answered by the plane as the content it does not hold,
/// not by the router as a request naming no operation.
pub(crate) fn addresses_readme_content(req: &RtRequest) -> bool {
    crate::state::addresses_readme_store(service_common::request_path(req.uri()))
}
