// SPDX-License-Identifier: CC0-1.0

//! The idempotency token a call of this service that declares one takes, and what a request
//! stating none of it is answered.
//!
//! Every create of this service declares `ClientToken` (`@idempotencyToken`, `@length` 1..64,
//! `@pattern ^[\u{0021}-\u{007E}]+$`), and the model leaves the member OPTIONAL on every input
//! that declares it, documenting it as one "The SDK generates \[…\] automatically when the
//! field is omitted". So a request that states the member not at all states nothing this
//! service refuses it for: the call is served and mints its resource once, exactly as a call
//! under a token never seen before does — there is simply no earlier call it can be a replay
//! of.
//!
//! A value the member DOES state is held to the member's own constraints, and to nothing
//! besides: one outside its `@length` or its `@pattern` — the empty string among them — is
//! refused by those constraints at the input-validation front door, in the constraint envelope
//! every other bad value is stated in ([`super::validation`]). No handler has a rule of its own
//! about the member.
//!
//! The token a request does state is read once more, by the handlers, where it decides replay
//! ([`crate::state::idempotency_token_of`]): a retry carrying the token of an earlier call
//! replays that call's resource, and one carrying it with other parameters is the mismatch the
//! model names.
