// SPDX-License-Identifier: CC0-1.0

//! Retired: the cases this suite drove live in `crate::an_idempotency_token_is_required`, which
//! is where the rule about `ClientToken` lives, beside `crate::idempotency_token_value_boundary`
//! for the values that member may carry while it IS stated.
//!
//! A create of a resource ON a bus that states no `ClientToken` is REFUSED for the member —
//! recorded behaviour requires it on the wire — and that refusal is decided from the request
//! alone, so the bus the create names is never resolved: a create on a bus that does not exist,
//! stating no token, is the token refusal rather than the not-found, which is the ordering row
//! that suite drives (`crate::request_parameters_decide_before_resolution` keeps the same
//! ordering over this service's other parameters). `crate::modelled_input_refusal` keeps the
//! refusals the model's own constraints declare.
