// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It read the rule that a lifecycle hook HOLDS the instance taking its transition and that the
//! hold is announced once on the account's default event bus — the wait state, the
//! `detail-type` of each transition, the `detail` carrying the group, the instance, the hook,
//! the `LifecycleTransition`, the hook's `NotificationMetadata` and the `LifecycleActionToken`,
//! and each way the hold ends (the token, the instance id, a heartbeat and then the token, the
//! hook's own deadline, either result) — over the whole assembled service set.
//!
//! Every row of it is pinned, over the SAME four services on one engine and over wider tables,
//! by the owning crate's own suites:
//! `services/service-com-amazonaws-autoscaling-autoscaling-2011-01-01/tests/all/lifecycle_hook_event_stream.rs`
//! (the announcement, the two ends of the move it stands inside, the settled step under its own
//! outcome, and the hold the hook's deadline resolves) and
//! `.../tests/all/lifecycle_hook_execution.rs` (the wait states, the callbacks and the refusals
//! a callback addressing no held action is answered with). That the ASSEMBLED router is what
//! claims Auto Scaling's own in-process publication is pinned for the same publisher by the two
//! sibling suites beside this one — [`super::autoscaling_lifecycle_events_reach_a_corrected_rule`]
//! for the step events and [`super::autoscaling_lifecycle_hook_target_receives_the_hold`] for the
//! hook's own notification target — so no property is left unread by retiring this one.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget: a second suite of one
//! rule is that budget spent twice.
