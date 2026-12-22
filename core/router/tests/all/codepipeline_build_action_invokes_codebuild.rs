// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed only services the OWNING crate's own
//! integration-test target already mounts, and every half of its rule is read there.
//!
//! It drove a CodePipeline action of category `Build` provided by `CodeBuild` over
//! CodePipeline, CodeBuild and Amazon S3 on one engine: that the pipeline does not perform
//! the action's work itself but STARTS a build of the project the action's `ProjectName`
//! names, passing the environment variables the action declares, reports that build as its
//! external execution and takes its outcome from the build's own terminal status; and that a
//! project the account does not hold is a declaration the pipeline cannot run, reported as a
//! configuration error with no build started. Each of those services is a dependency or a
//! dev-dependency of
//! `services/service-com-amazonaws-codepipeline-codepipeline-20150709`, so the suite needed
//! none of the other service crates this crate's one integration-test target links, whose
//! compiled code has to stay inside the link budget.
//!
//! Where each half is read now, in that crate's own target:
//!
//! * that the action starts the named project's build with the environment variables it
//!   declares, reports the build as its external execution and settles from the build's own
//!   terminal status, and that a project the account does not hold fails the action with a
//!   configuration error and starts nothing — `tests/all/image_and_build_actions.rs`;
//! * the JOIN in both directions over a build that really runs its buildspec, succeeding and
//!   failing — `tests/all/pipeline_driven_builds.rs` and `tests/all/build_action_artifacts.rs`.
