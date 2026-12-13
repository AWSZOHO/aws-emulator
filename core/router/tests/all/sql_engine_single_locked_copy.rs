// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It read the committed `Cargo.lock` and the committed manifests as TEXT, asserting that the
//! SQL engine binding and the native library it links are locked as ONE copy at or past the
//! release this workspace pins, and that no service manifest states a requirement admitting
//! the line that pin replaced. It started no router and called no service, so it needed none
//! of the service crates this crate's one integration-test target links, whose compiled code
//! has to stay inside the link budget.
//!
//! Both crates are rows of the pinned-component table of
//! `services/smithy-model-embed/tests/all/workspace_locked_component_pins.rs`, in a crate
//! whose test target links that crate alone; the requirement rule is read there as well, over
//! every service manifest that declares either crate.
