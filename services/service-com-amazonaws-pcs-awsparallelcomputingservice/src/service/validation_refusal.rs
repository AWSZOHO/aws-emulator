// SPDX-License-Identifier: CC0-1.0

//! How this service states the framework's boundary refusal of a request whose values break
//! the constraints its model declares.
//!
//! The framework hands a service that refusal STRUCTURALLY — one violation per constraint
//! the request broke — and lets the service choose the words, because no model records them.
//! What this service chooses is the ENVELOPE the clauses are joined in
//! ([`crate::state::validation_envelope`]: the count, then the fixed
//! ` validation error(s) detected: `, the parenthesised plural written whatever the count
//! is) and the VALUE half of a clause about a value's size or magnitude, which it withholds
//! ([`super::wire::withholds_the_submitted_value`]).
//!
//! Nothing else is reworded: the member path, the requirement sentences, the `@pattern`
//! rendering and the clause separator are the framework's and
//! [`::service_common::validation_message`]'s, so this service cannot drift from the rest of
//! the tree on any of them — and the envelope is the same one the refusals this service's
//! own handlers word carry (`crate::state::constraint_violations`), so the two halves of the
//! service state one sentence.

use ::smithy_server_runtime::{Refusal, Refused};

/// The error code this service answers a constraint refusal with: the `ValidationException`
/// its operations declare (answered under this service's one client-error status,
/// [`super::wire::CLIENT_ERROR_STATUS`]). Supplied with the message, so a client branches on
/// the code that matches the words it is shown.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// State `refusal` the way this service states it, or `None` to keep the framework's own
/// wording.
///
/// This is the whole [`::smithy_server_runtime::Service::override_refusal`] body for this
/// service. `None` for anything that is not a constraint refusal — an unauthenticated caller
/// keeps the framework's code and wording — and `None` for a refusal carrying no violation
/// to state.
#[must_use]
pub fn constraint_refusal(refusal: &Refusal) -> Option<Refused> {
    let clauses = ::service_common::validation_message::stated_clauses(
        refusal,
        ::service_common::validation::unanchored,
        super::wire::withholds_the_submitted_value,
    );
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_owned(),
        message: crate::state::validation_envelope(&clauses)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};

    /// One violation of `kind` at `path`, carrying the value a request submitted.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_owned(),
            kind,
            value: value.map(str::to_owned),
            sensitive: false,
        }
    }

    /// RULE: the envelope states the clause count and then the fixed parenthesised plural,
    /// whatever that count is — the sentence this service's own handlers word too.
    ///
    /// The rows differ along what the rule generalises over: how many violations one request
    /// broke, and which constraint class each is.
    #[test]
    fn the_envelope_states_the_count_and_the_fixed_parenthesised_plural() {
        let cases: Vec<(&str, Vec<Violation>, &str)> = vec![
            (
                "one violation",
                vec![violation(
                    "clusterName",
                    ViolationKind::MinLength(3),
                    Some("ab"),
                )],
                "1 validation error(s) detected: ",
            ),
            (
                "two violations",
                vec![
                    violation("clusterName", ViolationKind::MinLength(3), Some("ab")),
                    violation("maxResults", ViolationKind::MaxValue("100".to_owned()), Some("101")),
                ],
                "2 validation error(s) detected: ",
            ),
            (
                "an absent required member",
                vec![violation(
                    "scheduler",
                    ViolationKind::MissingRequiredMember,
                    None,
                )],
                "1 validation error(s) detected: ",
            ),
        ];
        for (case, violations, expected_prefix) in cases {
            let refused = constraint_refusal(&Refusal::Invalid(violations))
                .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                refused.code, VALIDATION_EXCEPTION,
                "case {case:?}: expected the modelled code, got {:?}",
                refused.code
            );
            assert!(
                refused.message.starts_with(expected_prefix),
                "case {case:?}: expected the envelope {expected_prefix:?}, got {:?}",
                refused.message
            );
        }
    }

    /// RULE: a clause about a value's SIZE or MAGNITUDE states no value, every other class
    /// keeps the framework's clause, and a `@pattern` requirement is quoted without the
    /// anchors the model writes it with.
    #[test]
    fn a_clause_withholds_a_size_and_quotes_a_pattern_unanchored() {
        let cases: Vec<(&str, Violation, &str)> = vec![
            (
                "a @length minimum violation",
                violation("clusterName", ViolationKind::MinLength(3), Some("ab")),
                "1 validation error(s) detected: Value at 'clusterName' failed to satisfy \
                 constraint: Member must have length greater than or equal to 3",
            ),
            (
                "a @range maximum violation",
                violation("maxResults", ViolationKind::MaxValue("100".to_owned()), Some("101")),
                "1 validation error(s) detected: Value at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 100",
            ),
            (
                "an absent required member",
                violation("scheduler", ViolationKind::MissingRequiredMember, None),
                "1 validation error(s) detected: Value null at 'scheduler' failed to satisfy \
                 constraint: Member must not be null",
            ),
            (
                "a @pattern violation",
                violation(
                    "clientToken",
                    ViolationKind::Pattern("^[a-zA-Z0-9]+$".to_owned()),
                    Some("not a token!"),
                ),
                "1 validation error(s) detected: Value 'not a token!' at 'clientToken' failed \
                 to satisfy constraint: Member must satisfy regular expression pattern: \
                 [a-zA-Z0-9]+",
            ),
        ];
        for (case, broken, expected) in cases {
            let refused = constraint_refusal(&Refusal::Invalid(vec![broken]))
                .unwrap_or_else(|| panic!("case {case:?}: a constraint refusal must be stated"));
            assert_eq!(
                refused.message, expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refused.message
            );
        }
    }

    /// RULE: a refusal that is not about the request's values keeps the framework's wording.
    #[test]
    fn an_unauthenticated_caller_is_not_reworded() {
        assert!(
            constraint_refusal(&Refusal::Unauthenticated).is_none(),
            "case \"an unauthenticated caller\": expected the framework's own wording"
        );
    }
}
