// SPDX-License-Identifier: CC0-1.0

//! The memory store's own ceiling: how this service words [`MAX_MEMORIES`] being met, and the
//! retention ceiling every request that configures a memory's event expiry is held to.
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

/// The longest event retention, in days, a memory may be configured with.
///
/// The service enforces this ceiling on the `eventExpiryDuration` of every request that
/// configures a memory's retention, and the model states it where it states the member's
/// bounds most recently: `HarnessManagedMemoryConfiguration$eventExpiryDuration` is
/// `@range(min 3, max 365)`
/// (`smithy_query shape=HarnessManagedMemoryConfiguration`), and `UpdateMemory` documents the
/// same member as "The number of days after which memory events will expire, between 7 and
/// 365 days" (`smithy_query doc shape=UpdateMemoryInput member=eventExpiryDuration`). The
/// `@range(min 3, max 3650)` the create and the update inputs declare for it is the looser
/// bound of the two, which the boundary walk refuses outside of; a value inside that range but
/// past this ceiling is refused HERE.
///
/// Only the MAXIMUM is enforced beyond the model's own range: no refusal of a value below the
/// documented floor of 7 is on record, so the floor stays the `@range` minimum the boundary
/// walk already applies.
pub const MAX_EVENT_EXPIRY_DURATION_DAYS: i32 = 365;

/// The member a request carries a memory's event retention under, which the refusal below
/// names: the same spelling on `CreateMemory` and on `UpdateMemory`
/// (`smithy_query operation=CreateMemory,UpdateMemory`).
const EVENT_EXPIRY_DURATION_MEMBER: &str = "eventExpiryDuration";

/// Hold a requested event retention to [`MAX_EVENT_EXPIRY_DURATION_DAYS`], the way the
/// enforcing operation words a constraint violation.
///
/// `None`, or a value at or below the ceiling, is accepted; anything above it is the modelled
/// `ValidationException` (HTTP 400), so the memory is left exactly as it was and the caller's
/// error path runs. `input_schema` is the enforcing operation's own input shape, which decides
/// how the clause is worded ([`crate::service::validation`]) — the sentence itself is not
/// spelled here, so a bound a HANDLER enforces reads exactly like one the boundary walk
/// enforces.
pub fn checked_event_expiry_duration(
    requested: Option<i32>,
    input_schema: &'static ::aws_smithy_schema::Schema,
) -> Result<(), ValidationException> {
    let Some(requested) = requested.filter(|days| *days > MAX_EVENT_EXPIRY_DURATION_DAYS) else {
        return Ok(());
    };
    let violation = ::aws_smithy_schema_server::constraints::Violation {
        path: EVENT_EXPIRY_DURATION_MEMBER.to_string(),
        kind: ::aws_smithy_schema_server::constraints::ViolationKind::MaxValue(
            MAX_EVENT_EXPIRY_DURATION_DAYS.to_string(),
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
                     {MAX_EVENT_EXPIRY_DURATION_DAYS}"
                )
            }),
        reason: VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: None,
    })
}
