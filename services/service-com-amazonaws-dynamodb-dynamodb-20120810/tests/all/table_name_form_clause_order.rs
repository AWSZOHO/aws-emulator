// SPDX-License-Identifier: CC0-1.0

//! The ORDER a refusal states the rules of the table-NAME form in, for the operations that
//! address a TABLE by that member.
//!
//! RULE: a table-naming member carries either a table's ARN or a NAME, and a name is held to
//! the form a table name takes — 3 to 255 characters, all of them admitted by the expression
//! the doc of that member declares (`CreateTable$TableName`; the model declares neither bound
//! on the member itself, which admits an ARN too —
//! `smithy_query(query="shape", shape="com.amazonaws.dynamodb#TableArn")` gives `@length`
//! 1..1024 and no pattern). One value can break two of those rules at once, and a refusal from
//! an operation that addresses the TABLE states every rule it broke in the order the FORM
//! states its rules: its LENGTH first, then the characters it is spelt with — the same order
//! the validating walk that reports the same form ahead of a handler states them in.
//!
//! The rows span what the rule generalises over: how many rules the one value breaks (its
//! floor alone, its ceiling alone, its expression alone, the floor and the expression at once,
//! the ceiling and the expression at once), WHERE the excluded character sits in the value,
//! and WHICH of the table-addressing operations is served (a read of the table, its delete,
//! its update and its create). The control row carries a name INSIDE the form, which breaks no
//! rule of it and earns no clause about the member at all.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message, validation_envelope};

/// The requirement phrase the form's floor states — 3 characters.
const BELOW_THE_FLOOR: &str = "Member must have length greater than or equal to 3";

/// The requirement phrase its ceiling states — 255 characters.
const PAST_THE_CEILING: &str = "Member must have length less than or equal to 255";

/// The requirement phrase its expression states, unanchored as this service's refusals quote
/// one.
const OUTSIDE_THE_PATTERN: &str =
    "Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+";

/// The clause one broken rule earns about the table-naming member, over the name the request
/// sent.
fn clause(name: &str, requirement: &str) -> String {
    format!("Value '{name}' at 'tableName' failed to satisfy constraint: {requirement}")
}

/// One operation that addresses a table by that member: its name, and how a request of it
/// carrying one table name is built.
type TableOperation = (&'static str, fn(&str) -> Value);

/// The operations that address a table by that member, each with the rest of a request of its
/// own so the only thing wrong with it is the name.
fn table_operations() -> Vec<TableOperation> {
    vec![
        ("DescribeTable", |name| json!({"TableName": name})),
        ("DeleteTable", |name| json!({"TableName": name})),
        ("UpdateTable", |name| {
            json!({"TableName": name, "DeletionProtectionEnabled": true})
        }),
        ("CreateTable", |name| {
            json!({
                "TableName": name,
                "BillingMode": "PAY_PER_REQUEST",
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            })
        }),
    ]
}

/// One submitted name: the case, the name, and the requirements the refusal states IN ORDER.
struct Name {
    case: &'static str,
    name: String,
    requirements: Vec<&'static str>,
}

fn names() -> Vec<Name> {
    // A value past the form's ceiling that is ALSO spelt with a character the expression
    // excludes: two independent rules of one value, both inside the bound the MEMBER declares.
    let long_and_spelt_badly = format!("{}!", "x".repeat(255));
    vec![
        Name {
            case: "one character below the floor",
            name: "ab".to_string(),
            requirements: vec![BELOW_THE_FLOOR],
        },
        Name {
            case: "a character the expression excludes, at an admitted length",
            name: "bad name!".to_string(),
            requirements: vec![OUTSIDE_THE_PATTERN],
        },
        Name {
            case: "one character past the ceiling",
            name: "x".repeat(256),
            requirements: vec![PAST_THE_CEILING],
        },
        Name {
            case: "below the floor, with the excluded character last",
            name: "d!".to_string(),
            requirements: vec![BELOW_THE_FLOOR, OUTSIDE_THE_PATTERN],
        },
        Name {
            case: "below the floor, with the excluded character first",
            name: "!x".to_string(),
            requirements: vec![BELOW_THE_FLOOR, OUTSIDE_THE_PATTERN],
        },
        Name {
            case: "past the ceiling and outside the expression at once",
            name: long_and_spelt_badly,
            requirements: vec![PAST_THE_CEILING, OUTSIDE_THE_PATTERN],
        },
    ]
}

#[tokio::test]
async fn a_table_addressing_operation_states_the_forms_rules_in_the_forms_order() {
    let router = emulator();
    for name in names() {
        for (operation, request) in table_operations() {
            let case = format!("{} on {operation}", name.case);
            let clauses: Vec<String> = name
                .requirements
                .iter()
                .map(|requirement| clause(&name.name, requirement))
                .collect();
            let expected = validation_envelope(&clauses);
            let (status, body) = call(&router, operation, request(&name.name)).await;
            let stated = message(&body);
            assert_eq!(
                (status, error_code(&body).as_str(), stated.as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {case:?}: expected {expected:?}, got {status} with {stated:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_name_inside_the_form_earns_no_clause_about_the_member() {
    // The CONTROL: a name the form admits breaks no rule of it, so nothing any of these
    // operations answers is about the table-naming member — which is what makes the rows above
    // answers about the form rather than about the requests around them.
    let router = emulator();
    for (operation, request) in table_operations() {
        let (status, body) = call(&router, operation, request("NameInsideTheForm")).await;
        let stated = message(&body);
        assert!(
            !stated.contains("at 'tableName' failed to satisfy constraint"),
            "case \"a name inside the form on {operation}\": expected no clause about the \
             member, got {status} with {stated:?}"
        );
    }
}
