// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a leg, kept for the reason
//! [`crate::cognito_user_pool_replica_lifecycle_on_a_started_emulator`] is.
//!
//! It drove a standalone Amazon ECS task's whole lifecycle to the Amazon SQS target of the
//! EventBridge rule matching it, on the emulator a client STARTS. The rule all of its rows are
//! rows of (every status a placed task moves into is published once onto the account's default
//! bus as `aws.ecs` / `ECS Task State Change`, carrying the task Amazon ECS holds at that
//! instant, so a rule whose pattern names that source, detail type and cluster delivers the
//! task's whole run) is stated and spanned by
//! [`crate::ecs_task_run_to_stop_events_reach_their_sqs_target`], which pins it over a router
//! assembled inside the test process; what this file held was a second driving of that rule on
//! the started binary.
//!
//! It asserts nothing, on purpose.
