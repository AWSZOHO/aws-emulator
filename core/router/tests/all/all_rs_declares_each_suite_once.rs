// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It read the TEXT of this workspace's committed declaration roots — each crate holding a
//! root that compiles its suites, and each list declaring every suite once, through a
//! `#[path]` naming a file that exists — and started no router and called no service, so it
//! needed none of the service crates this crate's one integration-test target links, whose
//! compiled code has to stay inside the link budget.
//!
//! Those rules are now read over the same committed files, together with the two rules its
//! readers served (`every_suite_file_is_declared`,
//! `workspace_assembles_every_service_crate_on_disk`) and the router's own root
//! (`router_test_target_is_automod_rooted`), in a crate whose test target links that crate
//! alone, at `services/smithy-model-embed/tests/all/workspace_suite_declarations.rs`.
