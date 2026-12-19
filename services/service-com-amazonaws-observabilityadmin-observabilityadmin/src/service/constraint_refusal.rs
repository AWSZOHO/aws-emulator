// SPDX-License-Identifier: CC0-1.0

//! How this service words a request the model's own rules refuse — the ONE renderer behind
//! every operation, so two refusals of one class cannot be worded two ways.
//!
//! # The clause
//!
//! The envelope, the member path and the requirement are the framework's
//! (`N validation error(s) detected: <subject> at '<member path>' failed to satisfy
//! constraint: <requirement>`, rendered by this tree's one statement of it in
//! [`::service_common::validation_message`]), so a constraint class the framework gains later
//! cannot arrive with a sentence of this service's own.
//!
//! Two parts of it are this endpoint's, and each is a rule rather than one recorded string:
//!
//! * the SUBJECT is the member's POSITION ALONE — `Value at '<member path>'` — for every
//!   clause, whatever the member and whatever the requirement: this endpoint names what it
//!   refused and never what the caller sent there, so a value outside a `@range`, a token
//!   outside an enum's value set and a member the request omitted are all stated by position.
//!   It is a property of the SERVICE rather than of a request or of one member, so it holds
//!   for every operation and at whatever depth a refusal was found. A member the request left
//!   out therefore reads `Value at '<path>' … Member must not be null` as well: the `null`
//!   the framework writes where a value would go is the absence, and this endpoint states no
//!   value half at all;
//! * the clauses are ordered by MEMBER PATH, compared as text
//!   ([`::service_common::validation_message::in_member_path_order`]), so a request breaking
//!   two members' rules is refused with the same message whichever order it wrote them in and
//!   whichever order the walk reached them.
//!
//! Everything else — which rules are applied, which members a clause names, the count the
//! envelope opens with and the `; ` between clauses — stays the framework's and this tree's
//! shared wording.
//!
//! # Where it is reached from
//!
//! Twice, for the one reason a refusal can be found in two places: the framework's own
//! sequence words a refusal it found through `Service::override_refusal`, and the door in
//! front of each operation ([`super::input_refusal`]) words the refusals that sequence cannot
//! find at all. Both call this function, so the two cannot drift.

use ::service_common::validation_message::{
    aws_validation_refusal_withholding_violations, in_member_path_order,
};
use ::smithy_server_runtime::{Refusal, Refused};

/// How this service states `refusal`, or `None` to keep the framework's own wording for a
/// refusal that is not about a value the request carried.
///
/// An authentication refusal is NOT this function's: the request never reached an operation,
/// so there is nothing about the model's rules to say about it, and this endpoint answers it
/// ahead of dispatch in an envelope of its own ([`super::front_door`]).
#[must_use]
pub(super) fn constraint_refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    let ordered = Refusal::Invalid(
        in_member_path_order(violations)
            .into_iter()
            .cloned()
            .collect(),
    );
    // `true` for every clause: this endpoint states the member's position and never the value
    // the request carried there (see the module docs). Nothing else of the clause is chosen
    // here.
    aws_validation_refusal_withholding_violations(&ordered, |_| true)
}

#[cfg(test)]
mod tests {
    use super::constraint_refusal;
    use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};
    use ::smithy_server_runtime::Refusal;

    /// A violation of `kind` at `path`, carrying the value a request put there.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// RULE: every clause states the member's position alone, whatever the requirement and
    /// whatever the request carried there. The rows span the constraint classes a refusal of
    /// this endpoint can carry, each with a value for the clause to withhold.
    #[test]
    fn every_clause_states_the_position_and_not_the_value() {
        let rows: Vec<(&str, Violation, &str)> = vec![
            (
                "a value above a @range maximum",
                violation("maxResults", ViolationKind::MaxValue("100".to_string()), Some("101")),
                "1 validation error detected: Value at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 100",
            ),
            (
                "a value below a @range minimum",
                violation("maxResults", ViolationKind::MinValue("1".to_string()), Some("0")),
                "1 validation error detected: Value at 'maxResults' failed to satisfy \
                 constraint: Member must have value greater than or equal to 1",
            ),
            (
                "a token outside an enum's value set",
                violation(
                    "format",
                    ViolationKind::EnumValue(vec!["BICEP".to_string()]),
                    Some("TERRAFORM"),
                ),
                "1 validation error detected: Value at 'format' failed to satisfy constraint: \
                 Member must satisfy enum value set: [BICEP]",
            ),
            (
                "a member the request omitted",
                violation(
                    "connectorConfiguration.azure.tenantIdentifier",
                    ViolationKind::MissingRequiredMember,
                    None,
                ),
                "1 validation error detected: Value at \
                 'connectorConfiguration.azure.tenantIdentifier' failed to satisfy constraint: \
                 Member must not be null",
            ),
            (
                "a value shorter than a @length minimum",
                violation("name", ViolationKind::MinLength(1), Some("")),
                "1 validation error detected: Value at 'name' failed to satisfy constraint: \
                 Member must have length greater than or equal to 1",
            ),
        ];
        for (case, violation, expected) in rows {
            let stated = constraint_refusal(&Refusal::Invalid(vec![violation]))
                .unwrap_or_else(|| panic!("case {case:?}: expected a refusal, got none"));
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
            assert_eq!(
                stated.code, "ValidationException",
                "case {case:?}: expected the modelled error code, got {:?}",
                stated.code
            );
        }
    }

    /// RULE: the clauses are ordered by member path however the walk reached them, and the
    /// envelope counts every one of them.
    #[test]
    fn the_clauses_are_counted_and_ordered_by_member_path() {
        let stated = constraint_refusal(&Refusal::Invalid(vec![
            violation(
                "connectorConfiguration.azure.tenantIdentifier",
                ViolationKind::MissingRequiredMember,
                None,
            ),
            violation(
                "connectorConfiguration.azure.clientIdentifier",
                ViolationKind::MissingRequiredMember,
                None,
            ),
        ]))
        .expect("two violations are a refusal");
        let expected = "2 validation errors detected: Value at \
                        'connectorConfiguration.azure.clientIdentifier' failed to satisfy \
                        constraint: Member must not be null; Value at \
                        'connectorConfiguration.azure.tenantIdentifier' failed to satisfy \
                        constraint: Member must not be null";
        assert_eq!(
            stated.message, expected,
            "case {:?}: expected {expected:?}, got {:?}",
            "two absences the walk reached in declaration order", stated.message
        );
    }

    /// RULE: a refusal that is not about a value the request carried keeps the framework's
    /// own wording, so the authentication layer's verdict is not reworded here.
    #[test]
    fn a_refusal_that_is_not_about_a_value_is_not_worded_here() {
        assert!(
            constraint_refusal(&Refusal::Unauthenticated).is_none(),
            "case {:?}: expected no wording of this service's own, got one",
            "an unauthenticated caller"
        );
        assert!(
            constraint_refusal(&Refusal::Invalid(Vec::new())).is_none(),
            "case {:?}: expected no wording for a refusal with no violation, got one",
            "no violation at all"
        );
    }
}
