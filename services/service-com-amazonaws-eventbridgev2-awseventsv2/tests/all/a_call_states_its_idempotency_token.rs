// SPDX-License-Identifier: CC0-1.0

//! Retired: the premise this suite was written on — that a call whose input declares
//! `ClientToken` is served only when the request carries a value in that member, and that a
//! request stating it not at all is refused `400` `InvalidInputException` / "ClientToken is
//! required" — is not this service's rule. The model marks the member optional on every input
//! that declares it and documents "The SDK generates one automatically when the field is
//! omitted"; a member the model leaves optional is not a missing request parameter, and a
//! request reaching the service without it is served: the call is idempotent on nothing, and
//! the create it carries mints its resource once.
//!
//! Where this suite's cases live now: `crate::a_call_omitting_the_idempotency_token_is_served`
//! drives the whole rule over every call whose input declares the member — the three creates
//! and the rotation of a webhook credential — over the payloads a create can carry, over a bus
//! that is there and one that is not, and over what a tokenless call replays (nothing);
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry while it IS
//! stated and the envelope a value outside them earns; and `crate::modelled_input_refusal`
//! keeps the refusals the model's own constraints declare.
