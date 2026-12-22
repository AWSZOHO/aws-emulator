// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — merged into the sibling that already pins every rule it
//! read, `all/ssm_maintenance_window_and_parameter_policy_events.rs`.
//!
//! It read what a RUN of a maintenance window publishes onto the account's default EventBridge
//! bus: the three levels of the run, the envelope members every one of them carries (the
//! account, the Region, the window's own ARN among the `resources`, an id and a time) and the
//! status a task the serving service REFUSED publishes. The sibling drives the same three
//! services over the same transitions for two task types rather than one, and it now carries
//! the envelope members, the `start-time`, the task-execution id each level names and the
//! refused task's `FAILED` as rows of its own, so nothing that was asserted here is unasserted.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
