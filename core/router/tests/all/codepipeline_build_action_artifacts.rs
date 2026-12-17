// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the ARTIFACTS a CodePipeline `CodeBuild` action and the build it starts exchange
//! — the build built FROM the action's input artifact and putting what it produced at the
//! object the action's output artifact occupies, with an action declaring no output artifact
//! uploading nothing.
//!
//! It mounted CodePipeline, CodeBuild, Amazon S3 and IAM on one shared engine itself rather
//! than through `build_router`, and every one of those four is reachable from the owning
//! crate's own integration-test target, so it needed none of the other service crates this
//! crate's one integration-test target links, whose compiled code has to stay inside the link
//! budget.
//!
//! The same rows now run there, at
//! `services/service-com-amazonaws-codepipeline-codepipeline-20150709/tests/all/build_action_artifacts.rs`.
