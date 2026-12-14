// SPDX-License-Identifier: CC0-1.0

//! That the `Item` member of a transactional read's `ItemResponse` follows the PAIRS its own
//! read came to, driven end to end over the wire.
//!
//! RULE under test: the `Item` member of an `ItemResponse`
//! (`smithy_query(query="shape", shape="ItemResponse")` — one optional `Item` targeting
//! `AttributeMap` and nothing else) holds what that read projected, and a `TransactGetItems` slot
//! carries it exactly where the read came to a PAIR — so a get that came to pairs reports exactly
//! those pairs, while a get that came to none is the `ItemResponse` with no member in it, whether
//! its key held no item or its projection named no location of the item it FOUND. Both
//! clauses of "If a requested item could not be retrieved, the corresponding ItemResponse
//! object is Null, or if the requested item has no projected attributes, the corresponding
//! ItemResponse object is an empty Map" (`TransactGetItems$Responses`) are therefore one wire
//! shape: the empty object. The PartiQL read transaction answers the same envelope on ITS own
//! rule, decided by the match rather than by the pairs: a statement that matched a row carries
//! the member whatever its projection came to, so the member is an existence probe there.
//!
//! The single-item readers decide their own member differently again — `GetItem` reports the item
//! it found whatever the projection came to (`projected_item_member_absence`).
//!
//! What is pinned here is the INVARIANT, over rows that differ along what the rules
//! generalise over: why the read came to no pair (an attribute the item does not hold, a
//! path into a map that holds nothing there, a path past the end of a stored list, a path
//! through a scalar, several such paths at once, a key holding no item), how many gets the
//! transaction carries and in which positions such a get sits (alone, two of them together,
//! beside a get that does come to pairs), and both readers that answer in that envelope
//! (`TransactGetItems` and the PartiQL read transaction).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{emulator, ok};
use crate::table_items::create_active_table;

/// The table every read below addresses: one string partition key, named in lower case so a
/// PartiQL statement can address it unquoted.
const TABLE: &str = "pairbackeditem";

/// The item the projections are applied to: attributes of several shapes, so a path can come
/// to nothing inside a map, past the end of a list and through a scalar.
fn stored_item() -> Value {
    json!({
        "pk": {"S": "seed"},
        "note": {"S": "hello"},
        "doc": {"M": {"leaf": {"S": "deep"}}},
        "parts": {"L": [{"S": "zero"}, {"S": "one"}]},
    })
}

/// A second item under its own key: "Transaction requests cannot include multiple operations
/// on one item", so a get read BESIDE another one has to address a different item.
fn neighbour_item() -> Value {
    json!({"pk": {"S": "other"}, "note": {"S": "hello"}})
}

/// The emulator holding that table and those two items.
async fn seeded() -> MultiServiceRouter {
    let router = emulator();
    create_active_table(&router, TABLE, &[("pk", "HASH", "S")]).await;
    for item in [stored_item(), neighbour_item()] {
        ok(&router, "PutItem", json!({"TableName": TABLE, "Item": item})).await;
    }
    router
}

/// One `Get` element: the partition it addresses and the attributes it projects.
fn get(partition: &str, projection: &str) -> Value {
    json!({"Get": {
        "TableName": TABLE,
        "Key": {"pk": {"S": partition}},
        "ProjectionExpression": projection,
    }})
}

/// The `Responses` a transactional get of `elements` reports.
async fn transacted(router: &MultiServiceRouter, elements: Vec<Value>) -> Value {
    let answered = ok(
        router,
        "TransactGetItems",
        json!({"TransactItems": elements}),
    )
    .await;
    answered["Responses"].clone()
}

/// The `Item` reported at `at`, and `None` where that slot carried no member.
fn item_at(responses: &Value, at: usize) -> Option<Value> {
    responses[at].get("Item").cloned()
}

/// What one slot's optional `Item` member says about the read it corresponds to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Slot {
    /// The pairs the read projected to.
    Pairs,
    /// No member at all: the `ItemResponse` object with nothing in it — what a get reports for
    /// a read that came to no pair, a key that retrieved no item and a projection that named no
    /// location of the item it found alike, and what a statement reports for a key it did not
    /// match.
    NoMember,
    /// The member PRESENT and holding no pair — what a statement that MATCHED a row reports when
    /// its projection named no location of that row, and a shape no `TransactGetItems` slot takes.
    EmptyMember,
}

/// Every slot of `responses` carries at most the one member the shape declares, and says
/// what `shapes` expects of it — which is the whole of what an `ItemResponse` states.
fn assert_slots(case: &str, responses: &Value, shapes: &[Slot]) {
    let slots = responses
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a Responses list, got {responses}"));
    assert_eq!(
        slots.len(),
        shapes.len(),
        "case {case:?}: expected {} slot(s), got {responses}",
        shapes.len()
    );
    for (at, (slot, shape)) in slots.iter().zip(shapes).enumerate() {
        let members = slot.as_object().unwrap_or_else(|| {
            panic!("case {case:?}: slot {at} must be an ItemResponse object, got {slot}")
        });
        assert!(
            members.keys().all(|member| member == "Item"),
            "case {case:?}: slot {at} may carry only the Item member, got {slot}"
        );
        let got = match members.get("Item").and_then(Value::as_object) {
            None => Slot::NoMember,
            Some(pairs) if pairs.is_empty() => Slot::EmptyMember,
            Some(_) => Slot::Pairs,
        };
        assert_eq!(
            got, *shape,
            "case {case:?}: slot {at} expected {shape:?}, got {slot}"
        );
    }
}

#[tokio::test]
async fn a_get_that_came_to_no_pair_is_the_slot_with_no_member() {
    let router = seeded().await;

    // Every reason a get comes to no pair, each form on its own: the projection named no
    // location of the item it found, or the key held no item at all. One shape answers both.
    for (case, element) in [
        ("an attribute the item does not hold", get("seed", "absent")),
        (
            "a path into a map that holds nothing there",
            get("seed", "doc.gap"),
        ),
        (
            "a path past the end of a stored list",
            get("seed", "parts[9]"),
        ),
        (
            "a path through a scalar, which holds no member",
            get("seed", "note.gap"),
        ),
        (
            "several paths that all come to nothing",
            get("seed", "absent, doc.gap, parts[9]"),
        ),
        ("a key that holds no item", get("absent", "note")),
        (
            "a key that holds no item, projected with a path naming nothing",
            get("absent", "doc.gap"),
        ),
    ] {
        let responses = transacted(&router, vec![element]).await;
        assert_eq!(
            responses,
            json!([{}]),
            "case {case:?}: expected one ItemResponse with no member in it, got {responses}"
        );
        assert_slots(case, &responses, &[Slot::NoMember]);
    }
}

#[tokio::test]
async fn a_get_that_came_to_pairs_reports_exactly_those_pairs() {
    let router = seeded().await;

    for (case, element, expected) in [
        (
            "an attribute the item holds",
            get("seed", "note"),
            json!({"note": {"S": "hello"}}),
        ),
        (
            "one path that comes to a pair beside two that do not",
            get("seed", "absent, note, parts[9]"),
            json!({"note": {"S": "hello"}}),
        ),
        (
            "a path into a map that does name a member",
            get("seed", "doc.leaf"),
            json!({"doc": {"M": {"leaf": {"S": "deep"}}}}),
        ),
        (
            "a path at an index the stored list holds",
            get("seed", "parts[1]"),
            json!({"parts": {"L": [{"S": "one"}]}}),
        ),
    ] {
        let responses = transacted(&router, vec![element]).await;
        assert_eq!(
            item_at(&responses, 0),
            Some(expected.clone()),
            "case {case:?}: expected Item {expected}, got {responses}"
        );
        assert_slots(case, &responses, &[Slot::Pairs]);
    }
}

#[tokio::test]
async fn every_slot_of_a_transaction_is_decided_by_its_own_read() {
    let router = seeded().await;

    // Several gets in one transaction: each `ItemResponse` "corresponds to the
    // TransactGetItem object in the same position", so a slot that came to no pair neither
    // takes its neighbour's member nor lends it one.
    let matching = json!({"note": {"S": "hello"}});
    for (case, elements, expected, shapes) in [
        (
            "two gets that both came to no pair",
            vec![get("seed", "absent"), get("other", "vanished")],
            json!([{}, {}]),
            &[Slot::NoMember, Slot::NoMember][..],
        ),
        (
            "a get without pairs before one with them",
            vec![get("seed", "absent"), get("other", "note")],
            json!([{}, {"Item": matching.clone()}]),
            &[Slot::NoMember, Slot::Pairs][..],
        ),
        (
            "a get without pairs after one with them",
            vec![get("other", "note"), get("seed", "parts[9]")],
            json!([{"Item": matching.clone()}, {}]),
            &[Slot::Pairs, Slot::NoMember][..],
        ),
        (
            "a missing key, a missed projection and a get with pairs",
            vec![
                get("absent", "note"),
                get("seed", "doc.gap"),
                get("other", "note"),
            ],
            json!([{}, {}, {"Item": matching.clone()}]),
            &[Slot::NoMember, Slot::NoMember, Slot::Pairs][..],
        ),
    ] {
        let responses = transacted(&router, elements.clone()).await;
        assert_eq!(
            responses.as_array().map(Vec::len),
            Some(elements.len()),
            "case {case:?}: one ItemResponse per element, got {responses}"
        );
        assert_eq!(
            responses, expected,
            "case {case:?}: expected the responses {expected}, got {responses}"
        );
        assert_slots(case, &responses, shapes);
    }
}

#[tokio::test]
async fn the_partiql_read_transaction_decides_the_member_on_its_match() {
    let router = seeded().await;

    // The other reader of this envelope answers on its own slot rule: a statement that MATCHED a
    // row carries the member — holding the pairs it selected, and the map with nothing in it
    // where its projection named no location of that row — and only a key that holds no item
    // carries none.
    for (case, projection, partition, expected, shapes) in [
        (
            "an attribute the item does not hold",
            "absent",
            "seed",
            json!([{"Item": {}}]),
            &[Slot::EmptyMember][..],
        ),
        (
            "a key that holds no item",
            "note",
            "absent",
            json!([{}]),
            &[Slot::NoMember][..],
        ),
        (
            "an attribute the item holds",
            "note",
            "seed",
            json!([{"Item": {"note": {"S": "hello"}}}]),
            &[Slot::Pairs][..],
        ),
        (
            "the whole item",
            "*",
            "other",
            json!([{"Item": {"pk": {"S": "other"}, "note": {"S": "hello"}}}]),
            &[Slot::Pairs][..],
        ),
    ] {
        let answered = ok(
            &router,
            "ExecuteTransaction",
            json!({"TransactStatements": [{"Statement": format!(
                "SELECT {projection} FROM {TABLE} WHERE pk = '{partition}'"
            )}]}),
        )
        .await;
        let responses = answered["Responses"].clone();
        assert_eq!(
            responses, expected,
            "case {case:?}: expected the responses {expected}, got {answered}"
        );
        assert_slots(case, &responses, shapes);
    }
}

#[tokio::test]
async fn the_transactional_reads_leave_the_stored_items_whole() {
    let router = seeded().await;

    transacted(
        &router,
        vec![
            get("seed", "absent"),
            get("other", "doc.gap"),
            get("absent", "note"),
        ],
    )
    .await;
    // A read reports what a projection came to; a slot that reported no pair neither narrowed
    // the stored item nor minted one at the key that held none.
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "seed"}}}),
    )
    .await;
    assert_eq!(
        read["Item"],
        stored_item(),
        "the projected reads must leave the stored item whole, got {read}"
    );
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "absent"}}}),
    )
    .await;
    assert_eq!(
        read.get("Item"),
        None,
        "the read must not mint the item its slot reported nothing for, got {read}"
    );
}
