// SPDX-License-Identifier: CC0-1.0

//! Unit tests for the parts of the re-evaluation that are this module's own: the form a
//! replacement document has to be in, how a matched statement is identified, and that
//! every effect, check type and policy type the handler names is a member of the model's
//! own catalog for it.
//!
//! The operation's behaviour on the wire is driven end to end in the crate's integration
//! suite (`tests/all/get_request_authorization_details.rs`), which is where the rule over
//! a table of replacement documents is asserted; what is tested here is reachable only
//! from inside this module.

use ::serde_json::{json, Value};

use super::{
    is_policy_document, policy_statements, statement_identifier, CHECKED_POLICY_TYPES,
    CHECK_EFFECT_VALUES, CHECK_TYPE_VALUES, EFFECT_ALLOW, EFFECT_EXPLICIT_DENY,
    EFFECT_IMPLICIT_DENY, EVALUATED_EFFECT_VALUES, POLICY_TYPE_VALUES,
    RESOURCE_GRAMMAR_POLICY_TYPES, STATEMENT_ALLOW, STATEMENT_DENY, STATEMENT_EFFECT_VALUES,
};

/// Every effect, check type and policy type this module names is a member of the model's
/// own catalog for it, so a model update that renames one is a failing test rather than a
/// response carrying a value the model does not declare.
#[test]
fn every_named_value_is_a_modeled_enum_member() {
    for effect in [EFFECT_ALLOW, EFFECT_EXPLICIT_DENY, EFFECT_IMPLICIT_DENY] {
        assert!(
            CHECK_EFFECT_VALUES.contains(&effect),
            "case {effect:?}: expected a CheckEffect member, got {CHECK_EFFECT_VALUES:?}"
        );
        assert!(
            EVALUATED_EFFECT_VALUES.contains(&effect),
            "case {effect:?}: expected an EvaluatedEffect member, got {EVALUATED_EFFECT_VALUES:?}"
        );
    }
    for effect in [STATEMENT_ALLOW, STATEMENT_DENY] {
        assert!(
            STATEMENT_EFFECT_VALUES.contains(&effect),
            "case {effect:?}: expected a StatementEffect member, got {STATEMENT_EFFECT_VALUES:?}"
        );
    }
    for (check_type, policy_type) in CHECKED_POLICY_TYPES {
        assert!(
            CHECK_TYPE_VALUES.contains(check_type),
            "case {check_type:?}: expected a CheckType member, got {CHECK_TYPE_VALUES:?}"
        );
        assert!(
            POLICY_TYPE_VALUES.contains(policy_type),
            "case {policy_type:?}: expected a PolicyType member, got {POLICY_TYPE_VALUES:?}"
        );
    }
    for policy_type in RESOURCE_GRAMMAR_POLICY_TYPES {
        assert!(
            POLICY_TYPE_VALUES.contains(policy_type),
            "case {policy_type:?}: expected a PolicyType member, got {POLICY_TYPE_VALUES:?}"
        );
    }
}

/// Every `CheckType` the model declares is decided from some policy type: a check the
/// table did not cover would be decided from no policy of the record at all.
#[test]
fn every_modeled_check_type_names_the_policies_it_is_decided_from() {
    for check_type in CHECK_TYPE_VALUES {
        assert!(
            CHECKED_POLICY_TYPES
                .iter()
                .any(|(checked, _)| checked == check_type),
            "case {check_type:?}: expected the check to name a policy type, got \
             {CHECKED_POLICY_TYPES:?}"
        );
    }
}

/// A replacement is a policy document only in the form the model documents for it — "the
/// only supported top-level elements are Version and Statement" — and the rows span what
/// a caller can send in its place.
#[test]
fn a_replacement_is_a_policy_document_only_in_the_modeled_form() {
    let rows: &[(&str, Value, bool)] = &[
        (
            "a one-statement policy",
            json!({"Version": "2012-10-17", "Statement": [{"Effect": "Allow"}]}),
            true,
        ),
        (
            "a policy stating one statement as an object",
            json!({"Statement": {"Effect": "Deny"}}),
            true,
        ),
        (
            "a policy with several statements",
            json!({
                "Version": "2012-10-17",
                "Statement": [{"Effect": "Allow"}, {"Effect": "Deny"}],
            }),
            true,
        ),
        (
            "a document with a top-level element the model does not support",
            json!({"Statement": [{"Effect": "Allow"}], "Id": "policy"}),
            false,
        ),
        (
            "a document with no Statement element",
            json!({"Version": "2012-10-17"}),
            false,
        ),
        (
            "a document whose Statement list is empty",
            json!({"Statement": []}),
            false,
        ),
        (
            "a document whose Statement list holds a value that is not a statement",
            json!({"Statement": ["Allow"]}),
            false,
        ),
        ("a document that is not an object", json!(["Allow"]), false),
        ("a document that is a string", json!("{}"), false),
        ("a document that is null", Value::Null, false),
    ];
    for (case, document, expected) in rows {
        let actual = is_policy_document(document);
        assert_eq!(
            actual, *expected,
            "case {case:?}: expected is_policy_document == {expected}, got {actual} for \
             {document}"
        );
    }
}

/// A matched statement is identified by its own `Sid`, and by a generated one when it
/// carries none — whichever form the document states its statements in.
#[test]
fn a_statement_is_identified_by_its_sid_or_by_its_position() {
    let document = json!({
        "Statement": [
            {"Sid": "First", "Effect": "Allow"},
            {"Effect": "Deny"},
            {"Sid": "Third", "Effect": "Allow"},
        ],
    });
    for (at, expected) in [(0, "First"), (1, "Statement2"), (2, "Third")] {
        let actual = statement_identifier(&document, at);
        assert_eq!(
            actual, expected,
            "case statement {at}: expected {expected:?}, got {actual:?}"
        );
    }

    let one = json!({"Statement": {"Effect": "Allow"}});
    assert_eq!(
        policy_statements(&one).len(),
        1,
        "case \"one statement stated as an object\": expected one statement, got {one}"
    );
    assert_eq!(
        statement_identifier(&one, 0),
        "Statement1",
        "case \"one statement stated as an object\": expected a generated identifier"
    );
}
