// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of two rules the
//! owning crate already pins in process, kept because `automod` declares one module per `.rs`
//! file under `tests/all/`.
//!
//! What it held: the two round trips a client that bootstraps Auto Scaling instances makes —
//! an instance held in the launching wait state while any `EC2_INSTANCE_LAUNCHING` lifecycle
//! action is outstanding and admitted to `InService` when the last one is resolved, and a
//! capacity outside the group's configured bounds refused without moving anything — driven
//! against the built binary over TLS with signed calls.
//!
//! Who holds those rules now: the Auto Scaling crate's own `all/lifecycle_hook_execution.rs`,
//! `all/launching_hook_catches_the_next_call.rs` and
//! `all/capacity_intent_refusals_move_nothing.rs`, each over a wider table, on a router
//! assembled inside the test process; the started binary's own lifecycle leg stays pinned beside
//! this file by [`crate::asg_lifecycle_events_on_a_started_emulator`] and
//! [`crate::asg_notifications_on_a_started_emulator`].
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
