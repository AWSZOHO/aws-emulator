// SPDX-License-Identifier: CC0-1.0

//! The idempotency token a call of this service that declares one takes, and what a request
//! stating none of it is answered.
//!
//! Every create of this service declares `ClientToken` (`@idempotencyToken`, `@length` 1..64,
//! `@pattern ^[\u{0021}-\u{007E}]+$`), as does the rotation of a webhook credential, and the
//! member is OPTIONAL: a request stating it not at all is served, and is idempotent on nothing.
//! `@idempotencyToken` is a CLIENT-side default — "The SDK generates one automatically when the
//! field is omitted" — so a code-generated client fills it in for every call it sends, and the
//! service requires it of none.
//!
//! Nothing about the member is read before this service's store: a create on a bus that is not
//! there, stating no token, is that bus's not-found.
//!
//! A value the member DOES state is held to the member's own constraints: one outside its
//! `@length` or its `@pattern` — the empty string among them — is refused by those constraints at
//! the input-validation front door, in the constraint envelope every other bad value is stated in
//! ([`super::validation`]).
//!
//! The token a request states is read by the handlers, where it decides replay
//! ([`crate::state::idempotency_token_of`], the one reading of the member): a retry carrying the
//! token of an earlier call replays that call's resource, and one carrying it with other
//! parameters is the mismatch the model names.
