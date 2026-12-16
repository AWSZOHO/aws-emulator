// SPDX-License-Identifier: CC0-1.0

//! Retired: the cases this suite drove live in
//! `crate::a_call_omitting_the_idempotency_token_is_served`, which is where the rule about
//! `ClientToken` lives, beside `crate::idempotency_token_value_boundary` for the values that
//! member may carry while it IS stated.
//!
//! A create of a resource ON a bus that states no `ClientToken` is SERVED — the member is
//! optional in the model — so what decides such a create is the bus it names: a create on a bus
//! that does not exist is the not-found refusal, which is the row that suite drives
//! (`crate::request_parameters_decide_before_resolution` keeps the ordering over this service's
//! other parameters, the ones a value the model refuses is read from the request alone for).
//! `crate::modelled_input_refusal` keeps the refusals the model's own constraints declare.
