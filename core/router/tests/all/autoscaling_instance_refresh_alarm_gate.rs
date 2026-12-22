// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read the rule that an instance refresh is gated on the CloudWatch alarms its
//! `Preferences.AlarmSpecification` names, over the whole assembled service set. Its own header
//! said where the RULE lives: how many monitors are named, which state each is in, where the
//! sounding one sits in the list and a name no alarm answers to are pinned over tables by the
//! owning crate's suite
//! `services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/tests/all/instance_refresh_lifecycle.rs`,
//! which reads the same CloudWatch store through the same seam; what this suite added was the
//! same request path over the production service set, which the Auto Scaling suites beside it
//! reach with the same services — [`super::autoscaling_alarm_action_executes_its_scaling_policy`]
//! and [`super::autoscaling_target_tracking_alarm_tracks_the_target`] for the CloudWatch half,
//! [`super::autoscaling_lifecycle_events_reach_a_corrected_rule`] for the Amazon EC2 half.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a second suite of one
//! rule is that budget spent twice.
