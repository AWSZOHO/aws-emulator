// SPDX-License-Identifier: CC0-1.0

//! The ORDER the clauses about ONE member are stated in, which this endpoint states PER
//! POSITION rather than per constraint class.
//!
//! One value can break two requirements of the member that carries it at once — a `@length`
//! bound and the `@pattern` beside it — and the refusal then carries a clause about each,
//! joined in one counted envelope ([`crate::service`] owns the words, this module owns only
//! their order). Which of the two comes FIRST is not derivable from the constraint classes,
//! from the shape, or from the value: this endpoint's recorded refusals state a member's
//! EXPRESSION clause before its BOUND clause at most positions, and the opposite at the
//! positions listed in [`BOUND_BEFORE_EXPRESSION`] — `CancelIngestionJob`'s `collectionId`
//! is recorded bound-first while `ListIngestionJobs`' and `GetIngestionJob`'s `collectionId`,
//! the SAME `CollectionId` shape at the same member name with the same two requirements, are
//! recorded expression-first, and the two values recorded past that shape's length ceiling
//! are both forty-one lowercase characters. The order is therefore a fact about the position
//! (the operation and the member path a clause names), held here as data, with this
//! endpoint's expression-first order as what every position not listed keeps.
//!
//! What is NOT per position: the clauses themselves, their member paths and their
//! requirements, which stay exactly as the validating walk collected them; the
//! expression-first order an unlisted position is stated in, which is the tree's own
//! (`service_common::validation_message::in_pattern_first_order`, applied to that member's
//! clauses alone); the bound-first order a listed position keeps, which is the order that
//! walk collected (it evaluates a `@length` bound before the `@pattern` beside it); and the
//! order of the MEMBERS of one message, which stays where that walk found them. Only WHICH
//! positions keep the collected order is decided here, so a listed position cannot be worded
//! differently from an unlisted one.
//!
//! An entry is added only for a position whose OWN refusals are recorded bound-first —
//! nothing is inferred from a neighbouring member or operation — and a key that explained
//! both orders from the model, the value or the clause text would replace the table rather
//! than extend it.

use ::aws_smithy_schema_server::constraints::Violation;

/// The positions whose refusals are recorded stating a member's BOUND clause before the
/// `@pattern` clause beside it, as (the operation's wire name, the member path a clause names
/// the value at).
///
/// Each entry is a position whose OWN refusals are recorded that way, with the recording
/// behind it:
///
/// * `CancelIngestionJob`/`collectionId` — a forty-one character collection id is answered
///   `… at 'collectionId' failed to satisfy constraint: Member must have length less than or
///   equal to 40; … Member must satisfy regular expression pattern: [a-z0-9]{3,40}`;
/// * `UpdateCollectionGroup`/`id` — a forty-one character group id is answered with that same
///   pair about `id`, bound first.
///
/// Everything else is stated with that member's expression clause first, which is what this
/// endpoint's other recorded refusals show (`GetIngestionJob`'s and `ListIngestionJobs`'
/// `collectionId`).
const BOUND_BEFORE_EXPRESSION: &[(&str, &str)] = &[
    ("CancelIngestionJob", "collectionId"),
    ("UpdateCollectionGroup", "id"),
];

/// Whether the clauses about the member `path` of `operation` keep the order the validating
/// walk collected them in, which states that member's bound before its expression.
fn keeps_the_collected_order(operation: Option<&str>, path: &str) -> bool {
    let Some(operation) = operation else {
        // A refusal stated where the operation is not in scope keeps this endpoint's own
        // order, which is what every position but the listed ones is recorded in.
        return false;
    };
    BOUND_BEFORE_EXPRESSION
        .iter()
        .any(|(stated, member)| *stated == operation && *member == path)
}

/// `violations` in the order one refusal of `operation` states them: the clauses about a
/// position recorded bound-first exactly where the walk collected them, every other member's
/// clauses with that member's expression clause first, and the members themselves left where
/// that walk found them.
///
/// The expression-first order itself is not written here — it is the tree's own
/// (`service_common::validation_message::in_pattern_first_order`), applied to the clauses of
/// ONE member at a time, which is what makes this a GATE on that order rather than a second
/// copy of it.
#[must_use]
pub(super) fn in_stated_clause_order(
    operation: Option<&str>,
    violations: &[Violation],
) -> Vec<Violation> {
    let mut stated: Vec<Violation> = Vec::with_capacity(violations.len());
    let mut done: Vec<&str> = Vec::new();
    for violation in violations {
        // Each member is stated whole at its FIRST clause; its later clauses went with it.
        if done.contains(&violation.path.as_str()) {
            continue;
        }
        done.push(violation.path.as_str());
        let about_this_member: Vec<Violation> = violations
            .iter()
            .filter(|clause| clause.path == violation.path)
            .cloned()
            .collect();
        if keeps_the_collected_order(operation, &violation.path) {
            stated.extend(about_this_member);
            continue;
        }
        stated.extend(
            ::service_common::validation_message::in_pattern_first_order(&about_this_member)
                .into_iter()
                .cloned(),
        );
    }
    stated
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::aws_smithy_schema_server::constraints::ViolationKind;

    /// A violation of the length bound of `path`, as the validating walk collects it: before
    /// the expression violation of the same member.
    fn bound(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::MaxLength(40),
            value: Some("c".repeat(41)),
            sensitive: false,
        }
    }

    /// A violation of the expression of `path`.
    fn expression(path: &str) -> Violation {
        Violation {
            path: path.to_string(),
            kind: ViolationKind::Pattern("[a-z0-9]{3,40}".to_string()),
            value: Some("c".repeat(41)),
            sensitive: false,
        }
    }

    /// The paths and constraint classes of `violations`, as the pairs an order is compared by:
    /// `true` is the expression clause.
    fn stated(violations: &[Violation]) -> Vec<(String, bool)> {
        violations
            .iter()
            .map(|violation| {
                (
                    violation.path.clone(),
                    matches!(violation.kind, ViolationKind::Pattern(_)),
                )
            })
            .collect()
    }

    /// One row of the table below: the case, the operation the refusal is of, the clauses as
    /// collected, and the paths and constraint classes in the order stated.
    type Row = (
        &'static str,
        Option<&'static str>,
        Vec<Violation>,
        Vec<(&'static str, bool)>,
    );

    /// RULE: the clauses of a position recorded bound-first keep the collected order, every
    /// other position states its expression clause first, and neither the operation nor the
    /// member path alone decides it — the same member path is inverted on one operation and
    /// not on another, and one operation inverts one of its members and not another.
    #[test]
    fn only_a_recorded_position_keeps_the_collected_clause_order() {
        let rows: [Row; 6] = [
            (
                "a recorded position: the collected order stands",
                Some("CancelIngestionJob"),
                vec![bound("collectionId"), expression("collectionId")],
                vec![("collectionId", false), ("collectionId", true)],
            ),
            (
                "the same member of another operation: the expression clause leads",
                Some("ListIngestionJobs"),
                vec![bound("collectionId"), expression("collectionId")],
                vec![("collectionId", true), ("collectionId", false)],
            ),
            (
                "another member of a recorded operation: the expression clause leads",
                Some("CancelIngestionJob"),
                vec![bound("ingestionJobId"), expression("ingestionJobId")],
                vec![("ingestionJobId", true), ("ingestionJobId", false)],
            ),
            (
                "both members at once: each in its own order, the members where they were",
                Some("CancelIngestionJob"),
                vec![
                    bound("collectionId"),
                    expression("collectionId"),
                    bound("ingestionJobId"),
                    expression("ingestionJobId"),
                ],
                vec![
                    ("collectionId", false),
                    ("collectionId", true),
                    ("ingestionJobId", true),
                    ("ingestionJobId", false),
                ],
            ),
            (
                "the operation out of scope: this endpoint's own order",
                None,
                vec![bound("collectionId"), expression("collectionId")],
                vec![("collectionId", true), ("collectionId", false)],
            ),
            (
                "one clause about a recorded position: nothing to order",
                Some("UpdateCollectionGroup"),
                vec![bound("id"), bound("description")],
                vec![("id", false), ("description", false)],
            ),
        ];

        for (case, operation, collected, expected) in rows {
            let actual = stated(&in_stated_clause_order(operation, &collected));
            let expected: Vec<(String, bool)> = expected
                .into_iter()
                .map(|(path, pattern)| (path.to_string(), pattern))
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
