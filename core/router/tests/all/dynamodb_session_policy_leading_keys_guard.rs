// SPDX-License-Identifier: CC0-1.0

//! A MOVED suite, intentionally empty.
//!
//! What it held — a partition-scoped session policy on the DynamoDB data plane, and what IAM's
//! set qualifiers say about a call that addresses no partition at all — is pinned in the crate
//! that owns the decision, at
//! `services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/session_policy_leading_keys_guard.rs`,
//! which mounts the same three services on one engine and drives them over the same router,
//! row for row and assertion for assertion. Nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget
//! the merge gate measures: a suite whose services are ALL reachable from the owning crate's
//! own test target (STS is a dependency of that service, IAM a dev-dependency of it) spends
//! none of that budget there. The siblings that moved the same way for the same reason are
//! `dynamodb_session_policy_authorization.rs` and `dynamodb_session_policy_projection_scope.rs`.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
