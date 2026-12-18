// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove an `sts:AssumeRole` refused on the policies in force and read the authorization id
//! its message hands out back through the service that SERVES the authorization details of a
//! refused request — three crates on one engine. The id's resolution through that service is
//! already pinned here by `iam_denial_authorization_details_resolve`, over the one seam every
//! service files such a record through, and this crate's single integration-test target links
//! every service crate, whose compiled code has to stay inside the link budget.
//!
//! What was this suite's own — that an `AssumeRole` denial closes with the pointer naming one
//! authorization id twice, over the classes of refusal and of signing credential — is read in
//! the token service's own crate, whose test target links that service and the identity service
//! alone, at
//! `services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/tests/all/assume_role_denial_authorization_details.rs`.
