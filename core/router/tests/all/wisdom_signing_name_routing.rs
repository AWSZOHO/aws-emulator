// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: what it read is carried by the suites named below,
//! and this crate's one integration-test target links every service crate, so its compiled
//! code has to stay inside the link budget.
//!
//! What it held, and where it is carried:
//!
//! * the ROUTING half — WHICH of the two views of the shared `wisdom` endpoint claims a
//!   request, route by route, and that a `wisdom`-signed request is dispatched rather than
//!   refused `AmbiguousService` — was never read here in the first place: its own header
//!   said so. [`super::wisdom_qconnect_signing_name_routing`] owns it, over both
//!   registration keys, the routes both models bind, a route only the larger model declares
//!   and the `/tags` space, with the "never a router-level refusal" assertions beside them;
//! * the endpoint-wide REFUSAL WORDING it added on top — that a refusal reads the same
//!   whichever view answered — is a wording rule of the two owning crates, whose own suites
//!   pin the sentence each of their operations refuses with, and of
//!   [`super::assembled_router_refusal_identities`] for what the assembled router itself
//!   answers.
