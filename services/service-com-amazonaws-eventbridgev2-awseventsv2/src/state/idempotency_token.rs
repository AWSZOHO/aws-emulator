// SPDX-License-Identifier: CC0-1.0

//! The idempotency token every call of this service that is idempotent on one takes it in,
//! and what a request stating that member not at all is refused with.
//!
//! The member is `ClientToken` (`@idempotencyToken`, `@length` 1..64,
//! `@pattern ^[\u{0021}-\u{007E}]+$`), declared on the input of the three creates — of an
//! event bus, of an EventSource and of a subscriber — and of the rotation of a webhook
//! credential. The model marks it optional and the trait on it is a CLIENT-side default
//! ("The SDK generates one automatically when the field is omitted"), but recorded behaviour
//! of this service is that the member is required ON THE WIRE: a request that states it not at
//! all is refused `InvalidInputException` (400) and nothing is resolved, read or minted for it.
//!
//! Two readings of the member live here, so no two handlers can disagree about either:
//!
//! * [`missing_idempotency_token`] — the refusal of a request that states no token at all,
//!   which every call declaring the member asks FIRST, from the request alone, before the
//!   resource the request names is resolved and before anything is written;
//! * [`idempotency_token_of`] — the token a served call is idempotent ON, which decides replay:
//!   a retry carrying the token of an earlier call replays that call's resource, and one
//!   carrying it with other parameters is the mismatch the model names.
//!
//! A value the member DOES state is held to the member's own constraints: one outside its
//! `@length` or its `@pattern` — the empty string among them — is refused by those constraints
//! at the input-validation front door, in the constraint envelope every other bad value is
//! stated in (`crate::service::validation`).

use crate::service::types_local::InvalidInputException;

/// The member every call of this service that is idempotent on a token takes that token in,
/// as the model spells it on the wire.
pub const CLIENT_TOKEN_MEMBER: &str = "ClientToken";

/// The whole `Message` of the `InvalidInputException` a call whose input declares an
/// idempotency token answers when the request states that member not at all.
///
/// FIXED text of that error class, with the MEMBER NAME its one variable part — taken from the
/// model rather than from the request, which states nothing for it. Nothing of the request's
/// own values appears in it: the caller is told which member it left out, not what it sent.
#[must_use]
pub fn member_is_required(member: &str) -> String {
    format!("{member} is required")
}

/// The refusal of a call whose input declares the idempotency token and whose request states
/// no usable one, or `None` for a request that states one.
///
/// Asked from the REQUEST alone, so every handler that takes the member asks it before the
/// store is read: a request missing the member is refused for that member rather than for the
/// resource it happens to name, and a refused call mints nothing.
#[must_use]
pub fn missing_idempotency_token(client_token: Option<&str>) -> Option<InvalidInputException> {
    if idempotency_token_of(client_token).is_some() {
        return None;
    }
    Some(InvalidInputException {
        message: Some(member_is_required(CLIENT_TOKEN_MEMBER)),
    })
}

/// The idempotency token `client_token` carries for the call to be idempotent ON —
/// the member stated, with a value the member can carry.
///
/// The ONE reading of that member for this service, so no two handlers can disagree about
/// which call is idempotent on a token. It decides REPLAY: a stored resource's own token
/// is what a later retry is matched against.
#[must_use]
pub fn idempotency_token_of(client_token: Option<&str>) -> Option<&str> {
    client_token.filter(|token| !token.trim().is_empty())
}
