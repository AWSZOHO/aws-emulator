// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the whole S3 -> EventBridge rule -> CodePipeline chain — a write into an
//! EventBridge-enabled bucket starting the pipeline a rule targets, recorded as started by
//! that rule and sourcing the version the write created — over the services the chain spans.
//!
//! Those services are reachable from the owning crate's own integration-test target, which
//! mounts Amazon S3, EventBridge, IAM and the token service beside CodePipeline on one shared
//! engine, so the suite needed none of the other service crates this crate's one
//! integration-test target links, whose compiled code has to stay inside the link budget.
//!
//! The same rows now run there, at
//! `services/service-com-amazonaws-codepipeline-codepipeline-20150709/tests/all/s3_event_rule_starts_the_pipeline.rs`.
