// SPDX-License-Identifier: CC0-1.0

//! What a PartiQL `UPDATE` that names attributes the stored item does NOT carry leaves
//! behind, read back through `GetItem`.
//!
//! RULE under test: an assignment of an accepted statement names a document of the addressed
//! item whether or not that document exists — an attribute the item does not carry is ADDED
//! by it — and the item the statement leaves is COMMITTED before the statement is
//! acknowledged, so a later strongly consistent read reports every attribute the item was
//! created with AND every attribute the statement set. A statement is acknowledged only if its
//! effect is stored: there is no answer that reports success and leaves the item as it stood.
//!
//! The rows differ along what the rule generalises over: how many attributes the statement
//! adds, the DATATYPE each one carries (a string, a number, a boolean, a string set, a list, a
//! map and a null), whether the statement also changes an attribute the item already had,
//! whether it names a member of a map the item carries, and which surface runs it
//! (`ExecuteStatement`, `BatchExecuteStatement`, `ExecuteTransaction`).
//!
//! The text a statement may state its actions in is pinned by
//! `tests/all/partiql_update_action_clauses.rs`; what is pinned HERE is the STATE an accepted
//! one leaves.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, emulator, ok};
use crate::table_items::create_active_table;

/// The table every statement addresses, keyed by one string attribute.
const TABLE: &str = "addedattributes";

/// The key of the item the statements address.
const KEY: &str = "PROD-015";

/// The item the fixture seeds: the attributes it is CREATED with, which every read afterwards
/// must still report.
fn seeded_item() -> Value {
    json!({
        "id": {"S": KEY},
        "name": {"S": "production-server"},
        "environment": {"S": "production"},
        "created_by": {"S": "terraform"},
        "doc": {"M": {"keep": {"N": "7"}}},
    })
}

/// An emulator holding that table, with the fixture item stored.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("id", "HASH", "S")]).await;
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

/// The item stored under [`KEY`], read strongly consistently.
async fn stored(router: &MultiServiceRouter) -> Value {
    ok(
        router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"id": {"S": KEY}}, "ConsistentRead": true}),
    )
    .await["Item"]
        .clone()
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

/// One row: the case, the statement, and the `(attribute, value)` pairs the item must carry
/// afterwards BESIDE everything it was created with.
struct Row {
    case: &'static str,
    statement: String,
    added: Vec<(&'static str, Value)>,
}

/// The statements the rule is driven over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one attribute the item does not carry",
            statement: format!(
                "UPDATE \"{TABLE}\" SET ec2_instance_id = 'i-0a1b' WHERE id = '{KEY}'"
            ),
            added: vec![("ec2_instance_id", json!({"S": "i-0a1b"}))],
        },
        Row {
            case: "two attributes the item does not carry, one clause each",
            statement: format!(
                "UPDATE \"{TABLE}\" SET ec2_instance_id = 'i-0a1b' SET ec2_instance_type = \
                 't3.micro' WHERE id = '{KEY}'"
            ),
            added: vec![
                ("ec2_instance_id", json!({"S": "i-0a1b"})),
                ("ec2_instance_type", json!({"S": "t3.micro"})),
            ],
        },
        Row {
            case: "added attributes of several datatypes",
            statement: format!(
                "UPDATE \"{TABLE}\" SET tally = 7 SET flag = true SET tags = <<'a', 'b'>> \
                 SET listed = [1, 'a'] SET nested = {{'in': 'deep'}} WHERE id = '{KEY}'"
            ),
            added: vec![
                ("tally", json!({"N": "7"})),
                ("flag", json!({"BOOL": true})),
                ("tags", json!({"SS": ["a", "b"]})),
                ("listed", json!({"L": [{"N": "1"}, {"S": "a"}]})),
                ("nested", json!({"M": {"in": {"S": "deep"}}})),
            ],
        },
        Row {
            case: "an attribute the item carries changed beside one it does not",
            statement: format!(
                "UPDATE \"{TABLE}\" SET environment = 'staging' SET ec2_instance_id = 'i-0a1b' \
                 WHERE id = '{KEY}'"
            ),
            added: vec![
                ("environment", json!({"S": "staging"})),
                ("ec2_instance_id", json!({"S": "i-0a1b"})),
            ],
        },
        Row {
            case: "a member a map the item carries does not have",
            statement: format!("UPDATE \"{TABLE}\" SET doc.added = 'in' WHERE id = '{KEY}'"),
            added: vec![(
                "doc",
                json!({"M": {"keep": {"N": "7"}, "added": {"S": "in"}}}),
            )],
        },
    ]
}

#[tokio::test]
async fn an_accepted_update_adds_the_attributes_it_names_and_a_read_reports_them() {
    let router = seeded().await;

    for row in rows() {
        reseed(&router).await;
        let (status, answered) = on_surface(&router, "ExecuteStatement", &row.statement).await;
        assert_eq!(
            status,
            200,
            "case {:?} ({:?}): expected HTTP 200, got {status} with {answered}",
            row.case,
            row.statement
        );
        let held = stored(&router).await;
        // Every attribute the statement set is there...
        for (attribute, expected) in &row.added {
            let actual = match held.get(*attribute) {
                Some(value) => sorted_members(value),
                None => Value::Null,
            };
            assert_eq!(
                &actual,
                expected,
                "case {:?} ({:?}): expected {attribute} {expected:?}, got {held}",
                row.case,
                row.statement
            );
        }
        // ...and so is every attribute the item was created with that the statement did not
        // name, so an added attribute never costs the item one it had.
        let untouched = seeded_item();
        for (attribute, expected) in untouched.as_object().expect("the seeded item") {
            if row.added.iter().any(|(named, _)| named == attribute) {
                continue;
            }
            assert_eq!(
                held.get(attribute),
                Some(expected),
                "case {:?} ({:?}): expected {attribute} to survive as {expected:?}, got {held}",
                row.case,
                row.statement
            );
        }
    }
}

#[tokio::test]
async fn the_same_statement_leaves_the_same_item_on_every_surface() {
    let router = seeded().await;
    let statement = format!(
        "UPDATE \"{TABLE}\" SET ec2_instance_id = 'i-0a1b' SET ec2_instance_type = 't3.micro' \
         WHERE id = '{KEY}'"
    );

    for surface in [
        "ExecuteStatement",
        "BatchExecuteStatement",
        "ExecuteTransaction",
    ] {
        reseed(&router).await;
        let (status, answered) = on_surface(&router, surface, &statement).await;
        assert_eq!(
            status, 200,
            "case {surface} running {statement:?}: expected HTTP 200, got {status} with \
             {answered}"
        );
        let mut expected = seeded_item();
        expected["ec2_instance_id"] = json!({"S": "i-0a1b"});
        expected["ec2_instance_type"] = json!({"S": "t3.micro"});
        assert_eq!(
            stored(&router).await,
            expected,
            "case {surface} running {statement:?}: expected every added attribute stored"
        );
    }
}
