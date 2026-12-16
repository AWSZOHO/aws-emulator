// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It paired every crate directory on disk with a `Cargo.lock` entry and started no router and
//! called no service, so nothing it reported was about what the emulator answers. That every
//! service crate on disk is assembled into the router is read by
//! `workspace_assembles_every_service_crate_on_disk`, and the rule this suite read is now read
//! over the same committed files, out of a test binary that links one crate, at
//! `services/smithy-model-embed/tests/all/workspace_lockfile_covers_every_member.rs`: a crate
//! the lock does not carry fails a `--locked` build before anything compiles, so the build
//! reports the lock rather than the crate, and the committed pair is read directly instead.
//! The lock readers the pinned-copy suites use stay in
//! `workspace_lockfile_covers_every_manifest`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
