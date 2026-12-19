// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests,
//! `services/service-com-amazonaws-ecs-amazonec2containerservicev20141113/tests/all/ecs_task_stop_follows_the_end_of_its_program.rs`,
//! where EventBridge and Amazon SQS are mounted beside Amazon ECS on the same engine exactly
//! as the production router mounts them — the way every other event suite of that crate reads
//! what a publication delivered. Every row moved with it unchanged, over that crate's own
//! Amazon VPC seeding helper rather than this crate's.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
