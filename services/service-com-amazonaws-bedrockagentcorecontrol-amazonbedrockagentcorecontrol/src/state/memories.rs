// SPDX-License-Identifier: CC0-1.0

//! The memory store's own ceiling: how this service words [`MAX_MEMORIES`] being met, and the
//! retention ceiling the UPDATE path holds a memory's event expiry to.
//!
//! Stated once, beside the memory record rather than in any one `ops/` file, because more
//! than one path writes into that store — `CreateMemory` and the harness that creates the
//! memory it manages — and one store cannot be reported full in two different sentences.

use super::*;

/// How this service words [`MAX_MEMORIES`] being met: the ceiling the account is at, in the
/// form every ceiling of this service is reported in.
pub fn memory_quota_met() -> String {
    format!("this account already holds the maximum of {MAX_MEMORIES} memories")
}

/// The longest event retention, in days, an UPDATE may set on a memory.
///
/// `UpdateMemory` is the one path whose refusal of a retention tighter than the member's own
/// `@range(min 3, max 3650)` (`smithy_query operation=UpdateMemory`) is on record: a value
/// past this ceiling is refused with the modelled `ValidationException`, naming this limit.
/// No other path carries that tighter ceiling — `CreateMemory` accepts its member's whole
/// modelled range, up to and including its inclusive maximum, and the harness configuration
/// shape declares its own `@range(min 3, max 365)`, which the boundary walk applies — so the
/// ceiling is named here as the update's, not as the member's everywhere.
///
/// Only the MAXIMUM is enforced beyond the model's own range: no refusal of a value below the
/// documented floor of 7 is on record, so the floor stays the `@range` minimum the boundary
/// walk already applies.
pub const MAX_UPDATED_EVENT_EXPIRY_DURATION_DAYS: i32 = 365;

/// The member a request carries a memory's event retention under, which the refusal below
/// names: the same spelling on `CreateMemory` and on `UpdateMemory`
/// (`smithy_query operation=CreateMemory,UpdateMemory`).
const EVENT_EXPIRY_DURATION_MEMBER: &str = "eventExpiryDuration";

/// Hold a retention an UPDATE asks for to [`MAX_UPDATED_EVENT_EXPIRY_DURATION_DAYS`], the way
/// the enforcing operation words a constraint violation.
///
/// `None`, or a value at or below the ceiling, is accepted; anything above it is the modelled
/// `ValidationException` (HTTP 400), so the memory is left exactly as it was and the caller's
/// error path runs. `input_schema` is the enforcing operation's own input shape, which decides
/// how the clause is worded ([`crate::service::validation`]) — the sentence itself is not
/// spelled here, so a bound a HANDLER enforces reads exactly like one the boundary walk
/// enforces.
pub fn checked_updated_event_expiry_duration(
    requested: Option<i32>,
    input_schema: &'static ::aws_smithy_schema::Schema,
) -> Result<(), ValidationException> {
    let Some(requested) =
        requested.filter(|days| *days > MAX_UPDATED_EVENT_EXPIRY_DURATION_DAYS)
    else {
        return Ok(());
    };
    let violation = ::aws_smithy_schema_server::constraints::Violation {
        path: EVENT_EXPIRY_DURATION_MEMBER.to_string(),
        kind: ::aws_smithy_schema_server::constraints::ViolationKind::MaxValue(
            MAX_UPDATED_EVENT_EXPIRY_DURATION_DAYS.to_string(),
        ),
        value: Some(requested.to_string()),
        sensitive: false,
    };
    Err(ValidationException {
        // One value past one bound is one violation of a class that module words, so the
        // message always renders; the fallback states the member and the ceiling rather than
        // an empty sentence.
        message: crate::service::validation::handler_refusal_message(&[violation], input_schema)
            .unwrap_or_else(|| {
                format!(
                    "{EVENT_EXPIRY_DURATION_MEMBER} must be at most \
                     {MAX_UPDATED_EVENT_EXPIRY_DURATION_DAYS}"
                )
            }),
        reason: VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: None,
    })
}
