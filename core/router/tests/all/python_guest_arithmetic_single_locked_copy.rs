// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! The rule it stated — one locked copy of each crate of the Python guest's arbitrary-precision
//! arithmetic, each below the first release this toolchain cannot compile, and every manifest
//! requiring one of them accepting the locked copy and refusing that release — is stated for the
//! whole set of pinned components, this one among them, by `pinned_locked_component_releases`,
//! which carries its crates, its ceiling and the manifest that states the release this
//! workspace takes as one row of its table. The shared lock and manifest readers stay in
//! `workspace_lockfile_covers_every_manifest`, and the EXACT pin the substrate's own manifest
//! carries stays in `python_guest_integer_arithmetic_single_locked_copy`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: five suites stating
//! this one rule a component at a time also re-tested the same shared readers with a synthetic
//! table each.
