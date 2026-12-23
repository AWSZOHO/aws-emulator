// SPDX-License-Identifier: CC0-1.0

//! One `ItemCollectionMetrics` entry per item COLLECTION, however many of a call's writes
//! landed in it.
//!
//! The rule: on a table that has a local secondary index, a multi-item write asked for
//! `ReturnItemCollectionMetrics=SIZE` reports one entry per item collection its writes
//! reached — "information about any item collections that were affected by individual
//! `UpdateItem`, `PutItem`, or `DeleteItem` operations"
//! (`TransactWriteItemsOutput$ItemCollectionMetrics`, and the same member of
//! `BatchWriteItemOutput`) — keyed by `ItemCollectionKey`, "the partition key value of the
//! item collection". A collection is a place, not an event, so two writes into one
//! collection are one entry; an action that writes nothing (a `ConditionCheck`) reaches no
//! collection and contributes none.
//!
//! Asserted over the shapes a multi-item write comes in rather than one example: both
//! surfaces that report the member, puts and deletes in one batch, and a transaction mixing
//! `Put`, `Update`, `Delete` and `ConditionCheck` over several collections, with one
//! collection written twice in each. `tests/all/index_capacity_and_item_collections.rs`
//! pins what ONE write reports for a collection; what is added here is how many entries a
//! call reports for one.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{describe_when_active, emulator, ok};

/// The table every case writes to: a composite key with a local secondary index, which is
/// what makes a table report item-collection metrics at all ("if the table does not have any
/// local secondary indexes, this information is not returned in the response").
async fn collection_table(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": name,
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "S"},
                {"AttributeName": "lsk", "AttributeType": "N"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
            "LocalSecondaryIndexes": [{
                "IndexName": "lsi1",
                "KeySchema": [
                    {"AttributeName": "pk", "KeyType": "HASH"},
                    {"AttributeName": "lsk", "KeyType": "RANGE"},
                ],
                "Projection": {"ProjectionType": "ALL"},
            }],
        }),
    )
    .await;
    describe_when_active(router, name, name).await;
}

/// The partition key values a response's `ItemCollectionMetrics` names for `table`, sorted,
/// with every entry checked for the members one entry carries.
fn reported_collections(case: &str, table: &str, body: &Value) -> Vec<String> {
    let entries = body["ItemCollectionMetrics"][table]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut keys: Vec<String> = entries
        .iter()
        .map(|entry| {
            let estimate = entry["SizeEstimateRangeGB"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                estimate.len(),
                2,
                "case {case:?}: an entry reports the two-element size estimate, got {entry}"
            );
            entry["ItemCollectionKey"]["pk"]["S"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("case {case:?}: an entry names its collection key, got {entry}")
                })
                .to_string()
        })
        .collect();
    keys.sort();
    keys
}

/// One item of the collection `partition`.
fn item(partition: &str, sort: &str, lsk: i64) -> Value {
    json!({
        "pk": {"S": partition},
        "sk": {"S": sort},
        "lsk": {"N": lsk.to_string()},
    })
}

#[tokio::test]
async fn a_batch_reports_each_collection_it_wrote_once() {
    let router = emulator();
    let table = "BatchCollections";
    collection_table(&router, table).await;
    // One item to delete, so the batch below carries a delete as well as its puts.
    ok(
        &router,
        "PutItem",
        json!({"TableName": table, "Item": item("ada", "seed", 1)}),
    )
    .await;

    // Rows: each is a batch whose writes reach a set of collections, with the collections it
    // is then required to report — a collection written once, one written twice by puts, one
    // written by a put and a delete, and one written three times.
    let rows: [(&str, Vec<Value>, Vec<&str>); 4] = [
        (
            "one put into one collection",
            vec![json!({"PutRequest": {"Item": item("solo", "a", 1)}})],
            vec!["solo"],
        ),
        (
            "two puts into one collection beside a put into another",
            vec![
                json!({"PutRequest": {"Item": item("ada", "a", 1)}}),
                json!({"PutRequest": {"Item": item("ada", "b", 2)}}),
                json!({"PutRequest": {"Item": item("bo", "a", 1)}}),
            ],
            vec!["ada", "bo"],
        ),
        (
            "a delete and a put in one collection",
            vec![
                json!({"DeleteRequest": {"Key": {"pk": {"S": "ada"}, "sk": {"S": "seed"}}}}),
                json!({"PutRequest": {"Item": item("ada", "c", 3)}}),
            ],
            vec!["ada"],
        ),
        (
            "three writes into one collection and one into a second",
            vec![
                json!({"PutRequest": {"Item": item("cyd", "a", 1)}}),
                json!({"PutRequest": {"Item": item("cyd", "b", 2)}}),
                json!({"PutRequest": {"Item": item("cyd", "c", 3)}}),
                json!({"PutRequest": {"Item": item("dee", "a", 1)}}),
            ],
            vec!["cyd", "dee"],
        ),
    ];

    for (case, requests, expected) in rows {
        let answered = ok(
            &router,
            "BatchWriteItem",
            json!({
                "RequestItems": {table: requests},
                "ReturnItemCollectionMetrics": "SIZE",
            }),
        )
        .await;
        assert_eq!(
            answered["UnprocessedItems"][table],
            Value::Null,
            "case {case:?}: an on-demand table serves the whole batch, got {answered}"
        );
        let reported = reported_collections(case, table, &answered);
        assert_eq!(
            reported,
            expected
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<String>>(),
            "case {case:?}: one entry per collection written, however many writes reached it, \
             got {reported:?} from {answered}"
        );
    }
}

#[tokio::test]
async fn a_transaction_reports_each_written_collection_once_and_no_condition_check() {
    let router = emulator();
    let table = "TransactCollections";
    collection_table(&router, table).await;
    // The items the transaction's update, delete and condition check are about.
    for seed in [
        item("east", "held", 1),
        item("north", "held", 1),
        item("west", "held", 1),
    ] {
        ok(
            &router,
            "PutItem",
            json!({"TableName": table, "Item": seed}),
        )
        .await;
    }

    // A transaction over four collections: `east` is written twice (a put and an update),
    // `north` by a delete, `south` by a put, and `west` only CHECKED — so `west` reaches no
    // collection and the three written ones are reported once each.
    let answered = ok(
        &router,
        "TransactWriteItems",
        json!({
            "ReturnItemCollectionMetrics": "SIZE",
            "TransactItems": [
                {"Put": {"TableName": table, "Item": item("east", "put", 2)}},
                {"Update": {
                    "TableName": table,
                    "Key": {"pk": {"S": "east"}, "sk": {"S": "held"}},
                    "UpdateExpression": "SET #v = :v",
                    "ExpressionAttributeNames": {"#v": "v"},
                    "ExpressionAttributeValues": {":v": {"S": "moved"}},
                }},
                {"Delete": {
                    "TableName": table,
                    "Key": {"pk": {"S": "north"}, "sk": {"S": "held"}},
                }},
                {"Put": {"TableName": table, "Item": item("south", "put", 1)}},
                {"ConditionCheck": {
                    "TableName": table,
                    "Key": {"pk": {"S": "west"}, "sk": {"S": "held"}},
                    "ConditionExpression": "attribute_exists(pk)",
                }},
            ],
        }),
    )
    .await;
    let reported = reported_collections("a transaction over four collections", table, &answered);
    assert_eq!(
        reported,
        vec!["east".to_string(), "north".to_string(), "south".to_string()],
        "case \"a transaction over four collections\": each collection a Put, Update or Delete \
         wrote is reported once and the ConditionCheck's is not, got {reported:?} from {answered}"
    );
}
