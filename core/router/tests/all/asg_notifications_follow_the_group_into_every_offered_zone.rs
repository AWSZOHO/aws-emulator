// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a leg, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove a group's Amazon SNS notifications for a group placed in each Availability Zone the
//! account's Amazon EC2 reports an offering of its instance type in. Both halves of what it held
//! are pinned by the suites that own them: which zones offer an instance type is Amazon EC2's
//! own rule, spanned by that service's own crate; and that a group configured with
//! `PutNotificationConfiguration` publishes each event type that configuration names onto the
//! topic it names and onto no other — the configuration itself as
//! `autoscaling:TEST_NOTIFICATION` and every instance it moves as
//! `autoscaling:EC2_INSTANCE_LAUNCH` / `autoscaling:EC2_INSTANCE_TERMINATE` — is stated and
//! spanned by [`crate::asg_notification_configurations_reach_only_their_topics`] in process and
//! by [`crate::asg_notifications_on_a_started_emulator`] on the started binary. What this file
//! held was those two rules driven together over one more placement.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling pins over a wider table is the first thing to go.
//!
//! It asserts nothing, on purpose.
