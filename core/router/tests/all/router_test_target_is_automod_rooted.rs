// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It read the TEXT of this target's own root — `tests/all/main.rs` declares the directory
//! beside it with `automod`, and no `tests/all.rs` sits beside it, which cargo would reject as
//! a second target named `all` — and started no router and called no service, so it needed
//! none of the service crates this crate's one integration-test target links, whose compiled
//! code has to stay inside the link budget.
//!
//! The rule is now read over the same committed files, beside the other rules about this
//! workspace's declaration roots, in a crate whose test target links that crate alone, at
//! `services/smithy-model-embed/tests/all/workspace_suite_declarations.rs`.
