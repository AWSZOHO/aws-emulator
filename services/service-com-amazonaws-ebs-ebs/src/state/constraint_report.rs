// SPDX-License-Identifier: CC0-1.0

//! The framework's constraint report, held to the `Message` member that has to carry it.
//!
//! An operation that takes a member OFF the request boundary (`skip_validation`) judges it
//! against the model's own constraints itself and reports the result in the framework's own
//! report — the same walk, the same clause and the same envelope the boundary would have
//! produced. What differs is where the report travels: the boundary puts it in a synthetic
//! envelope of its own, while a report the SERVICE raises travels in a MODELLED error, whose
//! `Message` member targets `ErrorMessage` and carries that shape's `@length`
//! ([`super::ERROR_MESSAGE_MAX_LENGTH`]).
//!
//! Nothing enforces an OUTPUT constraint at runtime — the validating walk runs over
//! operation INPUTS — and the clause the framework writes quotes the rejected value at a
//! ceiling of its own that is as large as that whole `Message` member, while a member taken
//! off the boundary has no enforced bound at all by the time a clause quotes its value. So a
//! report put in a modelled `Message` is sized by the REQUEST unless it is held here: this
//! module is where every report this service raises is held, exactly as
//! [`super::fitted_message`] holds every sentence the service words for itself.
//!
//! What one clause quotes is held to what THAT CLAUSE leaves of the maximum, rather than to a
//! share of one budget divided between the clauses of a report: the same value has to earn
//! the same clause from every operation that judges the member
//! ([`super::checksum`], [`super::checksum_algorithm`] each declare one form for the several
//! operations that bind it), and a share depends on what ELSE a particular request broke. So
//! the hold is a property of the clause and of the model alone.

use ::aws_smithy_schema_server::constraints::Violation;

use super::ERROR_MESSAGE_MAX_LENGTH;

/// The framework's report over `violations`, with what the REQUEST sized in it — the value
/// each clause quotes — held to what that clause's own prose leaves of the `Message` member
/// carrying it, and `None` when there is no violation to report (exactly as the framework's
/// own envelope answers).
///
/// The report itself is the framework's: the count, the clauses, their member paths, their
/// requirement sentences and the separator between them are all rendered by
/// `aws_smithy_schema_server::envelope`, so a member the service judges is reported exactly
/// as one the boundary judges and no part of that wording is restated here. The ONE thing
/// this adds is the fit, and it touches only the values the clauses quote.
///
/// A report stating ONE clause therefore fits the member that carries it whatever the
/// request sent. A request breaking several constraints at once states a clause for each,
/// and the clauses' own prose — member paths and requirement sentences, all of them the
/// MODEL's — can fill the member on its own; every clause is still stated, because a clause
/// the caller has to act on is worse lost than stated past the bound, and no request can
/// lengthen the report beyond what its model-sized clauses take.
pub fn fitted(violations: &[Violation]) -> Option<String> {
    let fitted: Vec<Violation> = violations.iter().map(held).collect();
    ::aws_smithy_schema_server::envelope(&fitted)
}

/// `violation` with the value its clause quotes held to [`quoting_budget`], and unchanged
/// when it quotes none or when holding it would state the value in MORE characters than the
/// value itself takes — a value shorter than the marker naming its own byte count is quoted
/// whole, since that count would say less in more characters.
fn held(violation: &Violation) -> Violation {
    let Some(value) = quoted_value(violation) else {
        return violation.clone();
    };
    let Some(budget) = quoting_budget(violation) else {
        return violation.clone();
    };
    // The elision is the tree's one elision of an echo
    // (`service_common::validation::echo_held_to`): a character-boundary-safe prefix keeping
    // the marker that names the whole value's byte count, which is the marker the framework's
    // own walk writes, so a caller reads one convention whichever side judged the value and
    // still learns how much it sent. Counted in BYTES against a maximum the model counts in
    // characters, which is the conservative reading of the same bound.
    let held = ::service_common::validation::echo_held_to(value, budget);
    if held.len() >= value.len() {
        return violation.clone();
    }
    Violation {
        value: Some(held.into_owned()),
        ..violation.clone()
    }
}

/// How much of its value one clause may quote: what the report stating that clause ALONE
/// takes once the clause's own prose is in it, subtracted from the maximum of the member the
/// report is carried in.
///
/// Measured by rendering that one-clause report with the value EMPTY, so the envelope, the
/// member path, the requirement sentence and the punctuation between them are counted as the
/// framework words them and this cannot drift from the wording it holds. The count is a
/// property of the clause, so a given member's given requirement leaves the same room for a
/// value in every report it is stated in.
fn quoting_budget(violation: &Violation) -> Option<usize> {
    let bare = Violation {
        value: Some(String::new()),
        ..violation.clone()
    };
    let prose = ::aws_smithy_schema_server::envelope(::std::slice::from_ref(&bare))?.len();
    Some(ERROR_MESSAGE_MAX_LENGTH.saturating_sub(prose))
}

/// The value the clause of `violation` quotes, and `None` for a clause that quotes none: an
/// absent member, which has no value to quote, and a `@sensitive` member, whose value the
/// walk withholds from the clause altogether. Neither is sized by the request, so neither is
/// held.
fn quoted_value(violation: &Violation) -> Option<&str> {
    if violation.sensitive {
        return None;
    }
    violation.value.as_deref()
}
