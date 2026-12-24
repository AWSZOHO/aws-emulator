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
//! Three parts of it are this endpoint's, and each is a rule rather than one recorded string:
//!
//! * the SUBJECT is decided by WHERE the refused member sits. A member of the operation's own
//!   input shape — a parameter of the API, which the endpoint refuses in front of the body it
//!   carries — is stated by its POSITION ALONE, `Value at '<member path>'`, whatever the
//!   requirement: a page size outside a `@range` and a token outside an enum's value set are
//!   both named by position. A member NESTED inside something that input carried — a
//!   structure, a union variant or a collection element, anything whose path takes a step
//!   below the input shape — is stated with the value the request wrote there,
//!   `Value '<value>' at '<member path>'`, so a body carrying several members of one
//!   enumerated type says WHICH of them was refused. Both halves are properties of the
//!   POSITION rather than of a request, an operation or one member, so each holds for every
//!   operation and every requirement at its own depth;
//! * a member the request carried NO value at is stated by position too, at whatever depth:
//!   the `null` the framework writes where a value would go is the absence rather than a
//!   value, and this endpoint states no value half for it. A member whose value the
//!   validating walk withheld (a `@sensitive` one) is stated the same way, because there is
//!   no value at hand to quote;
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
use ::smithy_server_runtime::{Refusal, Refused, Violation};

/// The step a member path takes from a shape into a member of something that shape carried:
/// a path holding one is a member BELOW the operation's own input shape, and a path holding
/// none names a member of that input shape itself.
const NESTING_STEP: char = '.';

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
    // Every clause states the member's position; the value half is stated only where the
    // refused member sits below the operation's own input shape and the request carried a
    // value there (see the module docs). Nothing else of the clause is chosen here.
    aws_validation_refusal_withholding_violations(&ordered, states_no_value)
}

/// Whether the clause for `violation` states NO value half: a member of the operation's own
/// input shape, a member the request carried no value at, and one whose value the validating
/// walk withheld.
///
/// Keyed on the violation rather than on a list of members or operations, so an input shape
/// the model later nests another structure inside is stated by the same rule.
fn states_no_value(violation: &Violation) -> bool {
    violation.value.is_none() || violation.sensitive || !violation.path.contains(NESTING_STEP)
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

    /// RULE: a clause about a member of the operation's own input shape states that member's
    /// position alone, whatever the requirement and whatever the request carried there; so
    /// does a clause about a member the request carried no value at, at whatever depth. The
    /// rows span the constraint classes a refusal of this endpoint can carry, each with a
    /// value for the clause to withhold, plus the absence that has none.
    #[test]
    fn a_clause_about_the_inputs_own_member_states_the_position_and_not_the_value() {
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
            (
                "a nested member whose value the walk withheld",
                Violation {
                    path: "rule.selectionCriteria".to_string(),
                    kind: ViolationKind::MinLength(1),
                    value: None,
                    sensitive: true,
                },
                "1 validation error detected: Value at 'rule.selectionCriteria' failed to \
                 satisfy constraint: Member must have length greater than or equal to 1",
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

    /// RULE: a clause about a member NESTED below the operation's input shape quotes the value
    /// the request wrote there, whatever the requirement and however deep the member sits.
    ///
    /// The rows span what the rule generalises over: the constraint classes such a clause can
    /// be about, the depth of the member (one step below the input shape, and one reached
    /// through a collection element), and the kind of value quoted.
    #[test]
    fn a_clause_about_a_nested_member_quotes_the_value_it_carried() {
        let rows: Vec<(&str, Violation, &str)> = vec![
            (
                "a token outside an enum's value set, one step below the input",
                violation(
                    "rule.resourceType",
                    ViolationKind::EnumValue(vec![
                        "AWS::EC2::Instance".to_string(),
                        "AWS::EC2::VPC".to_string(),
                    ]),
                    Some("AWS::TotallyBogus::NotAResource"),
                ),
                "1 validation error detected: Value 'AWS::TotallyBogus::NotAResource' at \
                 'rule.resourceType' failed to satisfy constraint: Member must satisfy enum \
                 value set: [AWS::EC2::Instance, AWS::EC2::VPC]",
            ),
            (
                "a token outside an enum's value set, at a collection element",
                violation(
                    "rule.telemetrySourceTypes[0]",
                    ViolationKind::EnumValue(vec!["VPC_FLOW_LOGS".to_string()]),
                    Some("VPC_FLOW_LOG"),
                ),
                "1 validation error detected: Value 'VPC_FLOW_LOG' at \
                 'rule.telemetrySourceTypes[0]' failed to satisfy constraint: Member must \
                 satisfy enum value set: [VPC_FLOW_LOGS]",
            ),
            (
                "a value above a @range maximum below the input",
                violation(
                    "rule.destinationConfiguration.retentionInDays",
                    ViolationKind::MaxValue("3653".to_string()),
                    Some("3654"),
                ),
                "1 validation error detected: Value '3654' at \
                 'rule.destinationConfiguration.retentionInDays' failed to satisfy constraint: \
                 Member must have value less than or equal to 3653",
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
