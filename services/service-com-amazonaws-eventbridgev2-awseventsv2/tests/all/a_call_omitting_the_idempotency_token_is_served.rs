// SPDX-License-Identifier: CC0-1.0

//! Retired: the premise this suite was written on — that a call whose input declares
//! `ClientToken` is SERVED when the request states that member not at all — is not this
//! service's rule. A request that reaches the service without the member is refused `400`
//! `InvalidInputException` / "ClientToken is required", before anything the request says
//! about a resource is read and without writing anything: the model marks the member
//! optional and documents that "The SDK generates one automatically when the field is
//! omitted", but the SERVICE requires the value, and a request parameter that is missing is
//! exactly what `InvalidInputException` ("A request parameter is missing or not valid.")
//! states.
//!
//! Where this suite's cases live now: `crate::a_call_states_its_idempotency_token` drives the
//! whole rule over every call whose input declares the member — the three creates and the
//! rotation of a webhook credential — over the payloads a create can carry, over a bus that
//! is there and one that is not, and over the operations the member does not appear on at
//! all; `crate::idempotency_token_value_boundary` keeps the values the member may carry and
//! the envelope a value outside them earns; and `crate::modelled_input_refusal` keeps the
//! refusals the model's own constraints declare.
