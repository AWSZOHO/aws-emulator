// SPDX-License-Identifier: CC0-1.0

//! The table a `dynamodb` `ResourceId` names, judged by the service that OWNS it.
//!
//! # The rule
//!
//! A scalable target is a capacity dimension OF A RESOURCE, so registering one resolves that
//! resource in the service that owns it — and that service judges the identifier it is handed
//! by its own model before it looks for anything. An identifier outside the constraints the
//! owning service declares is therefore not a resource that is absent: it is a value that
//! service refuses as invalid input, and this service reports what it was told inside the
//! envelope it reports every resource-level refusal in
//! ([`super::resource_validation_failed`]): `Validation failed for resource: <resource id>,
//! scalable dimension: <dimension>. Reason: <what the owning service said>`.
//!
//! # Where the requirement comes from: the owning crate, not a copy of it
//!
//! Nothing about a table name is stated here. The whole reason is built from Amazon DynamoDB's
//! own crate, which is where that service states it once for its own handlers and for its own
//! boundary:
//!
//! * the clauses the MEMBER a request carries the name in earns come from that model's own
//!   schema for the operation that reads a table (`DescribeTableInput`), walked by the
//!   framework's own constraint walk, so the bound a clause quotes is the one the model
//!   declares and no number is written down twice;
//! * the clauses the table NAME itself earns come from that crate's own reading of the form a
//!   name takes (`submitted_table_name_rules`, which states which of its rules a submitted
//!   value breaks — the member's own wider bound included, so a value past it is reported by
//!   that bound alone, exactly as that service reports it);
//! * the sentence each clause is worded with, the member path it names, the echo it quotes and
//!   the envelope they are counted in are that crate's own (`constraint_clause`,
//!   `TABLE_NAME_MEMBER_PATH`, `echoed_table_name`, `validation_message`).
//!
//! So the reason this service relays is the sentence that service answers for the same value,
//! and the two cannot drift. Only the TABLE name is judged: it is the one identifier a
//! `dynamodb` resource id always carries, and the one a request to the owning service is made
//! of. The work is one pass over a value the resource id's own `@length` already bounds.
//!
//! One thing is this service's own: the value a clause QUOTES is the name as the resource id
//! carried it, whole. The recorded reason quotes the whole name, and what bounds it here is the
//! `@length` maximum of the member that carried it into THIS service (`ResourceIdMaxLen1600`),
//! so a clause can no more be sized by a request than the resource id it is built from.

use ::aws_smithy_schema_server::constraints::{validate, Violation};
use ::service_com_amazonaws_dynamodb_dynamodb_20120810 as dynamodb;

/// The reason the owning service gives for a table name its own model refuses, or `None` for a
/// name it accepts.
///
/// Its boundary's clauses first and its own form's after them, which is the order that service
/// reaches them in: the member is read before the name inside it is.
#[must_use]
pub fn refused_table_name(table_name: &str) -> Option<String> {
    let declared = declared_member_clauses(table_name);
    let form = dynamodb::state::submitted_table_name_rules(table_name)
        .into_iter()
        .map(|rule| {
            dynamodb::state::constraint_clause(
                dynamodb::state::TABLE_NAME_MEMBER_PATH,
                Some(table_name),
                &rule.requirement(),
            )
        });
    dynamodb::state::validation_message(declared.into_iter().chain(form))
}

/// The clauses the MEMBER a request carries a table name in earns for `table_name`, read off
/// the owning service's own model for the operation that reads a table.
///
/// The walk elides a long echo as it records a violation — wire text AWS never emits — so the
/// clause is worded from that same violation with the name restored whole, and nothing about
/// the requirement or the member path is restated here.
fn declared_member_clauses(table_name: &str) -> Vec<String> {
    let read = dynamodb::ops::types::DescribeTableInput {
        table_name: table_name.to_string(),
    };
    validate(&read, dynamodb::ops::types::DESCRIBE_TABLE_INPUT_SCHEMA)
        .into_iter()
        .map(|violation| {
            Violation {
                value: Some(table_name.to_string()),
                ..violation
            }
            .message()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a table name outside the constraints the owning service declares is reported with
    /// that service's own constraint clause, and one inside them is reported with nothing. The
    /// rows differ along what the rule generalises over: a name the expression admits, a
    /// character outside it (a tab, a control character, a space), each published bound of the
    /// name's own form with one value past it, and the bound the member itself declares with
    /// one value past that.
    #[test]
    fn a_table_name_is_held_to_the_constraints_the_owning_service_declares() {
        /// The shortest name the owning service's form admits, and the longest.
        const MIN_NAME: usize = 3;
        const MAX_NAME: usize = 255;
        /// The longest value the member that carries it admits.
        const MAX_MEMBER: usize = 1024;

        // (case, the name, the requirement a clause must state, if any)
        type Row = (&'static str, String, Option<&'static str>);
        let rows: &[Row] = &[
            ("a plain name", "orders".to_string(), None),
            ("a name at the form's minimum", "n".repeat(MIN_NAME), None),
            ("a name at the form's maximum", "n".repeat(MAX_NAME), None),
            (
                "a name carrying every character the expression admits",
                "Orders_2.v-1".to_string(),
                None,
            ),
            (
                "a name with a tab",
                "orders\u{9}".to_string(),
                Some("Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+"),
            ),
            (
                "a name with a control character",
                "or\u{1}ders".to_string(),
                Some("Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+"),
            ),
            (
                "a name with a space",
                "my orders".to_string(),
                Some("Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+"),
            ),
            (
                "a name one character short of the form's minimum",
                "n".repeat(MIN_NAME - 1),
                Some("Member must have length greater than or equal to 3"),
            ),
            (
                "a name one character past the form's maximum",
                "n".repeat(MAX_NAME + 1),
                Some("Member must have length less than or equal to 255"),
            ),
            (
                "a name at the bound the member itself declares",
                "n".repeat(MAX_MEMBER),
                Some("Member must have length less than or equal to 255"),
            ),
            (
                "a name one character past the bound the member itself declares",
                "n".repeat(MAX_MEMBER + 1),
                Some("Member must have length less than or equal to 1024"),
            ),
        ];

        for (case, name, requirement) in rows {
            let refused = refused_table_name(name);
            match requirement {
                None => assert!(
                    refused.is_none(),
                    "case {case:?}: expected the name to be accepted, got {refused:?}"
                ),
                Some(requirement) => {
                    let stated = refused.unwrap_or_default();
                    let expected = format!(
                        "1 validation error detected: Value '{name}' at 'tableName' failed to \
                         satisfy constraint: {requirement}"
                    );
                    assert_eq!(
                        stated, expected,
                        "case {case:?}: expected {expected:?}, got {stated:?}"
                    );
                }
            }
        }
    }
}
