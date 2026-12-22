// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — each rule it read is read where that rule's own
//! component owns it.
//!
//! It read a maintenance window's `LAMBDA` task: that the task runs the function its `TaskArn`
//! names and is reported as running for as long as that function runs, and that a cancel of a
//! run whose function is still running leaves that task `CANCELLED`. That a `LAMBDA` dispatch
//! really invokes the function it names — the cross-service half, over Systems Manager, Lambda,
//! IAM, STS and CloudFormation — is pinned by `all/ssm_cron_window_lambda_record_chain.rs`, whose
//! rows drive the same dispatch to completion and read the function's own effect, with the three
//! linked records the run writes. The run-side half — a dispatch reported running for as long as
//! the work it handed over takes, and a cancel leaving what it stopped `CANCELLED` while a task
//! queued behind a running group reports no action at all — belongs to the clock-driven run the
//! Systems Manager crate owns, and that crate's suites pin it over wider rows:
//! `services/service-com-amazonaws-ssm-amazonssm/tests/all/maintenance_window_waits_for_the_work_it_started.rs`,
//! `.../maintenance_window_cancel_withholds_queued_tasks.rs` and
//! `.../maintenance_window_dispatch_claims.rs`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
