// SPDX-License-Identifier: CC0-1.0

//! The SESSIONS this front door is serving right now.
//!
//! A statement of this API is run by a session, and a client can ask the server which sessions
//! it is serving: PostgreSQL's `pg_stat_activity` is "one row per server process, showing
//! information related to the current activity of that process", which is how a client finds
//! out whether a statement of an earlier call is still running. The answer has to come from a
//! RECORD of what this front door is serving, so this module is that record: a call registers
//! the session serving it before it reaches the data plane and the registration is dropped when
//! the call is answered, so the rows the view reports are the sessions there actually are —
//! including a call whose statement is WAITING (`super::sleep_builtin`) and one whose statement
//! was carried on past a timeout (`super::Database::run_within`), both of which outlive the
//! lock the data plane is served under and neither of which this record could report by
//! guessing.
//!
//! BOUNDED: a registration is one call's, so the record holds at most as many as there are
//! calls in flight, and never more than [`MAX_TRACKED_SESSIONS`] — a call past that is served
//! exactly as it would be and is simply not reported, rather than growing the record without
//! limit. Nothing here holds a lock while a statement runs: the record is its own small lock,
//! taken to add, to drop and to read a row and released at once.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// How many sessions this front door reports at once.
pub const MAX_TRACKED_SESSIONS: usize = 64;

/// One session this front door is serving: the backend serving it, what it is serving, and the
/// statement it is running.
#[derive(Debug, Clone)]
pub struct Session {
    /// The identifier this front door gives the backend serving the session.
    ///
    /// Minted here rather than read from the host: one process runs every database of this
    /// emulator, so the process it runs in identifies no backend of it, while the view's rows
    /// have to be told apart — and a statement asking which backend is serving it
    /// (`pg_backend_pid()`) is answered with this same identifier.
    pub backend: i64,
    /// The database the call addressed, under the name the call named it by; empty for a call
    /// that named none.
    pub database: String,
    /// The database user the call authenticated as; empty where no call resolved one.
    pub user: String,
    /// The statement the session is running.
    pub query: String,
}

/// Every session this front door is serving right now.
///
/// A handle on the one record, cloned wherever it is read or added to: the state holds it and
/// hands a clone to each call's budget, so a statement reading the view reads the same record
/// every other call registers in.
#[derive(Debug, Clone, Default)]
pub struct Sessions(Arc<Mutex<Vec<Session>>>);

impl Sessions {
    /// Register the session serving `query` against `database` as `user`, and keep it
    /// registered until the answer is given — which is when the registration this hands back is
    /// dropped.
    #[must_use]
    pub fn serving(&self, database: &str, user: &str, query: &str) -> ServedSession {
        let backend = next_backend();
        let mut held = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if held.len() < MAX_TRACKED_SESSIONS {
            held.push(Session {
                backend,
                database: database.to_string(),
                user: user.to_string(),
                query: query.to_string(),
            });
        }
        drop(held);
        ServedSession {
            sessions: self.clone(),
            backend,
        }
    }

    /// Every session registered now, in the order they were registered.
    #[must_use]
    pub fn running(&self) -> Vec<Session> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Drop the registration of the backend `backend`.
    fn answered(&self, backend: i64) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|session| session.backend != backend);
    }
}

/// One session's registration, held for as long as the call it serves.
///
/// Dropped on EVERY path the call can take — the answer, a refusal, an early return, a panic —
/// because it is dropped by going out of scope: a record of sessions that are no longer there
/// would be exactly the wrong answer to the question the view is asked.
#[derive(Debug)]
pub struct ServedSession {
    sessions: Sessions,
    backend: i64,
}

impl ServedSession {
    /// The backend serving this session, which is what a statement of it reports for itself.
    #[must_use]
    pub fn backend(&self) -> i64 {
        self.backend
    }
}

impl Drop for ServedSession {
    fn drop(&mut self) {
        self.sessions.answered(self.backend);
    }
}

/// The next backend identifier, from the ONE counter this front door mints them from.
///
/// Process-wide and only ever increasing, so two sessions served at the same instant — on one
/// database or on several — are two backends, and an identifier is never handed out twice.
fn next_backend() -> i64 {
    static NEXT: AtomicI64 = AtomicI64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the record holds the sessions this front door is serving — one row per call while
    /// it is being served, each on a backend of its own — and a call that has been answered is
    /// in no row of it.
    #[test]
    fn the_record_holds_the_sessions_being_served() {
        let sessions = Sessions::default();
        assert!(
            sessions.running().is_empty(),
            "case \"nothing being served\": expected no session, got {:?}",
            sessions.running()
        );

        let first = sessions.serving("appdb", "master", "SELECT 1");
        let second = sessions.serving("", "master", "SELECT 2");
        let running = sessions.running();
        assert_eq!(
            running.len(),
            2,
            "case \"two calls being served\": expected two sessions, got {running:?}"
        );
        assert_ne!(
            first.backend(),
            second.backend(),
            "case \"two calls being served\": each is a backend of its own, got {running:?}"
        );
        assert_eq!(
            (
                running[0].database.as_str(),
                running[0].user.as_str(),
                running[0].query.as_str(),
                running[0].backend,
            ),
            ("appdb", "master", "SELECT 1", first.backend()),
            "case \"the first call's row\": expected what the call is serving, got {running:?}"
        );

        drop(first);
        let running = sessions.running();
        assert_eq!(
            running
                .iter()
                .map(|session| session.backend)
                .collect::<Vec<i64>>(),
            vec![second.backend()],
            "case \"one call answered\": only the other call is still being served, got \
             {running:?}"
        );
        drop(second);
        assert!(
            sessions.running().is_empty(),
            "case \"both calls answered\": expected no session, got {:?}",
            sessions.running()
        );
    }

    /// RULE: the record is bounded — a call past [`MAX_TRACKED_SESSIONS`] is served exactly as
    /// it would be and is simply not reported, so no stream of calls can grow it without limit.
    #[test]
    fn the_record_is_bounded() {
        let sessions = Sessions::default();
        let held: Vec<ServedSession> = (0..MAX_TRACKED_SESSIONS + 8)
            .map(|index| sessions.serving("appdb", "master", &format!("SELECT {index}")))
            .collect();
        assert_eq!(
            sessions.running().len(),
            MAX_TRACKED_SESSIONS,
            "case \"more calls than the record holds\": expected it capped at \
             {MAX_TRACKED_SESSIONS}"
        );
        // Every call still got a backend of its own, whether or not its row is reported.
        let backends: std::collections::HashSet<i64> =
            held.iter().map(ServedSession::backend).collect();
        assert_eq!(
            backends.len(),
            held.len(),
            "case \"more calls than the record holds\": every call is still its own backend"
        );
        drop(held);
        assert!(
            sessions.running().is_empty(),
            "case \"every call answered\": expected no session, got {:?}",
            sessions.running()
        );
    }
}
