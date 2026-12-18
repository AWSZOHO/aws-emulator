// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read the Classic Elastic Load Balancing SAMPLE-POLICY CATALOGUE — `DescribeLoadBalancerPolicies`
//! with no `LoadBalancerName` — which is a rule of ONE service, and it is pinned there over a
//! wider table than this suite carried: the owning crate's
//! `services/service-com-amazonaws-elasticloadbalancing-elasticloadbalancing-v7/tests/all/sample_policy_catalog.rs`
//! reports every predefined configuration under the documented prefix, each described by the whole
//! attribute set of its policy type in the published order, and
//! `described_load_balancer_policies.rs` beside it carries the same describe's other halves. The one
//! thing this suite added — that the request reaches the Classic model through the shared
//! `elasticloadbalancing` front door at all — is pinned for the whole family by
//! [`super::elb_shared_name_claims_its_own_wire_surface`], whose rows include the query root post at
//! either API version.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a suite that needs a
//! single service costs that budget nothing where it belongs.
