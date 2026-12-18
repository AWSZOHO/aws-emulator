// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It read the completion barrier a waiting client builds on `Deployment$State` — a client
//! re-reads a deployment until `State` is one of the members no further transition follows and
//! only then reads the configuration — over rows differing in how the release is paced, how it
//! ends and therefore which terminal member releases the wait. Both AppConfig APIs are mounted
//! on one engine by the AppConfig crate's own suites, so the rule is read there instead:
//! `services/service-com-amazonaws-appconfig-amazonappconfig/tests/all/deployment_state_barrier_releases.rs`
//! drives the barrier itself over those same axes and checks the two projections a poller has
//! agree once the release has settled, `deployment_state_wire_form` pins each member's wire
//! token, and what a settled or withdrawn release leaves in service is read through a
//! configuration session by `deployment_tick_directive` and `get_configuration`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
