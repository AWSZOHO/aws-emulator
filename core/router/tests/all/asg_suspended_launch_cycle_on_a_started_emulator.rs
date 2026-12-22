// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a second driving, on the STARTED binary, of a rule the owning
//! crate already pins in process, kept because `automod` declares one module per `.rs` file
//! under `tests/all/`.
//!
//! What it held: the suspend / record-capacity / resume cycle of an Auto Scaling group's
//! `Launch` process — every capacity change accepted and reported while the process is suspended
//! with no member added and the suspension reported as a `SuspendedProcess`, and the shortfall
//! launched into service once the process runs again with no further call.
//!
//! Who holds that rule now: the Auto Scaling crate's own
//! `all/suspended_launch_capacity_intent.rs`, which pins the capacity a withheld change records,
//! and `all/resumed_launch_brings_members_into_service.rs`, which pins the members a resumption
//! brings into service; on the started binary the group's lifecycle stays driven beside this
//! file by [`crate::asg_lifecycle_events_on_a_started_emulator`] and
//! [`crate::asg_notifications_on_a_started_emulator`].
//!
//! What is knowingly given up: this particular cycle driven with signed, verified calls against
//! the built binary. The emulator is still built, booted and served on every submit by the merge
//! gate's own boot-and-serve check.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling already pins over a wider table is where that reach is bought most cheaply. It
//! asserts nothing, on purpose.
