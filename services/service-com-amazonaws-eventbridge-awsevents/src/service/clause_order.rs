// SPDX-License-Identifier: CC0-1.0

//! The order this service states the clauses of ONE `ValidationException` in.
//!
//! The members stay in the order the framework's validating walk reported them — the order
//! the input shape declares them — and within ONE member the clauses are stated in the order
//! the OPERATION's own front door CHECKS the value. Most of this API's operations measure a
//! value against the ceiling on its size first and match it against the expression it must
//! satisfy second; the operations listed in [`GRAMMAR_BEFORE_THE_CEILING`] do it the other way
//! round. Every other requirement — the floor on a value's size, a `@range` bound, an enum
//! value set, an absent required member, a uniqueness requirement — is stated after both,
//! whichever of the two orders an operation takes. So a value shorter than its member admits
//! is refused for its grammar first and its size second on every operation of this API, while
//! one LONGER than its member admits is refused for its size first on most of them and for its
//! grammar first on the operations named below.
//!
//! Only the ORDER is decided here. Each clause, its member path and its requirement sentence
//! stay the framework's, so a refusal this order is applied to cannot word a constraint
//! differently from one it is not.
//!
//! Why the order is per OPERATION and not one rule for the whole API: the order a front door
//! states two clauses of one member in is a property of that front door, which is why the
//! shared orders (`service_common::validation_message`) are a menu rather than a rule — and
//! this API's recorded refusals take two rows of that menu, one member shape (`RuleName`,
//! targeted by the rule a target listing names and by the name a rule read names alike) being
//! recorded in BOTH orders depending on the operation the member sits in. The operations
//! below are therefore reference data about this API, as this service's published expressions
//! (`crate::state::pattern_requirement`) and enum value sets (`super::enum_value_sets`) are,
//! and not something readable off the model.

use smithy_server_runtime::{Violation, ViolationKind};
use std::collections::HashMap;

/// The operations of this API whose front door checks a value's GRAMMAR before the ceiling on
/// its size, so a value breaking both is refused for its expression first.
///
/// Reference data, and the evidence for it, so the next operation recorded in either order can
/// be placed without re-deriving the contrast. One value and one member SHAPE are recorded in
/// BOTH orders, which is what rules out every order that could be read off the request:
///
/// * a rule ARN submitted where a rule NAME belongs — past `RuleName`'s maximum of 64 and
///   outside its expression — is refused by `ListTargetsByRule` with the EXPRESSION clause
///   first and by `DescribeRule` with the CEILING clause first, at `rule` and at `name`;
/// * an account id past `AccountId`'s maximum of 12 and outside its expression is refused by
///   `CreatePartnerEventSource` with the CEILING clause first;
/// * a value below a member's `@length` FLOOR and outside its expression — an empty rule name,
///   bus name, replay name or name prefix — is refused with the expression clause first on
///   every operation recorded, this one included.
///
/// So neither the member, its shape, its value nor the direction of the broken bound decides
/// which of the two orders a refusal takes: the OPERATION does, and which order each takes is
/// reference data about this API rather than something readable off the model. An operation is
/// named here by the name the model gives it, which is the name the served operation reports
/// (`smithy_server_runtime::Operation::NAME`).
const GRAMMAR_BEFORE_THE_CEILING: [&str; 1] = ["ListTargetsByRule"];

/// Where one violation's clause sits among the clauses about the SAME member: the lower the
/// rank, the earlier the clause is stated.
///
/// The two classes an operation can order differently are the `@length` ceiling a value is
/// measured against and the `@pattern` its grammar is checked against
/// ([`GRAMMAR_BEFORE_THE_CEILING`] names the operations that check the grammar first); every
/// other requirement — the `@length` floor, a `@range` bound, an enum value set, an absent
/// required member, a uniqueness requirement — is stated after both. Ranking rather than
/// sorting by variant keeps the comparison total and leaves [`ViolationKind`] (which is
/// `#[non_exhaustive]`) free to grow: a class this service has no order for lands in the last
/// bucket and keeps the walk's own position.
fn clause_rank(grammar_first: bool, kind: &ViolationKind) -> u8 {
    match kind {
        ViolationKind::MaxLength(_) => u8::from(grammar_first),
        ViolationKind::Pattern(_) => u8::from(!grammar_first),
        _ => 2,
    }
}

/// The violations of one refusal of `operation` in the order this service states them.
///
/// `operation` is the modelled name of the operation the request was refused for, and decides
/// only which of the two orders above the clauses about one member take; a refusal found where
/// that name is not known (a body no codec could read, which reaches
/// [`super::EmulatedService::override_refusal`] with the violations alone) names no operation
/// and takes this API's usual order.
///
/// Each violation's key is computed ONCE, in a single pass that remembers where each member
/// was first reported, rather than inside the comparator: a comparator that rescanned the
/// slice would read each path once per pair it is asked about. The sort is STABLE, so two
/// violations this key cannot separate keep the order the walk collected them in, and the
/// walk hands over at most its own ceiling of violations
/// (`service_common::validation::MAX_VIOLATIONS`), so the work is bounded by the framework
/// rather than by one request.
#[must_use]
pub fn as_this_service_states_them<'v>(
    operation: &str,
    violations: &'v [Violation],
) -> Vec<&'v Violation> {
    let grammar_first = GRAMMAR_BEFORE_THE_CEILING.contains(&operation);
    let mut first_reported_at: HashMap<&str, usize> = HashMap::with_capacity(violations.len());
    let mut keyed: Vec<((usize, u8), &Violation)> = violations
        .iter()
        .enumerate()
        .map(|(position, violation)| {
            let member = *first_reported_at
                .entry(violation.path.as_str())
                .or_insert(position);
            (
                (member, clause_rank(grammar_first, &violation.kind)),
                violation,
            )
        })
        .collect();
    keyed.sort_by_key(|(key, _)| *key);
    keyed.into_iter().map(|(_, violation)| violation).collect()
}

#[cfg(test)]
mod tests {
    //! Which order each class of clause takes, for an operation that checks the grammar
    //! first and for one that does not. The rule is driven through real requests in
    //! `tests/all/refusal_clause_order.rs`.

    use super::*;

    /// One violation, as the boundary walk hands it over.
    fn violation(path: &str, kind: ViolationKind) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: Some("v".to_string()),
            sensitive: false,
        }
    }

    /// The classes of one member, handed over in the order the walk happens to report them,
    /// come back in the order the operation checks them: the ceiling and the expression
    /// swapped between the two orders, everything else last either way, and the MEMBERS kept
    /// in the order they were first reported.
    #[test]
    fn one_members_clauses_take_the_order_the_operation_checks_them_in() {
        let reported = [
            violation("name", ViolationKind::MinLength(1)),
            violation("name", ViolationKind::Pattern("^a$".to_string())),
            violation("name", ViolationKind::MaxLength(64)),
            violation("other", ViolationKind::Pattern("^b$".to_string())),
            violation("other", ViolationKind::MaxLength(12)),
        ];
        // (case, the operation, the classes expected in order)
        let rows: [(&str, &str, [&ViolationKind; 5]); 2] = [
            (
                "an operation that checks the ceiling first",
                "DescribeRule",
                [
                    &reported[2].kind,
                    &reported[1].kind,
                    &reported[0].kind,
                    &reported[4].kind,
                    &reported[3].kind,
                ],
            ),
            (
                "an operation that checks the grammar first",
                GRAMMAR_BEFORE_THE_CEILING[0],
                [
                    &reported[1].kind,
                    &reported[2].kind,
                    &reported[0].kind,
                    &reported[3].kind,
                    &reported[4].kind,
                ],
            ),
        ];
        for (case, operation, expected) in rows {
            let stated = as_this_service_states_them(operation, &reported);
            let actual: Vec<&ViolationKind> =
                stated.iter().map(|violation| &violation.kind).collect();
            let expected: Vec<&ViolationKind> = expected.to_vec();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A refusal that names no operation — one found where the served operation is not known —
    /// takes this API's usual order, the ceiling first.
    #[test]
    fn a_refusal_naming_no_operation_takes_the_usual_order() {
        let reported = [
            violation("name", ViolationKind::Pattern("^a$".to_string())),
            violation("name", ViolationKind::MaxLength(64)),
        ];
        let stated = as_this_service_states_them("", &reported);
        let actual: Vec<&ViolationKind> = stated.iter().map(|violation| &violation.kind).collect();
        let expected = vec![&reported[1].kind, &reported[0].kind];
        assert_eq!(
            actual, expected,
            "a refusal naming no operation: expected {expected:?}, got {actual:?}"
        );
    }
}
