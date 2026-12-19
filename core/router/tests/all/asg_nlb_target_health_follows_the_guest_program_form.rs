// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a leg, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove the health verdicts of an Auto Scaling group's registrations against guests whose
//! program arrived in each form a user-data document declares. Both halves of what it held are
//! pinned by the suites that own them: WHICH verdict a target group's checks reach is stated
//! and spanned by [`crate::asg_registered_target_health_verdicts`], and WHICH program a guest
//! runs for a user-data document of a given form is Amazon EC2's own rule, spanned over every
//! published form (a `#!` script, a `#cloud-boothook`, a `#cloud-config` and a MIME multipart
//! archive) by that service's own crate — `instance_guest_user_data_cadence.rs` and
//! `instance_guest_user_data_delivery.rs`. What this file held was those two rules driven
//! together once more.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling pins over a wider table is the first thing to go.
//!
//! It asserts nothing, on purpose.
