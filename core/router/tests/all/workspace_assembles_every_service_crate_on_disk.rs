// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It read the TEXT of the root manifest's members list against the service-crate directories
//! on disk — a directory the list does not name is built by nothing, so that service answers no
//! request and no test of it runs — and started no router and called no service, so it needed
//! none of the service crates this crate's one integration-test target links, whose compiled
//! code has to stay inside the link budget.
//!
//! The rule is now read over the same committed files, beside the rules about this workspace's
//! declaration roots, in a crate whose test target links that crate alone, at
//! `services/smithy-model-embed/tests/all/workspace_suite_declarations.rs`.
