// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! Where the identity-based half of a DynamoDB data-plane decision sits in the order a request
//! is served in — before the request's keys are read against the table's key schema — is pinned
//! in the owning service's own crate, at
//! `services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/identity_scope_precedes_key_validation.rs`,
//! which mounts IAM, STS and DynamoDB on one engine and drives them over the same router, row
//! for row and assertion for assertion.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite whose three
//! services are all reachable from the owning crate's own test target (STS is a dependency of
//! that service, IAM a dev-dependency of it) spends none of that budget there.
