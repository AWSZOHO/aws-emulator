// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It read the committed `Cargo.lock` as TEXT, asserting that the JSON reader every service
//! parses a caller's document with is locked as ONE copy, at or past the release that carries
//! both fixes to its borrowed-window handover. The lock entry is the only place that floor can
//! be stated: the one declaration of the crate is the root manifest's bare caret on major 1,
//! which a fix may not edit.
//!
//! It started no router and called no service, so it needed none of the service crates this
//! crate's one integration-test target links, whose compiled code has to stay inside the link
//! budget. That crate is a row of the pinned-component table of
//! `services/smithy-model-embed/tests/all/workspace_locked_component_pins.rs`, carrying the
//! same floor, in a crate whose test target links that crate alone.
