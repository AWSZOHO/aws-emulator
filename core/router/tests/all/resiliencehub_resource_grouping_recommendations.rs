// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! It drove Resilience Hub's `ListResourceGroupingRecommendations` through a
//! `MultiServiceRouter` carrying that ONE service — the same harness, over the same
//! rules, as the owning crate's own suite, which holds the exhaustive tables for them:
//! `services/service-com-amazonaws-resiliencehub-awsresiliencehub/tests/all/application_lifecycle.rs`
//! (`a_grouping_recommendation_groups_the_resources_one_source_defined_together`,
//! `grouping_recommendations_are_what_the_finished_analysis_produced`,
//! `an_application_this_service_holds_none_of_has_no_grouping_recommendations`). The one
//! rule this suite stated that the owning crate did not — the account-wide listing, its
//! paging and a `nextToken` it did not issue — moved there as
//! `a_grouping_recommendation_listing_pages_one_order_and_refuses_a_foreign_token`, so
//! nothing it pinned is unpinned.
//!
//! A suite needing one service belongs in that service's crate, and this crate's one
//! integration-test target links every service crate, so its compiled code has to stay
//! inside the link budget. The file is left without items because the router's
//! `tests/all/` compiles every file beside it.
