// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one driving of a rule its sibling pins.
//!
//! What it held: an ECS service whose containers run an image out of this account's Amazon ECR
//! registry, its running tasks registered as targets of exactly the groups its own `loadBalancers`
//! bindings name, at the private address its interface was given and on the port the binding names.
//!
//! The rule — Amazon ECS registers each running task of an `awsvpc` service as a target of every
//! group the placement's bindings name and nowhere otherwise, whatever registry the image came
//! from — is pinned by the sibling this suite named itself,
//! `ecs_targets_follow_the_services_own_bindings.rs`; that an ECR-sourced image is fetched and the
//! task runs at all is pinned by `codebuild_pushed_image_runs_on_ecs` and the ECR-backed task
//! suites beside it, and where the image came from decides whether the task runs, never which
//! group it is a target of.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures: a binary that does not link blocks every release, and a further driving
//! of a rule its sibling pins is the first thing to go.
