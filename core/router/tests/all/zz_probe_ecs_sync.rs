// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a probe, kept because `automod` declares one module per
//! `.rs` file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove a Step Functions `Task` state's run-a-job (`.sync`) integration over Amazon ECS
//! across the shapes a client registers and places a container task in — an execution role
//! and an `awslogs` destination on the revision, a placement naming no security group beside
//! its subnet, a grant scoped to the revision the state names by family — to find which of
//! them a task is not submitted for. The rule all of them are rows of is stated and spanned
//! by the suite that owns it, [`crate::sfn_ecs_run_task_run_a_job_sync`], so what this file
//! held was a second driving of that rule.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the
//! merge gate measures — a binary that does not link blocks every release. The probes of
//! this directory are where that reach is bought most cheaply. It asserts nothing, on
//! purpose.
