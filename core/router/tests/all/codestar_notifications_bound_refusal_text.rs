// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it needed ONE service, so its rules are read in the
//! crate that owns them.
//!
//! It drove the bounds `codestar-notifications` keeps — the per-rule tag bound on the create
//! and tag paths, the same bound met by the MERGE into the tags a rule already holds, and
//! the per-region and whole-store rule-count bounds — through
//! `aws_emulator_router::build_router`, mounting every service crate of the workspace to
//! exercise one of them. The rules, and every row, are read over the same wire by that
//! crate's own suites, whose test target links that crate alone:
//! `services/service-com-amazonaws-codestarnotifications-codestarnotifications-20191015/tests/all/error_message_rules.rs`
//! (`a_bound_refusal_states_the_one_text_declared_beside_the_bound`,
//! `the_merged_tag_bound_states_the_services_same_one_text`,
//! `the_rule_count_bounds_state_the_services_one_text_per_bound`) and
//! `tests/all/tag_resource.rs`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the x86-64 link budget: a
//! single-service suite kept here spends that budget and proves nothing a suite in the owning
//! crate does not.
