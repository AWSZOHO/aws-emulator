// SPDX-License-Identifier: CC0-1.0

//! Retired: the cases this suite drove — that a call whose input declares `ClientToken` is SERVED
//! when the request states that member not at all — are this service's rule, and they live in
//! `crate::a_call_states_its_idempotency_token`, which drives the whole rule over every call whose
//! input declares the member (the three creates and the rotation of a webhook credential), over
//! the payloads a create can carry, over a bus that is there and one that is not, and over what a
//! served call leaves behind.
//!
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry while it IS
//! stated and the envelope a value outside them earns; and `crate::modelled_input_refusal` keeps
//! the refusals the model's own constraints declare.
