// SPDX-License-Identifier: CC0-1.0

//! WHERE a constraint broken by a LIST's ELEMENTS is stated, and WHAT that clause says.
//!
//! The rule under test, over the whole class of list members rather than one recorded
//! request: a constraint that an ELEMENT of a list breaks is reported once at the LIST
//! member — `Value '[<element>, …]' at '<the list member>' failed to satisfy constraint:
//! Member must satisfy constraint: [<every requirement the element shape declares>]` —
//! never at a synthetic `<list>.<position>.member` path, and never as the one requirement
//! that happened to fail. So two offending elements of one list, and one element breaking
//! two of its requirements, are each ONE validation error about one member, and the caller
//! is told everything an element of that list has to satisfy rather than only what the
//! value it sent missed first.
//!
//! The requirement set is read off the MODEL (`Identifiers`' element targets
//! `com.amazonaws.gameliftstreams#Identifier`, `@length 1..128` and a `@pattern`:
//! `smithy_query(query="shape", shape="Identifiers,Identifier")`), because the refusal
//! carries only the constraints that FAILED — a set read off the violations would be
//! missing the ones the value satisfied.
//!
//! The rows differ along which requirement the element breaks (the pattern, the length
//! floor, the length ceiling, and two of them at once), along how many elements offend
//! (one, two, one among well-formed ones), along the element's position in the list, and
//! along the operation that binds the list.
//!
//! Its sibling `collection_length_clause.rs` tables the OTHER clause a collection member
//! earns: the one about the collection's own `@length`, which states the bound the list
//! itself broke.

use serde_json::{json, Value};

use super::stream_workflow::{call, emulator, ACCOUNT, REGION};

/// The wire error code of this service's input-validation refusal.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// `Identifier`'s `@pattern` as this service publishes it — see
/// `published_pattern_clause.rs`, which tables that rendering on its own.
const IDENTIFIER_PATTERN: &str =
    "(^[a-zA-Z0-9-]+$)|(^arn:aws:gameliftstreams:([^: ]*):([0-9]{12}):([^: ]*)$)";

/// Every requirement an element of `Identifiers` has to satisfy, in the order a clause
/// states them: the `@length` ceiling, its floor, then the `@pattern`.
fn identifier_element_set() -> String {
    format!(
        "Member must satisfy constraint: [Member must have length less than or equal to \
         128, Member must have length greater than or equal to 1, Member must satisfy \
         regular expression pattern: {IDENTIFIER_PATTERN}]"
    )
}

/// 129 identifier characters: inside the pattern, one past the element's `@length`
/// maximum.
fn over_long_identifier() -> String {
    "a".repeat(129)
}

/// Assert one answer is a 400 `ValidationException` and return the modelled `Message` it
/// carries.
fn validation_message(case: &str, status: u16, body: &Value) -> String {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400, got {status} {body}"
    );
    assert_eq!(
        body.get("__type").and_then(Value::as_str),
        Some(VALIDATION_EXCEPTION),
        "case {case:?}: expected a {VALIDATION_EXCEPTION} body, got {body}"
    );
    body.get("Message")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: no modelled Message member in {body}"))
        .to_string()
}

/// One element-constraint refusal: the case name, the operation's path, the identifiers
/// the request carried and the member the clause names.
type Row = (&'static str, &'static str, Vec<String>, &'static str);

#[tokio::test]
async fn a_constraint_an_element_breaks_is_stated_once_at_the_list_member() {
    let router = emulator();
    let long = over_long_identifier();

    let rows: Vec<Row> = vec![
        // ---- one element outside the element's @pattern: the recorded case ----
        (
            "DisassociateApplications with one identifier outside the element pattern",
            "/streamgroups/sg-1/disassociations",
            vec!["a_9ZY8X7Wv9".to_string()],
            "applicationIdentifiers",
        ),
        // ---- the mirror operation, which binds the same list ----
        (
            "AssociateApplications with one identifier outside the element pattern",
            "/streamgroups/sg-1/associations",
            vec!["a_9ZY8X7Wv9".to_string()],
            "applicationIdentifiers",
        ),
        // ---- TWO offending elements: still one validation error ----
        (
            "DisassociateApplications with two identifiers outside the element pattern",
            "/streamgroups/sg-1/disassociations",
            vec!["a_9ZY8X7Wv9".to_string(), "a.9ZY8X7Wv8".to_string()],
            "applicationIdentifiers",
        ),
        // ---- one offending element among well-formed ones, away from position 1 ----
        (
            "DisassociateApplications with a bad identifier after two good ones",
            "/streamgroups/sg-1/disassociations",
            vec![
                "a-9ZY8X7Wv1".to_string(),
                "a-9ZY8X7Wv2".to_string(),
                "a_9ZY8X7Wv9".to_string(),
            ],
            "applicationIdentifiers",
        ),
        // ---- the element's @length floor: the empty element ----
        (
            "DisassociateApplications with an empty identifier",
            "/streamgroups/sg-1/disassociations",
            vec![String::new()],
            "applicationIdentifiers",
        ),
        // ---- the element's @length ceiling ----
        (
            "DisassociateApplications with an identifier past the element maximum",
            "/streamgroups/sg-1/disassociations",
            vec![long.clone()],
            "applicationIdentifiers",
        ),
        // ---- two requirements of ONE element: still one validation error ----
        (
            "DisassociateApplications with an identifier both too long and outside the pattern",
            "/streamgroups/sg-1/disassociations",
            vec![format!("{long}_")],
            "applicationIdentifiers",
        ),
    ];

    let element_set = identifier_element_set();
    for (case, path, identifiers, member) in &rows {
        let (status, got) = call(
            &router,
            "POST",
            path,
            Some(json!({"ApplicationIdentifiers": identifiers})),
        )
        .await;
        let message = validation_message(case, status, &got);
        let expected = format!(
            "1 validation error detected: Value '[{}]' at '{member}' failed to satisfy \
             constraint: {element_set}",
            identifiers.join(", ")
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
        assert!(
            !message.contains(".member"),
            "case {case:?}: the clause names the list member, not an element position, got \
             {message:?}"
        );
    }
}

#[tokio::test]
async fn a_list_whose_elements_all_satisfy_the_element_set_earns_no_such_clause() {
    let router = emulator();
    // The other side of the same rule: the CHECK is the model's, so a list whose elements
    // are all inside the element shape's constraints earns no element clause at all. The
    // rows span both branches of the element's pattern and each end of its length bound.
    let at_the_maximum = "a".repeat(128);
    let arn = format!("arn:aws:gameliftstreams:{REGION}:{ACCOUNT}:application/a-9ZY8X7Wv6");
    let rows: Vec<(&str, Vec<String>)> = vec![
        ("one bare identifier", vec!["a-9ZY8X7Wv6".to_string()]),
        ("one identifier ARN", vec![arn]),
        ("an identifier at the element maximum", vec![at_the_maximum]),
        ("the shortest identifier", vec!["a".to_string()]),
    ];

    for (case, identifiers) in &rows {
        let (status, got) = call(
            &router,
            "POST",
            "/streamgroups/sg-1/disassociations",
            Some(json!({"ApplicationIdentifiers": identifiers})),
        )
        .await;
        let stated = got
            .get("Message")
            .and_then(Value::as_str)
            .unwrap_or_default();
        assert!(
            !stated.contains("Member must satisfy constraint: ["),
            "case {case:?}: every element is inside the element set, got {status} {got}"
        );
    }
}
