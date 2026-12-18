// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It read the alerts MediaTailor holds against a resource over HTTP, and mounted THAT
//! service alone — so it needed none of the other service crates this crate's one
//! integration-test target links, whose compiled code has to stay inside the link budget.
//!
//! The same rule is now driven the same way, request for request, in the crate that owns
//! it, at
//! `services/service-com-amazonaws-mediatailor-mediatailor/src/state/alerts_read_over_the_wire.rs`.
