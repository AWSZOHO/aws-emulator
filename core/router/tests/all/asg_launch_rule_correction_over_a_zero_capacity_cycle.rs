// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a leg, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove the correction of an EventBridge rule whose pattern could not match a group's
//! launch, over a capacity walk that went back to zero in between and in a Region of the
//! client's choosing. The rule all of its rows are rows of (a group publishes one
//! `aws.autoscaling` / `EC2 Instance Launch Successful` envelope per instance it brings into
//! service, onto the default bus of the Region the group lives in, and EventBridge delivers each
//! envelope to the targets of every rule whose CURRENT pattern agrees with it) is stated and
//! spanned by [`crate::autoscaling_lifecycle_events_reach_a_corrected_rule`], which pins the
//! correction itself, and by [`crate::asg_lifecycle_event_delivery_over_a_capacity_walk`], which
//! pins the walk. What this file held was that same correction driven once more.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling pins over a wider table is the first thing to go.
//!
//! It asserts nothing, on purpose.
