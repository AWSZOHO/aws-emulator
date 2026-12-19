// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove the ONE Region-scoped resolution every Interconnect call that MUTATES a
//! connection goes through — `UpdateConnection` in both the members it changes,
//! `DeleteConnection` and `AcceptConnectionProposal` — over every Region under test, and
//! every call it made was answered by the Interconnect service beside the one owning the
//! account's Direct Connect gateways: the pair the owning crate's own integration target
//! already mounts on one engine, as its three sibling suites moved there do
//! ([`crate::interconnect_page_cursor_verdict_is_shared`] names one). The reason this
//! suite's own header gave for living here — that the owning crate rooted its integration
//! tests at a hand-declared `tests/all.rs` a fix may not edit — no longer holds: that
//! crate is rooted at `tests/all/main.rs`, which `automod` picks a new suite up from with
//! nothing to declare. The suite now lives there, as
//! `services/service-com-amazonaws-interconnect-interconnect/tests/all/mutable_connection_lookup_is_shared.rs`,
//! with every row and assertion unchanged; nothing of it was dropped.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget; the
//! fixer tool set that wrote it can write a file but not remove one.
