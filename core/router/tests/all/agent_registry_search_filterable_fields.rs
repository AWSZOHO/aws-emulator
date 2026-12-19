// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a suite that MOVED.
//!
//! What it held — every field an Agent Registry metadata filter may name resolving to the
//! value the record carries for it, and a name outside that set being refused with the set
//! enumerated in its declared order — needs the Agent Registry control and data planes and
//! nothing else: it mounted those two on a router of its own rather than the assembled one.
//! It moved unchanged, assertion for assertion, into
//! `services/service-com-amazonaws-agentregistrycontrol-agentregistrycontrol/tests/all/search_filterable_fields.rs`,
//! where both planes are mounted on one router over one shared engine exactly as
//! `core/router/src/lib.rs` mounts them — so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget:
//! a suite that needs ONE service's planes belongs in that service's own test binary.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test;
//! the next change to touch this directory should delete it.
