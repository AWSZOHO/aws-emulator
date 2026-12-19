// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one driving of a rule its siblings pin.
//!
//! What it held: an Auto Scaling group's launch and terminate steps, over a walk of its capacity
//! up, back to zero and up again, delivered to the EventBridge rules whose patterns agree with
//! each envelope and to no rule differing from it in a field its pattern pins — including a rule
//! rewritten to an agreeing pattern.
//!
//! The rule — every instance a group brings into or takes out of service is published once on the
//! default bus under `aws.autoscaling` and that step's detail type, naming the group and the
//! instance, and EventBridge delivers it by the pattern a rule carries NOW — is pinned by the
//! siblings this suite named itself: `autoscaling_lifecycle_events_reach_a_corrected_rule` for the
//! corrected-rule leg and `asg_lifecycle_events_on_a_started_emulator` for the same rule on the
//! emulator a client starts, with `asg_notifications_follow_the_group_into_every_offered_zone`
//! beside them for the publication itself.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a further driving
//! of a rule its siblings pin is the first thing to go.
