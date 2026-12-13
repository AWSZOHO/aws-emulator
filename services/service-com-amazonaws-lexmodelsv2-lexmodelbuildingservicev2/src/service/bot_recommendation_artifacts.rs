// SPDX-License-Identifier: CC0-1.0

//! Serves a bot recommendation's artifacts at the pre-signed URLs
//! `DescribeBotRecommendation` hands out for them.
//!
//! A finished recommendation reports `botLocaleExportUrl`, "the presigned URL link of the
//! recommended bot definition", and `associatedTranscriptsUrl`, "the presigned url link of
//! the associated transcript"; the location this emulator keeps those artifacts at is this
//! emulator itself: the read signs a URL addressing the path
//! [`crate::state::bot_recommendation_artifact_path`] gives each one, so the URL leads back
//! here and verifies, and this route answers a `GET` on that address with the bytes the job
//! assembled when it was recorded.
//!
//! The model binds no operation to those paths — an artifact is not an API call, it is what
//! the API points at — so the route is claimed through
//! [`smithy_server_runtime::Service::override_operation`], and the path space it lives in
//! through [`smithy_server_runtime::Service::can_handle`], rather than through the generated
//! routing table. It is claimed only for a PRE-SIGNED request, whose signature and expiry
//! window the framework verifies before the route runs; WHICH artifact the address reaches is
//! then decided by the stored recommendations, so an address naming a job this store no
//! longer holds, or one that has not reached the status in which its results are there,
//! reaches no artifact.
//!
//! It only READS: a download neither records nor settles anything beyond the status
//! transitions the clock already owed the stored jobs.

use std::sync::Arc;

use aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use smithy_server_runtime::{http, BoxFuture, ErasedOperation, OperationContext, Service};

use super::download_plane::{
    download_response, is_presigned, DOWNLOAD_METHOD, PLAIN_MEDIA_TYPE,
};

/// What this route answers an address that names no artifact this emulator holds: a
/// pre-signed download URL is fetched by a plain HTTP client rather than by an AWS SDK, so
/// the answer is the status itself with a one-line reason, and no API error envelope.
const NO_ARTIFACT: &str = "no bot recommendation artifact at this location\n";

/// Serves the download of one bot recommendation's artifacts.
///
/// Owns the shared engine, as an operation does, because the bytes it serves are the ones the
/// stored job carries: nothing is held beside the recommendations, so a download and a read
/// of the same recommendation cannot disagree about what it found.
pub struct BotRecommendationArtifactRoute<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> BotRecommendationArtifactRoute<Eng> {
    /// Build the route from the shared engine, as this service's operations are built.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The artifact `req` asks for, or `None` when the request is not a download this route
    /// serves.
    ///
    /// Two things make it one: the path, read back by the same rule the address is built from
    /// ([`crate::state::addressed_bot_recommendation_artifact`]), and the SigV4 query
    /// authentication of a pre-signed request. Whether a job is HELD at that address is not
    /// decided here but where the jobs are (see [`Self::stored_artifact`]).
    pub fn claims(
        &self,
        req: &RtRequest,
    ) -> Option<crate::state::AddressedBotRecommendationArtifact> {
        if req.method() != DOWNLOAD_METHOD || !is_presigned(req.uri()) {
            return None;
        }
        crate::state::addressed_bot_recommendation_artifact(service_common::request_path(
            req.uri(),
        ))
    }

    /// Whether `parts` addresses the artifact path space at all — the claim
    /// [`smithy_server_runtime::Service::can_handle`] makes, so a URL this service handed out
    /// is not answered as a request naming no operation.
    pub fn claims_path(&self, parts: &http::request::Parts) -> bool {
        crate::state::addresses_bot_recommendation_artifact(parts.uri.path())
    }

    /// The bytes the artifact that address names carries, or `None` when this store serves
    /// nothing there: it holds no recommendation at that address — one it never recorded, or
    /// one it no longer keeps — or the job has not reached the status in which its results
    /// are there.
    ///
    /// The status is read SETTLED, so a job whose completion the clock has already made due
    /// is downloadable here exactly when `DescribeBotRecommendation` announces it.
    fn stored_artifact(
        &self,
        addressed: &crate::state::AddressedBotRecommendationArtifact,
    ) -> Option<::bytes::Bytes> {
        let state = crate::state::service_state(&*self.engine)?;
        let mut store = state.lock();
        let recommendation = store.settled_addressed_bot_recommendation(addressed)?;
        // The bytes are refcounted, so what is taken out of the critical section is a handle
        // on the job's own artifact rather than a copy of it.
        recommendation
            .available()
            .then(|| recommendation.artifact(addressed.artifact))
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for BotRecommendationArtifactRoute<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The context is not consulted, because a PRE-SIGNED fetch carries no caller identity
        // for it to hold: what the framework verified before this route ran is a signature
        // over this method, this path and this query. WHICH artifact the address reaches is
        // decided by the stored recommendations alone.
        let answer = match self.claims(req) {
            Some(addressed) => match self.stored_artifact(&addressed) {
                Some(bytes) => {
                    download_response(200, crate::state::EXPORT_ARCHIVE_MEDIA_TYPE, bytes)
                }
                None => download_response(
                    404,
                    PLAIN_MEDIA_TYPE,
                    ::bytes::Bytes::from_static(NO_ARTIFACT.as_bytes()),
                ),
            },
            // Unreachable through an `override_operation` that hands this route only the
            // requests it claims; answered as the framework answers a request that named no
            // operation rather than guessed at.
            None => svc.definition().routing_error_response(req),
        };
        Box::pin(async move { answer })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` keeps the framework's own decision for this service: the URL this route
        // serves is SigV4 query-signed, and nothing here may weaken that.
        None
    }
}
