// SPDX-License-Identifier: CC0-1.0

//! The idempotency token a call of this service that declares one takes, and what a request
//! stating none of it is answered.
//!
//! Every create of this service declares `ClientToken` (`@idempotencyToken`, `@length` 1..64,
//! `@pattern ^[\u{0021}-\u{007E}]+$`), as does the rotation of a webhook credential. The model
//! marks the member optional and documents the trait on it as a CLIENT-side default ("The SDK
//! generates one automatically when the field is omitted"), but recorded behaviour of this
//! service is that the member is REQUIRED on the wire: a request that states it not at all is
//! refused `InvalidInputException` (400), whose `Message` names the member it left out.
//!
//! That refusal is decided from the request alone and answered by the handler that takes the
//! member, ahead of everything about this service's store: a create naming a bus that is not
//! there and stating no token is refused for the TOKEN, and the bus it named is never resolved
//! and never reported. The one reading of both halves of the member —
//! `crate::state::missing_idempotency_token`, the refusal, and
//! `crate::state::idempotency_token_of`, the token a served call is idempotent on — lives in
//! `crate::state::idempotency_token`, so no two handlers can disagree about either.
//!
//! A value the member DOES state is held to the member's own constraints: one outside its
//! `@length` or its `@pattern` — the empty string among them — is refused by those constraints at
//! the input-validation front door, in the constraint envelope every other bad value is stated in
//! ([`super::validation`]).
//!
//! The token a request states then decides replay: a retry carrying the token of an earlier call
//! replays that call's resource, and one carrying it with other parameters is the mismatch the
//! model names.
