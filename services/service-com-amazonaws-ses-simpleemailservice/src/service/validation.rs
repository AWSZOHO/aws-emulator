// SPDX-License-Identifier: CC0-1.0

//! The WORDS of this service's input-constraint refusals: how the structured
//! [`Refusal`]s the framework's boundary walk produces become the error code and the
//! `message` an awsQuery caller is refused with.
//!
//! [`crate::service`] owns the SEAM (`Service::override_refusal`) and this module owns the
//! sentence, so the clause rules live in one place rather than in the seam that applies
//! them. WHAT is enforced is always the model's: every violation handed here comes from
//! `aws_smithy_schema_server::constraints`, which reads the `@required`, `@length`,
//! `@range`, `@pattern`, `@enum` and `@uniqueItems` traits codegen captured off the model.
//! Only the WORDS are chosen here.
//!
//! The rules, each holding for every constrained member of every operation rather than for
//! the members one report happened to cite:
//!
//! 1. one error CODE for every structural refusal of this query API, whichever layer found
//!    it ([`VALIDATION_ERROR`]) — an absent required member is found while READING the
//!    request and a bad value while WALKING the one that was read, but to a caller they
//!    are one class of refusal and a client branches on one code for both. The framework's
//!    own default splits them (`MalformedInput` for the read, `ValidationError` for the
//!    walk), which is what this rule replaces;
//! 2. the envelope is AWS's `N validation error(s) detected: ` over one clause per
//!    offending member, joined with `; ` in the order the walk found them — the
//!    framework's own, so it cannot drift;
//! 3. a clause states the value the member held, its dotted path and the requirement it
//!    failed — EXCEPT for the classes whose clause states the position and the
//!    REQUIREMENT alone ([`states_the_value`]): an ABSENT member, which held no value to
//!    report, a value outside an enum's admitted set, where that set is the whole of
//!    what a caller needs in order to resubmit, and a value outside a declared LENGTH,
//!    where the requirement is the bound and the value is the caller's own payload —
//!    which for a member bounded in the hundreds of kilobytes is a document no refusal
//!    reproduces. All three are decided by the violation's CLASS, so each holds for every
//!    member of every operation carrying that constraint;
//! 4. an enum clause states the admitted VALUE SET and the position —
//!    `Value at '<path>' failed to satisfy constraint: Member must satisfy enum value set:
//!    [ … ]`. The set's MEMBERSHIP is the model's; the ORDER it is listed in is the one the
//!    front layer's own hash table of those values is walked in
//!    ([`service_common::validation_message::in_hashed_enum_order`], this tree's one home
//!    for that order), whatever order the model declares them in. The order is derived from
//!    the values' own text, so it is a property of the SET and not of the member or the
//!    operation reaching it: one enum states one ordered set wherever it is reached, and an
//!    enum the model gains or reorders needs no row here.
//!
//! A violation class this module has no wording for keeps the FRAMEWORK's own clause for
//! that one violation ([`ViolationKind`] is `#[non_exhaustive]`, so a class can be added
//! upstream), which leaves the rest of the refusal worded here.
//!
//! An authentication refusal is not a structural one and keeps the framework's 403 and
//! wording.

use aws_smithy_schema_server::{envelope, Violation, ViolationKind};
use service_common::validation_message::{in_hashed_enum_order, valueless_clause};
use smithy_server_runtime::{Refusal, Refused};

/// The error code this service's query API answers EVERY structural refusal with (rule 1).
///
/// It is also the code the framework's query renderer picks for a value that failed a
/// declared bound, so the rule changes only the other half — a member the request left
/// out, which the framework answers `MalformedInput` for.
const VALIDATION_ERROR: &str = "ValidationError";

/// Whether a clause of this violation's class states the value the member held (rule 3).
///
/// The exceptions are classes, not members: an ABSENT member held nothing to report, an
/// enum rejection's clause carries the admitted set, which is what a caller acts on, and a
/// LENGTH rejection's clause carries the bound that was crossed, which is the whole of what
/// the caller has to act on — the value itself is the payload the caller already holds.
fn states_the_value(kind: &ViolationKind) -> bool {
    !matches!(
        kind,
        ViolationKind::MissingRequiredMember
            | ViolationKind::EnumValue(_)
            | ViolationKind::MinLength(_)
            | ViolationKind::MaxLength(_)
    )
}

/// The clause a violation of a VALUELESS class states: the framework's own with the
/// `Value null ` / `Value '<submitted>' ` half reduced to `Value `, so the position and
/// the requirement stay exactly the framework's. `None` when the class states its value.
///
/// The drop itself is the shared one ([`valueless_clause`]), so a clause that states no
/// value reads alike here and everywhere else it is dropped; only WHICH classes drop it is
/// chosen here ([`states_the_value`]).
fn clause_without_the_value(violation: &Violation) -> Option<String> {
    if states_the_value(&violation.kind) {
        return None;
    }
    valueless_clause(violation)
}

/// State `refusal` the way this service states it, or `None` to keep the framework's own
/// wording — the whole `Service::override_refusal` body for this service.
///
/// The code travels with the message, always: a client branches on the code, so a message
/// without its matching code is worse than leaving both alone.
pub fn refusal(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        // Not a structural refusal: an unauthenticated caller keeps the framework's 403
        // code and wording.
        return None;
    };
    // Rule 4: each enum's admitted set re-listed by the shared derivation of that order
    // ([`in_hashed_enum_order`]) rather than by a second one written here, and every other
    // violation handed on untouched.
    let restated: Vec<Violation> = violations.iter().map(in_hashed_enum_order).collect();
    // The envelope and every clause are the framework's; the valueless classes then drop
    // their value half, which the framework has no way to leave out (a clause carrying no
    // value reads `Value null at …`, which is how it states an ABSENT member).
    let mut message = envelope(&restated)?;
    for violation in &restated {
        if let Some(valueless) = clause_without_the_value(violation) {
            message = message.replace(&violation.message(), &valueless);
        }
    }
    Some(Refused {
        code: VALIDATION_ERROR.to_string(),
        message,
    })
}

#[cfg(test)]
mod tests {
    use super::refusal;
    use aws_smithy_schema_server::{Violation, ViolationKind};
    use smithy_server_runtime::Refusal;

    /// An absent member is stated with the position and the requirement, under the one
    /// code every structural refusal of this API carries.
    #[test]
    fn an_absent_member_is_stated_without_a_value() {
        let stated = refusal(&Refusal::Invalid(vec![Violation {
            path: "destination".to_string(),
            kind: ViolationKind::MissingRequiredMember,
            value: None,
            sensitive: false,
        }]))
        .expect("a structural refusal is stated");
        assert_eq!(
            (stated.code.as_str(), stated.message.as_str()),
            (
                "ValidationError",
                "1 validation error detected: Value at 'destination' failed to satisfy \
                 constraint: Member must not be null"
            ),
            "case an absent required member: got {stated:?}"
        );
    }

    /// An enum rejection states the admitted set in the order the shared derivation lists
    /// it, whatever order the walk handed it, and does not echo the value it refused.
    #[test]
    fn an_enum_rejection_states_the_listed_set_and_no_value() {
        // The rows differ along what the rule generalises over: how many values the enum
        // declares (two, three, four), the member path (a top-level member, one nested in a
        // structure, one nested in a list inside a structure), and how the stated order
        // relates to the declared one (reversed, unchanged, permuted). Each expected
        // listing is this tree's shared derivation over that enum's declared values
        // (`service_common::validation_message::hashed_enum_order`), not a per-enum row.
        for (case, path, declared, stated) in [
            (
                "a two-valued enum whose stated order reverses the declared one",
                "identityType",
                vec!["EmailAddress", "Domain"],
                "[Domain, EmailAddress]",
            ),
            (
                "a nested member's two-valued enum, stated reversed",
                "deliveryOptions.tlsPolicy",
                vec!["Require", "Optional"],
                "[Optional, Require]",
            ),
            (
                "a two-valued enum two structures and a list deep, stated reversed",
                "rule.actions.1.member.lambdaAction.invocationType",
                vec!["Event", "RequestResponse"],
                "[RequestResponse, Event]",
            ),
            (
                "a three-valued enum whose stated order is its declared one",
                "notificationType",
                vec!["Bounce", "Complaint", "Delivery"],
                "[Bounce, Complaint, Delivery]",
            ),
            (
                "a four-valued enum stated in neither the declared nor the sorted order",
                "configurationSetAttributeNames.1.member",
                vec![
                    "eventDestinations",
                    "trackingOptions",
                    "deliveryOptions",
                    "reputationOptions",
                ],
                "[reputationOptions, trackingOptions, deliveryOptions, eventDestinations]",
            ),
        ] {
            let refused = refusal(&Refusal::Invalid(vec![Violation {
                path: path.to_string(),
                kind: ViolationKind::EnumValue(
                    declared.iter().map(|value| (*value).to_string()).collect(),
                ),
                value: Some("Bogus".to_string()),
                sensitive: false,
            }]))
            .expect("a structural refusal is stated");
            let expected = format!(
                "1 validation error detected: Value at '{path}' failed to satisfy constraint: \
                 Member must satisfy enum value set: {stated}"
            );
            assert_eq!(
                refused.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
        }
    }

    /// A value outside a declared LENGTH is stated with the position and the bound that
    /// was crossed, and never with the payload it rejected — whichever bound it is, whatever
    /// the member and however large the value.
    #[test]
    fn a_length_rejection_states_the_bound_and_no_value() {
        // The rows differ along what the rule generalises over: which bound was crossed,
        // the member path (a top-level member and one nested in a list element), and how
        // large the rejected value is.
        let payload = "p".repeat(262_145);
        for (case, path, kind, submitted, requirement) in [
            (
                "a top-level member past its maximum",
                "templateData",
                ViolationKind::MaxLength(262_144),
                payload.as_str(),
                "Member must have length less than or equal to 262144",
            ),
            (
                "a nested member past its maximum",
                "destinations.1.member.replacementTemplateData",
                ViolationKind::MaxLength(262_144),
                payload.as_str(),
                "Member must have length less than or equal to 262144",
            ),
            (
                "a member short of its minimum",
                "policyName",
                ViolationKind::MinLength(1),
                "",
                "Member must have length greater than or equal to 1",
            ),
        ] {
            let refused = refusal(&Refusal::Invalid(vec![Violation {
                path: path.to_string(),
                kind,
                value: Some(submitted.to_string()),
                sensitive: false,
            }]))
            .expect("a structural refusal is stated");
            let expected = format!(
                "1 validation error detected: Value at '{path}' failed to satisfy constraint: \
                 {requirement}"
            );
            assert_eq!(
                refused.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
        }
    }

    /// Every other class keeps the framework's clause, value and all.
    #[test]
    fn another_class_keeps_the_frameworks_clause() {
        let stated = refusal(&Refusal::Invalid(vec![Violation {
            path: "maxItems".to_string(),
            kind: ViolationKind::MaxValue("1000".to_string()),
            value: Some("1001".to_string()),
            sensitive: false,
        }]))
        .expect("a structural refusal is stated");
        assert_eq!(
            stated.message,
            "1 validation error detected: Value '1001' at 'maxItems' failed to satisfy \
             constraint: Member must have value less than or equal to 1000",
            "case a value past a declared bound: got {stated:?}"
        );
    }
}
