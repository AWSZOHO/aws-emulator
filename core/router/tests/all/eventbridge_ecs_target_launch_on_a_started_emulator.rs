// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule its siblings
//! already pin, kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: for each event a rule matches, every target naming an Amazon ECS cluster
//! invoked by RUNNING the task its `EcsParameters` describe in that cluster, as the role the
//! target names, with what the target asked to receive carried as the run's `overrides`, and
//! each task's interface holding a public address exactly when its own target asked for one.
//!
//! Who holds that rule now: [`crate::eventbridge_ecs_target_hands_over_every_task_role`] for the
//! handover and the role each run is made as, and the Amazon ECS crate's own run-task suites for
//! what `AwsVpcConfiguration$assignPublicIp` decides about a task's interface.
//!
//! What is knowingly given up: the handover made as an in-process call the emulator makes to
//! ITSELF, signed with its own credentials and verified at its own front door. The emulator is
//! still built, booted and served on every submit by the merge gate's own boot-and-serve check,
//! and the started-binary EventBridge deliveries that remain beside this file still cross that
//! configuration.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
