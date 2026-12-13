// SPDX-License-Identifier: CC0-1.0

//! How this service WORDS a request the framework's own boundary walk refused — the
//! constraint classes [`super::validation`] declines, which reach the refusal seam.
//!
//! # The rule
//!
//! Such a refusal is reported in the counted constraint envelope
//! (`N validation error(s) detected: Value '<value>' at '<member path>' failed to satisfy
//! constraint: <requirement>`), and the envelope, the member paths, the value half and
//! every requirement clause are the framework's, taken from
//! [`::service_common::validation_message`] — so nothing about them is spelled here. What
//! this service chooses, and all it chooses, is the two RENDERINGS that go inside a clause:
//!
//! * a `@pattern` requirement quotes the expression WITHOUT the whole-value `^`…`$` pair the
//!   model wraps it in to turn a find into a whole-value match
//!   ([`::service_common::validation::unanchored`]). The rendering belongs to the
//!   expression, so it holds for every member of this model carrying an anchored pattern,
//!   and an expression anchored at one end only, or not at all, is quoted exactly as the
//!   model writes it. The CHECK always runs the model's pattern as written; only the
//!   quoting drops the pair.
//! * an enumerated type's admissible values are listed in the order the front door's own
//!   TABLE of those values is walked — ascending bucket of each value's own string hash
//!   ([`::service_common::validation_message::in_hashed_enum_order`], this tree's one home
//!   for that derivation) — and not in the order the model declares them. The order is
//!   COMPUTED from the values themselves, so it belongs to the enumerated TYPE and is wired
//!   in for EVERY enum of this model: every member targeting one type is listed alike, in
//!   any operation and at any depth, and a type the model gains needs nothing added here.
//!
//! Only those two move; a violation of any other class comes back with the framework's own
//! clause, and a refusal that is not about a value at all (an unauthenticated caller) keeps
//! the framework's own code and wording.

use ::aws_smithy_schema_server::constraints::Violation;
use ::service_common::validation::unanchored;
use ::service_common::validation_message::{aws_validation_refusal_with, in_hashed_enum_order};
use ::smithy_server_runtime::{Refusal, Refused};

/// How this service states `refusal`, or `None` to keep the framework's own wording.
///
/// `None` for anything that is not an input-constraint refusal: an authentication failure is
/// a different fault, with its own code and status, and nothing about it is this service's to
/// word.
pub(crate) fn refused(refusal: &Refusal) -> Option<Refused> {
    let Refusal::Invalid(violations) = refusal else {
        return None;
    };
    // The enum ORDER is settled before the envelope words anything, so only the values of an
    // enum clause move and every other violation reaches the clause untouched; the `@pattern`
    // QUOTING is the one choice the envelope itself takes.
    let stated: Vec<Violation> = violations.iter().map(in_hashed_enum_order).collect();
    aws_validation_refusal_with(&Refusal::Invalid(stated), unanchored)
}

#[cfg(test)]
mod tests {
    use ::aws_smithy_schema_server::constraints::ViolationKind;

    use super::*;

    /// One violation of `kind` at `path`, holding the value the request submitted, as the
    /// framework's walk hands the refusal seam one.
    fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
        Violation {
            path: path.to_string(),
            kind,
            value: value.map(str::to_string),
            sensitive: false,
        }
    }

    /// The message one violation is stated with.
    fn stated(violation: Violation) -> String {
        refused(&Refusal::Invalid(vec![violation]))
            .expect("a constraint refusal is worded")
            .message
    }

    /// RULE: a `@pattern` requirement quotes the expression without the whole-value `^`…`$`
    /// pair the model wraps it in, and an expression that carries no such pair is quoted
    /// exactly as the model writes it.
    ///
    /// The rows span the forms the model's expressions take: a wrapped character class, a
    /// wrapped class with a repetition bound, a wrapped alternation, an expression anchored
    /// at one end only, one anchored at neither end, and one whose trailing `$` is an escaped
    /// dollar rather than an anchor.
    #[test]
    fn a_pattern_requirement_drops_the_whole_value_anchors() {
        // (case, the pattern the model declares, the expression the clause quotes)
        let rows: &[(&str, &str, &str)] = &[
            (
                // `ExportJobId`'s own expression (`smithy_query(query="shape",
                // shape="ExportJobId")`).
                "a wrapped character class",
                "^[a-z0-9]+$",
                "[a-z0-9]+",
            ),
            (
                // `ClientToken`'s (`smithy_query(query="shape", shape="ClientToken")`).
                "a wrapped class with a repetition bound",
                r"^[\x21-\x7E]{1,64}$",
                r"[\x21-\x7E]{1,64}",
            ),
            (
                "a wrapped alternation",
                "^(arn:.*|[a-z]+)$",
                "(arn:.*|[a-z]+)",
            ),
            (
                "an expression anchored at its open alone",
                "^[a-z0-9]+",
                "^[a-z0-9]+",
            ),
            (
                // `NonEmptyString`'s (`smithy_query(query="shape", shape="NonEmptyString")`).
                "an expression anchored at neither end",
                r"\S",
                r"\S",
            ),
            (
                "a trailing escaped dollar, which is not an anchor",
                r"^[a-z]+\$",
                r"^[a-z]+\$",
            ),
        ];

        for (case, declared, quoted) in rows {
            let message = stated(violation(
                "exportJobId",
                ViolationKind::Pattern((*declared).to_string()),
                Some("export-job-1"),
            ));
            let expected = format!(
                "1 validation error detected: Value 'export-job-1' at 'exportJobId' failed to \
                 satisfy constraint: Member must satisfy regular expression pattern: {quoted}"
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE: an enumerated type's admissible set is listed in the order the front door's own
    /// table of those values is walked, whichever order the set reached the clause in.
    ///
    /// The rows are enumerated types of THIS model, each with the set as the front door lists
    /// it; the values come from the generated value lists
    /// (`smithy_query(query="shape", shape="<the type>")` reports the same set), and the
    /// order is the shared derivation's
    /// (`service_common::validation_message::in_hashed_enum_order`). Only `ExportStatus` is
    /// the type the recordings pin; the others are types the issue did not cite, so a
    /// derivation that happened to fit one set alone fails here.
    #[test]
    fn an_enumerated_set_is_listed_in_the_front_doors_table_order() {
        use crate::ops::types::shared_types::{
            CONTROL_FINDING_GENERATOR_VALUES, EXPORT_STATUS_VALUES, FINDINGS_EXPORT_FORMAT_VALUES,
            SEVERITY_RATING_VALUES, STANDARDS_PROVIDER_VALUES,
        };

        // (case, the type's admissible values, the set as a clause lists it)
        let rows: &[(&str, &[&str], &str)] = &[
            (
                "ExportStatus",
                EXPORT_STATUS_VALUES,
                "[SUCCEEDED, CANCELLED, FAILED, RUNNING]",
            ),
            (
                "FindingsExportFormat",
                FINDINGS_EXPORT_FORMAT_VALUES,
                "[OCSF_JSON, CSV]",
            ),
            (
                "ControlFindingGenerator",
                CONTROL_FINDING_GENERATOR_VALUES,
                "[STANDARD_CONTROL, SECURITY_CONTROL]",
            ),
            (
                "StandardsProvider",
                STANDARDS_PROVIDER_VALUES,
                "[Azure, GCP, AWS]",
            ),
            (
                "SeverityRating",
                SEVERITY_RATING_VALUES,
                "[HIGH, LOW, MEDIUM, CRITICAL]",
            ),
        ];

        for (case, declared, listed) in rows {
            let values: Vec<String> = declared.iter().map(|value| (*value).to_string()).collect();
            let message = stated(violation(
                "status",
                ViolationKind::EnumValue(values.clone()),
                Some("PENDING"),
            ));
            let expected = format!(
                "1 validation error detected: Value 'PENDING' at 'status' failed to satisfy \
                 constraint: Member must satisfy enum value set: {listed}"
            );
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            // The set the clause lists is the type's own, re-ordered and nothing else.
            let mut listed_values: Vec<&str> = listed
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(", ")
                .collect();
            listed_values.sort_unstable();
            let mut sorted = values.clone();
            sorted.sort_unstable();
            assert_eq!(
                listed_values,
                sorted.iter().map(String::as_str).collect::<Vec<&str>>(),
                "case {case:?}: only the ORDER moves, got {message:?}"
            );
        }
    }

    /// RULE: every other constraint class is stated exactly as the framework states it.
    #[test]
    fn another_constraint_class_keeps_the_frameworks_clause() {
        // (case, the violation)
        let rows: &[(&str, Violation)] = &[
            (
                "a length floor",
                violation("name", ViolationKind::MinLength(1), Some("")),
            ),
            (
                "a length ceiling",
                violation("nextToken", ViolationKind::MaxLength(512), Some("x")),
            ),
            (
                "a numeric ceiling",
                violation(
                    "maxResults",
                    ViolationKind::MaxValue("20".to_string()),
                    Some("21"),
                ),
            ),
            (
                "an absent required member",
                violation("exportJobId", ViolationKind::MissingRequiredMember, None),
            ),
        ];

        for (case, carried) in rows {
            let message = stated(carried.clone());
            let expected = format!("1 validation error detected: {}", carried.message());
            assert_eq!(
                message, expected,
                "case {case:?}: expected the framework's own clause, got {message:?}"
            );
        }
    }

    /// RULE: a refusal that is not about a value the request carried keeps the framework's
    /// own code and wording.
    #[test]
    fn an_authentication_refusal_is_not_restated() {
        assert!(
            refused(&Refusal::Unauthenticated).is_none(),
            "expected the framework's own wording for a refusal that is not about a value"
        );
    }
}
