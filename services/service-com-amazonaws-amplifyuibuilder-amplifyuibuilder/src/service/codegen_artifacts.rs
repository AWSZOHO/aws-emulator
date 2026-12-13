// SPDX-License-Identifier: CC0-1.0

//! Serves the ARTIFACT a settled codegen job published, at the presigned address that job
//! reports.
//!
//! `CodegenJob$asset.downloadUrl` is "the URL to use to access the asset"
//! (`smithy_query(query="shape", shape="CodegenJobAsset")`), an address a client follows
//! next, and what it names is this emulator's own base URL: the location a settled job
//! signs ([`crate::state::ArtifactAddress`]) leads back here, and this route answers a
//! `GET` (or a `HEAD`, which is the same answer without the body) on it with the archive
//! that job's run generated, read out of the store ([`crate::state::codegen_artifact`]).
//! Nothing a client is handed leaves the endpoint it is already talking to.
//!
//! The model binds no operation to that path — a download location is the address an API
//! member points at rather than an API call — so the route is claimed through
//! [`smithy_server_runtime::Service::override_operation`] rather than through the generated
//! routing table. That is also what authenticates it: it is claimed only for a PRE-SIGNED
//! read, whose signature and expiry window the framework's own request authentication
//! verifies before this route runs, exactly as it verifies a modelled operation's request.
//! WHICH job's artifact an address may reach is then decided by the address itself, against
//! the store that published it.
//!
//! Nothing here writes: what is served is the archive the job's record holds, so
//! downloading it leaves the store exactly as the next caller would have found it.

use ::std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse, StatusCode};
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The methods such an address is followed with: the method it was signed for, and the read
/// of the same representation without its body.
const FETCH_METHODS: [&str; 2] = ["GET", "HEAD"];

/// The media type an answer that is not the archive itself carries: the address is followed
/// by a plain HTTP client rather than by an AWS SDK, so a miss is a small JSON document and
/// no API error envelope.
const PLANE_MEDIA_TYPE: &str = "application/json";

/// What this plane answers an address that leads to no artifact of this emulator: one
/// sentence carrying nothing from the request, so a caller cannot probe for the artifacts
/// of jobs it was not handed an address for.
const NO_ARTIFACT_MESSAGE: &str = "The requested codegen artifact does not exist";

/// What it answers a method other than the read of a document.
const METHOD_MESSAGE: &str = "A codegen job's artifact is read by GET or HEAD";

/// What it answers a read that states no presigned authorization for this location.
const UNAUTHORIZED_MESSAGE: &str = "The requested codegen artifact is read through its \
                                    presigned address";

/// Serves the archive the artifact address of one settled codegen job names.
///
/// Owns the shared engine, as this service's operations do, because the artifact it serves
/// is the one that store holds: nothing is copied aside, so a read of the job and a
/// download of its artifact cannot disagree about it.
pub struct CodegenArtifactRoute<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> CodegenArtifactRoute<Eng> {
    /// Build the route from the shared engine, as this service's operations are built.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// Which job's artifact `req` downloads, or `None` when the request is not a download
    /// this route serves.
    ///
    /// Three things make it one: the method, the path, and the SigV4 QUERY presentation of
    /// a presigned request for this service, read through the workspace's one reading of
    /// one (`service_common::sigv4_presentation`) — the question asked before anything is
    /// verified, so that a request stating no such authorization is never served here and
    /// the framework's own verifier decides the rest. Whether the address names an artifact
    /// this store holds is decided where the store is, so an address naming a job that
    /// published none is answered exactly as one naming a job that never existed.
    pub fn claims(
        &self,
        req: &RtRequest,
        signing_name: &str,
    ) -> Option<crate::state::CodegenArtifactTarget> {
        if !FETCH_METHODS.contains(&req.method()) {
            return None;
        }
        let uri: ::http::Uri = req.uri().parse().ok()?;
        if !::service_common::sigv4_presentation::presigned_presentation_is_complete(
            &uri,
            signing_name,
            ::std::time::SystemTime::now(),
        ) {
            return None;
        }
        crate::state::parse_codegen_artifact_path(::service_common::request_path(req.uri()))
    }

    /// The artifact one published address names, or `None` when this store serves nothing
    /// there.
    fn artifact(
        &self,
        target: &crate::state::CodegenArtifactTarget,
    ) -> Option<crate::state::CodegenArtifact> {
        let state = crate::state::service_state(&*self.engine)?;
        let held = state.lock().codegen_artifact(target);
        held
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for CodegenArtifactRoute<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The caller's identity is not consulted: a PRE-SIGNED download carries none for
        // this route to hold — what the framework verified before it ran is a signature
        // over this method, this path and this query. WHICH artifact the address may reach
        // is therefore decided by the address itself, against the store that published it.
        // The context is read for this service's signing name alone, which is what makes a
        // presigned request one of THIS service's.
        let answered = match self.claims(req, ctx.identity().signing_name()) {
            Some(target) => match self.artifact(&target) {
                Some(artifact) => {
                    let body = (req.method() != "HEAD").then(|| artifact.content.to_vec());
                    served(artifact.media_type, artifact.content.len(), body)
                }
                // The address leads to no artifact of this emulator: no job published one
                // there, or this process never held it. There is nothing at this location.
                None => refused(404, NO_ARTIFACT_MESSAGE),
            },
            // Unreachable through an `override_operation` that hands this route only the
            // requests it claims; answered as the framework answers a request that named
            // no operation rather than guessed at.
            None => svc.definition().routing_error_response(req),
        };
        Box::pin(async move { answered })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` keeps the framework's own decision for this service: the address this
        // route serves is SigV4 query-signed, and nothing here may weaken that.
        None
    }
}

/// What this plane answers a request to an artifact address it does not serve: a method
/// other than the read of a document, and a read stating no presigned authorization.
///
/// Reached from [`crate::service::EmulatedService::override_routing_error`], the seam such a
/// request falls to once this route has declined it, so the plane answers for its own
/// addresses rather than leaving the service's modelled routing failure to speak for them.
pub fn declined(req: &RtRequest) -> RtResponse {
    if FETCH_METHODS.contains(&req.method()) {
        return refused(403, UNAUTHORIZED_MESSAGE);
    }
    refused(405, METHOD_MESSAGE)
}

/// The archive itself: its media type, its length, and its bytes for a read that asked for
/// them.
fn served(media_type: &str, length: usize, body: Option<Vec<u8>>) -> RtResponse {
    let mut response = RtResponse::new(
        answered_status(200),
        body.map_or_else(SdkBody::empty, SdkBody::from),
    );
    response
        .headers_mut()
        .insert("content-type", media_type.to_string());
    response
        .headers_mut()
        .insert("content-length", length.to_string());
    response
}

/// One refusal of this plane: the status, and a JSON document carrying the reason.
///
/// The plane is plain HTTPS rather than a modelled operation — the model binds nothing to
/// its path — so it answers in this one small envelope instead of the service's restJson1
/// one, and it is not finished through the service's front door: the headers that door adds
/// belong to the AmplifyUIBuilder API's own responses. Every message is a constant of this
/// module, never anything from the request.
fn refused(status: u16, message: &str) -> RtResponse {
    let body = ::serde_json::json!({ "message": message }).to_string();
    let length = body.len();
    let mut response = RtResponse::new(answered_status(status), SdkBody::from(body));
    response
        .headers_mut()
        .insert("content-type", PLANE_MEDIA_TYPE);
    response
        .headers_mut()
        .insert("content-length", length.to_string());
    response
}

/// A status this plane answers with. Every call site passes a constant of this module, so
/// the conversion cannot fail.
fn answered_status(code: u16) -> StatusCode {
    StatusCode::try_from(code).unwrap_or_else(|_| {
        StatusCode::try_from(500u16).expect("500 is a status every HTTP response may carry")
    })
}
