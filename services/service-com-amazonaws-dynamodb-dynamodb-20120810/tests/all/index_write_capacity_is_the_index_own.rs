// SPDX-License-Identifier: CC0-1.0

//! A global secondary index's write capacity is the INDEX's own, not the table's.
//!
//! The rule: "global secondary indexes ... have their own provisioned throughput settings
//! for read and write activity that are separate from those of the table"
//! (`GlobalSecondaryIndex$ProvisionedThroughput`), so the units a write projects into such
//! an index are taken from the credit that index has accrued at ITS rate, while the units
//! the item itself (and every local secondary index entry beside it) costs are taken from
//! the table's. Two consequences, both asserted here:
//!
//! 1. a table whose index is provisioned like the table serves exactly the writes the
//!    table's own capacity serves — adding an index does not halve what a table absorbs;
//! 2. the ceiling that turns a write down is the one that ran out, and the refusal names
//!    it: the index sentence for an under-provisioned index, the table sentence for an
//!    under-provisioned table.
//!
//! Every row drives the operations over the wire, and nothing here measures the wall clock:
//! each assertion is about WHICH credit a write was taken from, read off what the service
//! served and what it refused.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_dynamodb_dynamodb_20120810::state::{
    INDEX_THROUGHPUT_EXCEEDED_MESSAGE, THROUGHPUT_EXCEEDED_MESSAGE,
};

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// Create a PROVISIONED table at `write_units`, with one global secondary index at
/// `index_write_units` when `index_write_units` is given, and wait until it serves writes.
async fn provisioned_table(
    router: &MultiServiceRouter,
    name: &str,
    write_units: i64,
    index_write_units: Option<i64>,
) {
    let mut body = json!({
        "TableName": name,
        "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
        "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
        "BillingMode": "PROVISIONED",
        "ProvisionedThroughput": {
            "ReadCapacityUnits": write_units,
            "WriteCapacityUnits": write_units,
        },
    });
    if let Some(units) = index_write_units {
        // The attribute the index is keyed on is defined only where an index keys on it:
        // "number of attributes in KeySchema does not exactly match number of attributes
        // defined in AttributeDefinitions" is what a definition no schema keys on earns.
        body["AttributeDefinitions"] = json!([
            {"AttributeName": "pk", "AttributeType": "S"},
            {"AttributeName": "gpk", "AttributeType": "S"},
        ]);
        body["GlobalSecondaryIndexes"] = json!([{
            "IndexName": "gsi1",
            "KeySchema": [{"AttributeName": "gpk", "KeyType": "HASH"}],
            "Projection": {"ProjectionType": "ALL"},
            "ProvisionedThroughput": {
                "ReadCapacityUnits": units,
                "WriteCapacityUnits": units,
            },
        }]);
    }
    ok(router, "CreateTable", body).await;
}

/// Wait until `name` serves writes, the way a client waits for a new table.
async fn when_active(router: &MultiServiceRouter, name: &str) {
    describe_when_active(router, name, name).await;
}

/// One small item, carrying the attribute the index above is keyed on.
fn item(at: usize) -> Value {
    json!({"pk": {"S": format!("k{at}")}, "gpk": {"S": format!("g{at}")}})
}

/// How many of a `count`-item batch `table` served.
async fn landed(router: &MultiServiceRouter, table: &str, count: usize) -> usize {
    let requests: Vec<Value> = (0..count)
        .map(|at| json!({"PutRequest": {"Item": item(at)}}))
        .collect();
    let (status, answered) = call(
        router,
        "BatchWriteItem",
        json!({"RequestItems": {table: requests}}),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {table}: a batch inside the credit of a fresh table is served, got {status} with \
         {answered}"
    );
    count
        - answered["UnprocessedItems"][table]
            .as_array()
            .map_or(0, Vec::len)
}

#[tokio::test]
async fn an_index_provisioned_like_its_table_costs_the_table_nothing_extra() {
    let router = emulator();
    // Two tables created together, so both have accrued the same credit at the same rate
    // when the batches below reach them: one with no index at all, one with an index
    // provisioned exactly like the table. What a write projects into that index is the
    // index's own cost, so the two tables serve the same batch.
    provisioned_table(&router, "Bare", 5, None).await;
    provisioned_table(&router, "Indexed", 5, Some(5)).await;
    // Both creates are in before either wait, so the two tables have accrued the same credit
    // at the same rate by the time the batches below reach them.
    when_active(&router, "Bare").await;
    when_active(&router, "Indexed").await;

    let bare = landed(&router, "Bare", 25).await;
    let indexed = landed(&router, "Indexed", 25).await;
    assert!(
        bare > 0 && indexed > 0,
        "case \"a batch on a fresh provisioned table\": each table serves what its credit \
         covers, got {bare} on the bare table and {indexed} on the indexed one"
    );
    // The two batches are a moment apart, so the credit each met differs by the rate over
    // that moment: the rule is that the index costs the TABLE nothing, not that two clocks
    // agree to the item, so the slack is a fraction of a second of the table's rate — far
    // narrower than the half of the batch an index charged to its table would cost.
    let difference = bare.abs_diff(indexed);
    assert!(
        difference <= 3,
        "case \"the same batch on a bare and an indexed table\": the index is provisioned \
         like the table, so the table serves the same batch either way, got {bare} items on \
         the bare table against {indexed} on the indexed one"
    );
}

#[tokio::test]
async fn the_refusal_names_the_ceiling_that_ran_out() {
    let router = emulator();
    // Rows: which side is under-provisioned, and the sentence the refusal must then state.
    // The table and the index each accrue credit at their own rate, so a stream of writes
    // runs out the SMALLER of them first and is refused for it.
    let rows: [(&str, i64, i64, &str); 2] = [
        (
            "an under-provisioned index under a generous table",
            400,
            1,
            INDEX_THROUGHPUT_EXCEEDED_MESSAGE,
        ),
        (
            "an under-provisioned table under a generous index",
            1,
            400,
            THROUGHPUT_EXCEEDED_MESSAGE,
        ),
    ];

    for (case, table_units, index_units, expected) in rows {
        let name = format!("Bound{table_units}x{index_units}");
        provisioned_table(&router, &name, table_units, Some(index_units)).await;
        when_active(&router, &name).await;

        // Write until the smaller ceiling turns a write down. The bound is generous — the
        // credit a table seconds old holds is a few seconds of its rate — and what is
        // asserted is the refusal, never how long it took to meet one.
        let mut refusal = None;
        for at in 0..2000 {
            let (status, answered) = call(
                &router,
                "PutItem",
                json!({"TableName": &name, "Item": item(at)}),
            )
            .await;
            if status != 200 {
                refusal = Some((status, answered));
                break;
            }
        }
        let (status, answered) = refusal.unwrap_or_else(|| {
            panic!("case {case:?}: a stream of writes past the smaller ceiling is refused")
        });
        assert_eq!(
            (status, error_code(&answered).as_str(), message(&answered)),
            (
                400,
                "ProvisionedThroughputExceededException",
                expected.to_string()
            ),
            "case {case:?}: the refusal names the ceiling that ran out, got {status} with \
             {answered}"
        );
    }
}
