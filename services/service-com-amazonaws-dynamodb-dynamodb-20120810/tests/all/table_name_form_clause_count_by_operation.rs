// SPDX-License-Identifier: CC0-1.0

//! HOW MANY clauses a refusal of a bare `TableName` outside the form a table name takes
//! states, and which operation decides it.
//!
//! RULE: a table-naming member carries either a table's ARN or a NAME, and a name is held to
//! the form a table name takes — at least 3 and at most 255 characters, all of them admitted
//! by the expression the model declares on that shape
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#TableName")` gives `@length`
//! 3..255 and `@pattern ^[a-zA-Z0-9_.-]+$`). One value can break two of those rules at once,
//! and the operation being served decides how many of them the refusal states:
//!
//! * the KEYED READ (`GetItem`) and the two table WALKS (`Query`, `Scan`) report one value
//!   against ONE bound, so a name outside the form earns the clause for the FIRST rule it
//!   broke, in the order the form states its rules — the length bounds, then the characters;
//! * the single-item WRITES state EVERY rule the value broke, the expression's clause first.
//!
//! Each clause is the one the validating walk words for a member it refused — the lowerCamel
//! `tableName` path, the submitted name quoted, and the requirement — and the envelope counts
//! the clauses it carries.
//!
//! The rows span what the rule generalises over: how many of the form's rules the one value
//! breaks (its floor alone, its expression alone, and both at once), WHICH character the
//! expression excludes and where in the value it sits, and the operation that resolves the
//! name (both walks, the keyed read and the three single-item writes). The control rows carry
//! a name INSIDE the form, which breaks no rule of it and so earns no clause at all.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, error_code, message, validation_envelope};
use crate::table_items::create_active_table;

/// The table the control rows address, created so a request naming it is answered about
/// something other than the table's existence.
const TABLE: &str = "ClauseCountByOperation";

/// The requirement phrase the form's floor states, as AWS words it — 3 characters, the
/// minimum the shape a table-naming member targets declares.
const BELOW_THE_FLOOR: &str = "Member must have length greater than or equal to 3";

/// The requirement phrase the form's expression states, unanchored as this service's
/// refusals quote one.
const OUTSIDE_THE_PATTERN: &str = "Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+";

/// The clause one broken rule earns about the table-naming member, over the name the request
/// sent. Written out here rather than read off the crate under test, so the WORDING is what
/// these rows are held to.
fn clause(name: &str, requirement: &str) -> String {
    format!("Value '{name}' at 'tableName' failed to satisfy constraint: {requirement}")
}

/// How many of the form's rules one operation's refusal states.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stated {
    /// The first rule the value broke, in the order the form states its rules.
    FirstRule,
    /// Every rule it broke, the expression's clause first.
    EveryRule,
}

/// One operation that resolves a table-naming member, with how it states the form and how a
/// request of it carrying `name` is built.
struct Resolver {
    operation: &'static str,
    stated: Stated,
    request: fn(&str) -> Value,
}

/// The operations this suite drives: the two table walks and the keyed read, which state one
/// rule, and the three single-item writes, which state every rule.
fn resolvers() -> Vec<Resolver> {
    vec![
        Resolver {
            operation: "Query",
            stated: Stated::FirstRule,
            request: |name| {
                json!({"TableName": name, "KeyConditionExpression": "pk = :p",
                       "ExpressionAttributeValues": {":p": {"S": "one"}}})
            },
        },
        Resolver {
            operation: "Scan",
            stated: Stated::FirstRule,
            request: |name| json!({"TableName": name}),
        },
        Resolver {
            operation: "GetItem",
            stated: Stated::FirstRule,
            request: |name| json!({"TableName": name, "Key": {"pk": {"S": "one"}}}),
        },
        Resolver {
            operation: "PutItem",
            stated: Stated::EveryRule,
            request: |name| json!({"TableName": name, "Item": {"pk": {"S": "one"}}}),
        },
        Resolver {
            operation: "DeleteItem",
            stated: Stated::EveryRule,
            request: |name| json!({"TableName": name, "Key": {"pk": {"S": "one"}}}),
        },
        Resolver {
            operation: "UpdateItem",
            stated: Stated::EveryRule,
            request: |name| {
                json!({"TableName": name, "Key": {"pk": {"S": "one"}},
                       "UpdateExpression": "SET v = :v",
                       "ExpressionAttributeValues": {":v": {"S": "x"}}})
            },
        },
    ]
}

/// One submitted name: the case, the name itself, the rules it breaks in the FORM's order
/// (the length bounds, then the characters) and the rules it breaks in the order the
/// every-rule report states them (the expression first).
struct Name {
    case: &'static str,
    name: &'static str,
    in_the_forms_order: Vec<&'static str>,
    expression_first: Vec<&'static str>,
}

fn names() -> Vec<Name> {
    vec![
        Name {
            case: "one rule: a name one character below the floor",
            name: "ab",
            in_the_forms_order: vec![BELOW_THE_FLOOR],
            expression_first: vec![BELOW_THE_FLOOR],
        },
        Name {
            case: "one rule: a character the expression excludes, at an admitted length",
            name: "bad name!",
            in_the_forms_order: vec![OUTSIDE_THE_PATTERN],
            expression_first: vec![OUTSIDE_THE_PATTERN],
        },
        Name {
            case: "both rules: below the floor, with the excluded character last",
            name: "a;",
            in_the_forms_order: vec![BELOW_THE_FLOOR, OUTSIDE_THE_PATTERN],
            expression_first: vec![OUTSIDE_THE_PATTERN, BELOW_THE_FLOOR],
        },
        Name {
            case: "both rules: below the floor, with the excluded character first",
            name: "!x",
            in_the_forms_order: vec![BELOW_THE_FLOOR, OUTSIDE_THE_PATTERN],
            expression_first: vec![OUTSIDE_THE_PATTERN, BELOW_THE_FLOOR],
        },
    ]
}

/// An emulator holding one ACTIVE table, so the control rows address a table that exists.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    router
}
/// RULE: the walks state the first rule of the form the name broke; every other resolver
/// states all of them, the expression's clause first.
#[tokio::test]
async fn how_many_of_the_forms_rules_a_refusal_states_follows_the_operation() {
    let router = seeded().await;

    for name in names() {
        for resolver in resolvers() {
            let case = format!("{} on {}", name.case, resolver.operation);
            let requirements = match resolver.stated {
                Stated::FirstRule => &name.in_the_forms_order[..1],
                Stated::EveryRule => &name.expression_first[..],
            };
            let clauses: Vec<String> = requirements
                .iter()
                .map(|requirement| clause(name.name, requirement))
                .collect();
            let expected = validation_envelope(&clauses);
            let (status, body) = call(&router, resolver.operation, (resolver.request)(name.name))
                .await;
            let stated = message(&body);
            assert_eq!(
                (status, error_code(&body).as_str(), stated.as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {case:?}: expected {expected:?}, got {status} with {stated:?}"
            );
        }
    }
}

/// The CONTROL: a name INSIDE the form breaks no rule of it, so no resolver states a
/// constraint about the table-naming member at all — which is what makes the rows above
/// answers about the form rather than about the request around them.
#[tokio::test]
async fn a_name_inside_the_form_earns_no_clause_from_any_resolver() {
    let router = seeded().await;

    for resolver in resolvers() {
        let case = format!("a name inside the form on {}", resolver.operation);
        let (status, body) = call(&router, resolver.operation, (resolver.request)(TABLE)).await;
        let stated = message(&body);
        assert!(
            !stated.contains("at 'tableName' failed to satisfy constraint"),
            "case {case:?}: a name inside the form breaks no rule of it, got {status} with \
             {stated:?}"
        );
    }
}
