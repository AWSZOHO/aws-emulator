// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! The SCOPE a credential was minted with, on the DynamoDB data plane — a session policy can
//! only take permissions away, and a refusal ends at the document that withheld the grant — is
//! pinned in the owning service's own crate, at
//! `services/service-com-amazonaws-dynamodb-dynamodb-20120810/tests/all/session_policy_authorization.rs`,
//! which mounts IAM, STS and DynamoDB on one engine and drives them over the same router, row
//! for row and assertion for assertion.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite whose three
//! services are all reachable from the owning crate's own test target (STS is a dependency of
//! that service, IAM a dev-dependency of it) spends none of that budget there.
