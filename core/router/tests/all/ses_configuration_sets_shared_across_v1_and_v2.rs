// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the rule that a configuration set belongs to the ACCOUNT rather than to the API
//! that recorded it: a set recorded through either Amazon SES surface is described and listed
//! by both, a second create of its name on the other surface is the naming conflict it is, an
//! option written through one surface is reported by the other in that API's own spelling of
//! it, a delete served on either surface removes it from both, and the Amazon Pinpoint Email
//! API answers for the same sets.
//!
//! The four services sharing the `ses` signing name are mounted on one engine, and the same
//! rows are driven over the same in-process transport, in the crate that owns the v2 surface:
//! `services/service-com-amazonaws-sesv2-simpleemailservice-v2/tests/all/
//! configuration_sets_shared_across_surfaces.rs`, whose test target links those crates alone —
//! all four are dependencies of it already, and the suite takes its XML readers and its
//! query-component encoder from the ones that crate's own test binary states once, so the move
//! grew no second copy of them.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the x86-64 link budget a release is
//! refused past: a suite a single service crate's target can run belongs in that crate.
