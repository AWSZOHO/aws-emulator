// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! The rule it stated — one locked copy of the SQL engine binding and of the native SQLite
//! library it links, each at or past the release this workspace pins, and every service
//! manifest declaring the binding requiring that release — is stated for the whole set of
//! pinned components, this one among them, by `pinned_locked_component_releases`, which carries
//! its crates, its floors and the release it refuses as one row of its table. The shared lock
//! and manifest readers stay in `workspace_lockfile_covers_every_manifest`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: five suites stating
//! this one rule a component at a time also re-tested the same shared readers with a synthetic
//! table each.
