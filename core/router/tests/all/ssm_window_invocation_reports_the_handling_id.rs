// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — every row it read is pinned by the two siblings that
//! already drive the dispatch each row was about.
//!
//! It read that an invocation of a dispatched maintenance-window task reports "the ID of the
//! action performed in the service that actually handled the task invocation"
//! (`MaintenanceWindowExecutionTaskInvocationIdentity$ExecutionId`), resolved through that
//! service's own read of the work, for each task type and the id space it mints.
//! `all/ssm_maintenance_window_starts_its_state_machine.rs` pins the `STEP_FUNCTIONS` row — the
//! invocation's `ExecutionId` is the `executionArn` Step Functions lists, and `DescribeExecution`
//! resolves it — and `all/ssm_maintenance_window_and_parameter_policy_events.rs` pins the
//! `RUN_COMMAND` and `AUTOMATION` rows, resolving the id each invocation reports through
//! `GetCommandInvocation` and `GetAutomationExecution`. That the two reads of ONE invocation
//! report the same value needs one service, so it is read in the crate that owns it.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
