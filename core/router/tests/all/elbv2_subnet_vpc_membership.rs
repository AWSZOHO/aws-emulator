// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one whose rule the OWNING crate tables, kept because `automod`
//! declares one module per `.rs` file under `tests/all/` and this target refuses a file it
//! cannot declare.
//!
//! What it drove: two VPCs created through Amazon EC2, a load balancer in one of them, and
//! every placement mixing in a subnet of the other refused — "All subnets must belong to the
//! same VPC" — over the whole router on a sized thread.
//!
//! Every rule it read is read elsewhere, over more inputs than its rows spanned:
//!
//! * the RULE itself, and the refusal class and sentence it is answered with, is tabled in the
//!   crate that owns it,
//!   `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/subnet_vpc_membership.rs`,
//!   directly over what Amazon EC2 reports for the subnets a request names — including the
//!   cases a stood-up VPC cannot reach (no EC2 to ask, a subnet EC2 reports no VPC for) — and
//!   over the wire path with no EC2 mounted;
//! * that Elastic Load Balancing really RESOLVES the account's network against Amazon EC2 and
//!   answers from what EC2 reported — the VPC a load balancer's subnets belong to among them,
//!   and a security group of ANOTHER VPC refused on the same reading — is
//!   [`crate::elbv2_network_resolution`], which stays and drives both services on one engine.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A second driving of a rule the owning crate already tables is where that
//! reach is bought most cheaply. Nothing here is imported by another suite: the siblings that
//! name this file do so in prose only.
