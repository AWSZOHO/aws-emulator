// SPDX-License-Identifier: CC0-1.0

//! Which statements of a `BatchExecuteStatement` take part in the rule that a batch names
//! each item at most once.
//!
//! The rule under test: only the statements the batch SERVES as single-item operations
//! address an item, so a read whose `WHERE` clause addresses no single item of a table
//! names no item for another statement to collide with — it is reported in its own slot
//! ("A HTTP 200 response does not mean that all statements in the BatchExecuteStatement
//! succeeded. Error details for individual statements can be found under the Error field of
//! the BatchStatementResponse for each statement") while every statement beside it is still
//! served and the call answers 200. The request-level refusal stays reserved for a batch
//! whose SERVED statements name one item twice.
//!
//! The table spans what the rule generalises over — the FORM that makes a read address no
//! single item: no `WHERE` clause at all, a clause that pins the whole key beside a term
//! that is no equality (a boolean function, a comparison that is not `=`, a negation, a
//! branch of an `OR`), a clause that pins less than the whole key, a clause that pins none
//! of it, a source that is a secondary index, and an order over a result set. Every row
//! pairs that statement with a legal read of the SAME item, which is what makes the batch a
//! duplicate-key candidate, and every request goes over the wire through the same
//! `MultiServiceRouter` the emulator's front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table every row below reads: a partition key, a sort key, and one local secondary
/// index, so a row can differ along the SOURCE the statement names.
const TABLE: &str = "PartiqlBatchUnservedStatements";

/// The local secondary index over the same partition key, keyed by `lsk`.
const LSI: &str = "lsi1";

/// The sentence a batch read that does not address ONE item by the primary key earns, which
/// is fixed text for that error class.
const KEY_EQUALITY: &str = "Select statements within BatchExecuteStatement must specify the \
                            primary key in the where clause.";

/// The sentence a batch read that asks for an ORDER over a result set earns.
const ORDERED: &str = "ORDER BY is not supported for a read statement in a \
                       BatchExecuteStatement, which reports at most one item";

/// How a batch whose SERVED statements name one item twice is refused, as the classic batch
/// surfaces state the same rule.
const DUPLICATE_KEYS: &str = "Provided list of item keys contains duplicates";

/// The item every row reads back, as it is stored.
fn stored_item() -> Value {
    json!({"pk": {"S": "p1"}, "sk": {"S": "s1"}, "ss": {"S": "yes"}, "lsk": {"S": "a"}})
}

/// The legal read of that item: equality on every key attribute and nothing else.
fn keyed_read() -> String {
    format!("SELECT * FROM \"{TABLE}\" WHERE pk = 'p1' AND sk = 's1'")
}

/// Create the table and seed the two items the rows read.
async fn seeded(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "S"},
                {"AttributeName": "lsk", "AttributeType": "S"},
            ],
            "LocalSecondaryIndexes": [{
                "IndexName": LSI,
                "KeySchema": [
                    {"AttributeName": "pk", "KeyType": "HASH"},
                    {"AttributeName": "lsk", "KeyType": "RANGE"},
                ],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    describe_when_active(router, "the batch statement table", TABLE).await;
    ok(
        router,
        "PutItem",
        json!({"TableName": TABLE, "Item": stored_item()}),
    )
    .await;
    ok(
        router,
        "PutItem",
        json!({
            "TableName": TABLE,
            "Item": {"pk": {"S": "p2"}, "sk": {"S": "s2"}, "lsk": {"S": "b"}},
        }),
    )
    .await;
}

#[tokio::test]
async fn a_statement_this_batch_cannot_serve_is_reported_in_its_own_slot_beside_the_served_ones() {
    let router = emulator();
    seeded(&router).await;

    // Each row: the case, the statement that addresses no single item, and the sentence its
    // own slot states. Each is batched AHEAD of a legal read of the same item, so a batch
    // that counted it as an item addressed would refuse the whole request for a duplicate.
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "no WHERE clause at all",
            format!("SELECT * FROM \"{TABLE}\""),
            KEY_EQUALITY,
        ),
        (
            "the whole key beside a boolean function",
            format!(
                "SELECT * FROM \"{TABLE}\" WHERE pk = 'p1' AND sk = 's1' AND attribute_exists(ss)"
            ),
            KEY_EQUALITY,
        ),
        (
            "the whole key beside a comparison that is not an equality",
            format!("SELECT * FROM \"{TABLE}\" WHERE pk = 'p1' AND sk = 's1' AND ss > 'a'"),
            KEY_EQUALITY,
        ),
        (
            "the whole key beside a negation",
            format!("SELECT * FROM \"{TABLE}\" WHERE pk = 'p1' AND sk = 's1' AND NOT ss = 'no'"),
            KEY_EQUALITY,
        ),
        (
            "the whole key beside a disjunction over a non-key attribute",
            format!(
                "SELECT * FROM \"{TABLE}\" WHERE pk = 'p1' AND sk = 's1' AND (ss = 'yes' OR ss = \
                 'no')"
            ),
            KEY_EQUALITY,
        ),
        (
            "the partition key alone",
            format!("SELECT * FROM \"{TABLE}\" WHERE pk = 'p1'"),
            KEY_EQUALITY,
        ),
        (
            "an equality on no key attribute at all",
            format!("SELECT * FROM \"{TABLE}\" WHERE ss = 'yes'"),
            KEY_EQUALITY,
        ),
        (
            "the whole table key pinned on a secondary index",
            format!("SELECT * FROM \"{TABLE}\".\"{LSI}\" WHERE pk = 'p1' AND sk = 's1'"),
            KEY_EQUALITY,
        ),
        (
            "the whole key with an order over the result set",
            format!("SELECT * FROM \"{TABLE}\" WHERE pk = 'p1' AND sk = 's1' ORDER BY sk"),
            ORDERED,
        ),
    ];

    for (case, statement, expected) in rows {
        let (status, answered) = call(
            &router,
            "BatchExecuteStatement",
            json!({"Statements": [
                {"Statement": statement.clone()},
                {"Statement": keyed_read()},
            ]}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?} ({statement}): a statement this batch cannot serve is its own slot's \
             failure, so the batch answers 200, got {status} with {answered}"
        );
        let responses = answered["Responses"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?} ({statement}): expected Responses, got {answered}"));
        assert_eq!(
            responses.len(),
            2,
            "case {case:?} ({statement}): Responses is positional, one entry per submitted \
             statement, got {answered}"
        );
        assert_eq!(
            (
                responses[0]["Error"]["Code"].as_str(),
                responses[0]["Error"]["Message"].as_str()
            ),
            (Some("ValidationError"), Some(expected)),
            "case {case:?} ({statement}): expected the slot to state that rule, got {answered}"
        );
        assert_eq!(
            responses[1]["Item"],
            stored_item(),
            "case {case:?} ({statement}): the legal statement beside it is still served, got \
             {answered}"
        );
        assert_eq!(
            responses[1]["TableName"],
            json!(TABLE),
            "case {case:?} ({statement}): a slot that reached its table names it, got {answered}"
        );
    }
}

#[tokio::test]
async fn a_batch_whose_served_statements_name_one_item_twice_is_still_refused_as_a_whole() {
    let router = emulator();
    seeded(&router).await;

    // Each row names the SAME item from two statements the batch does serve, however the
    // clause spells the key: the rule is about the item, so the request is refused and
    // nothing of it is served.
    let rows: Vec<(&str, Value)> = vec![
        (
            "the same read twice",
            json!([{"Statement": keyed_read()}, {"Statement": keyed_read()}]),
        ),
        (
            "the key equalities in the other order",
            json!([
                {"Statement": keyed_read()},
                {"Statement": format!(
                    "SELECT * FROM \"{TABLE}\" WHERE sk = 's1' AND pk = 'p1'"
                )},
            ]),
        ),
        (
            "one of the keys bound by a marker",
            json!([
                {"Statement": keyed_read()},
                {"Statement": format!("SELECT * FROM \"{TABLE}\" WHERE pk = ? AND sk = 's1'"),
                 "Parameters": [{"S": "p1"}]},
            ]),
        ),
        (
            "two writes of one item",
            json!([
                {"Statement": format!("UPDATE \"{TABLE}\" SET v = 1 WHERE pk = 'p1' AND sk = 's1'")},
                {"Statement": format!("UPDATE \"{TABLE}\" SET v = 2 WHERE pk = 'p1' AND sk = 's1'")},
            ]),
        ),
    ];

    for (case, statements) in rows {
        let (status, answered) = call(
            &router,
            "BatchExecuteStatement",
            json!({"Statements": statements}),
        )
        .await;
        assert_eq!(
            (
                status,
                error_code(&answered).as_str(),
                message(&answered).as_str()
            ),
            (400, "ValidationException", DUPLICATE_KEYS),
            "case {case:?}: expected the duplicate-keys refusal of the request, got {status} \
             with {answered}"
        );
        assert!(
            answered.get("Responses").is_none(),
            "case {case:?}: a refused request serves no statement, got {answered}"
        );
    }

    // Nothing of the refused write batch was applied.
    let read = ok(
        &router,
        "GetItem",
        json!({
            "TableName": TABLE,
            "Key": {"pk": {"S": "p1"}, "sk": {"S": "s1"}},
            "ConsistentRead": true,
        }),
    )
    .await;
    assert_eq!(
        read["Item"],
        stored_item(),
        "case the refused write batch: none of its statements was applied, got {read}"
    );
}

#[tokio::test]
async fn the_statements_bound_is_still_a_refusal_of_the_request() {
    let router = emulator();
    seeded(&router).await;

    // `Statements` is `@length min 1 max 25`, so a list outside that bound is a defect of the
    // REQUEST — each published bound, and one past it on each side.
    let within: Vec<Value> = (0..25)
        .map(|index| json!({"Statement": format!(
            "SELECT * FROM \"{TABLE}\" WHERE pk = 'p{index}' AND sk = 's1'"
        )}))
        .collect();
    let answered = ok(
        &router,
        "BatchExecuteStatement",
        json!({"Statements": within}),
    )
    .await;
    assert_eq!(
        answered["Responses"].as_array().map(Vec::len),
        Some(25),
        "case 25 statements: the whole bound is served, one slot each, got {answered}"
    );

    let one_statement = ok(
        &router,
        "BatchExecuteStatement",
        json!({"Statements": [{"Statement": keyed_read()}]}),
    )
    .await;
    assert_eq!(
        one_statement["Responses"][0]["Item"],
        stored_item(),
        "case one statement: the lower bound is served, got {one_statement}"
    );

    let beyond: Vec<Value> = (0..26)
        .map(|index| json!({"Statement": format!(
            "SELECT * FROM \"{TABLE}\" WHERE pk = 'p{index}' AND sk = 's1'"
        )}))
        .collect();
    for (case, statements) in [("no statement at all", json!([])), ("26 statements", json!(beyond))]
    {
        let (status, answered) = call(
            &router,
            "BatchExecuteStatement",
            json!({"Statements": statements}),
        )
        .await;
        assert_eq!(
            (status, error_code(&answered).as_str()),
            (400, "ValidationException"),
            "case {case:?}: the bound on Statements refuses the request, got {status} with \
             {answered}"
        );
        assert!(
            answered.get("Responses").is_none(),
            "case {case:?}: a refused request serves no statement, got {answered}"
        );
        assert!(
            !message(&answered).is_empty(),
            "case {case:?}: the refusal states what is wrong with the request, got {answered}"
        );
    }
}
