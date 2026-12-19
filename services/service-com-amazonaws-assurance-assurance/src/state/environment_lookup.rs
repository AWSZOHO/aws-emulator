// SPDX-License-Identifier: CC0-1.0

//! The FORM a value naming an environment must take, and how a value outside it is refused.
//!
//! # The rule
//!
//! Each arm of `EnvironmentLookup` carries the `@length` and `@pattern` the model declares for
//! it (`smithy_query(query="shape",shape="EnvironmentLookup")`), and those are rules about the
//! REQUEST: a value outside them is refused as invalid input, before the store is asked
//! anything. Reporting such a value as a lookup MISS would be a different answer altogether —
//! a 404 where the request was never well formed — and a client keying its retry or its create
//! on a not-found would act on it.
//!
//! # Why the handler states it
//!
//! A constraint declared on a UNION MEMBER reaches no validating walk: the generated union
//! carries one member schema per arm with the member's name and type alone (the
//! `union_for` codegen attaches no trait map, unlike the struct codegen beside it), so the
//! framework's boundary validator — which reads each leaf's constraints off the schema it was
//! written with — finds none to apply, whatever the model declares. The rule therefore lives
//! where the value first has a shape this crate can read: the handler that takes the lookup,
//! ahead of every store read.
//!
//! The expressions are the model's own, evaluated by the workspace's one reading of a modelled
//! `@pattern` (`service_common::unapplied_patterns::modelled_pattern_admits`, the same engines
//! and the same find semantics every other request of this tree is held to), so nothing here
//! decides for itself what a pattern admits.

use crate::ops::types::EnvironmentLookup;

/// The length `EnvironmentLookup$domain` admits, inclusive
/// (`smithy_query(query="shape",shape="DomainIdentifier")`: `@length` min 3, max 64).
pub const DOMAIN_LENGTH: (usize, usize) = (3, 64);

/// The expression `EnvironmentLookup$domain` admits
/// (`smithy_query(query="shape",shape="DomainIdentifier")`): a domain prefix, or the
/// environment's UUID.
pub const DOMAIN_PATTERN: &str =
    "^[a-z][a-z0-9-]{1,62}[a-z0-9]$|^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$";

/// The length `EnvironmentLookup$environmentArn` admits, inclusive
/// (`smithy_query(query="shape",shape="EnvironmentArn")`: `@length` min 3, max 2048).
pub const ENVIRONMENT_ARN_LENGTH: (usize, usize) = (3, 2048);

/// The expression `EnvironmentLookup$environmentArn` admits
/// (`smithy_query(query="shape",shape="EnvironmentArn")`): the environment's whole ARN, or its
/// bare id.
pub const ENVIRONMENT_ARN_PATTERN: &str = "^(arn:aws[a-zA-Z-]*:assurance:[a-z0-9-]+:[0-9]{12}:environment/[a-zA-Z0-9][a-zA-Z0-9\\-]*|[a-zA-Z0-9][a-zA-Z0-9\\-]*)$";

/// How this service states the form the `domain` arm admits.
///
/// Fixed text: it describes the member's declared form rather than the value the request sent,
/// so a caller is told what to send and nothing of the request is echoed back. The bounds are
/// interpolated from [`DOMAIN_LENGTH`], the same constant the check reads.
pub fn domain_form_message() -> String {
    let (min, max) = DOMAIN_LENGTH;
    format!(
        "The domain must be {min}-{max} characters: lowercase letters, digits and hyphens, \
         starting with a letter and ending with a letter or digit, or the environment's UUID."
    )
}

/// How this service states the form the `environmentArn` arm admits, worded as the sibling arm
/// states its own: the member's declared form, with no part of the request in it.
pub fn environment_arn_form_message() -> String {
    let (min, max) = ENVIRONMENT_ARN_LENGTH;
    format!(
        "The environmentArn must be {min}-{max} characters: the ARN of a governance \
         environment, or the environment's ID of letters, digits and hyphens starting with a \
         letter or digit."
    )
}

/// Why `lookup` is not a value this service will resolve, or `None` when it is one.
///
/// Each arm is held to its OWN declared length and expression, so the arm a request chose is
/// the one whose form it is told about.
pub fn refusal(lookup: &EnvironmentLookup) -> Option<String> {
    match lookup {
        EnvironmentLookup::environmentArn(reference)
            if !admits(reference, ENVIRONMENT_ARN_LENGTH, ENVIRONMENT_ARN_PATTERN) =>
        {
            Some(environment_arn_form_message())
        }
        EnvironmentLookup::Domain(domain) if !admits(domain, DOMAIN_LENGTH, DOMAIN_PATTERN) => {
            Some(domain_form_message())
        }
        // Inside the form its arm admits: a value this service resolves against the store.
        EnvironmentLookup::environmentArn(_) | EnvironmentLookup::Domain(_) => None,
    }
}

/// Whether `value` is inside `length` and matches `pattern` — the member's whole declared form.
///
/// `@length` on a string counts CHARACTERS, which is what the framework's own walk counts for
/// every other member of this model.
fn admits(value: &str, length: (usize, usize), pattern: &'static str) -> bool {
    let (min, max) = length;
    let characters = value.chars().count();
    characters >= min
        && characters <= max
        && ::service_common::unapplied_patterns::modelled_pattern_admits(pattern, value)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a value is resolved only when it is inside its arm's declared length AND matches
    /// its arm's declared expression; anything else is refused with the form that arm admits.
    ///
    /// The rows span what the rule generalises over: which arm carries the value, which half
    /// of the form it breaks (length at each published bound and one past it, the expression's
    /// character set, its first and last character, each of its two alternatives), and the
    /// forms each arm admits.
    #[test]
    fn each_arm_admits_exactly_the_form_the_model_declares_for_it() {
        // (case, the lookup, whether this service resolves it)
        let rows: Vec<(&str, EnvironmentLookup, bool)> = vec![
            (
                "a domain prefix",
                EnvironmentLookup::Domain("payments-governance".to_string()),
                true,
            ),
            (
                "an environment UUID as the domain",
                EnvironmentLookup::Domain("e5ef8367-609c-4404-8cbd-35279ea20fd0".to_string()),
                true,
            ),
            (
                "a domain at the published minimum length",
                EnvironmentLookup::Domain("abc".to_string()),
                true,
            ),
            (
                "a domain at the published maximum length",
                EnvironmentLookup::Domain(format!("a{}c", "b".repeat(62))),
                true,
            ),
            (
                "a domain one character past the published maximum",
                EnvironmentLookup::Domain(format!("a{}c", "b".repeat(63))),
                false,
            ),
            (
                "a domain one character short of the published minimum",
                EnvironmentLookup::Domain("ab".to_string()),
                false,
            ),
            (
                "a domain carrying an underscore and upper case",
                EnvironmentLookup::Domain("Payments_Governance".to_string()),
                false,
            ),
            (
                "a domain starting with a digit",
                EnvironmentLookup::Domain("1payments".to_string()),
                false,
            ),
            (
                "a domain ending with a hyphen",
                EnvironmentLookup::Domain("payments-".to_string()),
                false,
            ),
            (
                "a UUID written in upper case",
                EnvironmentLookup::Domain("E5EF8367-609C-4404-8CBD-35279EA20FD0".to_string()),
                false,
            ),
            (
                "an environment ARN",
                EnvironmentLookup::environmentArn(
                    "arn:aws:assurance:us-west-2:000000000000:environment/\
                     e5ef8367-609c-4404-8cbd-35279ea20fd0"
                        .to_string(),
                ),
                true,
            ),
            (
                "a bare environment id, which that arm also admits",
                EnvironmentLookup::environmentArn(
                    "e5ef8367-609c-4404-8cbd-35279ea20fd0".to_string(),
                ),
                true,
            ),
            (
                "an id in upper case, which that arm admits",
                EnvironmentLookup::environmentArn("Environment-1".to_string()),
                true,
            ),
            (
                "a reference carrying an underscore",
                EnvironmentLookup::environmentArn("environment_1".to_string()),
                false,
            ),
            (
                "an ARN of another service",
                EnvironmentLookup::environmentArn(
                    "arn:aws:s3:::a-bucket/an-object".to_string(),
                ),
                false,
            ),
            (
                "a reference one character short of the published minimum",
                EnvironmentLookup::environmentArn("ab".to_string()),
                false,
            ),
            (
                "a reference at the published maximum length",
                EnvironmentLookup::environmentArn("a".repeat(2048)),
                true,
            ),
            (
                "a reference one character past the published maximum",
                EnvironmentLookup::environmentArn("a".repeat(2049)),
                false,
            ),
        ];

        for (case, lookup, resolved) in rows {
            let refused = refusal(&lookup);
            assert_eq!(
                refused.is_none(),
                resolved,
                "case {case:?}: expected this service to {} it, got {refused:?}",
                if resolved { "resolve" } else { "refuse" }
            );
        }
    }

    /// RULE: a refusal states the form the arm the request chose admits, and nothing of the
    /// value it carried.
    #[test]
    fn a_refusal_states_the_form_its_own_arm_admits() {
        let domain = refusal(&EnvironmentLookup::Domain("Not_A_Domain".to_string()));
        assert_eq!(
            domain.as_deref(),
            Some(domain_form_message().as_str()),
            "a malformed domain is told the form the domain arm admits"
        );
        let reference = refusal(&EnvironmentLookup::environmentArn(
            "not_a_reference".to_string(),
        ));
        assert_eq!(
            reference.as_deref(),
            Some(environment_arn_form_message().as_str()),
            "a malformed reference is told the form that arm admits"
        );
        for (case, worded) in [
            ("the domain arm", domain_form_message()),
            ("the reference arm", environment_arn_form_message()),
        ] {
            assert!(
                !worded.contains("Not_A_Domain") && !worded.contains("not_a_reference"),
                "case {case:?}: a refusal echoes no value, got {worded:?}"
            );
        }
    }
}
