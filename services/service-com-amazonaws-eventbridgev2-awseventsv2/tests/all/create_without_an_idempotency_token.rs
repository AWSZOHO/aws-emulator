// SPDX-License-Identifier: CC0-1.0

//! Retired: this suite's cases live in
//! `crate::a_call_omitting_the_idempotency_token_is_served` and
//! `crate::idempotency_token_value_boundary`, which pin the whole rule about this service's
//! `ClientToken` member.
//!
//! A call whose input declares the member is SERVED when the request states it not at all — the
//! model leaves the member optional — and refused in AWS's constraint envelope when it states a
//! value the member cannot carry: a value of zero length among them, which the member's own
//! `@length` 1..64 and `@pattern` exclude. Those suites drive the rule over every call that
//! takes the member. `crate::modelled_input_refusal` keeps the refusals the model's own
//! constraints declare.
