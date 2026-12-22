// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — each rule it read is read where that rule's own
//! component owns it.
//!
//! It read a maintenance-window run whose dispatch was still in flight: that a run read for the
//! first time long after its occurrence settles only on work that was PERFORMED, and that a
//! dispatch whose work has not been performed is reported as running while the priority group
//! queued behind it is not dispatched at all. Both are properties of the clock-driven run the
//! Systems Manager crate owns and drives with its own dispatches, and that crate's suites pin
//! them over wider rows than this one had:
//! `services/service-com-amazonaws-ssm-amazonssm/tests/all/maintenance_window_waits_for_the_work_it_started.rs`
//! (a run settles only once the work its dispatch handed over has finished, and the task queued
//! behind that dispatch has started nothing at all),
//! `.../maintenance_window_dispatch_claims.rs`,
//! `.../maintenance_window_run_detail_and_parameters.rs` (a group still queued behind the running
//! one) and `.../maintenance_window_cancel_withholds_queued_tasks.rs`. That a `LAMBDA` dispatch
//! really invokes the function its `TaskArn` names, which is the cross-service half this suite
//! used to hold its dispatch open with, is pinned by
//! `all/ssm_cron_window_lambda_record_chain.rs`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
