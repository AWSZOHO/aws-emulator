// SPDX-License-Identifier: CC0-1.0

//! Withdrawn: the rule this suite drove — that a call whose input declares the idempotency
//! token is served ONLY when the request states that member — is not this service's. The model
//! leaves `ClientToken` optional on every input that declares it and documents it as one the
//! SDK generates when the field is omitted, and a recorded create that states none of it is
//! answered with the bus it minted, so a request omitting the member is SERVED.
//!
//! The cases live in `crate::a_call_omitting_the_idempotency_token_is_served`, which drives the
//! whole rule over every call whose input declares the member — the three creates and the
//! rotation of a webhook credential — over the payloads a create can carry, over a bus that is
//! there and one that is not, over what a tokenless create replays (nothing), and over the
//! calls the rule does not reach.
//!
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry while it IS
//! stated and the envelope a value outside them earns;
//! `crate::request_parameters_decide_before_resolution` keeps the ordering (a parameter read
//! from the request alone is answered before the resource the request names is resolved); and
//! `crate::modelled_input_refusal` keeps the refusals the model's own constraints declare.
