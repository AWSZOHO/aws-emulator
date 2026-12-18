// SPDX-License-Identifier: CC0-1.0

//! Merged suite, intentionally empty.
//!
//! Its rows — what a client reads of an Amazon ECS blue/green production route WHILE one
//! increment's window is open, under a predefined canary built-in, a canary of this account's
//! own and a linear shift of its own — now run from the one scaffold in
//! `codedeploy_ecs_blue_green_moves_the_production_listener.rs`, beside the rows that read
//! where the same deployment ends. Nothing they assert was dropped: the three tests are there
//! under the same names.
//!
//! They were merged because the two suites stood up the SAME scenario (a `CODE_DEPLOY` Amazon
//! ECS service behind an ALB, a deployment group naming its pair of target groups and its
//! production listener, and a deployment whose AppSpec names the replacement revision) from
//! two copies of one scaffold, and this crate's one integration-test target links every
//! service crate, so its compiled code has to stay inside the link budget.
//!
//! The file is left without items because that is how this crate retires a suite; a new suite
//! for the staged window belongs beside the rows it shares a scaffold with.
