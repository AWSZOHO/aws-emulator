// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler ran.
//!
//! The centralized walk enforces the modelled input constraints and hands [`Refusal`] to
//! [`crate::service`] STRUCTURALLY — one `Violation` per offending member, carrying the
//! dotted path it sits at, what it failed and what it held — because no model records the
//! sentence a service says.
//!
//! The one choice this service makes about that sentence is that every class whose
//! violation has a VALUE states none of it: a clause names the member path and the
//! constraint that member has to respect and stops there, whichever member carried the
//! value, whichever bound it broke and whatever it held. A member ABSENT from the request
//! has no value to withhold and is stated as the `null` it was — a fact about the shape of
//! the request rather than a value the caller sent.
//!
//! WHAT SETTLED that choice: the captured page-size refusal of `SearchPublicRecords` that
//! the replay gate walks carries the value-withholding form, and only that form replays
//! clean. A reader asked to quote the number for a class again should replay that transcript
//! first.
//!
//! The envelope, its error count, the clause, the member paths, the value half and every
//! constraint class's requirement sentence belong to
//! [`service_common::validation_message`] — the shared home for this wording — and to the
//! framework behind it. None of them is spelled here, so this service cannot word a
//! constraint differently from the services that state the same sentence; the one thing this
//! seam chooses is WHICH class withholds its value half, and here that is all of them.
//! `tests/all/constraint_refusal_wording.rs` pins those clauses over the wire.

use service_common::validation_message::{
    aws_validation_refusal_withholding_violations, envelope_over, valueless_clause,
};
use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// How this service states `refusal`, or `None` to keep the framework's own wording.
///
/// `None` for anything that is not an input-constraint refusal: an authentication refusal is
/// a different failure with its own status and code, and nothing about it is this service's
/// to word. The code travels with the message and stays the modelled `ValidationException`
/// (HTTP 400) a client branches on.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    aws_validation_refusal_withholding_violations(refusal, states_no_value)
}

/// Whether the clause stating `violation` leaves its value half out.
///
/// Every class that HAS a value does: the member path and the constraint are the whole of
/// what a caller is told about what it sent. A member that was not there carries no value to
/// leave out, so its clause keeps the `null` the framework states it with.
fn states_no_value(violation: &Violation) -> bool {
    !matches!(violation.kind, ViolationKind::MissingRequiredMember)
}

/// The whole message a report of ONE constraint violation states, for a handler that restates
/// a modelled bound its own walk depends on.
///
/// It goes through the SAME clause and envelope the boundary refusal above goes through, so a
/// value outside a bound reads the same however it reached the operation. The framework's own
/// clause is the fallback for a violation whose value half the shared layer cannot drop,
/// which keeps this path free of a second spelling.
pub(crate) fn stated_constraint(violation: &Violation) -> String {
    let clause = valueless_clause(violation).unwrap_or_else(|| violation.message());
    let stated = envelope_over(::std::slice::from_ref(&clause));
    stated.unwrap_or(clause)
}

#[cfg(test)]
mod tests {
    use super::*;

    use smithy_server_runtime::ViolationKind;

    /// One violation of `kind` at `path`, for the value a request sent.
    fn violation(path: &str, kind: ViolationKind, value: &str) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: Some(value.to_owned()),
            sensitive: false,
        }
    }

    /// Every class this service's own model reaches states the member it sat at and the
    /// constraint it broke, and NO value half — whichever member, whichever end of the bound
    /// and whatever magnitude or length was submitted. The wire-level counterpart, over the
    /// real operation and its real members, is `tests/all/constraint_refusal_wording.rs`.
    #[test]
    fn a_constraint_clause_names_its_member_and_bound_and_states_no_value() {
        for (path, kind, submitted, requirement) in [
            (
                "maxResults",
                ViolationKind::MaxValue("100".to_owned()),
                "101",
                "Member must have value less than or equal to 100",
            ),
            (
                "maxResults",
                ViolationKind::MinValue("1".to_owned()),
                "0",
                "Member must have value greater than or equal to 1",
            ),
            (
                "maxResults",
                ViolationKind::MaxValue("100".to_owned()),
                "2147483647",
                "Member must have value less than or equal to 100",
            ),
            (
                "nextToken",
                ViolationKind::MinLength(1),
                "",
                "Member must have length greater than or equal to 1",
            ),
            (
                "searchQuery",
                ViolationKind::MaxLength(1024),
                "a very long query",
                "Member must have length less than or equal to 1024",
            ),
        ] {
            let stated = refused(&Refusal::Invalid(vec![violation(
                path,
                kind.clone(),
                submitted,
            )]))
            .expect("an input-constraint refusal is this service's to state");
            let expected = format!(
                "1 validation error detected: Value at '{path}' failed to satisfy constraint: \
                 {requirement}"
            );
            assert_eq!(
                stated.message, expected,
                "case {path} {kind:?} of {submitted:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// A member absent from the request is stated as the `null` it was: the shape of the
    /// request rather than a value a caller sent, so there is nothing to withhold.
    #[test]
    fn an_absent_member_states_the_null_it_was() {
        let absent = Violation {
            path: "records".to_owned(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        };
        let stated = refused(&Refusal::Invalid(vec![absent]))
            .expect("an absent required member is a constraint refusal");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value null at 'records' failed to satisfy \
             constraint: Member must not be null",
            "an absent member states the null it was, got {:?}",
            stated.message
        );
    }

    /// A handler restating a modelled bound of its own states the SAME sentence the boundary
    /// refusal does, so one value outside one bound reads one way however it arrived.
    #[test]
    fn a_restated_bound_reads_as_the_boundary_refusal_does() {
        for (kind, submitted) in [
            (ViolationKind::MaxValue("100".to_owned()), "101"),
            (ViolationKind::MinValue("1".to_owned()), "0"),
        ] {
            let one = violation("maxResults", kind.clone(), submitted);
            let restated = stated_constraint(&one);
            let at_the_boundary = refused(&Refusal::Invalid(vec![one.clone()]))
                .expect("an input-constraint refusal is this service's to state")
                .message;
            assert_eq!(
                restated, at_the_boundary,
                "case {kind:?} of {submitted:?}: expected {at_the_boundary:?}, got {restated:?}"
            );
        }
    }

    /// An authentication refusal is not this service's to word, and the code a constraint
    /// refusal travels with stays the modelled one.
    #[test]
    fn only_an_input_constraint_refusal_is_reworded() {
        assert_eq!(
            refused(&Refusal::Unauthenticated),
            None,
            "an authentication refusal is not this service's to word"
        );
        let chosen = refused(&Refusal::Invalid(vec![violation(
            "maxResults",
            ViolationKind::MaxValue("100".to_owned()),
            "101",
        )]))
        .expect("an input-constraint refusal is reworded");
        assert_eq!(
            chosen.code, "ValidationException",
            "the code stays the modelled one, got {:?}",
            chosen.code
        );
    }
}
