// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the crate that owns what it tested already holds it.
//!
//! It drove whether a `pythonshell` run is dispatched at all against the TRUST document of the
//! role the job runs as — which principal it admits, which action it names, which effect it
//! states — with the script and the marker it writes served by Amazon S3 and the role written
//! through IAM's own API. The Glue crate's own suite over that rule,
//! `services/service-com-amazonaws-glue-awsglue/tests/all/job_run_execution_role.rs`, mounts the
//! same services on one engine and drives a WIDER table: the same trust documents plus what the
//! policies in force grant the run, each row executing its script and asserting the state the run
//! comes to rest in, the failure line it carries and the object it did or did not write.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
