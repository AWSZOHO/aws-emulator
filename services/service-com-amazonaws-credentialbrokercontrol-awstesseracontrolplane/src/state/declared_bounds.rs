// SPDX-License-Identifier: CC0-1.0

//! The declared bounds this service's HANDLERS have to apply, and the envelope they
//! are stated in.
//!
//! Every constraint the model declares is refused by the framework's own walk before
//! a handler runs — except the ones nested inside a UNION. A union's member schema
//! carries the member's name, its index and its shape type and nothing else, so a
//! `@length` declared on a union member is a rule the walk cannot see and that only
//! the code reading that union can apply. Left unapplied, a value past such a bound
//! is not refused at all: it is attempted, and whatever the attempt runs into is
//! reported instead of the 400 the bound calls for.
//!
//! The clause such a refusal states is the framework's and this tree's shared one
//! ([`::service_common::validation_message`]), stated over the same structural
//! violation the walk would have produced, so a bound applied here and a bound the
//! walk applies cannot be worded two ways.

use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
use ::smithy_server_runtime::Refusal;

use crate::ops::types::ValidationException;

use super::{invalid_field_value, REASON_INVALID_FIELD_VALUE};

/// Refuse `value` when it is outside the `@length` bounds declared for the member at
/// `path`, as the boundary envelope states that refusal.
///
/// `@length` counts a string's CHARACTERS, which is what the walk counts too.
pub fn within_declared_length(
    path: &str,
    value: &str,
    min: usize,
    max: usize,
) -> Result<(), ValidationException> {
    let length = value.chars().count();
    if length > max {
        return Err(stated(path, ViolationKind::MaxLength(as_bound(max))));
    }
    if length < min {
        return Err(stated(path, ViolationKind::MinLength(as_bound(min))));
    }
    Ok(())
}

/// The bound as the violation carries one. A declared `@length` bound is far inside
/// `i64`, so a value that does not fit is reported as the largest bound there is
/// rather than wrapping into a smaller one.
fn as_bound(bound: usize) -> i64 {
    i64::try_from(bound).unwrap_or(i64::MAX)
}

/// The modelled 400 for one violation, worded by the shared renderer.
///
/// The value half is stated by nobody: this service names the member it refused and
/// never what the caller sent there, which is also why `sensitive` is set — the
/// members this is applied to are the credential values themselves.
fn stated(path: &str, kind: ViolationKind) -> ValidationException {
    let violation = Violation {
        path: path.to_string(),
        kind,
        value: None,
        sensitive: true,
    };
    let refusal = Refusal::Invalid(vec![violation]);
    match ::service_common::validation_message::aws_validation_refusal_withholding_violations(
        &refusal,
        |_| true,
    ) {
        Some(refused) => ValidationException {
            message: refused.message,
            reason: REASON_INVALID_FIELD_VALUE.to_string(),
        },
        // The renderer states every violation class this service builds, so there is
        // nothing it declines; the service's own field refusal stands behind it all
        // the same, so a class it ever declines is still a 400 naming the member.
        None => invalid_field_value(path, "the value is outside the bounds this API declares"),
    }
}
