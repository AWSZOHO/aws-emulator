// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It read the rollout position an `AT_DEPLOYMENT_TICK` event states — the share of targets the
//! deployment is available to at the instant the point is dispatched, under the
//! `PercentageComplete` member the API reports that quantity by, never going backwards across
//! the ticks of one rollout — over rows differing in `GrowthType` and `GrowthFactor`. All three
//! services that rule turns on are mounted on one engine by the AppConfig crate's own suites,
//! so it is read there instead, over the same axes and with the event taken off the Amazon SQS
//! queue exactly as a client takes it:
//! `services/service-com-amazonaws-appconfig-amazonappconfig/tests/all/deployment_tick_position.rs`,
//! which also holds a target across a growth interval so the position each invocation is handed
//! is the one the clock owes the deployment then. The shares a rollout reports to its own
//! readers stay pinned by that crate's `rollout_advances_over_the_wire` and
//! `first_growth_share_reaches_its_targets`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
