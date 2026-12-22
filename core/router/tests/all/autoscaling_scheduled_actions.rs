// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read a group's scheduled scaling actions over the whole assembled service set. Its own
//! header said where the RULES live: the upsert, the projection, the selection and the refusals
//! of a scheduled action are pinned over tables by the owning crate's suite
//! `services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/tests/all/scaling_policies/scheduled_actions.rs`,
//! and what this suite added was the same request path over the production service set — a
//! property every other Auto Scaling suite beside it reaches with the same two services
//! (Amazon EC2 holding the launch template, Auto Scaling resolving it as the group is created),
//! among them [`super::autoscaling_lifecycle_events_reach_a_corrected_rule`] and
//! [`super::autoscaling_lifecycle_hook_target_receives_the_hold`].
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a second suite of one
//! rule is that budget spent twice.
