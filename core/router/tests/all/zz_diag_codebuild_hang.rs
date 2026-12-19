// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It was added under a diagnostic name while a build's run was being traced, and carried two
//! rules that have since been placed where each belongs:
//!
//! * what a build's output artifacts are SEALED with — the project's `encryptionKey`, the
//!   alias spelling of it, the destination that opts out and the build that overrides the
//!   opt-out — is `codebuild_artifact_encryption.rs`, which drives it over the wire
//!   `codebuild_s3_build_output.rs` owns instead of a second copy of that request builder;
//! * that builds of one project started TOGETHER each reach a terminal status, each mint the
//!   report run their buildspec declared, and leave the object their shared destination key
//!   composes in the store, is the CodeBuild crate's own
//!   `tests/all/concurrent_builds_to_one_artifact_key.rs`, which reads that store through the
//!   S3 client its `artifact_upload_authorization.rs` already builds over the in-process
//!   callback — the seam the build's own upload travels over.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
