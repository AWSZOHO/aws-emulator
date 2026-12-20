// SPDX-License-Identifier: CC0-1.0

//! Moved: what this service's creates do with `ClientToken` is pinned by
//! `crate::an_idempotency_token_is_required`, which is where the rule lives, beside
//! `crate::idempotency_token_value_boundary` for the values that member may carry.
//!
//! A call whose input declares the member is REFUSED when the request states it not at all —
//! recorded behaviour requires the member on the wire, whatever the model's optional marking and
//! its client-side default say — and refused in the constraint envelope the member's own
//! `@length` 1..64 and `@pattern` put a value they exclude in. The suite that pins both readings
//! spans every call that takes the member: the three creates and the rotation of a webhook
//! credential.
