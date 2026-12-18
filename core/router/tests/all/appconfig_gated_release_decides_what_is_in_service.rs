// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests.
//!
//! It read what a gate AppConfig consults before starting a deployment decides: a refused
//! `StartDeployment` persists nothing — no deployment record, no deployment number, and the
//! bytes the data plane serves stay the ones the refused call never changed — while the same
//! request, once the gate lets it through, takes the next deployment number and puts its
//! version in service. Every service that rule turns on is mounted on one engine by the
//! AppConfig crate's own suites, so it is read there instead:
//! `services/service-com-amazonaws-appconfig-amazonappconfig/tests/all/extension_gate_refusal_message.rs`
//! reads the refusal per class of target failure and that nothing is persisted for it,
//! `extension_action_points` the event a gate is handed at each binding level,
//! `configuration_profile_validators` that a refused call consumes no deployment number and the
//! next call is still the environment's first, and `get_configuration` which version a client is
//! served once a release has settled. The cross-service half — a gate whose target is a resource
//! of another service, invoked over the assembled router — stays with
//! `appconfig_pre_start_gate_runs_its_function` and
//! `appconfig_pre_create_action_decides_the_stored_version`.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
