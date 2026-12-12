// SPDX-License-Identifier: CC0-1.0

//! How this service states the framework's boundary refusal of a request whose values break
//! the constraints its model declares.
//!
//! The framework hands a service that refusal STRUCTURALLY — one violation per constraint
//! the request broke — and lets the service choose the words, because no model records them.
//! What this service chooses is the ENVELOPE the clauses are joined in
//! ([`crate::state::validation_envelope`]: the count, the inflected count word, then the
//! clauses) and the VALUE half of a clause about a value's size or magnitude, which it
//! withholds ([`super::wire::withholds_the_submitted_value`]).
//!
//! Nothing else is reworded: the member path, the requirement sentences, the `@pattern`
//! rendering and the clause separator are the framework's and
//! [`::service_common::validation_message`]'s, so this service cannot drift from the rest of
//! the tree on any of them — and the envelope is the same one the refusals this service's
//! own handlers word carry (`crate::state::constraint_violations`), so the two halves of the
//! service state one sentence.
//!
//! A refusal is more than a sentence: `com.amazonaws.pcs#ValidationException` declares
//! `message` and `reason` `@required` and `fieldList` beside them
//! (`smithy_query(query="shape",shape="ValidationException,ValidationExceptionField")`),
//! and [`::smithy_server_runtime::Refused`] carries only an error code and a message. So the
//! whole modelled shape is built here, recorded for the request being served, and answered
//! by [`super::modelled_refusal`] — which is the only way a boundary refusal can reach a
//! caller as the error the model declares.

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
///
/// The code and the message are what this seam can return; the `reason` and the `fieldList`
/// of the same refusal travel through [`super::modelled_refusal::note_worded_refusal`], so
/// the body a caller reads is the whole modelled shape.
#[must_use]
pub fn constraint_refusal(refusal: &Refusal) -> Option<Refused> {
    let stated = stated_fields(refusal);
    if stated.is_empty() {
        return None;
    }
    let exception = crate::state::stated_constraint_violations(&stated);
    super::modelled_refusal::note_worded_refusal(&exception);
    Some(Refused {
        code: VALIDATION_EXCEPTION.to_owned(),
        message: exception.message,
    })
}

/// Every clause `refusal` states, each with the member path it is reported against.
///
/// One clause per violation, each stated by the tree's own renderer over that ONE violation
/// (`::service_common::validation_message::stated_clauses`), so a clause here is the same
/// text as in a message joining them all and the member path it is about stays beside it —
/// which is what a `fieldList` entry reports. Bounded by the same ceiling that renderer
/// bounds a message's clauses by (`::service_common::validation::MAX_VIOLATIONS`), so the
/// work of stating a refusal is a constant of the tree rather than something one request
/// chooses.
///
/// Empty for anything that is not a constraint refusal, for one carrying no violation, and
/// for a violation class the tree states no clause for.
fn stated_fields(refusal: &Refusal) -> Vec<(String, String)> {
    let Refusal::Invalid(violations) = refusal else {
        return Vec::new();
    };
    violations
        .iter()
        .take(::service_common::validation::MAX_VIOLATIONS)
        .filter_map(|violation| {
            let clause = ::service_common::validation_message::stated_clauses(
                &Refusal::Invalid(vec![violation.clone()]),
                ::service_common::validation::unanchored,
                super::wire::withholds_the_submitted_value,
            )
            .into_iter()
            .next()?;
            Some((violation.path.clone(), clause))
        })
        .collect()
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

    /// RULE: the envelope states the clause count and then the inflected count word — the
    /// sentence this service's own handlers word too.
    ///
    /// The rows differ along what the rule generalises over: how many violations one request
    /// broke, and which constraint class each is.
    #[test]
    fn the_envelope_states_the_count_and_the_inflected_count_word() {
        let cases: Vec<(&str, Vec<Violation>, &str)> = vec![
            (
                "one violation",
                vec![violation(
                    "clusterName",
                    ViolationKind::MinLength(3),
                    Some("ab"),
                )],
                "1 validation error detected: ",
            ),
            (
                "two violations",
                vec![
                    violation("clusterName", ViolationKind::MinLength(3), Some("ab")),
                    violation("maxResults", ViolationKind::MaxValue("100".to_owned()), Some("101")),
                ],
                "2 validation errors detected: ",
            ),
            (
                "an absent required member",
                vec![violation(
                    "scheduler",
                    ViolationKind::MissingRequiredMember,
                    None,
                )],
                "1 validation error detected: ",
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
                "1 validation error detected: Value at 'clusterName' failed to satisfy \
                 constraint: Member must have length greater than or equal to 3",
            ),
            (
                "a @range maximum violation",
                violation("maxResults", ViolationKind::MaxValue("100".to_owned()), Some("101")),
                "1 validation error detected: Value at 'maxResults' failed to satisfy \
                 constraint: Member must have value less than or equal to 100",
            ),
            (
                "an absent required member",
                violation("scheduler", ViolationKind::MissingRequiredMember, None),
                "1 validation error detected: Value null at 'scheduler' failed to satisfy \
                 constraint: Member must not be null",
            ),
            (
                "a @pattern violation",
                violation(
                    "clientToken",
                    ViolationKind::Pattern("^[a-zA-Z0-9]+$".to_owned()),
                    Some("not a token!"),
                ),
                "1 validation error detected: Value 'not a token!' at 'clientToken' failed \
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

    /// One row of the body table: the case, the violations one request broke, and the
    /// `(member path, clause)` pairs the refusal has to report for them.
    type BodyCase = (
        &'static str,
        Vec<Violation>,
        Vec<(&'static str, &'static str)>,
    );

    /// RULE: the refusal the caller is answered with carries every member the model declares
    /// — the sentence, the `@required` reason, and one `fieldList` entry per clause whose
    /// name is the member path and whose message is that clause.
    ///
    /// The rows span what the rule generalises over: the constraint class, how many members
    /// one request broke, and a member nested below the input's top level.
    #[test]
    fn the_refusal_states_a_reason_and_one_field_per_clause() {
        let cases: Vec<BodyCase> = vec![
            (
                "a @range minimum violation on a nested member",
                vec![violation(
                    "slurmConfiguration.scaleDownIdleTimeInSeconds",
                    ViolationKind::MinValue("1".to_owned()),
                    Some("0"),
                )],
                vec![(
                    "slurmConfiguration.scaleDownIdleTimeInSeconds",
                    "Value at 'slurmConfiguration.scaleDownIdleTimeInSeconds' failed to \
                     satisfy constraint: Member must have value greater than or equal to 1",
                )],
            ),
            (
                "a @length maximum violation on a list",
                vec![violation(
                    "nodeLifecycleActions.stages.nodeBootstrapped",
                    ViolationKind::MaxLength(20),
                    Some("21 items"),
                )],
                vec![(
                    "nodeLifecycleActions.stages.nodeBootstrapped",
                    "Value at 'nodeLifecycleActions.stages.nodeBootstrapped' failed to \
                     satisfy constraint: Member must have length less than or equal to 20",
                )],
            ),
            (
                "two members broken by one request",
                vec![
                    violation("maxResults", ViolationKind::MaxValue("100".to_owned()), Some("101")),
                    violation("scheduler", ViolationKind::MissingRequiredMember, None),
                ],
                vec![
                    (
                        "maxResults",
                        "Value at 'maxResults' failed to satisfy constraint: Member must \
                         have value less than or equal to 100",
                    ),
                    (
                        "scheduler",
                        "Value null at 'scheduler' failed to satisfy constraint: Member \
                         must not be null",
                    ),
                ],
            ),
        ];
        for (case, violations, expected) in cases {
            let stated = stated_fields(&Refusal::Invalid(violations.clone()));
            let exception = crate::state::stated_constraint_violations(&stated);
            assert_eq!(
                exception.reason,
                crate::state::REASON_FIELD_VALIDATION_FAILED,
                "case {case:?}: expected the field-validation reason, got {:?}",
                exception.reason
            );
            let fields: Vec<(String, String)> = exception
                .field_list
                .clone()
                .unwrap_or_default()
                .into_iter()
                .map(|field| (field.name, field.message))
                .collect();
            let wanted: Vec<(String, String)> = expected
                .iter()
                .map(|(name, message)| ((*name).to_string(), (*message).to_string()))
                .collect();
            assert_eq!(
                fields, wanted,
                "case {case:?}: expected one field per clause, got {fields:?}"
            );
            // The sentence states the same clauses, in the same order.
            for (_, clause) in &wanted {
                assert!(
                    exception.message.contains(clause.as_str()),
                    "case {case:?}: expected the clause {clause:?} in {:?}",
                    exception.message
                );
            }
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
