// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It read the committed `Cargo.lock` and the committed manifests as TEXT, asserting that the
//! Python guest's arbitrary-precision arithmetic crates are each locked as ONE copy at the
//! release the interpreter is built against and BELOW the first release whose declared
//! `rust-version` is ahead of this toolchain, and that the substrate's manifest states that
//! pin exactly. It started no router and called no service, so it needed none of the service
//! crates this crate's one integration-test target links, whose compiled code has to stay
//! inside the link budget.
//!
//! Those crates are rows of the pinned-component table of
//! `services/smithy-model-embed/tests/all/workspace_locked_component_pins.rs`, each carrying
//! that floor and that refused release, in a crate whose test target links that crate alone.
