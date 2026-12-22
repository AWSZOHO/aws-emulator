// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — each half of what it read is pinned where that half
//! belongs.
//!
//! It read two rules at once. The ANNOUNCEMENT half — a notification policy acting for every
//! parameter that carries one, announced once on the account's default EventBridge bus at an
//! instant before the expiration it warns about, leaving the parameter as it stands — needs the
//! three services and is pinned by
//! `all/ssm_maintenance_window_and_parameter_policy_events.rs` and by
//! `all/ssm_parameter_policy_action_reports_the_instant_its_policy_states.rs`, whose rows span
//! the counts and units a lead is stated in and whose one rule lists several parameters. The
//! PAGINATED metadata read half — each page holding at most the `MaxResults` it was bounded by,
//! each parameter reported exactly once across the walk, the page that exhausts the store
//! handing out no token, and each policy reported in the status its own action reached — is ONE
//! service's, so it is read in the crate that owns it:
//! `services/service-com-amazonaws-ssm-amazonssm/tests/all/parameter_page_composition.rs`,
//! `.../parameter_page_tokens.rs`, `.../parameter_metadata.rs` and
//! `.../parameter_policy_status_clock.rs`.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
