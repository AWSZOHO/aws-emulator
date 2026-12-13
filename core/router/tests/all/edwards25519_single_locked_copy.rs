// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It read the committed `Cargo.lock` and the committed manifests as TEXT, asserting that
//! the Ed25519 signature crate and the curve arithmetic under it are locked as ONE copy at
//! or past the release this workspace pins — the curve release that fixes the incorrect
//! scalar multiplication and the lowest signature release that resolves it — and that no
//! service manifest states a requirement admitting an earlier one. It started no router and
//! called no service, so it needed none of the service crates this crate's one
//! integration-test target links, whose compiled code has to stay inside the link budget.
//!
//! Both crates, and those two releases, are rows of the pinned-component table of
//! `services/smithy-model-embed/tests/all/workspace_locked_component_pins.rs`, in a crate
//! whose test target links that crate alone; the suite there reads the same two committed
//! files and reports the same states — a second locked copy, a copy outside the bound, and a
//! service manifest requirement that would admit a release pinned away from.
