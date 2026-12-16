// SPDX-License-Identifier: CC0-1.0

//! Withdrawn: the rule this suite drove — that a call whose input declares the idempotency
//! token is served when the request states that member not at all — is not this service's.
//! A call that declares `ClientToken` is served only with it, and the cases live in
//! `crate::an_idempotency_token_is_required`, which drives the whole rule over every call whose
//! input declares the member — the three creates and the rotation of a webhook credential —
//! over the payloads a create can carry, over a bus that is there and one that is not, and over
//! the calls the rule does not reach.
//!
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry and the
//! envelope a value outside them earns; `crate::request_parameters_decide_before_resolution`
//! keeps the ordering (a parameter read from the request alone is answered before the resource
//! the request names is resolved); and `crate::modelled_input_refusal` keeps the refusals the
//! model's own constraints declare.
