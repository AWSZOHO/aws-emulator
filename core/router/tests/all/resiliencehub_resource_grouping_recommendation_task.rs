// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It drove Resilience Hub's `StartResourceGroupingRecommendationTask` and
//! `DescribeResourceGroupingRecommendationTask` through a `MultiServiceRouter` carrying
//! that ONE service — the same harness, over the same rules, as the owning crate's own
//! suite, which holds the exhaustive tables for them:
//! `services/service-com-amazonaws-resiliencehub-awsresiliencehub/tests/all/application_lifecycle.rs`
//! (`a_grouping_recommendation_task_is_the_one_the_start_recorded`,
//! `an_application_this_service_holds_none_of_has_no_grouping_task`,
//! `a_grouping_id_addresses_a_task_only_under_its_own_application`), so nothing this
//! suite pinned is unpinned.
//!
//! A suite needing one service belongs in that service's crate, and this crate's one
//! integration-test target links every service crate, so its compiled code has to stay
//! inside the link budget. The file is left without items because the router's
//! `tests/all/` compiles every file beside it.
