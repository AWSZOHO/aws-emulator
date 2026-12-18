// SPDX-License-Identifier: CC0-1.0

//! The idempotency token a call of this service that declares one takes, and what a request
//! stating none of it is answered.
//!
//! Every create of this service declares `ClientToken` (`@idempotencyToken`, `@length` 1..64,
//! `@pattern ^[\u{0021}-\u{007E}]+$`), as does the rotation of a webhook credential, and this
//! service SERVES such a call only WITH it: a request stating the member not at all is refused
//! `400` `InvalidInputException` carrying this service's sentence for a missing request
//! parameter ([`crate::state::client_token_required`]). Each of those calls either provisions a
//! resource under a name it then owns or replaces a credential, so a caller whose request timed
//! out has to be able to repeat it without minting a second resource or rotating twice — which
//! is what the token is for, and a code-generated client fills it in for every call it sends
//! ("The SDK generates one automatically when the field is omitted"), so the only request that
//! reaches a handler without it is one that left the member out deliberately.
//!
//! That refusal is read from the REQUEST alone, so each handler answers it before it reaches
//! this service's store and before the resource the request names is resolved: a create on a
//! bus that is not there, stating no token, is the parameter refusal rather than the not-found.
//!
//! A value the member DOES state is held to the member's own constraints as well: one outside
//! its `@length` or its `@pattern` — the empty string among them — is refused by those
//! constraints at the input-validation front door, in the constraint envelope every other bad
//! value is stated in ([`super::validation`]).
//!
//! The token a request states is read once more, by the handlers, where it decides replay
//! ([`crate::state::idempotency_token_of`], the one reading of the member for both): a retry
//! carrying the token of an earlier call replays that call's resource, and one carrying it with
//! other parameters is the mismatch the model names.
