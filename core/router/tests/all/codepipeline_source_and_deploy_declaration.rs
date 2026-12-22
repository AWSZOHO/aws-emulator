// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove what CodePipeline does with a pipeline STRUCTURE a client submits: the structural
//! laws a `PipelineDeclaration` is held to, the service-resolved members the stored structure
//! comes back with, a name being in use once, an action held to its action type's published
//! artifact maximum, the tags a create applies, the millisecond resolution of every timestamp
//! on the wire, and the pre-store gate that refuses a role CodePipeline cannot assume.
//!
//! It called CodePipeline, IAM and Amazon S3, and every one of those three is reachable from
//! the owning crate's own integration-test target, so it needed none of the other service
//! crates this crate's one integration-test target links, whose compiled code has to stay
//! inside the link budget.
//!
//! The same rows now run there, over those services mounted on one shared engine, at
//! `services/service-com-amazonaws-codepipeline-codepipeline-20150709/tests/all/source_and_deploy_declaration.rs`.
