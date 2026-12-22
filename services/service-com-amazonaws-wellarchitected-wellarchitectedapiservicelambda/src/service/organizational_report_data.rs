// SPDX-License-Identifier: CC0-1.0

//! Serves the DATA ARTIFACT of an Organizational Report at the presigned address
//! `GetAgentOrganizationalReportData` hands out for it.
//!
//! `GetAgentOrganizationalReportDataResponse$downloadUrl` is "Presigned URL that can be used
//! to download the artifact", an address a client follows next, and what it names is this
//! emulator's own base URL: the location that operation signs
//! ([`crate::state::organizational_report_data_url`]) leads back here, and this route
//! answers a `GET` on it with the artifact of the report the address names, written in the
//! format the address names, read out of the store
//! ([`crate::state::organizational_report_artifact_at_address`]). Nothing a client is handed
//! leaves the endpoint it is already talking to.
//!
//! The model binds no operation to that path — a download location is the address an API
//! member points at rather than an API call — so the route is claimed through
//! [`smithy_server_runtime::Service::override_operation`] rather than through the generated
//! routing table. It is claimed only for a PRE-SIGNED `GET`, whose signature and expiry
//! window the framework's own request authentication verifies before this route runs; WHICH
//! report an address may reach is then decided by the address itself, against the store that
//! minted it.
//!
//! Nothing here writes, beyond the deletions the reports' own retention had already made due
//! — the same write every read of a report performs — so downloading an artifact leaves the
//! store exactly as the next caller would have found it.

use ::std::sync::Arc;

use ::aws_smithy_runtime_api::http::{
    Request as RtRequest, Response as RtResponse, StatusCode,
};
use ::aws_smithy_types::body::SdkBody;
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, Service};

/// The method such an address is followed with, which is the method it was signed for.
const FETCH_METHOD: &str = "GET";

/// The media type an answer that is not the artifact itself carries: the address is followed
/// by a plain HTTP client rather than by an AWS SDK, so a miss is a line of text and no API
/// error envelope.
const PLAIN_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

/// What this route answers an address that leads to no artifact of this emulator: the status
/// itself with a one-line reason, for the reason [`PLAIN_MEDIA_TYPE`] gives.
const NO_REPORT_DATA: &str = "no Organizational Report data at this location\n";

/// Serves the artifact one report's presigned address names.
///
/// Owns the shared engine, as this service's operations do, because the report it serves is
/// the one that store holds: nothing is copied aside, so the call that handed out the
/// address and the fetch of it cannot disagree about the report.
pub struct OrganizationalReportDataRoute<Eng> {
    engine: Arc<Eng>,
}

impl<Eng: Send + Sync + 'static> OrganizationalReportDataRoute<Eng> {
    /// Build the route from the shared engine, as this service's operations are built.
    pub fn new(engine: Arc<Eng>) -> Self {
        Self { engine }
    }

    /// The Region, report id and format whose artifact `req` downloads, or `None` when the
    /// request is not a download this route serves.
    ///
    /// Two things make it one: the method the address was signed for, and the SigV4 QUERY
    /// presentation of a presigned request for this service (the shared reading of one,
    /// `service_common::sigv4_presentation`) — whose signature and window the framework's own
    /// request authentication verifies before a route runs; this only decides whether the
    /// request LOOKS like one of those downloads. What it names is then read from the path
    /// the signer wrote ([`crate::state::organizational_report_data_in_path`]).
    pub fn claims(
        &self,
        req: &RtRequest,
        signing_name: &str,
    ) -> Option<(String, String, &'static str)> {
        if req.method() != FETCH_METHOD {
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
        // The segments percent-DECODED, which is the view the signer built the address from,
        // so an id that had to be encoded names the same report here as in the record.
        let segments: Vec<String> = ::service_common::request_path(req.uri())
            .strip_prefix('/')
            .unwrap_or_default()
            .split('/')
            .map(::service_common::percent_decode_path_label)
            .collect();
        crate::state::organizational_report_data_in_path(&segments)
    }
}

impl<Eng: Send + Sync + 'static> ErasedOperation for OrganizationalReportDataRoute<Eng> {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        // The caller's identity is not consulted: a PRE-SIGNED download carries none for this
        // route to hold — what the framework verified before it ran is a signature over this
        // method, this path and this query. WHICH report the address may reach is therefore
        // decided by the address itself, against the store that minted it. The context is read
        // for this service's signing name alone, which is what makes a presigned request one
        // of THIS service's.
        let answered = match self.claims(req, ctx.identity().signing_name()) {
            Some((region, report_id, format)) => {
                let served = crate::state::organizational_report_artifact_at_address(
                    &*self.engine,
                    &region,
                    &report_id,
                    format,
                    ::std::time::SystemTime::now(),
                );
                match (
                    served,
                    crate::state::organizational_report_media_type(format),
                ) {
                    (Some(artifact), Some(media_type)) => answer(200, media_type, artifact),
                    // The address leads to no artifact of this emulator: this endpoint never
                    // held that report, no longer does, or holds one the pipeline has not
                    // finished writing. There is nothing at this location.
                    _ => answer(404, PLAIN_MEDIA_TYPE, NO_REPORT_DATA.as_bytes().to_vec()),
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

/// One answer of this route: the bytes, their media type and their length.
fn answer(status: u16, media_type: &str, body: Vec<u8>) -> RtResponse {
    let length = body.len();
    let mut response = RtResponse::new(answered_status(status), SdkBody::from(body));
    response
        .headers_mut()
        .insert("content-type", media_type.to_string());
    response
        .headers_mut()
        .insert("content-length", length.to_string());
    response
}

/// A status this route answers with. Every call site passes a constant, so the conversion
/// cannot fail.
fn answered_status(code: u16) -> StatusCode {
    StatusCode::try_from(code).expect("a served address answers constant statuses")
}
