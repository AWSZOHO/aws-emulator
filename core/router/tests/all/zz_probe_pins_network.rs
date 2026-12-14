// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept for the reason
//! [`crate::zz_probe_started_estate`] is.
//!
//! It drove what an AVAILABLE cache holds against a client tearing its network down: the cache
//! subnet group its node is placed in, the subnet that node sits in, the VPC and security group
//! that subnet belongs to, and the member cluster of its replication group — each row the same
//! pinning read from one resource of the estate. The estate, the plumbing and the readers are
//! [`crate::ec2_elasticache_cache_subnet_group_pins_its_occupied_subnets`]'s, which asserts the
//! other half of that pinning — a group's membership cannot be modified off a subnet a node
//! occupies — and keeps the harness this file read.
//!
//! It asserts nothing, on purpose.
