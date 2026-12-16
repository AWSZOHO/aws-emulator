// SPDX-License-Identifier: CC0-1.0

//! What a PartiQL `UPDATE` whose action clause states a COMMA where SQL would join a second
//! action is answered with, driven end to end over every surface that runs a statement.
//!
//! RULE under test: one action clause of this dialect states ONE action — a `SET` one
//! assignment, a `REMOVE` one path — and a statement states a further action by writing the
//! clause keyword again (`SET x = 1 SET y = 2`, `REMOVE a REMOVE b`). A statement carrying on
//! past a complete action with anything but a clause keyword, the predicate or the `RETURNING`
//! clause — a comma, as SQL joins its assignments — is a token past an expression the grammar
//! reads no further, and the WHOLE statement is refused 400 `ValidationException` with AWS's
//! fixed sentence for that position. Because the refusal is of the whole statement, NO part of
//! it is applied: the item the statement named keeps every attribute it had, the attributes it
//! was created with and the attributes an earlier accepted statement gave it alike, and a
//! later read reports all of them.
//!
//! The commas the grammar states inside a VALUE are untouched by that: a list, map or bag
//! literal, a function's argument list, a projection list and an `INSERT`'s tuple each carry
//! commas that are part of the value or clause they stand in, and a statement carrying one is
//! served.
//!
//! The rows differ along what the rule generalises over: which clause the comma stands in
//! (`SET`, `REMOVE`, and one of each in the same statement), what stands after the comma (a
//! further action, the predicate's keyword, the clause keyword again, the end of the text),
//! what the assignments' right-hand sides are (a scalar, a list, a map and a bag literal, a
//! call, arithmetic), which document an action names, the order the statement states its
//! source in, how the keywords are spelled, and which surface runs it (`ExecuteStatement`,
//! `BatchExecuteStatement`, `ExecuteTransaction`).
//!
//! The text the grammar DOES read as a further action is the boundary of this rule, and
//! `tests/all/partiql_update_action_clauses.rs` pins it.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table every statement addresses, keyed by one string attribute.
const TABLE: &str = "commalists";

/// The key of the item the statements address.
const KEY: &str = "p1";

/// AWS's sentence for a token past a complete expression: the fixed statement-defect preamble
/// plus the parser's fixed phrase for that position.
const UNEXPECTED_TOKEN: &str =
    "Statement wasn't well formed, can't be processed: Unexpected token after expression";

/// The same sentence as one slot of a transaction states it, naming the slot the statement
/// stood in.
fn in_transaction_slot(index: usize) -> String {
    format!("Validation failed in TransactStatements[{index}]: {UNEXPECTED_TOKEN}")
}

/// The item the fixture seeds: the attributes a removal would take away, the numbers the
/// arithmetic reads, and a list a call appends to.
fn seeded_item() -> Value {
    json!({
        "pk": {"S": KEY},
        "a": {"N": "1"},
        "b": {"N": "2"},
        "note": {"S": "kept"},
        "l": {"L": [{"N": "1"}]},
        "m": {"M": {"keep": {"N": "7"}}},
    })
}

/// An emulator holding that table, with the fixture item stored. The table is waited for by
/// POLLING the reader for the status the clock owes it.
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
    describe_when_active(&router, "seed the comma-list table", TABLE).await;
    reseed(&router).await;
    router
}

/// Put the fixture item back as it was seeded, so each row starts from one state.
async fn reseed(router: &MultiServiceRouter) {
    ok(
        router,
        "PutItem",
        json!({"TableName": TABLE, "Item": seeded_item()}),
    )
    .await;
}

/// The item stored under [`KEY`].
async fn stored(router: &MultiServiceRouter) -> Value {
    ok(
        router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": KEY}}, "ConsistentRead": true}),
    )
    .await["Item"]
        .clone()
}

/// A set's members in one order, so a stored `SS` can be compared whatever order the store
/// reports it in.
fn sorted_members(value: &Value) -> Value {
    match value.get("SS").and_then(Value::as_array) {
        Some(members) => {
            let mut sorted: Vec<Value> = members.clone();
            sorted.sort_by_key(ToString::to_string);
            json!({"SS": sorted})
        }
        None => value.clone(),
    }
}

/// Run `statement` on one surface, and answer the HTTP status and body it came back with.
async fn on_surface(router: &MultiServiceRouter, surface: &str, statement: &str) -> (u16, Value) {
    let request = match surface {
        "ExecuteStatement" => json!({"Statement": statement}),
        "BatchExecuteStatement" => json!({"Statements": [{"Statement": statement}]}),
        "ExecuteTransaction" => json!({"TransactStatements": [{"Statement": statement}]}),
        other => panic!("no surface named {other}"),
    };
    call(router, surface, request).await
}

/// One statement form the comma rule is driven over: the case and the statement.
struct Row {
    case: &'static str,
    statement: String,
}

/// The statements whose action clause carries a comma where a further action would stand.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "two assignments joined by a comma",
            statement: format!("UPDATE \"{TABLE}\" SET x = 1, y = 2 WHERE pk = '{KEY}'"),
        },
        Row {
            case: "three assignments joined by commas",
            statement: format!(
                "UPDATE \"{TABLE}\" SET x = 'one', y = 2, z = true WHERE pk = '{KEY}'"
            ),
        },
        Row {
            case: "a comma list of every value form the grammar reads",
            statement: format!(
                "UPDATE \"{TABLE}\" SET mixedlist = [1, 'a', true], mixedmap = {{'a':1,'b':'x'}}, \
                 fresh = <<'p', 'q'>>, l = list_append(l, [3]), x = a + 1 WHERE pk = '{KEY}'"
            ),
        },
        Row {
            case: "two removals joined by a comma",
            statement: format!("UPDATE \"{TABLE}\" REMOVE a, note WHERE pk = '{KEY}'"),
        },
        Row {
            case: "a comma joining an assignment naming a map member to one naming an attribute",
            statement: format!("UPDATE \"{TABLE}\" SET m.deep = 'in', x = 1 WHERE pk = '{KEY}'"),
        },
        Row {
            case: "a comma in each of two clauses",
            statement: format!(
                "UPDATE \"{TABLE}\" SET x = 1, y = 2 REMOVE a, note WHERE pk = '{KEY}'"
            ),
        },
        Row {
            case: "a comma beside a repeated clause keyword",
            statement: format!(
                "UPDATE \"{TABLE}\" SET x = 1, y = 2 SET z = 3 WHERE pk = '{KEY}'"
            ),
        },
        Row {
            case: "the source stated first, with a comma",
            statement: format!("FROM \"{TABLE}\" WHERE pk = '{KEY}' SET x = 1, y = 2"),
        },
        Row {
            case: "keywords in lower case, with a comma",
            statement: format!("update \"{TABLE}\" set x = 1, y = 2 where pk = '{KEY}'"),
        },
        Row {
            case: "a comma followed by the predicate's keyword",
            statement: format!("UPDATE \"{TABLE}\" SET x = 1, WHERE pk = '{KEY}'"),
        },
        Row {
            case: "a comma followed by the clause keyword again",
            statement: format!("UPDATE \"{TABLE}\" SET x = 1, SET y = 2 WHERE pk = '{KEY}'"),
        },
        Row {
            case: "a comma the text runs out after",
            statement: format!("UPDATE \"{TABLE}\" REMOVE a,"),
        },
    ]
}

#[tokio::test]
async fn a_comma_where_a_further_action_would_stand_refuses_the_whole_statement() {
    let router = seeded().await;

    for row in rows() {
        reseed(&router).await;
        let (status, answered) = on_surface(&router, "ExecuteStatement", &row.statement).await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {:?} ({:?}): expected 400 ValidationException, got {status} with {answered}",
            row.case,
            row.statement
        );
        assert_eq!(
            message(&answered),
            UNEXPECTED_TOKEN,
            "case {:?} ({:?}): expected {UNEXPECTED_TOKEN:?}, got {answered}",
            row.case,
            row.statement
        );
        let held = stored(&router).await;
        assert_eq!(
            held,
            seeded_item(),
            "case {:?} ({:?}): a refused statement applies nothing, got {held}",
            row.case,
            row.statement
        );
    }
}

#[tokio::test]
async fn the_same_comma_is_the_same_defect_on_every_surface() {
    let router = seeded().await;
    let statement =
        format!("UPDATE \"{TABLE}\" SET x = 1, y = 2 REMOVE a, note WHERE pk = '{KEY}'");

    // A batch answers 200 and reports the defect in the slot that carried it; a transaction is
    // refused as a WHOLE, naming the slot the statement stood in. Neither applies any part of
    // it.
    reseed(&router).await;
    let (status, answered) = on_surface(&router, "BatchExecuteStatement", &statement).await;
    assert_eq!(
        (status, answered["Responses"][0]["Error"]["Code"].clone()),
        (200, json!("ValidationError")),
        "case the batch slot carrying the comma: expected the per-slot validation code, got \
         {status} with {answered}"
    );
    assert_eq!(
        answered["Responses"][0]["Error"]["Message"],
        json!(UNEXPECTED_TOKEN),
        "case the batch slot carrying the comma: expected {UNEXPECTED_TOKEN:?}, got {answered}"
    );
    assert_eq!(
        stored(&router).await,
        seeded_item(),
        "case the batch slot carrying the comma: nothing of it is applied"
    );

    reseed(&router).await;
    let (status, answered) = on_surface(&router, "ExecuteTransaction", &statement).await;
    assert_eq!(
        (status, message(&answered)),
        (400, in_transaction_slot(0)),
        "case the transaction slot carrying the comma: expected the slot-prefixed sentence, got \
         {status} with {answered}"
    );
    assert_eq!(
        stored(&router).await,
        seeded_item(),
        "case the transaction slot carrying the comma: nothing of it is applied"
    );
}

#[tokio::test]
async fn an_item_a_refused_statement_named_keeps_the_attributes_an_accepted_one_added() {
    let router = seeded().await;

    // Two attributes the item was NOT created with, added by a statement that states each of
    // its actions under its own clause keyword — so a read reports them before the refused
    // statement names the item at all.
    ok(
        &router,
        "ExecuteStatement",
        json!({"Statement": format!(
            "UPDATE \"{TABLE}\" SET grown = 'one' SET also = 'two' WHERE pk = '{KEY}'"
        )}),
    )
    .await;
    let mut whole = seeded_item();
    whole["grown"] = json!({"S": "one"});
    whole["also"] = json!({"S": "two"});
    assert_eq!(
        stored(&router).await,
        whole,
        "case the accepted statement: both its actions are stored and readable"
    );

    // Each statement below would take one of those attributes away, or overwrite it, if any
    // part of it ran; every one of them is refused for the comma it carries, and the item is
    // whole after each.
    for (case, statement) in [
        (
            "a removal list naming both of them",
            format!("UPDATE \"{TABLE}\" REMOVE grown, also WHERE pk = '{KEY}'"),
        ),
        (
            "an assignment list overwriting both of them",
            format!("UPDATE \"{TABLE}\" SET grown = 'x', also = 'y' WHERE pk = '{KEY}'"),
        ),
        (
            "a removal list past a complete assignment",
            format!("UPDATE \"{TABLE}\" SET note = 'n' REMOVE grown, also WHERE pk = '{KEY}'"),
        ),
    ] {
        let (status, answered) = on_surface(&router, "ExecuteStatement", &statement).await;
        assert_eq!(
            (status, message(&answered)),
            (400, UNEXPECTED_TOKEN.to_string()),
            "case {case:?} ({statement:?}): expected {UNEXPECTED_TOKEN:?}, got {status} with \
             {answered}"
        );
        assert_eq!(
            stored(&router).await,
            whole,
            "case {case:?} ({statement:?}): the refused statement took nothing away"
        );
    }
}

#[tokio::test]
async fn the_commas_a_value_or_another_clause_states_are_still_read() {
    let router = seeded().await;

    // A list, a map and a bag literal, a function's argument list and arithmetic, each in its
    // own clause: every comma here belongs to the value it stands in, so the statement is
    // served and every action is applied.
    reseed(&router).await;
    let statement = format!(
        "UPDATE \"{TABLE}\" SET mixedlist = [1, 'a', true] SET mixedmap = {{'a':1,'b':'x'}} \
         SET fresh = <<'p', 'q'>> SET l = list_append(l, [3]) SET x = a + 1 WHERE pk = '{KEY}'"
    );
    let (status, answered) = on_surface(&router, "ExecuteStatement", &statement).await;
    assert_eq!(
        status, 200,
        "case the values' own commas: expected HTTP 200, got {status} with {answered}"
    );
    let held = stored(&router).await;
    for (attribute, expected) in [
        (
            "mixedlist",
            json!({"L": [{"N": "1"}, {"S": "a"}, {"BOOL": true}]}),
        ),
        ("mixedmap", json!({"M": {"a": {"N": "1"}, "b": {"S": "x"}}})),
        ("fresh", json!({"SS": ["p", "q"]})),
        ("l", json!({"L": [{"N": "1"}, {"N": "3"}]})),
        ("x", json!({"N": "2"})),
    ] {
        let actual = match held.get(attribute) {
            Some(value) => sorted_members(value),
            None => Value::Null,
        };
        assert_eq!(
            actual, expected,
            "case the values' own commas: expected {attribute} {expected:?}, got {held}"
        );
    }

    // A projection list and an `INSERT`'s tuple state commas of their own too.
    let projected = ok(
        &router,
        "ExecuteStatement",
        json!({"Statement": format!("SELECT pk, b FROM \"{TABLE}\" WHERE pk = '{KEY}'")}),
    )
    .await;
    assert_eq!(
        projected["Items"][0],
        json!({"pk": {"S": KEY}, "b": {"N": "2"}}),
        "case a projection list: expected the attributes it named, got {projected}"
    );
    ok(
        &router,
        "ExecuteStatement",
        json!({"Statement":
            format!("INSERT INTO \"{TABLE}\" VALUE {{'pk': 'fresh', 'a': 1, 'b': 2}}")}),
    )
    .await;
    let inserted = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "fresh"}}, "ConsistentRead": true}),
    )
    .await;
    assert_eq!(
        inserted["Item"],
        json!({"pk": {"S": "fresh"}, "a": {"N": "1"}, "b": {"N": "2"}}),
        "case an INSERT tuple: expected every entry it listed, got {inserted}"
    );
}
