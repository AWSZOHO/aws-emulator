// SPDX-License-Identifier: CC0-1.0

//! Retired: the cases this suite drove — that a call whose input declares `ClientToken` is served
//! when the request states that member not at all — are NOT this service's rule. Recorded
//! behaviour is that the member is required on the wire: a request stating it not at all is
//! refused `400` `InvalidInputException` naming the member, before anything the request names is
//! resolved.
//!
//! The rule, and the cases that drive it over every call whose input declares the member — the
//! three creates and the rotation of a webhook credential — live in
//! `crate::an_idempotency_token_is_required`.
//!
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry while it IS
//! stated and the envelope a value outside them earns; and `crate::modelled_input_refusal` keeps
//! the refusals the model's own constraints declare.
