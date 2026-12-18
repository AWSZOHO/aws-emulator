// SPDX-License-Identifier: CC0-1.0

//! Retired: the rule this suite drove — that a call whose input declares `ClientToken` is SERVED
//! when the request states that member not at all — is not this service's. Recorded behaviour
//! refuses such a request `400` `InvalidInputException` / "ClientToken is required": each of these
//! calls provisions a resource under a name it then owns or replaces a credential, so the token a
//! retry is matched against is one the service requires rather than one a caller may omit, and a
//! code-generated client sends it on every such call.
//!
//! Where this suite's cases live now: `crate::a_call_states_its_idempotency_token` drives the whole
//! rule over every call whose input declares the member — the three creates and the rotation of a
//! webhook credential — over the payloads a create can carry, over a bus that is there and one that
//! is not, and over what a refused call leaves behind (nothing);
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry while it IS
//! stated and the envelope a value outside them earns; and `crate::modelled_input_refusal` keeps
//! the refusals the model's own constraints declare.
