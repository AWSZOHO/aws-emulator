// SPDX-License-Identifier: CC0-1.0

//! The Spark monitoring DASHBOARD of ONE interactive session: the document it is, the address
//! it is reached at, and what a fetch of that address answers.
//!
//! `GetDashboardUrl` "Retrieves the URL for the Spark monitoring dashboard for a Glue resource"
//! and answers one member, `Url` — "The URL for the Spark monitoring dashboard". So the
//! operation hands out an ADDRESS rather than the dashboard itself, and the three halves of
//! that live here, exactly as they do for a session's system log
//! ([`super::session_logs`]) — the other document this service hands out an address for:
//!
//! * WHAT the dashboard shows ([`SessionEntry::dashboard`]): the session's own record,
//!   rendered — the runtime its create asked for, the status it is in and since when, how far
//!   the code submitted to it has got, and each statement its runtime took up with the state
//!   that statement came to rest in. Every line is read off the stored record
//!   ([`SessionEntry`]), so the dashboard cannot show anything the session's own reads
//!   (`GetSession`, `GetStatement`) do not also report.
//! * WHERE it is reached ([`session_dashboard_url`]): an address PRESIGNED against this
//!   emulator's own signer for [`SESSION_DASHBOARD_URL_VALIDITY`], so a caller that follows it
//!   reaches the emulator that answered rather than a console this emulator does not serve, and
//!   the address stops working once that validity has passed. It names the Region and the
//!   session it is the dashboard of, which together are the whole address of a session
//!   ([`ComAmazonawsGlueAwsglueState::sessions`]), so no two sessions share one address.
//! * WHAT a fetch of that address answers ([`session_dashboard_at_address`]): the dashboard of
//!   the session the address names, as of the instant it is fetched — so what a client opens is
//!   this emulator's own record of that session and never a document invented for the fetch. An
//!   address naming a session this endpoint no longer holds answers nothing, and the route that
//!   serves it reports that as a location with nothing at it
//!   ([`crate::service::session_dashboard`]).
//!
//! Nothing here writes: the dashboard is a projection of the session's record, so handing out
//! its address and serving it leave the store exactly as the next caller would have found it.
//! The statuses the CLOCK had already made due are materialised on a COPY of the record when a
//! fetch renders it, which is the same thing a read of the session reports
//! ([`SessionEntry::settle_if_due`]) and changes nothing stored.

use super::*;

/// The path segment the Spark monitoring dashboard of one session is served at, below the
/// Region and the id that address that session.
pub const SESSION_DASHBOARD_PATH_SEGMENT: &str = "dashboard";

/// The media type the dashboard is served as: the document [`SessionEntry::dashboard`] renders
/// is lines of text, because this emulator runs no Spark web UI — what it can report of a
/// session's execution is the record it holds for it.
pub const SESSION_DASHBOARD_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

/// How long an address this service hands out for a session's dashboard stays valid: the same
/// span it signs the address of that session's system log for
/// ([`SESSION_LOGS_URL_VALIDITY`]), because both are addresses of one session's own documents
/// on this emulator and Glue publishes a validity for neither.
pub const SESSION_DASHBOARD_URL_VALIDITY: Duration = SESSION_LOGS_URL_VALIDITY;

/// The path, on this emulator, the dashboard of the session `session_id` of `region` is served
/// at. Decoded, as the signer takes it, and read back by the route that serves it
/// ([`session_in_dashboard_path`]).
///
/// The Region is part of the path for the reason it is part of a system log's
/// ([`session_system_logs_path`]): a session is served only through the endpoint that created
/// it, so two Regions may each hold a session under one id and each of those has a dashboard of
/// its own.
#[must_use]
pub fn session_dashboard_path(region: &str, session_id: &str) -> String {
    format!(
        "/{SESSION_LOGS_PATH_PREFIX}/{region}/{session_id}/{SESSION_DASHBOARD_PATH_SEGMENT}"
    )
}

/// The Region and session id whose dashboard `segments` are the path of, or `None` when they
/// are the path of no dashboard of this service.
///
/// `segments` are the path's segments percent-DECODED, which is the view the signer built the
/// address from, so an id that had to be encoded names the same session here as in the record.
#[must_use]
pub fn session_in_dashboard_path(segments: &[String]) -> Option<(String, String)> {
    match segments {
        [prefix, region, session_id, kind]
            if prefix == SESSION_LOGS_PATH_PREFIX
                && kind == SESSION_DASHBOARD_PATH_SEGMENT
                && !region.is_empty()
                && !session_id.is_empty() =>
        {
            Some((region.clone(), session_id.clone()))
        }
        _ => None,
    }
}

/// The presigned address the dashboard of the session `session_id` of `region` is reached at —
/// what `GetDashboardUrlResponse$Url` reports for that session.
///
/// Query-signed by this emulator's own signer for [`SESSION_DASHBOARD_URL_VALIDITY`]: a caller
/// that follows it reaches the emulator that answered — the route that serves it is
/// [`crate::service::session_dashboard`] — and the address carries the instant it was signed
/// and how long it stays valid, so it expires rather than addressing a dashboard for ever.
///
/// `None` when the request cannot be signed, which the answering call reports as its modelled
/// server error rather than an address that verifies nowhere.
#[must_use]
pub fn session_dashboard_url(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    session_id: &str,
) -> Option<String> {
    let path = session_dashboard_path(region, session_id);
    let request = ::smithy_server_runtime::SignedUrlRequest::new(
        ::http::Method::GET,
        ctx.identity().signing_name(),
        &path,
    );
    match ctx.url_signer().sign(request, SESSION_DASHBOARD_URL_VALIDITY) {
        Ok(url) => Some(url.as_str().to_string()),
        Err(error) => {
            ::tracing::warn!(
                error = ?error,
                "a Glue session's dashboard URL could not be presigned",
            );
            None
        }
    }
}

/// The dashboard a fetch of the address of the session `session_id` of `region` answers at
/// `now`, or `None` where this emulator holds no such session.
///
/// Read out of the one store every session-addressed operation reads, so what a client opens
/// cannot disagree with what `GetSession` and `GetStatement` report. The statuses the clock had
/// already made due are materialised on a COPY of the record, so the dashboard shows what the
/// clock had reached and the fetch itself writes nothing.
#[must_use]
pub fn session_dashboard_at_address<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    region: &str,
    session_id: &str,
    now: SystemTime,
) -> Option<String> {
    let state = super::service_state(engine)?;
    let mut session = {
        let store = state.lock();
        store.session(region, session_id)?.clone()
    };
    session.settle_if_due(now);
    session.settle_due_statements(now);
    Some(session.dashboard())
}

/// What the dashboard calls the session it reports on, and each figure it shows: the member of
/// the record the figure is read off, spelled as the modelled `Session` shape spells it, so a
/// client reading the dashboard and a client reading `GetSession` read one vocabulary.
const DASHBOARD_HEADING: &str = "Spark monitoring dashboard";

impl SessionEntry {
    /// This session's DASHBOARD: what its own record says its remote Spark runtime is doing.
    ///
    /// Rendered from the stored record and nothing else — the runtime the create asked for, the
    /// status the session is in and the instant it entered it ([`Self::status_since`]), the
    /// share of the code submitted to it that has finished ([`Self::progress`]), and each
    /// statement its runtime took up with the state it reached — so two renderings of one
    /// unchanged record are one document, and a statement or a status the record does not carry
    /// is shown by no line. The CODE a statement submitted is not written out — its size is —
    /// for the reason a system log leaves it out: what a statement wrote is the statement's own
    /// output, which `GetStatement` reports.
    #[must_use]
    pub fn dashboard(&self) -> String {
        let mut lines = vec![
            format!("{DASHBOARD_HEADING}: session {}", self.id),
            format!("SessionType: {}", self.session_type),
            format!(
                "Status: {} since {}",
                self.status,
                log_instant(self.status_since)
            ),
            format!("CreatedOn: {}", log_instant(self.created_on)),
            format!("Progress: {}", self.progress()),
        ];
        if let Some(completed_on) = self.completed_on {
            lines.push(format!("CompletedOn: {}", log_instant(completed_on)));
        }
        if let Some(glue_version) = &self.glue_version {
            lines.push(format!("GlueVersion: {glue_version}"));
        }
        if let Some(worker_type) = &self.worker_type {
            lines.push(format!("WorkerType: {worker_type}"));
        }
        if let Some(number_of_workers) = self.number_of_workers {
            lines.push(format!("NumberOfWorkers: {number_of_workers}"));
        }
        if let Some(max_capacity) = self.max_capacity {
            lines.push(format!("MaxCapacity: {max_capacity}"));
        }
        lines.push(format!("Statements: {}", self.statements.len()));
        for statement in &self.statements {
            lines.push(format!(
                "Statement {}: {} ({} characters of code)",
                statement.id,
                statement.state,
                statement.code.chars().count()
            ));
        }
        lines
            .into_iter()
            .map(|line| format!("{line}\n"))
            .collect::<String>()
    }
}
