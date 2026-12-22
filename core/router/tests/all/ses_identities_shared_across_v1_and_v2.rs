// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that an email identity belongs to the ACCOUNT rather than to the API that
//! recorded it: an identity recorded through any of the three APIs over that one set is listed
//! and reported by all of them, each in its own spelling of the verification status, a domain
//! identity's TXT `VerificationToken` is reported through the API that models one and stays the
//! stored value across reads, and a delete served on any surface removes it from all of them.
//!
//! The four services sharing the `ses` signing name are mounted on one engine, and the same
//! rows are driven over the same in-process transport, in the crate that owns the v2 surface:
//! `services/service-com-amazonaws-sesv2-simpleemailservice-v2/tests/all/
//! identities_shared_across_surfaces.rs`, whose test target links those crates alone — all four
//! are dependencies of it already, and the suite takes its XML readers and its query-component
//! encoder from the ones that crate's own test binary states once, so the move grew no second
//! copy of them.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the x86-64 link budget a release is
//! refused past: a suite a single service crate's target can run belongs in that crate.
