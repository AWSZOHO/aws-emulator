// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a leg, kept because `automod` declares one module per `.rs`
//! file under `tests/all/` and this target refuses a file it cannot declare.
//!
//! It drove a group's Amazon SNS notifications to a client that addresses the emulator by its
//! published endpoint rather than by each service's own host. The rule all of its rows are rows
//! of (an Auto Scaling group configured with `PutNotificationConfiguration` publishes each event
//! type that configuration names onto the topic it names and onto no other topic, as
//! `autoscaling:TEST_NOTIFICATION` the moment the configuration is stored and as
//! `autoscaling:EC2_INSTANCE_LAUNCH` / `autoscaling:EC2_INSTANCE_TERMINATE` for every instance
//! the group moves) is stated and spanned by
//! [`crate::asg_notification_configurations_reach_only_their_topics`], which pins the selection
//! and the read-back over a router assembled inside the test process, and by
//! [`crate::asg_notifications_on_a_started_emulator`], which pins the same chain on the started
//! binary; the placement dimension of it is held by
//! [`crate::asg_notifications_follow_the_group_into_every_offered_zone`]. What this file held
//! was that same chain read through one more addressing of the same code.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. A second driving of a rule
//! a sibling pins over a wider table is the first thing to go.
//!
//! It asserts nothing, on purpose.
