// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests,
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/ecs_container_log_reads.rs`,
//! where CloudWatch Logs is mounted beside Amazon ECS on the same engine exactly as the
//! production router mounts them — the way every other `awslogs` suite of that crate reads
//! what the driver delivered. Every round and every one of the three reads it makes
//! (`DescribeLogStreams`, `GetLogEvents`, `FilterLogEvents`) moved with it, unchanged.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
