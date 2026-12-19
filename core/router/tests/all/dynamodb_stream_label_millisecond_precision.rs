// SPDX-License-Identifier: CC0-1.0

//! A MOVED suite, intentionally empty.
//!
//! What it held — a DynamoDB stream's LABEL rendered at fixed millisecond precision, on the
//! streams service's own consumer surface and on the table that publishes to it, over every
//! sub-second component an instant can carry and every `StreamViewType` the model declares —
//! is pinned in the crate that owns the publishing side, at
//! `services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/stream_label_millisecond_precision.rs`,
//! which mounts both services on one engine and drives them over the same router, row for row
//! and assertion for assertion. Nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget
//! the merge gate measures: a suite whose two services are BOTH reachable from the owning
//! crate's own test target (the DynamoDB Streams crate is a dependency of that service, which
//! is how a table registers the stream it publishes to) spends none of that budget there. The
//! siblings that moved the same way for the same reason are
//! `dynamodb_identity_scope_precedes_key_validation.rs` and
//! `dynamodb_session_policy_authorization.rs`.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
