// SPDX-License-Identifier: CC0-1.0

//! WHERE a viewer request that states an `Origin` is served, and where it is not: the boundary
//! between what this plane ADMITS ([`super::viewer_admission`]) and what the emulator's own
//! FRONT DOOR refuses.
//!
//! The two are different questions, and reading one as the other is what makes a CORS response
//! headers policy look like an access gate.
//!
//! * What this PLANE admits is the question CloudFront answers, and its answer never depends on
//!   a `CorsConfig`: a viewer read is served whatever `Origin` it states, and the policy only
//!   selects the `Access-Control-*` headers the answer carries. That is the rule
//!   [`super::viewer_admission`] states and the address a distribution PUBLISHES applies
//!   ([`crate::state::edge_endpoint`]) — the address `Distribution$DomainName` carries, which
//!   is the one a viewer of CloudFront is handed and dials.
//! * What the emulator's own FRONT DOOR refuses is a question about the machine this emulator
//!   runs on: its endpoint is reachable from a page the developer's browser visits, so a
//!   request whose browser-set headers say a browser sent it from another site is refused
//!   there before any service sees it, whatever the service would have answered. That refusal
//!   is the emulator's, not CloudFront's; it is widened, if ever, by the operator who starts
//!   the process and never by a configuration a request wrote.
//!
//! So the address at which this plane's own answer to an `Origin`-bearing viewer read is
//! observable is the one the distribution publishes, and a request carrying a browser's own
//! same-origin classification is served at either. Both halves are asserted on the wire, where
//! the real front door decides them rather than a reading restated here, in
//! `tests/all/edge_cors_policy_is_never_an_access_gate.rs`.
