// SPDX-License-Identifier: CC0-1.0

//! How this service states the framework's boundary refusal of a request.
//!
//! The words are NOT written here. `service_common::validation_message` is the
//! cross-service home for them — the `N validation error(s) detected:` envelope, the
//! member paths, every requirement sentence and the unanchored `@pattern` expression —
//! and this module only makes the one choice that belongs to a service: WHICH of those
//! renderings this service's recordings show.
//!
//! The dialect those recordings show, for every constrained member of every operation of
//! this service:
//!
//! * a clause states the member path and the requirement broken and NO value the request
//!   carried — whichever member and whichever constraint class. A member that was not
//!   there at all has no value to withhold and keeps the `null` the framework states an
//!   absent member with.
//! * a `@pattern` requirement quotes the expression the service advertises: the modelled
//!   pattern with the whole-value anchors the model wrapped it in dropped. The CHECK still
//!   runs the pattern exactly as the model writes it; only the quoting differs.
//! * a constraint broken by an ELEMENT of a list is stated once at the member the list sat
//!   at, over the element shape's whole declared set — the grouping
//!   [`super::element_constraints`] owns, which reads that set off this model.
//! * the clauses of ONE message are stated in two passes: first every clause about a member
//!   the walk reported DIRECTLY, left where the walk found that member — which for a value it
//!   read is the order the operation's input shape declares its members — with a member's
//!   `@pattern` requirement ahead of every other requirement that same member broke (the
//!   shared derivation `service_common::validation_message::in_pattern_first_order`); then
//!   every clause stated at a collection member for a constraint its ELEMENTS broke, in the
//!   order the walk reached those collections. The count the envelope states is the count of
//!   the clauses that come out of it, so a member named once is counted once.
//!
//! Nothing here is keyed to an operation, to a member path or to a submitted value, so one
//! rule covers `vpcId`, `gatewayId`, `linkId`, `ruleId`, `resourceArn`, `description`,
//! `domainName`, the numeric bounds of a page size and every other constrained member
//! alike.

use service_common::validation::{list_of_element, unanchored};
use service_common::validation_message::{
    aws_validation_refusal_over_collections_stating_quoting_withholding_violations,
    in_pattern_first_order,
};
use smithy_server_runtime::{Refusal, Refused, Violation};

/// How this service states `refusal`, or `None` to keep the framework's own wording.
///
/// `None` covers both what this service does not reword (an authentication refusal is not
/// an input-constraint failure, and its code and status are not this service's to change)
/// and a refusal with nothing to state.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    aws_validation_refusal_over_collections_stating_quoting_withholding_violations(
        &Refusal::Invalid(in_stated_order(violations)),
        unanchored,
        // No clause of this service quotes a value, so a grouped clause quotes no collection
        // either: it states the member and what its elements must satisfy.
        |_| None,
        // The value half is dropped wherever there was a value to drop: the decision is
        // about the violation, not about a set of member paths, so a constraint class this
        // service has no recording of is stated the same way as the ones it has.
        |violation| violation.value.is_some() || violation.sensitive,
        super::element_constraints::stated_element_set,
        // A constraint one of a MAP's values broke keeps the clause the framework states at
        // the offending entry: no recording of this service shows the map grouping.
        |_| None,
    )
}

/// The violations of one refusal in the order this service states their clauses.
///
/// The order is about the VIOLATIONS rather than about any one clause, so it is settled here,
/// before the envelope is rendered: each clause, its member path and its requirement stay the
/// shared home's and the framework's, and only the order is this service's.
///
/// Two passes, as the dialect above states: the violations reported at a member of their own
/// first, left where the walk found their members and with each member's `@pattern`
/// requirement ahead of its others, then the ones stated at the collection their element
/// belongs to, in the order the walk reached them. Both passes are STABLE, so violations
/// neither rule separates keep the order the walk collected them in.
fn in_stated_order(violations: &[Violation]) -> Vec<Violation> {
    let (at_their_collection, at_their_own_member): (Vec<Violation>, Vec<Violation>) = violations
        .iter()
        .cloned()
        .partition(stated_at_its_collection);
    let mut stated: Vec<Violation> = in_pattern_first_order(&at_their_own_member)
        .into_iter()
        .cloned()
        .collect();
    stated.extend(at_their_collection);
    stated
}

/// Whether `violation` is one whose clause this service states at the LIST member its element
/// belongs to rather than at the element itself.
///
/// The same question [`super::element_constraints`] answers when it builds that clause — asked
/// through the same door, so the two cannot disagree about which violations move.
fn stated_at_its_collection(violation: &Violation) -> bool {
    list_of_element(&violation.path)
        .is_some_and(super::element_constraints::groups_at_its_collection)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smithy_server_runtime::{Violation, ViolationKind};

    /// One violation of `kind` at `path`, holding `value`.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: value.map(str::to_owned),
            sensitive: false,
        }
    }

    /// The clause this service states at the `subnetIds` member of this model for a
    /// constraint one of its elements broke, as [`super::super::element_constraints`] reads
    /// that set off the element shape.
    const SUBNET_ID_CLAUSE: &str = "Value at 'subnetIds' failed to satisfy constraint: Member \
                                    must satisfy constraint: [Member must have length less \
                                    than or equal to 24, Member must have length greater than \
                                    or equal to 15, Member must satisfy regular expression \
                                    pattern: subnet-\\w{8,17}]";

    /// The order a message states its clauses in, and the count it declares: every clause
    /// about a member of its own first, in the order the walk reported those members and
    /// with a member's `@pattern` ahead of its other requirements, then the clauses stated at
    /// a collection for its elements' constraints.
    ///
    /// The rows differ along how many members broke a constraint, how many requirements one
    /// member broke, how many elements of one list offended, and whether the offending
    /// members were reached before or after the list.
    #[test]
    fn clauses_state_the_members_first_and_count_each_once() {
        // (case, the violations as the walk collected them, the clauses the message carries
        // in order)
        let rows: [(&str, Vec<Violation>, Vec<&str>); 4] = [
            (
                "one member and one list element",
                vec![
                    violation("subnetIds.1.member", ViolationKind::MinLength(15), Some("subnet-1")),
                    violation(
                        "description",
                        ViolationKind::Pattern("^([a-z]*)$".to_owned()),
                        Some("not*allowed"),
                    ),
                ],
                vec![
                    "Value at 'description' failed to satisfy constraint: Member must satisfy \
                     regular expression pattern: ([a-z]*)",
                    SUBNET_ID_CLAUSE,
                ],
            ),
            (
                "a member that broke two requirements, its pattern stated first",
                vec![
                    violation("vpcId", ViolationKind::MinLength(12), Some("vpc-1")),
                    violation(
                        "vpcId",
                        ViolationKind::Pattern("^vpc-[a-f0-9]{8,17}$".to_owned()),
                        Some("vpc-1"),
                    ),
                    violation("subnetIds.1.member", ViolationKind::MinLength(15), Some("subnet-1")),
                    violation(
                        "description",
                        ViolationKind::Pattern("^([a-z]*)$".to_owned()),
                        Some("not*allowed"),
                    ),
                ],
                vec![
                    "Value at 'vpcId' failed to satisfy constraint: Member must satisfy regular \
                     expression pattern: vpc-[a-f0-9]{8,17}",
                    "Value at 'vpcId' failed to satisfy constraint: Member must have length \
                     greater than or equal to 12",
                    "Value at 'description' failed to satisfy constraint: Member must satisfy \
                     regular expression pattern: ([a-z]*)",
                    SUBNET_ID_CLAUSE,
                ],
            ),
            (
                "two members reached after the list, and two offending elements of it",
                vec![
                    violation("subnetIds.2.member", ViolationKind::MaxLength(24), Some("x")),
                    violation(
                        "subnetIds.1.member",
                        ViolationKind::Pattern("^subnet-x$".to_owned()),
                        Some("x"),
                    ),
                    violation("maxResults", ViolationKind::MaxValue("10".to_owned()), Some("11")),
                    violation("clientToken", ViolationKind::MissingRequiredMember, None),
                ],
                vec![
                    "Value at 'maxResults' failed to satisfy constraint: Member must have \
                     value less than or equal to 10",
                    "Value null at 'clientToken' failed to satisfy constraint: Member must not \
                     be null",
                    SUBNET_ID_CLAUSE,
                ],
            ),
            (
                "a constraint the list ITSELF broke, which is a member's own clause",
                vec![
                    violation("subnetIds", ViolationKind::MinLength(1), Some("0 items")),
                    violation(
                        "description",
                        ViolationKind::Pattern("^([a-z]*)$".to_owned()),
                        Some("not*allowed"),
                    ),
                ],
                vec![
                    "Value at 'subnetIds' failed to satisfy constraint: Member must have length \
                     greater than or equal to 1",
                    "Value at 'description' failed to satisfy constraint: Member must satisfy \
                     regular expression pattern: ([a-z]*)",
                ],
            ),
        ];
        for (case, offences, clauses) in rows {
            let stated = refused(&Refusal::Invalid(offences))
                .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal is stated"));
            let count = clauses.len();
            let word = if count == 1 { "error" } else { "errors" };
            let expected = format!(
                "{count} validation {word} detected: {}",
                clauses.join("; ")
            );
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
        }
    }

    /// The choice this module makes, stated where the wire cases in
    /// `tests/all/validation_message_wording.rs` cannot see it: a value the request carried
    /// is withheld for EVERY constraint class, a `@pattern` is quoted without the anchors
    /// the model wraps it in, and a member the request did not carry is still the `null` it
    /// was.
    #[test]
    fn a_submitted_value_is_withheld_and_a_pattern_loses_its_anchors() {
        // (case, the violation, the clause the message must carry)
        let rows = [
            (
                "a member outside its pattern",
                violation(
                    "vpcId",
                    ViolationKind::Pattern("^vpc-[a-f0-9]{8,17}$".to_owned()),
                    Some("not-a-valid-vpc-id"),
                ),
                "Value at 'vpcId' failed to satisfy constraint: Member must satisfy regular \
                 expression pattern: vpc-[a-f0-9]{8,17}",
            ),
            (
                "a value above its range maximum",
                violation("maxResults", ViolationKind::MaxValue("10".to_owned()), Some("11")),
                "Value at 'maxResults' failed to satisfy constraint: Member must have value \
                 less than or equal to 10",
            ),
            (
                "a value below its range minimum",
                violation("maxResults", ViolationKind::MinValue("1".to_owned()), Some("0")),
                "Value at 'maxResults' failed to satisfy constraint: Member must have value \
                 greater than or equal to 1",
            ),
            (
                "a member past its length maximum",
                violation("description", ViolationKind::MaxLength(255), Some(&"a".repeat(256))),
                "Value at 'description' failed to satisfy constraint: Member must have length \
                 less than or equal to 255",
            ),
            (
                "an absent required member",
                violation("clientToken", ViolationKind::MissingRequiredMember, None),
                "Value null at 'clientToken' failed to satisfy constraint: Member must not be \
                 null",
            ),
        ];
        for (case, offence, clause) in rows {
            let stated = refused(&Refusal::Invalid(vec![offence]))
                .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal is stated"));
            let expected = format!("1 validation error detected: {clause}");
            assert_eq!(
                stated.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                stated.message
            );
            assert_eq!(
                stated.code, "ValidationException",
                "case {case:?}: expected the modelled client error, got {:?}",
                stated.code
            );
        }
    }

    /// Nothing but a constraint refusal is reworded, and a refusal with nothing to state
    /// keeps the framework's wording.
    #[test]
    fn nothing_but_a_constraint_refusal_is_reworded() {
        for (case, refusal) in [
            ("an unauthenticated caller", Refusal::Unauthenticated),
            ("no violations at all", Refusal::Invalid(Vec::new())),
        ] {
            let stated = refused(&refusal);
            assert!(
                stated.is_none(),
                "case {case:?}: expected the framework's own wording, got {stated:?}"
            );
        }
    }
}
