// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the crate that owns what it tested already holds it.
//!
//! It drove what AWS Glue answers a `StartJobRun` the job's own concurrency ceiling does not
//! admit: the modelled `ConcurrentRunsExceededException` and that class's FIXED sentence, over
//! the ceiling a definition carries, the ceiling an `UpdateJob` moves it to, the runs in flight
//! when the refusal fires, and a job whose own name spells the refusal's words. The Glue crate's
//! own suite over that rule,
//! `services/service-com-amazonaws-glue-awsglue/tests/all/job_runs.rs`, tables the same ceilings
//! and the same updates (`the_ceiling_a_start_is_admitted_against_is_the_jobs_current_one`,
//! raised, lowered, left alone and reset), asserts the same fixed sentence and now also refuses a
//! job named after that sentence (`the_concurrency_refusal_echoes_nothing_of_the_job_it_refused`),
//! which is what showed the wording interpolates nothing.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
