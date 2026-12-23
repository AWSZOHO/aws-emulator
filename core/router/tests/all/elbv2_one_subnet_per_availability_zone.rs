// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one whose rule the OWNING crate tables, kept because `automod`
//! declares one module per `.rs` file under `tests/all/` and this target refuses a file it
//! cannot declare.
//!
//! What it drove: subnets created through Amazon EC2 in ONE Availability Zone, and the create
//! and the replacement naming two of them refused — "You can specify only one subnet per
//! Availability Zone" — over the whole router on a sized thread.
//!
//! Every rule it read is read elsewhere, over more inputs than its rows spanned:
//!
//! * the RULE itself, and the refusal class and sentence it is answered with, is tabled in the
//!   crate that owns it,
//!   `services/service-com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10/tests/all/subnet_availability_zones.rs`,
//!   directly over what Amazon EC2 reports for the subnets a request names — including the
//!   cases a stood-up zone cannot reach (no EC2 to ask, a subnet EC2 reports no zone for) —
//!   and over the wire path with no EC2 mounted;
//! * that Elastic Load Balancing really RESOLVES the account's network against Amazon EC2 and
//!   answers from what EC2 reported — the zone of each subnet a load balancer is attached to
//!   among them — is [`crate::elbv2_network_resolution`], which stays and drives both services
//!   on one engine.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A second driving of a rule the owning crate already tables is where that
//! reach is bought most cheaply. Nothing here is imported by another suite: the siblings that
//! name this file do so in prose only.
