// SPDX-License-Identifier: CC0-1.0

//! The idempotency token a call of this service that declares one is SERVED only with.
//!
//! Every create of this service declares `ClientToken` (`@idempotencyToken`, `@length` 1..64,
//! `@pattern ^[\u{0021}-\u{007E}]+$`) and the model leaves the member optional, so the
//! input-validation front door — which states the model's rules and nothing besides them
//! (`super::validation`) — lets a request that omits it through. This service nevertheless
//! requires it: a call whose input declares the token and whose request states no value for it
//! is refused `InvalidInputException`, the error the model lists as a common error of every
//! operation for "A request parameter is missing or not valid.", on its own `@httpError(400)`.
//!
//! The refusal is the FIRST thing such a call makes, ahead of every resource the request names:
//! a create that states no token is refused for the token whether or not the event bus,
//! subscriber or source it refers to exists, so the caller is told what is wrong with the
//! REQUEST rather than what is missing from the account.
//!
//! The token a request DOES state is read once more, by the handlers, where it decides replay
//! (`crate::state::idempotency_token_of`).

/// The whole `Message` of that refusal: the fixed sentence naming the member as the model
/// spells it ([`crate::state::CLIENT_TOKEN_MEMBER`]), with no variable part — the request
/// carried no value to name.
pub const CLIENT_TOKEN_REQUIRED: &str = "ClientToken is required";

/// Whether a request that carried `client_token` states the member at all, which is what
/// decides whether the call is served.
///
/// A value the member cannot carry — outside its declared `@length` or `@pattern`, the empty
/// string among them — never reaches a handler: the member's OWN constraints refuse it at the
/// front door, in the constraint envelope every other bad value is stated in. So what is left
/// to ask here is whether the request stated the member.
#[must_use]
pub fn states_a_client_token(client_token: Option<&str>) -> bool {
    client_token.is_some()
}
