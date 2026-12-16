// SPDX-License-Identifier: CC0-1.0

//! Which of this service's refusals QUOTE the value the request carried, asked of the one
//! chain that words them ([`super::stated_refusal`]).
//!
//! The two halves of that rule live elsewhere, and this module is where they meet: WHICH
//! members are quoted is the per-member table beside the service's other per-member readings
//! of a refusal ([`crate::state::clause_quotes_the_submitted_value`]), and RESTORING a value
//! the framework's own constraint walk elided is the shared wrapper's
//! (`::service_common::quoted_refusals`, mounted on the operations carrying such a member in
//! [`super::management_events`]). What is asked here is the WORDING over violations that
//! already carry the value the request submitted: the member whose clause quotes it, and
//! every other member, whose clause states the member and the requirement alone.
//!
//! End to end over the wire the same rule is `tests/all/policy_source_arn_refusals.rs`.

use aws_smithy_schema_server::{Violation, ViolationKind};

/// One violation as the walk hands it over: the value `value` at the member `path` broke
/// `kind`.
fn violation(path: &str, kind: ViolationKind, value: Option<&str>) -> Violation {
    Violation {
        path: path.to_string(),
        kind,
        value: value.map(str::to_string),
        sensitive: false,
    }
}

/// RULE: the clause stated for a member whose refusal quotes the submitted value carries that
/// value, and the clause for every other member carries the member and the requirement alone
/// — whichever constraint class the value broke, and whatever the value was.
#[test]
fn only_a_quoting_members_clause_states_the_submitted_value() {
    // Rows: the quoting member against the other members of this service carrying a bound,
    // over both bound classes (a string's `@length`, a number's `@range`) and over a value
    // outside a published pattern, with the values differing in length and kind.
    let rows: Vec<(&str, Violation, String)> = vec![
        (
            "the quoting member, past its length",
            violation(
                "policySourceArn",
                ViolationKind::MaxLength(2048),
                Some("arn:aws:iam::123456789012:user/David"),
            ),
            "1 validation error detected: Value 'arn:aws:iam::123456789012:user/David' at \
             'policySourceArn' failed to satisfy constraint: Member must have length less than \
             or equal to 2048"
                .to_string(),
        ),
        (
            "the quoting member, under its length",
            violation("policySourceArn", ViolationKind::MinLength(20), Some("arn")),
            "1 validation error detected: Value 'arn' at 'policySourceArn' failed to satisfy \
             constraint: Member must have length greater than or equal to 20"
                .to_string(),
        ),
        (
            "another member past its length",
            violation(
                "description",
                ViolationKind::MaxLength(1000),
                Some("a description past the bound"),
            ),
            "1 validation error detected: Value at 'description' failed to satisfy constraint: \
             Member must have length less than or equal to 1000"
                .to_string(),
        ),
        (
            "another member past its range",
            violation("maxItems", ViolationKind::MaxValue("1000".to_string()), Some("1001")),
            "1 validation error detected: Value at 'maxItems' failed to satisfy constraint: \
             Member must have value less than or equal to 1000"
                .to_string(),
        ),
        (
            "another member outside a published pattern",
            violation(
                "accessKeyId",
                ViolationKind::Pattern(r"^[\w]+$".to_string()),
                Some("AKIA/NOT/VALID/ID"),
            ),
            format!(
                "1 validation error detected: Value at 'accessKeyId' failed to satisfy \
                 constraint: Member must satisfy regular expression pattern: {}",
                r"[\w]+"
            ),
        ),
    ];
    for (case, violation, expected) in rows {
        let stated = super::stated_refusal(&[violation]).expect("a refusal is stated");
        assert_eq!(
            stated.message, expected,
            "case {case:?}: expected {expected:?}, got {:?}",
            stated.message
        );
    }
}

/// RULE: a member the request did not carry submitted no value to quote, so the quoting
/// member's ABSENCE is stated with the absent-member clause every other scalar member's is —
/// the requirement alone.
#[test]
fn an_absent_quoting_member_states_no_value() {
    let stated = super::stated_refusal(&[violation(
        "policySourceArn",
        ViolationKind::MissingRequiredMember,
        None,
    )])
    .expect("a refusal is stated");
    assert_eq!(
        stated.message,
        "1 validation error detected: Value at 'policySourceArn' failed to satisfy constraint: \
         Member must not be null",
        "expected the absent-member clause, got {:?}",
        stated.message
    );
}
