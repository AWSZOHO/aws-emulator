// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It drove a Glue workflow run whose CONDITIONAL trigger is satisfied — the gated stage running
//! inside the same run, its output derived from the stage before it, the run's statistics and
//! job nodes, a gate firing once per run, and a gate nothing armed firing nothing — over the
//! assembled router. Both services it reached, AWS Glue and Amazon S3, are mounted on one engine
//! by the Glue crate's own suites, so the whole table is driven there instead, with the same rows
//! and the same polling:
//! `services/service-com-amazonaws-glue-awsglue/tests/all/workflow_conditional_trigger_gates.rs`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
