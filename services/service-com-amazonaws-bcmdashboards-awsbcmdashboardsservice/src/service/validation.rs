// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the framework refused before any handler ran.
//!
//! The centralized walk enforces the modelled input constraints and hands [`Refusal`] to
//! [`crate::service`] STRUCTURALLY — one `Violation` per offending member, carrying the
//! dotted path it sits at, what it failed and what it held — because no model records the
//! sentence a service says. The one choice this service makes about that sentence is how a
//! `@pattern` requirement is quoted — the expression without the pair of whole-value anchors
//! the model wraps it in, which is the shared wording layer's default; the CHECK is unchanged,
//! it still runs the model's pattern as written, so only the rendering drops the pair.
//!
//! The STRING classes state the standard AWS clause IN FULL, the value half included:
//! `Value '<the value the request submitted>' at '<member path>' failed to satisfy constraint:
//! <requirement>`. A string outside a `@length` or outside a `@pattern` quotes itself, and a
//! member absent from the request states the `null` it was.
//!
//! Two classes state NO value. A COLLECTION over its `@length` has no scalar rendering to
//! quote, which is the shared layer's own rule. A NUMBER outside its member's declared
//! `@range` is the one this service chooses: its clause names the member path and the bound
//! alone — `Value at '<member path>' failed to satisfy constraint: Member must have value
//! {less,greater} than or equal to <bound>` — with the number the request submitted nowhere in
//! the sentence, at either end of the range, for any magnitude or sign, and for every `@range`
//! member of this service's surface at whatever depth it sits.
//!
//! WHY that class withholds it, stated here so the choice is not made again from scratch: the
//! two accounts this project holds of this one sentence disagree. A CAPTURED response of the
//! service — the transcript of a page-size refusal — states the clause without a value half,
//! while a hand-written check asserts the value-echoing form of the same refusal. A capture is
//! evidence of what the service said; an assertion is a claim about it, so this seam follows
//! the capture, and the sentence has been flipped between the two forms more than once by
//! reading only the other one. A reader asked to put the value half back for this class should
//! replay the captured refusal first: unless that transcript changes, the clause stays as it is
//! below, and the clause another class states is a separate question.
//!
//! The envelope, its error count, the clause, the member paths, the value half and every
//! constraint class's requirement sentence belong to
//! [`service_common::validation_message`] — the shared home for this wording — and to the
//! framework behind it. None of them is spelled here, so this service cannot word a
//! constraint differently from the services that state the same sentence; the ONE thing
//! chosen here is WHICH classes withhold the value half.
//! `tests/all/range_refusal_wording.rs` pins the range clause over the wire, and
//! `tests/all/refused_value_echo.rs` pins it over the whole numeric domain a declared range
//! refuses.

use service_common::validation_message::aws_validation_refusal_withholding_violations;
use smithy_server_runtime::{Refusal, Refused, Violation, ViolationKind};

/// How this service states `refusal`, or `None` to keep the framework's own wording.
///
/// `None` for anything that is not an input-constraint refusal: an authentication refusal is
/// a different failure with its own status and code, and nothing about it is this service's
/// to word. The code travels with the message and stays the modelled `ValidationException`
/// (HTTP 400) a client branches on.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    aws_validation_refusal_withholding_violations(refusal, withholds_value)
}

/// Whether the clause stating `violation` leaves its value half out.
///
/// Keyed on the constraint CLASS and not on the member, because that is what the choice is
/// about: a value outside a declared `@range` is stated at every `@range` member of this
/// service's surface with the member path and the broken bound alone, while the same member
/// keeps its value half for every other requirement it can break.
fn withholds_value(violation: &Violation) -> bool {
    matches!(
        violation.kind,
        ViolationKind::MinValue(_) | ViolationKind::MaxValue(_)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One violation of `kind` at `path`, for the value a request sent.
    fn violation(path: &str, kind: ViolationKind, value: &str) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: Some(value.to_owned()),
            sensitive: false,
        }
    }

    /// Either end of a declared range is stated with the member the number sat at and the
    /// bound it broke, and with no value half at all — whatever the magnitude or sign of what
    /// was submitted and at whatever depth the member sits. The wire-level counterpart, over
    /// real operations and real members, is `tests/all/range_refusal_wording.rs`.
    #[test]
    fn a_range_clause_names_its_member_and_bound_and_states_no_value() {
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
                "widgets.1.member.width",
                ViolationKind::MaxValue("6".to_owned()),
                "7",
                "Member must have value less than or equal to 6",
            ),
            (
                "widgets.1.member.height",
                ViolationKind::MinValue("4".to_owned()),
                "-7",
                "Member must have value greater than or equal to 4",
            ),
            (
                "maxResults",
                ViolationKind::MaxValue("100".to_owned()),
                "2147483647",
                "Member must have value less than or equal to 100",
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

    /// Every other scalar class states its value too: what the request submitted, and an
    /// absent member the `null` it was.
    #[test]
    fn another_class_states_its_value() {
        for (kind, expected) in [
            (
                ViolationKind::MinLength(20),
                "Value '101' at 'arn' failed to satisfy constraint: Member must have length \
                 greater than or equal to 20",
            ),
            (
                ViolationKind::MaxLength(50),
                "Value '101' at 'arn' failed to satisfy constraint: Member must have length \
                 less than or equal to 50",
            ),
            (
                ViolationKind::Pattern("^[0-9a-f]{32}$".to_owned()),
                "Value '101' at 'arn' failed to satisfy constraint: Member must satisfy \
                 regular expression pattern: [0-9a-f]{32}",
            ),
        ] {
            let stated = refused(&Refusal::Invalid(vec![violation("arn", kind.clone(), "101")]))
                .expect("an input-constraint refusal is this service's to state");
            let expected = format!("1 validation error detected: {expected}");
            assert_eq!(
                stated.message, expected,
                "case {kind:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }

        let absent = Violation {
            path: "name".to_owned(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        };
        let stated = refused(&Refusal::Invalid(vec![absent]))
            .expect("an absent required member is a constraint refusal");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value null at 'name' failed to satisfy constraint: \
             Member must not be null",
            "an absent member states the null it was, got {:?}",
            stated.message
        );
    }

    /// A COLLECTION over its `@length` states no value for its own reason: the walk's own
    /// summary of a list is not anything a caller submitted, and a list has no scalar
    /// rendering to quote.
    #[test]
    fn a_collection_length_clause_states_no_value() {
        let stated = refused(&Refusal::Invalid(vec![violation(
            "widgets",
            ViolationKind::MaxLength(20),
            "21 items",
        )]))
        .expect("an input-constraint refusal is this service's to state");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value at 'widgets' failed to satisfy constraint: \
             Member must have length less than or equal to 20",
            "a collection states the member and the bound alone, got {:?}",
            stated.message
        );
    }

    /// One request breaking a range AND another class states each clause under one envelope,
    /// each as its own class is stated: the range names its member and bound alone, the
    /// string quotes the value it was handed there.
    #[test]
    fn each_class_states_its_clause_under_one_envelope() {
        let stated = refused(&Refusal::Invalid(vec![
            violation("maxResults", ViolationKind::MaxValue("100".to_owned()), "101"),
            violation("nextToken", ViolationKind::MinLength(1), ""),
        ]))
        .expect("an input-constraint refusal is this service's to state");
        assert_eq!(
            stated.message,
            "2 validation errors detected: Value at 'maxResults' failed to satisfy \
             constraint: Member must have value less than or equal to 100; Value '' at \
             'nextToken' failed to satisfy constraint: Member must have length greater than \
             or equal to 1",
            "each class states its own clause, got {:?}",
            stated.message
        );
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
