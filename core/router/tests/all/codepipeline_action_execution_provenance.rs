// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It held the ONE walk over a response body that asserts every `Timestamp` this service
//! serializes is an epoch-seconds number at millisecond resolution, for the suite that read
//! it (`codepipeline_source_and_deploy_declaration`), and before that the rows that drove
//! what a CodePipeline action execution records about WHO performed it and WHAT the provider
//! that performed it called the work.
//!
//! Both the walk and the suites that read it now live in the owning crate's own
//! integration-test target, which mounts every service they need, so they needed none of the
//! other service crates this crate's one integration-test target links, whose compiled code
//! has to stay inside the link budget:
//! `services/service-com-amazonaws-codepipeline-codepipeline-20150709/tests/all/action_execution_provenance.rs`.
