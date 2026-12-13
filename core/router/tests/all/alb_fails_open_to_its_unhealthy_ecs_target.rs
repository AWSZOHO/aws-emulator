// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of the fail-open differential, whose rule now lives in the crate
//! that owns the topology it drives.
//!
//! The suite that stood here stood an Application Load Balancer up in front of an Amazon ECS
//! service and walked the three answers a client gets as its one target's health moves: the
//! fail-open to a registration the checks rejected with `Target.ResponseCodeMismatch`, the
//! return to `healthy` once the check is pointed at a path the container serves, and the load
//! balancer's own `503` once the group has no target to send the request to. Every one of those
//! assertions is now made, over a REAL connection to the address the load balancer published, by
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/alb_published_address_dialled_by_a_client.rs`,
//! whose crate already links the three services the rule needs (Amazon ECS, Amazon EC2 and
//! Elastic Load Balancing v2) — so nothing of the rule was lost and no second copy of it is kept.
//!
//! Why it is empty rather than gone: this one test target links every service crate of the
//! workspace, and the x86-64 release refuses to link a binary whose code reaches further than the
//! limit the merge gate measures — a binary that does not link blocks every release. A suite whose
//! services are all linked by one service crate's own test target is where that reach is bought
//! without losing coverage. It asserts nothing, on purpose.
