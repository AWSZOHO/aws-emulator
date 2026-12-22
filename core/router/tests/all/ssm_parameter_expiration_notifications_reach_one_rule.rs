// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty — merged into the two siblings that already pin every
//! rule it read.
//!
//! It read that a parameter policy notifying ahead of an expiration is acted on by the clock
//! for each parameter carrying one, whatever lead and unit it states, and that each action is
//! announced once on the account's default EventBridge bus naming the acting account, the
//! parameter's own ARN among its `resources`, the parameter, the type it was stored as, the
//! policy's own text and the `SUCCESS` of an action carried out — leaving the parameter as it
//! stands, with the notification reported finished and the expiration still pending.
//! `all/ssm_maintenance_window_and_parameter_policy_events.rs` pins that announcement over four
//! rows of counts and units, together with the account, the ARN, the detail members and the two
//! policy statuses, and
//! `all/ssm_parameter_policy_action_reports_the_instant_its_policy_states.rs` pins the fan-in
//! this suite was named for: ONE rule whose pattern lists several parameters receives one
//! announcement per parameter, each carrying that parameter's own instant.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget.
