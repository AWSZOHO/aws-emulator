// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! The rule it stated — one locked copy of the JSON reader every service parses a caller's
//! document with, at or past the release that fixes both advisories against its borrowed-window
//! handover — is stated for the whole set of pinned components, this one among them, by
//! `pinned_locked_component_releases`, which carries its crate and its floor as one row of its
//! table. The shared lock reader stays in `workspace_lockfile_covers_every_manifest`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: five suites stating
//! this one rule a component at a time also re-tested the same shared readers with a synthetic
//! table each.
