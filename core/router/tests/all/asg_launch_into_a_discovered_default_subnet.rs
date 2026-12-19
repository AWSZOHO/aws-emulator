// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a leg, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove a group whose placement a client discovered from the account's DEFAULT subnets, and
//! then the launch envelope that group published. Both halves of what it held are pinned by the
//! suites that own them: which subnets an account's Region offers by default, and what a launch
//! into one of them does, is Amazon EC2's own rule, spanned by that service's own crate; and
//! that every instance a group brings into service is published once onto the account's default
//! bus as `aws.autoscaling` / `EC2 Instance Launch Successful` is stated and spanned by
//! [`crate::asg_lifecycle_event_delivery_over_a_capacity_walk`] and by
//! [`crate::asg_lifecycle_events_on_a_started_emulator`]. What this file held was those two
//! rules driven together over one more placement.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling pins over a wider table is the first thing to go.
//!
//! It asserts nothing, on purpose.
