// SPDX-License-Identifier: CC0-1.0

//! Serves the SYSTEM LOG of a job run at the presigned address `GetSystemLogsForJobRun` hands
//! out for it.
//!
//! `GetSystemLogsForJobRunResponse$SystemLogsUrl` is "The URL to download the system logs for
//! the job run", an address a client follows next, and what it names is this emulator's own
//! base URL: the location that operation signs ([`crate::state::job_run_system_logs_url`])
//! leads back here, and this route answers a `GET` on it with the log of the run the address
//! names, read out of the store ([`crate::state::job_run_system_log_at_address`]). Nothing a
//! client is handed leaves the endpoint it is already talking to.
//!
//! The model binds no operation to that path — a download location is the address an API
//! member points at rather than an API call — so the route is claimed through
//! [`smithy_server_runtime::Service::override_operation`] rather than through the generated
//! routing table, exactly as the session's log download is ([`super::session_system_logs`]).
//! It is claimed only for a PRE-SIGNED `GET`, whose signature and expiry window the framework's
//! own request authentication verifies before this route runs; WHICH run an address may reach
//! is then decided by the address itself, against the store that minted it.
//!
//! Nothing here writes: what is served is a projection of the run's record (see that state
//! module), so downloading a log leaves the store exactly as the next caller would have found
//! it.

use ::std::sync::Arc;

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

use crate::service::presigned_downloads::{answer, presigned_download_segments, PLAIN_MEDIA_TYPE};
use crate::state::{
    job_run_in_system_logs_path, job_run_system_log_at_address, SYSTEM_LOGS_MEDIA_TYPE,
};

/// What this route answers an address that leads to no job run of this emulator: the status
/// itself with a one-line reason, for the reason [`PLAIN_MEDIA_TYPE`] gives.
const NO_SYSTEM_LOG: &str = "no job run system log at this location\n";

/// Serves the system log one job run's presigned address names.
///
/// Owns the shared engine, as this service's operations do, because the run it reports is the
/// one that store holds: nothing is copied aside, so a read of the run and a download of its
/// log cannot disagree about it.
pub struct JobRunSystemLogsRoute<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> JobRunSystemLogsRoute<Eng> {
    /// Build the route from the shared engine, as this service's operations are built.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The Region, job name and run id whose system log `req` downloads, or `None` when the
    /// request is not a download this route serves.
    ///
    /// What makes a request one of this service's presigned downloads at all is read in one
    /// place ([`presigned_download_segments`]), which hands back the path the way the signer
    /// wrote it; what this adds is which of those addresses are a job run's system log. Whether
    /// the run the address names is one this endpoint still holds is decided where the store
    /// is, so an address naming a run that is gone is answered exactly as one naming a run that
    /// never existed.
    pub fn claims(
        &self,
        req: &RtRequest,
        signing_name: &str,
    ) -> Option<(String, String, String)> {
        job_run_in_system_logs_path(&presigned_download_segments(req, signing_name)?)
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for JobRunSystemLogsRoute<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The caller's identity is not consulted: a PRE-SIGNED download carries none for this
        // route to hold — what the framework verified before it ran is a signature over this
        // method, this path and this query. WHICH run the address may reach is therefore
        // decided by the address itself, against the store that minted it. The context is read
        // for this service's signing name alone, which is what makes a presigned request one
        // of THIS service's.
        let answered = match self.claims(req, ctx.identity().signing_name()) {
            Some((region, job_name, run_id)) => {
                let served = job_run_system_log_at_address(
                    &*self.engine,
                    &region,
                    &job_name,
                    &run_id,
                    ::std::time::SystemTime::now(),
                );
                match served {
                    Some(log) => answer(200, SYSTEM_LOGS_MEDIA_TYPE, log.into_bytes()),
                    // The address leads to no run of this emulator: this endpoint never held
                    // one under that pair, or no longer does. There is nothing at this
                    // location.
                    None => answer(404, PLAIN_MEDIA_TYPE, NO_SYSTEM_LOG.as_bytes().to_vec()),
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
