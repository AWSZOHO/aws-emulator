// SPDX-License-Identifier: CC0-1.0

//! The SIGN-IN SESSION a portal admits a visitor on: what a portal whose `Authorization`
//! is a `CognitoConfig` establishes once the pool's hosted authorization server has
//! authenticated the visitor, and what a later visit is admitted by.
//!
//! "Provide no authorization for your portal. This makes your portal publicly accesible on
//! the web" is what the OTHER alternative of `Authorization` means
//! (`Authorization$None`, `smithy_query(query="shape", shape="Authorization")`), so a
//! portal configured with a user pool is NOT publicly readable: its site is served to a
//! visitor the pool authenticated and to nobody else. The session is what carries that
//! fact from the one visit that completed the authorization-code flow to the next request
//! the same visitor makes (`crate::service::portal`).
//!
//! A session belongs to ONE portal, so it is held on the portal's own record: a session of
//! one portal admits nobody to another, and a portal `DeletePortal` has taken away admits
//! nobody at all because its record is gone with it.
//!
//! Both bounds a store a caller can grow needs are here: the clock ends a session
//! ([`PORTAL_SESSION_LIFETIME`]) and a portal holds at most [`MAX_PORTAL_SESSIONS`] of
//! them, the ones expiring soonest being evicted past that — so repeated sign-ins cannot
//! grow one portal's record without limit.

use super::*;

/// How long one portal sign-in session admits the visitor it was established for.
///
/// A CHOSEN span: nothing AWS publishes states how long a developer portal's own session
/// lasts. What matters is that it ENDS — a visitor is sent back through the pool's
/// authorization server once it has, so admission is not permanent — and that nothing
/// sleeps for it: the instant the session expires is stored and compared against the clock
/// on every visit.
pub const PORTAL_SESSION_LIFETIME: Duration = Duration::from_secs(60 * 60);

/// The most sessions ONE portal holds at once. A visit that completes the flow records
/// one, so this is the bound on the growth a client can drive there; the sessions expiring
/// soonest are evicted past it, and the ones the clock has already ended are swept with the
/// same write.
pub const MAX_PORTAL_SESSIONS: usize = 1_000;

/// One visitor a portal has admitted: who the pool authenticated, and until when.
#[derive(Debug, Clone)]
pub struct PortalSession {
    /// The user pool whose hosted authorization server authenticated the visitor — the
    /// pool the portal's `CognitoConfig` names, so a grant of another pool establishes
    /// nothing here.
    pub user_pool_id: String,
    /// The app client the grant was issued to, which is the portal's own
    /// `CognitoConfig$AppClientId`.
    pub app_client_id: String,
    /// The stored user of that pool the grant authorized.
    pub username: String,
    /// When the session was established, and the instant the clock ends it at.
    pub started_at: SystemTime,
    pub expires_at: SystemTime,
}

impl Portal {
    /// Record `session` and answer the opaque id the visitor carries it by.
    ///
    /// The id is a fresh v4 UUID drawn from the tree's own uuid-backed generator
    /// (`emulator_telemetry::BatchId::random`), so nothing about the session can be read
    /// out of it and no id is guessable from another. Nothing is logged: the id is the
    /// credential the visitor presents.
    pub fn start_session(&mut self, session: PortalSession) -> String {
        let now = session.started_at;
        self.sessions.retain(|_, held| held.expires_at > now);
        while self.sessions.len() >= MAX_PORTAL_SESSIONS {
            let Some(evicted) = self
                .sessions
                .iter()
                .min_by_key(|(_, held)| held.expires_at)
                .map(|(id, _)| id.clone())
            else {
                break;
            };
            self.sessions.remove(&evicted);
        }
        let id = ::emulator_telemetry::BatchId::random().as_str().to_string();
        self.sessions.insert(id.clone(), session);
        id
    }

    /// The live session `id` names as of `now`, or `None` when this portal holds none under
    /// that id or the clock has already ended the one it holds.
    ///
    /// A pure READ: an expired session is computed as gone rather than swept, so a visit
    /// that is refused changes nothing a later visitor sees.
    pub fn session(&self, id: &str, now: SystemTime) -> Option<&PortalSession> {
        self.sessions.get(id).filter(|held| held.expires_at > now)
    }
}
