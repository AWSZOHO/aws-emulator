// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already mounts.
//!
//! What it held — Application Migration Service onboarding an account through the IAM service
//! that owns the resources an initialization establishes, the gated wave/application control
//! plane then serving that account, and `StartImport` placing a sheet staged in Amazon S3 into
//! the account's waves and applications — needs mgn beside Amazon S3 and IAM, and that crate's
//! own test target mounts exactly those on ONE shared engine: `tests/all/inventory_import.rs`
//! (mgn and Amazon S3 registered on one `MultiServiceRouter`, `Imports::fresh`) drives the
//! whole import flow, including `the_import_flow_runs_once_the_served_account_is_initialized`
//! and `the_import_contract_runs_on_a_newly_initialized_account`, which are this suite's own
//! rows; `tests/all/initialization_establishes_an_assumable_service_linked_role.rs` drives the
//! onboarding hop through IAM's own front door; and the gated control plane behind the
//! onboarding is read by `tests/all/onboarding_is_recorded_not_assumed.rs` and
//! `tests/all/only_the_onboarding_call_records_an_onboarding.rs`. So nothing it asserted is
//! unasserted now.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget: a
//! suite whose services the owning crate's own test binary already links belongs there.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
