// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It drove one IAM role behind Glue jobs in several Regions — the role one account-global entity
//! every Region's endpoint reports identically, each job definition reachable only through the
//! endpoint that created it, over `GetJob`, `BatchGetJobs` and `ListJobs`. Both services it
//! reached are mounted on one engine by the Glue crate's own suites, so the whole table is driven
//! there instead:
//! `services/service-com-amazonaws-glue-awsglue/tests/all/jobs_are_regional_while_their_role_is_global.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
