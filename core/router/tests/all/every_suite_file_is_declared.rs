// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It read the TEXT of this workspace's committed declaration roots — every suite file beside
//! a root is named by that root, because a file no root declares is compiled nowhere — and
//! started no router and called no service, so it needed none of the service crates this
//! crate's one integration-test target links, whose compiled code has to stay inside the link
//! budget.
//!
//! The rule is now read over the same committed files, beside the other rules about those
//! roots, in a crate whose test target links that crate alone, at
//! `services/smithy-model-embed/tests/all/workspace_suite_declarations.rs`.
