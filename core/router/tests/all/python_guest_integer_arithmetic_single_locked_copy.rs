// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It read the committed `Cargo.lock` and the committed manifests as TEXT, asserting that
//! the Python guest's integer arithmetic — the pinned crate and the crates it is built out
//! of — is locked as ONE copy at the release the substrate's own pin names, and that the
//! substrate's manifest states that pin EXACTLY rather than as a requirement a resolve may
//! walk forward. It started no router and called no service, so it needed none of the
//! service crates this crate's one integration-test target links, whose compiled code has to
//! stay inside the link budget.
//!
//! Those crates are now rows of the pinned-component table of
//! `services/smithy-model-embed/tests/all/workspace_locked_component_pins.rs`, in a crate
//! whose test target links that crate alone; the exact-pin rule is read there as well, over
//! the same manifest.
