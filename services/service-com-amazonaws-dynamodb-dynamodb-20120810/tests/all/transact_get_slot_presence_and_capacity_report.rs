// SPDX-License-Identifier: CC0-1.0

//! That WHICH slots of a `TransactGetItems` answer carry their `Item` member is decided by the
//! gets alone, whatever else the same answer reports — driven end to end over the wire.
//!
//! RULE under test: each `ItemResponse` of `Responses` carries its one optional `Item` member
//! (`smithy_query(query="shape", shape="ItemResponse")` declares that member and nothing else,
//! neither `@required` nor `@default`) exactly where ITS OWN get RETRIEVED an item, holding the map
//! that get's projection came to — the map with nothing in it where the projection named no
//! location of the item it found — and is the object with no member at all where the get's key
//! retrieved none: "If a requested item could not be retrieved, the corresponding ItemResponse
//! object is Null, or if the requested item has no projected attributes, the corresponding
//! ItemResponse object is an empty Map" (`TransactGetItems$Responses`), two clauses and the two
//! wire shapes the sibling suites pin. Nothing else about the
//! call moves it: not the capacity report the request asked for ("A value of TOTAL causes consumed
//! capacity information to be returned, and a value of NONE prevents that information from being
//! returned", `TransactGetItems$ReturnConsumedCapacity`), and not which of the tables the
//! transaction spans the get addressed — a get that came to no pair was still a charged read of
//! its table.
//!
//! The suites beside this one read the slot rule itself over the reasons a get comes to no pair
//! (`transact_get_unproductive_slot_is_empty`, `transactional_item_response_presence`) and against
//! the single-item reader (`transact_get_slot_tracks_the_single_item_read`). What is pinned HERE is
//! that the rule is a fact of each GET: one transaction spanning two tables, with productive and
//! unproductive gets interleaved, answers the same `Responses` body under every capacity arm the
//! operation documents, while the capacity report follows the arm on its own.

use std::collections::BTreeSet;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::table_items::create_active_table;

/// The first of the two tables the transaction spans.
const FIRST: &str = "slotspanfirst";

/// The second, so a slot's member is read for a get addressing another table in the same call.
const SECOND: &str = "slotspansecond";

/// The item stored under every key that holds one: attributes of several shapes, so a projection
/// can name nothing of it inside a map, past the end of a list and through a scalar.
fn stored_item(partition: &str) -> Value {
    json!({
        "pk": {"S": partition},
        "note": {"S": "hello"},
        "doc": {"M": {"leaf": {"S": "deep"}}},
        "parts": {"L": [{"S": "zero"}, {"S": "one"}]},
    })
}

/// The emulator holding both tables, with an item under every key the reads below address but
/// `"nothing"`.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    for table in [FIRST, SECOND] {
        create_active_table(&router, table, &[("pk", "HASH", "S")]).await;
    }
    for (table, partition) in [
        (FIRST, "pairs"),
        (FIRST, "missed"),
        (SECOND, "nested"),
        (SECOND, "aliased"),
    ] {
        ok(
            &router,
            "PutItem",
            json!({"TableName": table, "Item": stored_item(partition)}),
        )
        .await;
    }
    router
}

/// One get of the transaction: the table and partition it addresses, the projection it states and
/// the aliases that projection is stated through.
struct Read {
    table: &'static str,
    partition: &'static str,
    projection: &'static str,
    names: Option<Value>,
}

impl Read {
    /// A get written without aliases.
    fn of(table: &'static str, partition: &'static str, projection: &'static str) -> Self {
        Read {
            table,
            partition,
            projection,
            names: None,
        }
    }

    /// The `TransactGetItem` element this read submits.
    fn element(&self) -> Value {
        let mut get = json!({
            "TableName": self.table,
            "Key": {"pk": {"S": self.partition}},
            "ProjectionExpression": self.projection,
        });
        if let Some(names) = self.names.clone() {
            get["ExpressionAttributeNames"] = names;
        }
        json!({"Get": get})
    }
}

/// The gets of the one transaction every arm below reads, interleaved across both tables: a get
/// that comes to a pair, one whose list index is past the end of the stored list, one whose nested
/// path names nothing of the document it found, one whose aliased attribute the item does not
/// hold, one against a key that holds no item, and a last one that comes to a pair.
fn reads() -> Vec<Read> {
    vec![
        Read::of(FIRST, "pairs", "note"),
        Read::of(FIRST, "missed", "parts[9]"),
        Read::of(SECOND, "nested", "doc.gap"),
        Read {
            table: SECOND,
            partition: "aliased",
            projection: "#a",
            names: Some(json!({"#a": "absent"})),
        },
        Read::of(FIRST, "nothing", "note"),
        Read::of(SECOND, "nothing", "doc.leaf"),
    ]
}

/// The `Responses` body those gets must answer with, whatever else the call reports: the member
/// where the get's key retrieved an item, holding the map that get projected — the map with
/// nothing in it where its projection named no location of that item — and the object with no
/// member at all where the key retrieved none.
fn expected_responses() -> Value {
    json!([
        {"Item": {"note": {"S": "hello"}}},
        {"Item": {}},
        {"Item": {}},
        {"Item": {}},
        {},
        {},
    ])
}

/// The per-table `CapacityUnits` of `consumed`, keyed by table name, with every entry asserted to
/// carry a name and a positive figure — each get was a read of its table, whether or not its slot
/// reported a pair.
fn charged_tables(case: &str, consumed: &Value) -> BTreeSet<String> {
    let entries = consumed.as_array().unwrap_or_else(|| {
        panic!("case {case:?}: expected a list of per-table entries, got {consumed}")
    });
    let mut tables = BTreeSet::new();
    for entry in entries {
        let name = entry["TableName"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: every entry names its table, got {entry}"));
        let units = entry["CapacityUnits"].as_f64().unwrap_or_else(|| {
            panic!("case {case:?}: every entry reports its CapacityUnits, got {entry}")
        });
        assert!(
            units > 0.0,
            "case {case:?}: every get is a charged read of its table, got {entry}"
        );
        tables.insert(name.to_string());
    }
    tables
}

#[tokio::test]
async fn every_capacity_arm_answers_the_same_slots() {
    let router = seeded().await;

    let elements: Vec<Value> = reads().iter().map(Read::element).collect();
    // The arms the operation documents: the request that asks for nothing, the one that asks for
    // NONE and the one that asks for TOTAL. The slots are the gets' own answer under all three.
    for (case, arm) in [
        ("no ReturnConsumedCapacity at all", None),
        ("ReturnConsumedCapacity NONE", Some("NONE")),
        ("ReturnConsumedCapacity TOTAL", Some("TOTAL")),
    ] {
        let mut body = json!({"TransactItems": elements.clone()});
        if let Some(arm) = arm {
            body["ReturnConsumedCapacity"] = json!(arm);
        }
        let answered = ok(&router, "TransactGetItems", body).await;
        let responses = answered["Responses"].clone();
        assert_eq!(
            responses.as_array().map(Vec::len),
            Some(elements.len()),
            "case {case:?}: one ItemResponse per element, got {answered}"
        );
        let expected = expected_responses();
        assert_eq!(
            responses, expected,
            "case {case:?}: expected the body {expected}, got {answered}"
        );
        for (at, slot) in responses.as_array().into_iter().flatten().enumerate() {
            let members = slot.as_object().unwrap_or_else(|| {
                panic!("case {case:?}: slot {at} must be an ItemResponse object, got {slot}")
            });
            assert!(
                members.keys().all(|member| member == "Item"),
                "case {case:?}: slot {at} may carry only the Item member, got {slot}"
            );
        }

        // The capacity report follows the ARM, and says nothing about which slots carried a
        // member: every table the transaction spanned is charged either way.
        match arm {
            Some("TOTAL") => {
                let charged = charged_tables(case, &answered["ConsumedCapacity"]);
                let spanned: BTreeSet<String> =
                    [FIRST.to_string(), SECOND.to_string()].into_iter().collect();
                assert_eq!(
                    charged, spanned,
                    "case {case:?}: expected the tables {spanned:?} charged, got {answered}"
                );
            }
            _ => assert_eq!(
                answered.get("ConsumedCapacity"),
                None,
                "case {case:?}: an arm that asks for no capacity information reports none, got \
                 {answered}"
            ),
        }
    }
}

#[tokio::test]
async fn a_slot_with_no_member_leaves_its_key_as_it_was() {
    let router = seeded().await;

    let elements: Vec<Value> = reads().iter().map(Read::element).collect();
    ok(
        &router,
        "TransactGetItems",
        json!({"TransactItems": elements, "ReturnConsumedCapacity": "TOTAL"}),
    )
    .await;
    // Reporting a slot with no member neither narrows the item its projection was applied to nor
    // mints one at the key that held none.
    for (table, partition) in [
        (FIRST, "pairs"),
        (FIRST, "missed"),
        (SECOND, "nested"),
        (SECOND, "aliased"),
    ] {
        let read = ok(
            &router,
            "GetItem",
            json!({"TableName": table, "Key": {"pk": {"S": partition}},
                   "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            read["Item"],
            stored_item(partition),
            "case {table}/{partition}: the read must leave the stored item whole, got {read}"
        );
    }
    for table in [FIRST, SECOND] {
        let read = ok(
            &router,
            "GetItem",
            json!({"TableName": table, "Key": {"pk": {"S": "nothing"}}, "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            read.get("Item"),
            None,
            "case {table}: the read must not mint the item a memberless slot reported nothing \
             for, got {read}"
        );
    }
}
