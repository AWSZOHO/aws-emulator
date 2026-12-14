// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it is a strict subset of
//! [`crate::polled_session_statement_id_space`].
//!
//! It drove the interactive-session flow on the service's own clock — a session polled to
//! `READY`, one cell run and polled to its terminal state, then the statement addresses that
//! session answers — which that suite drives with the same polling, the same id-space table
//! over a space that MOVES as a second cell is run, the role the account's IAM holds, and the
//! delete that makes every address a miss. Keeping both would run the same flow twice.
