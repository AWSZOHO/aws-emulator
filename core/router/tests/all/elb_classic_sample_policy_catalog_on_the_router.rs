// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read SELECTING from the Classic Elastic Load Balancing sample-policy catalogue — a
//! `PolicyNames` list over a describe naming no load balancer — which is a rule of ONE service, and
//! the owning crate pins it over the same dimensions this suite varied (how many names a request
//! carries, which of them, in which order, a name repeated, and a name the set does not carry,
//! refused `PolicyNotFound` with the sentence naming it):
//! `services/service-com-amazonaws-elasticloadbalancing-elasticloadbalancing-v7/tests/all/sample_policy_catalog.rs`.
//! That it reaches the Classic model through the shared `elasticloadbalancing` front door is pinned
//! for the whole family by [`super::elb_shared_name_claims_its_own_wire_surface`].
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that needs a
//! single service costs that budget nothing where it belongs.
