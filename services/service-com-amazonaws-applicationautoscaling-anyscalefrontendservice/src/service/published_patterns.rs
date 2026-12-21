// SPDX-License-Identifier: CC0-1.0

//! The members this service publishes a NARROWER expression for than their modelled shape
//! declares.
//!
//! # The rule
//!
//! A member's `@pattern` is a rule about the REQUEST, and the expression a refusal quotes is the
//! one the SERVICE publishes for that member. For nearly every member of this service's model
//! that is the expression its target shape declares, which is where
//! [`crate::service`] holds every request to it. For a member whose published expression
//! differs, this module is the one place that difference is stated: the expression it publishes,
//! which is both what a value is held to and what a clause about it quotes — so the check and
//! the sentence cannot drift.
//!
//! Today that is one member. `DeleteScheduledAction`'s `ScheduledActionName` is typed as the
//! generic identifier shape, whose class admits every character from `\u0020` up, while the
//! expression the service PUBLISHES for that member — the one its own refusal of a malformed
//! name quotes, which is what the recorded refusal of that operation shows — is that class with
//! `\u007C` cut out of it. Only the `|` is cut: the recorded expression admits `:` and `/`,
//! which a resource identifier is spelled with, and the evidence for what a clause about that
//! member quotes is that refusal rather than any wider reading of the model. It is consistent
//! with the model's own `ScheduledActionName` shape, which no name carrying a `|` satisfies
//! (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ScheduledActionName")`),
//! so no name this service could ever hold is turned away by it.
//!
//! # How it is applied
//!
//! The value comes from the request's own leaves, read off the SAME built input the framework's
//! validating walk reads ([`::service_common::validation::submitted_request_leaves`]), and the
//! match is the one evaluation of a modelled expression this tree has
//! ([`::service_common::unapplied_patterns::modelled_pattern_admits`]) — the engines, the
//! readings and the step budget every other `@pattern` of this service is decided by. The clause
//! is the framework's own ([`Violation`]), so the member path, the sentence and the envelope are
//! the ones every other constraint refusal of this service carries.

use ::aws_smithy_schema_server::constraints::{Violation, ViolationKind};

/// One member whose published expression is narrower than its modelled shape's: the operation
/// that declares it, the member path a clause names it by, and the expression this service
/// publishes for it.
///
/// A raw string, because the `\uXXXX` escapes are part of the expression's own text — which is
/// what a clause quotes.
const NARROWED: &[(&str, &str, &str)] = &[(
    "DeleteScheduledAction",
    "scheduledActionName",
    r"^[\u0020-\u007B\u007D-\uD7FF\uE000-\uFFFD\uD800\uDC00-\uDBFF\uDFFF\r\n\t]*$",
)];

/// The expression `operation` publishes for the member at `path`, or `None` for a member whose
/// published expression is the one its modelled shape declares.
fn published(operation: &str, path: &str) -> Option<&'static str> {
    NARROWED
        .iter()
        .find(|(declared_by, member, _)| *declared_by == operation && *member == path)
        .map(|(_, _, pattern)| *pattern)
}

/// Whether a clause about the member at `path` is this module's to state for `operation` — so
/// the clause the member's DECLARED expression would have produced is left out, and one broken
/// expression is never stated twice.
#[must_use]
pub fn restates(operation: &str, path: &str) -> bool {
    published(operation, path).is_some()
}

/// Whether `operation` publishes a narrowed expression for any of its members at all — read
/// before a request's leaves are, so no request is read a second time for a clause that cannot
/// arise in it.
#[must_use]
pub fn declares(operation: &str) -> bool {
    NARROWED
        .iter()
        .any(|(declared_by, _, _)| *declared_by == operation)
}

/// Every violation of the narrowed expressions `operation` publishes, over the request's own
/// `leaves`.
///
/// Empty for an operation that publishes none, which is read first so no leaf is examined for a
/// clause that cannot arise in it, and for a request whose values every published expression
/// admits.
#[must_use]
pub fn violations(operation: &str, leaves: &[(String, String)]) -> Vec<Violation> {
    if !declares(operation) {
        return Vec::new();
    }
    leaves
        .iter()
        .filter_map(|(at, value)| {
            let pattern = published(operation, at)?;
            (!::service_common::unapplied_patterns::modelled_pattern_admits(pattern, value)).then(
                || Violation {
                    path: at.clone(),
                    kind: ViolationKind::Pattern(pattern.to_string()),
                    value: Some(value.clone()),
                    sensitive: false,
                },
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a value is held to the expression its member's operation PUBLISHES, and a clause
    /// about it quotes that same expression. The rows differ along what the rule generalises
    /// over: a value the narrowed class admits, the one character it cuts out of the declared
    /// class, a character neither class admits, a value at another member of the same
    /// operation, and the same member on an operation that publishes nothing for it.
    #[test]
    fn a_value_is_held_to_the_expression_its_operation_publishes() {
        /// One request's leaves, as the collecting walk reports them.
        type Leaves = &'static [(&'static str, &'static str)];
        /// One case: what it is, the operation, the leaves, and whether a clause is stated.
        type Row = (&'static str, &'static str, Leaves, bool);

        let rows: &[Row] = &[
            (
                "a name the narrowed class admits",
                "DeleteScheduledAction",
                &[("scheduledActionName", "nightly-scale-out")],
                false,
            ),
            (
                "the character the narrowed class cuts out",
                "DeleteScheduledAction",
                &[("scheduledActionName", "nightly|scale-out")],
                true,
            ),
            (
                "a character neither class admits",
                "DeleteScheduledAction",
                &[("scheduledActionName", "nightly\u{1}out")],
                true,
            ),
            (
                "another member of the same operation",
                "DeleteScheduledAction",
                &[("resourceId", "table/orders|now")],
                false,
            ),
            (
                "the same member on an operation that publishes no narrowed expression",
                "PutScheduledAction",
                &[("scheduledActionName", "nightly|scale-out")],
                false,
            ),
        ];

        for (case, operation, leaves, stated) in rows {
            let leaves: Vec<(String, String)> = leaves
                .iter()
                .map(|(at, value)| ((*at).to_string(), (*value).to_string()))
                .collect();
            let found = violations(operation, &leaves);
            assert_eq!(
                !found.is_empty(),
                *stated,
                "case {case:?}: expected a clause to be stated: {stated}, got {found:?}"
            );
            if let Some(violation) = found.first() {
                let ViolationKind::Pattern(quoted) = &violation.kind else {
                    panic!("case {case:?}: expected a pattern clause, got {violation:?}");
                };
                assert_eq!(
                    quoted,
                    published(operation, &violation.path).unwrap_or_default(),
                    "case {case:?}: expected the clause to quote the published expression, got \
                     {quoted:?}"
                );
            }
        }
    }
}
