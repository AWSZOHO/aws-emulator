// SPDX-License-Identifier: CC0-1.0

//! WHICH token a syntax error in an expression names when the parse stops at or beside a
//! bracketed LIST INDEX, and what the `near:` window around it quotes.
//!
//! THE RULE: a refusal counts a list index as the THREE tokens it is spelled from — the `[`,
//! the digits and the `]`, each a token of its own — so a parse that stops at an index names
//! the BRACKET the index opens with, and the window closes at the digits rather than past the
//! closing bracket. The window itself is the expression's OWN TEXT from the start of the token
//! before the stop to the end of the token after it, so its spacing is the request's. It is
//! the same lexical reading the refusals of a MALFORMED index already state (a negative index
//! is refused at the sign, quoting the bracket, the sign and the digit after it; an index
//! spelled as a word is refused by that word, quoting the brackets around it).
//!
//! THE SECOND RULE, about the same window: a document path STEP written after a CALL — `.name`
//! or `[i]` applied to what a function returned — is a parse stop at that step, because a step
//! is read only after a NAME and a call's result is no name. The refusal therefore quotes the
//! step rather than naming the function as one used where the grammar states none, which is
//! what a call standing where a CONDITION belongs earns.
//!
//! The rows differ along what the rules generalise over: WHERE the index sits relative to the
//! stop (at it, and one token after it), WHICH member carries the expression (a filter and a
//! projection, which are parsed by the same grammar with their own member named in the
//! sentence), the step that follows the call (`.name` and `[i]`), and the text around the stop
//! (a bare name, an alias, and a closing parenthesis) — because the window is read off the
//! tokens either way. The controls are the legal forms of the same text: an index after a
//! NAME, which every one of these members reads.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table every row scans: one partition key, which is all a refusal about an expression
/// needs.
const TABLE: &str = "ExpressionTokenWindows";

/// The sentence a parse stop states, over the token it stopped at and the text around it.
fn syntax_error(member: &str, token: &str, near: &str) -> String {
    format!("Invalid {member}: Syntax error; token: \"{token}\", near: \"{near}\"")
}

/// An emulator holding that table, ACTIVE, with one item in it.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "the expression-window table", TABLE).await;
    ok(
        &router,
        "PutItem",
        json!({
            "TableName": TABLE,
            "Item": {"pk": {"S": "one"}, "doc": {"M": {"deep": {"S": "x"}}},
                     "xs": {"L": [{"S": "x"}, {"S": "second"}]}},
        }),
    )
    .await;
    router
}

/// The name substitutions `expression` USES, and no other — a substitution an expression
/// never reads is a refusal of its own, and so is a table stated EMPTY, so an expression
/// that aliases nothing states no table at all.
fn names_used_by(expression: &str) -> Option<Value> {
    let declared = [("#a", "doc"), ("#x", "xs")];
    let used: serde_json::Map<String, Value> = declared
        .into_iter()
        .filter(|(alias, _)| expression.contains(alias))
        .map(|(alias, name)| (alias.to_string(), json!(name)))
        .collect();
    (!used.is_empty()).then(|| Value::Object(used))
}

/// A `Scan` whose `FilterExpression` is `expression`, with the one placeholder the rows use
/// defined so a refusal is about the expression's text.
fn filtered(expression: &str) -> Value {
    let mut request = json!({"TableName": TABLE, "FilterExpression": expression,
                             "ExpressionAttributeValues": {":v": {"S": "x"}}});
    if let Some(names) = names_used_by(expression) {
        request["ExpressionAttributeNames"] = names;
    }
    request
}

/// A `Scan` whose `ProjectionExpression` is `expression`, with the same name substitutions.
fn projected(expression: &str) -> Value {
    let mut request = json!({"TableName": TABLE, "ProjectionExpression": expression});
    if let Some(names) = names_used_by(expression) {
        request["ExpressionAttributeNames"] = names;
    }
    request
}

#[tokio::test]
async fn a_parse_that_stops_at_a_list_index_names_the_bracket_it_opens_with() {
    let router = seeded().await;

    // (case, the expression, the token the refusal names, the window it quotes). A `.`
    // followed by an index names no attribute, so the parse stops at the index — and the
    // index is three tokens, so what is named is its opening bracket and the window closes at
    // the digits.
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "an index where a path step's NAME belongs",
            "doc.[0] = :v",
            "[",
            ".[0",
        ),
        (
            "the same step behind an alias",
            "#a.[12] = :v",
            "[",
            ".[12",
        ),
        (
            "an index applied to what a call returned",
            "size(doc)[0] = :v",
            "[",
            ")[0",
        ),
        (
            "a NAMED step applied to what a call returned",
            "size(doc).b = :v",
            ".",
            ").b",
        ),
    ];

    for (case, expression, token, near) in rows {
        let expected = syntax_error("FilterExpression", token, near);
        let (status, body) = call(&router, "Scan", filtered(expression)).await;
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?} ({expression}): expected {expected:?}, got {status} with {body}"
        );
    }

    // The same window, stated by the other member the grammar reads: the sentence names the
    // member it travelled in and the token and window are the expression's own.
    for (case, expression, token, near) in [
        (
            "an index where a path step's name belongs, in a projection",
            "doc.[0]",
            "[",
            ".[0",
        ),
        (
            "the same step behind an alias, in a projection",
            "#x.[3]",
            "[",
            ".[3",
        ),
    ] {
        let expected = syntax_error("ProjectionExpression", token, near);
        let (status, body) = call(&router, "Scan", projected(expression)).await;
        assert_eq!(
            (status, error_code(&body).as_str(), message(&body).as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {case:?} ({expression}): expected {expected:?}, got {status} with {body}"
        );
    }
}

#[tokio::test]
async fn an_index_after_a_name_is_read_as_the_path_step_it_is() {
    let router = seeded().await;

    // The CONTROLS: the same brackets and digits where the grammar DOES read them — directly
    // after a name, written out and behind an alias — so the refusals above are about the
    // position of the index and not about indexes at all.
    for (case, request) in [
        (
            "an index after a written-out name, in a filter",
            filtered("xs[0] = :v"),
        ),
        (
            "an index after an alias, in a filter",
            filtered("#x[0] = :v"),
        ),
        (
            "an index after a name, in a projection",
            projected("pk, xs[0]"),
        ),
        (
            "a named step after a name, in a projection",
            projected("pk, doc.deep"),
        ),
    ] {
        let answered = ok(&router, "Scan", request).await;
        assert_eq!(
            answered["ScannedCount"],
            json!(1),
            "case {case:?}: expected the scan to be served, got {answered}"
        );
    }
}
