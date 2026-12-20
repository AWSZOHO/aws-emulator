// SPDX-License-Identifier: CC0-1.0

//! What a PartiQL `UPDATE` whose `SET` clause joins its assignments with COMMAS is answered
//! with, driven end to end over every surface that runs a statement.
//!
//! RULE under test: a `SET` clause states a comma-separated LIST of assignments, as the SQL
//! this dialect takes its update grammar from does (`SET a = 1, b = 2`), and every assignment
//! in the list is applied, each value stored with its own attribute type; a statement states a
//! further action by writing a clause keyword again as well (`SET x = 1 SET y = 2`). A
//! `REMOVE` clause states ONE path. A comma that joins no further assignment — one followed by
//! the predicate, by a clause keyword, by another comma or by the end of the text, and the
//! comma a `REMOVE` clause carries — is a token past an expression the grammar reads no
//! further, and the WHOLE statement is refused 400 `ValidationException` with AWS's fixed
//! sentence for that position; because the refusal is of the whole statement, NO part of it is
//! applied and the item keeps every attribute it had.
//!
//! The commas the grammar states inside a VALUE are untouched by either half: a list, map or
//! bag literal, a function's argument list, a projection list and an `INSERT`'s tuple each
//! carry commas that are part of the value or clause they stand in.
//!
//! The rows differ along what the rule generalises over: how many assignments the list joins,
//! what their right-hand sides are (a scalar of each type, a list, a map and a bag literal, a
//! call, arithmetic), which document an assignment names (an attribute, a member of a map),
//! what stands after the list (a repeated clause keyword, a removal, the predicate, the end of
//! the text), the order the statement states its source in, how the keywords are spelled, and
//! which surface runs it (`ExecuteStatement`, `BatchExecuteStatement`, `ExecuteTransaction`).
//!
//! The text the grammar reads as a further ACTION rather than as a further assignment is the
//! boundary of this rule, and `tests/all/partiql_update_action_clauses.rs` pins it.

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

/// The seeded item with each `(attribute, value)` written into it, and each attribute whose
/// value is `Null` taken away — the item a served statement must leave behind.
fn item_after(changes: &[(&str, Value)]) -> Value {
    let mut expected = seeded_item();
    for (attribute, value) in changes {
        match value {
            Value::Null => {
                expected.as_object_mut().expect("the item is an object").remove(*attribute);
            }
            value => expected[*attribute] = value.clone(),
        }
    }
    expected
}

/// Every set the item holds in one order, so one comparison answers for the whole item.
fn with_sorted_sets(item: &Value) -> Value {
    match item.as_object() {
        Some(entries) => Value::Object(
            entries
                .iter()
                .map(|(name, value)| (name.clone(), sorted_members(value)))
                .collect(),
        ),
        None => item.clone(),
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

/// One statement form the comma rule is driven over: the case, the statement, and the changes
/// the store must hold after it.
struct Served {
    case: &'static str,
    statement: String,
    changes: Vec<(&'static str, Value)>,
}

/// The statements whose `SET` clause joins its assignments with commas, each with what the
/// list leaves in the store.
fn served_rows() -> Vec<Served> {
    vec![
        Served {
            case: "two assignments joined by a comma",
            statement: format!("UPDATE \"{TABLE}\" SET x = 1, y = 2 WHERE pk = '{KEY}'"),
            changes: vec![("x", json!({"N": "1"})), ("y", json!({"N": "2"}))],
        },
        Served {
            case: "three assignments of three scalar types",
            statement: format!(
                "UPDATE \"{TABLE}\" SET x = 'one', y = 2, z = true WHERE pk = '{KEY}'"
            ),
            changes: vec![
                ("x", json!({"S": "one"})),
                ("y", json!({"N": "2"})),
                ("z", json!({"BOOL": true})),
            ],
        },
        Served {
            case: "a comma list of every value form the grammar reads",
            statement: format!(
                "UPDATE \"{TABLE}\" SET mixedlist = [1, 'a', true], mixedmap = {{'a':1,'b':'x'}}, \
                 fresh = <<'p', 'q'>>, l = list_append(l, [3]), x = a + 1 WHERE pk = '{KEY}'"
            ),
            changes: vec![
                (
                    "mixedlist",
                    json!({"L": [{"N": "1"}, {"S": "a"}, {"BOOL": true}]}),
                ),
                ("mixedmap", json!({"M": {"a": {"N": "1"}, "b": {"S": "x"}}})),
                ("fresh", json!({"SS": ["p", "q"]})),
                ("l", json!({"L": [{"N": "1"}, {"N": "3"}]})),
                ("x", json!({"N": "2"})),
            ],
        },
        Served {
            case: "a comma joining an assignment naming a map member to one naming an attribute",
            statement: format!("UPDATE \"{TABLE}\" SET m.deep = 'in', x = 1 WHERE pk = '{KEY}'"),
            changes: vec![
                ("m", json!({"M": {"keep": {"N": "7"}, "deep": {"S": "in"}}})),
                ("x", json!({"N": "1"})),
            ],
        },
        Served {
            case: "a comma list beside a clause keyword stating a further assignment",
            statement: format!(
                "UPDATE \"{TABLE}\" SET x = 1, y = 2 SET z = 3 WHERE pk = '{KEY}'"
            ),
            changes: vec![
                ("x", json!({"N": "1"})),
                ("y", json!({"N": "2"})),
                ("z", json!({"N": "3"})),
            ],
        },
        Served {
            case: "a comma list beside a removal",
            statement: format!(
                "UPDATE \"{TABLE}\" SET x = 1, y = 2 REMOVE note WHERE pk = '{KEY}'"
            ),
            changes: vec![
                ("x", json!({"N": "1"})),
                ("y", json!({"N": "2"})),
                ("note", Value::Null),
            ],
        },
        Served {
            case: "the source stated first, with a comma list",
            statement: format!("FROM \"{TABLE}\" WHERE pk = '{KEY}' SET x = 1, y = 2"),
            changes: vec![("x", json!({"N": "1"})), ("y", json!({"N": "2"}))],
        },
        Served {
            case: "keywords in lower case, with a comma list",
            statement: format!("update \"{TABLE}\" set x = 1, y = 2 where pk = '{KEY}'"),
            changes: vec![("x", json!({"N": "1"})), ("y", json!({"N": "2"}))],
        },
    ]
}

/// The statements whose comma joins no further assignment: what stands after it opens the next
/// clause, the predicate or nothing at all, and a `REMOVE` clause states one path.
fn refused_rows() -> Vec<(&'static str, String)> {
    vec![
        (
            "a comma followed by the predicate's keyword",
            format!("UPDATE \"{TABLE}\" SET x = 1, WHERE pk = '{KEY}'"),
        ),
        (
            "a comma followed by the clause keyword again",
            format!("UPDATE \"{TABLE}\" SET x = 1, SET y = 2 WHERE pk = '{KEY}'"),
        ),
        (
            "a comma followed by the other clause's keyword",
            format!("UPDATE \"{TABLE}\" SET x = 1, REMOVE b WHERE pk = '{KEY}'"),
        ),
        (
            "a doubled comma",
            format!("UPDATE \"{TABLE}\" SET x = 1,, y = 2 WHERE pk = '{KEY}'"),
        ),
        (
            "a comma the text runs out after",
            format!("UPDATE \"{TABLE}\" SET x = 1,"),
        ),
        (
            "two removals joined by a comma",
            format!("UPDATE \"{TABLE}\" REMOVE a, note WHERE pk = '{KEY}'"),
        ),
        (
            "a removal's comma the text runs out after",
            format!("UPDATE \"{TABLE}\" REMOVE a,"),
        ),
        (
            "an assignment list followed by a removal list",
            format!("UPDATE \"{TABLE}\" SET x = 1, y = 2 REMOVE a, note WHERE pk = '{KEY}'"),
        ),
    ]
}

#[tokio::test]
async fn a_comma_list_of_assignments_is_served_and_every_one_of_them_applied() {
    let router = seeded().await;

    for row in served_rows() {
        reseed(&router).await;
        let (status, answered) = on_surface(&router, "ExecuteStatement", &row.statement).await;
        assert_eq!(
            status, 200,
            "case {:?} ({:?}): expected HTTP 200, got {status} with {answered}",
            row.case, row.statement
        );
        let held = stored(&router).await;
        let expected = item_after(&row.changes);
        assert_eq!(
            with_sorted_sets(&held),
            with_sorted_sets(&expected),
            "case {:?} ({:?}): expected the item {expected}, got {held}",
            row.case,
            row.statement
        );
    }
}

#[tokio::test]
async fn a_comma_that_joins_no_further_assignment_refuses_the_whole_statement() {
    let router = seeded().await;

    for (case, statement) in refused_rows() {
        reseed(&router).await;
        let (status, answered) = on_surface(&router, "ExecuteStatement", &statement).await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?} ({statement:?}): expected 400 ValidationException, got {status} with \
             {answered}"
        );
        assert_eq!(
            message(&answered),
            UNEXPECTED_TOKEN,
            "case {case:?} ({statement:?}): expected {UNEXPECTED_TOKEN:?}, got {answered}"
        );
        let held = stored(&router).await;
        assert_eq!(
            held,
            seeded_item(),
            "case {case:?} ({statement:?}): a refused statement applies nothing, got {held}"
        );
    }
}

#[tokio::test]
async fn the_same_comma_list_is_read_the_same_way_on_every_surface() {
    let router = seeded().await;

    // A list the grammar reads is served on every surface, and every assignment in it is
    // applied whichever surface ran it.
    for surface in [
        "ExecuteStatement",
        "BatchExecuteStatement",
        "ExecuteTransaction",
    ] {
        reseed(&router).await;
        let statement = format!("UPDATE \"{TABLE}\" SET x = 1, y = 2 WHERE pk = '{KEY}'");
        let (status, answered) = on_surface(&router, surface, &statement).await;
        assert_eq!(
            status, 200,
            "case {surface:?} running a comma list: expected HTTP 200, got {status} with \
             {answered}"
        );
        let expected = item_after(&[("x", json!({"N": "1"})), ("y", json!({"N": "2"}))]);
        let held = stored(&router).await;
        assert_eq!(
            held, expected,
            "case {surface:?} running a comma list: expected the item {expected}, got {held}"
        );
    }

    // A comma that joins no assignment is the same defect on every surface: a batch answers
    // 200 and reports it in the slot that carried it; a transaction is refused as a WHOLE,
    // naming the slot the statement stood in. Neither applies any part of it.
    let statement =
        format!("UPDATE \"{TABLE}\" SET x = 1, y = 2 REMOVE a, note WHERE pk = '{KEY}'");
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

    // Two attributes the item was NOT created with, added by ONE comma list — so a read
    // reports them before the refused statements name the item at all.
    ok(
        &router,
        "ExecuteStatement",
        json!({"Statement": format!(
            "UPDATE \"{TABLE}\" SET grown = 'one', also = 'two' WHERE pk = '{KEY}'"
        )}),
    )
    .await;
    let mut whole = seeded_item();
    whole["grown"] = json!({"S": "one"});
    whole["also"] = json!({"S": "two"});
    assert_eq!(
        stored(&router).await,
        whole,
        "case the accepted comma list: both its assignments are stored and readable"
    );

    // Each statement below would take one of those attributes away, or overwrite it, if any
    // part of it ran; every one of them carries a comma that joins no further assignment, so
    // every one is refused and the item is whole after each.
    for (case, statement) in [
        (
            "a removal list naming both of them",
            format!("UPDATE \"{TABLE}\" REMOVE grown, also WHERE pk = '{KEY}'"),
        ),
        (
            "an assignment list whose comma states no further assignment",
            format!("UPDATE \"{TABLE}\" SET grown = 'x', WHERE pk = '{KEY}'"),
        ),
        (
            "a removal list past a complete assignment list",
            format!(
                "UPDATE \"{TABLE}\" SET note = 'n', b = 3 REMOVE grown, also WHERE pk = '{KEY}'"
            ),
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
