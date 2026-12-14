// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It drove the interactive-session flow — a session created as a role this account's IAM
//! holds, polled to `READY`, a cell run on it, polled to its terminal state, every statement
//! address that session answers as its id space moves, and the delete that makes each of them a
//! miss — over the assembled router. Both services it reached are mounted on one engine by the
//! Glue crate's own suites, so the whole flow is driven there instead, with the same table and
//! the same polling:
//! `services/service-com-amazonaws-glue-awsglue/tests/all/polled_session_statement_id_space.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
