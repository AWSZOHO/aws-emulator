// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is pinned by the two suites named
//! below, and this crate's one integration-test target links every service crate, so its
//! compiled code has to stay inside the link budget.
//!
//! Its DISPATCH half — that the `Version` field of an `awsQuery` envelope decides which of
//! the two Elastic Load Balancing models behind the shared `elasticloadbalancing` front door
//! serves it, that an action only one model declares is served or refused there, that a pair
//! neither resolves is refused `400 InvalidAction` in that model's own `awsQuery` XML rather
//! than the router's JSON, that the ELBv2 model stays reachable under the key naming IT, and
//! that both front doors read and write the ONE store — is pinned over eighteen rows
//! spanning the same three axes (the key signed for, the version named, which model declares
//! the action), through the same two services mounted on one engine, by
//! `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/shared_endpoint_routing.rs`,
//! beside `declared_action_set.rs` in that same crate, which drives the whole declared action
//! set through those front doors.
//!
//! Its CLAIM half — that exactly one service claims each request of the shared signing name,
//! whichever signal resolves the key — is pinned by
//! [`super::elb_shared_name_claims_its_own_wire_surface`], the one table of that rule for the
//! family: its rows ask the same `can_handle` question over all THREE services that publish
//! the name, over the same signals (a credential scope, a presigned query scope, an
//! unsigned request's `Host` label), the same endpoint hosts (the shared one, the ELBv2 one,
//! ELB Proxy's own, a bare emulator socket, a host of no service of the family) and both
//! routing keys, and then drives those same rows through the WHOLE assembled router.
