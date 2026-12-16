// SPDX-License-Identifier: CC0-1.0

//! Serves the Spark monitoring DASHBOARD of a session at the presigned address
//! `GetDashboardUrl` hands out for it.
//!
//! `GetDashboardUrlResponse$Url` is "The URL for the Spark monitoring dashboard", an address a
//! client follows next, and what it names is this emulator's own base URL: the location that
//! operation signs ([`crate::state::session_dashboard_url`]) leads back here, and this route
//! answers a `GET` on it with the dashboard of the session the address names, read out of the
//! store ([`crate::state::session_dashboard_at_address`]). Nothing a client is handed leaves
//! the endpoint it is already talking to.
//!
//! The model binds no operation to that path — a dashboard is the artifact an API member
//! points at rather than an API call — so the route is claimed through
//! [`smithy_server_runtime::Service::override_operation`] rather than through the generated
//! routing table, exactly as the download of a session's system log is
//! ([`super::session_system_logs`]). It is claimed only for a PRE-SIGNED `GET`, whose signature
//! and expiry window the framework's own request authentication verifies before this route
//! runs; WHICH session an address may reach is then decided by the address itself, against the
//! store that minted it.
//!
//! Nothing here writes: what is served is a projection of the session's record (see that state
//! module), so opening a dashboard leaves the store exactly as the next caller would have found
//! it.

use ::std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use crate::service::presigned_downloads::{answer, presigned_download_segments, PLAIN_MEDIA_TYPE};
use crate::state::{
    session_dashboard_at_address, session_in_dashboard_path, SESSION_DASHBOARD_MEDIA_TYPE,
};

/// What this route answers an address that leads to no session of this emulator: the status
/// itself with a one-line reason, for the reason [`PLAIN_MEDIA_TYPE`] gives.
const NO_DASHBOARD: &str = "no session dashboard at this location\n";

/// Serves the dashboard one session's presigned address names.
///
/// Owns the shared engine, as this service's operations do, because the session it reports is
/// the one that store holds: nothing is copied aside, so a read of the session and a fetch of
/// its dashboard cannot disagree about it.
pub struct SessionDashboardRoute<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> SessionDashboardRoute<Eng> {
    /// Build the route from the shared engine, as this service's operations are built.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The Region and session id whose dashboard `req` fetches, or `None` when the request is
    /// not a fetch this route serves.
    ///
    /// What makes a request one of this service's presigned downloads at all is read in one
    /// place ([`presigned_download_segments`]), which hands back the path the way the signer
    /// wrote it; what this adds is which of those addresses are a session's dashboard. Whether
    /// the session the address names is one this endpoint still holds is decided where the store
    /// is, so an address naming a deleted session is answered exactly as one naming a session
    /// that never existed.
    pub fn claims(&self, req: &RtRequest, signing_name: &str) -> Option<(String, String)> {
        session_in_dashboard_path(&presigned_download_segments(req, signing_name)?)
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for SessionDashboardRoute<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The caller's identity is not consulted, for the reason the system-log route gives: a
        // PRE-SIGNED fetch carries none for this route to hold — what the framework verified
        // before it ran is a signature over this method, this path and this query. WHICH
        // session the address may reach is therefore decided by the address itself, against the
        // store that minted it.
        let answered = match self.claims(req, ctx.identity().signing_name()) {
            Some((region, session_id)) => {
                let served = session_dashboard_at_address(
                    &*self.engine,
                    &region,
                    &session_id,
                    ::std::time::SystemTime::now(),
                );
                match served {
                    Some(dashboard) => answer(
                        200,
                        SESSION_DASHBOARD_MEDIA_TYPE,
                        dashboard.into_bytes(),
                    ),
                    // The address leads to no session of this emulator: this endpoint never
                    // held one under that id, or no longer does. There is nothing at this
                    // location.
                    None => answer(404, PLAIN_MEDIA_TYPE, NO_DASHBOARD.as_bytes().to_vec()),
                }
            }
            // Unreachable through an `override_operation` that hands this route only the
            // requests it claims; answered as the framework answers a request that named no
            // operation rather than guessed at.
            None => svc.definition().routing_error_response(req),
        };
        Box::pin(async move { answered })
    }

    fn auth_schemes(&self) -> Option<&'static [&'static str]> {
        // `None` keeps the framework's own decision for this service: the address this route
        // serves is SigV4 query-signed, and nothing here may weaken that.
        None
    }
}
