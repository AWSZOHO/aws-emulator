// SPDX-License-Identifier: CC0-1.0

//! What a `VectorIndexUpdates` `Delete` earns while the index it names is still being built,
//! driven over the wire (`POST /` with `X-Amz-Target: DynamoDB_20120810.<Operation>`).
//!
//! RULE: a delete of an index under construction is admitted exactly when the table's own
//! description already publishes that index as past the phase its resources are allocated
//! in — "You can delete an index that is being created during the Backfilling phase when
//! IndexStatus is set to CREATING and Backfilling is true. You can't delete the index that is
//! being created when IndexStatus is set to CREATING and Backfilling is false"
//! (`smithy_query(query="doc",shape="VectorIndexDescription",member="Backfilling")`). So an
//! index the table gave items to read — one whose description reports `Backfilling` true from
//! the moment it was asked for — is torn down on request straight away, while one with
//! nothing to read reports no `Backfilling` at all and is refused until its allocation ends,
//! with the modelled `ResourceInUseException` (HTTP 400 — "The operation conflicts with the
//! resource's availability ... You tried to update a resource that was already being
//! updated", `smithy_query(query="operation",operation="UpdateTable")`) worded `Attempt to
//! change a resource which is still in use: Index creation is in resource allocation phase.
//! Retry deletion during backfilling phase or when the index is active. Table: <table> Index:
//! <index>` — fixed text up to `Table:`, with the table and the index taken from the request.
//! That refusal writes nothing: the index is still there and still `CREATING`, and the same
//! delete is served once the phase it named has ended. What the delete does once it IS served
//! is `vector_index_build_phases`' and `vector_index_lifecycle_refusals`' rule.
//!
//! The decision is read off the DESCRIPTION rather than off the row, so the gate and the
//! members a client reads it from cannot disagree: whatever `(IndexStatus, Backfilling)` pair
//! the call that added the index answered is what each row's expectation is derived from.
//!
//! The rows span what the rule generalises over: whether the table already holds items for
//! the index to read (so whether the description reports a backfill at all), how many of
//! them, the index's own name form and distance function, and the name of the table the
//! refusal has to quote — because the message's variable parts are the request's and its
//! fixed text is the class's.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, describe_when_active, emulator, error_code, message, ok, table_when, REGION,
};

/// One index the delete is aimed at: the table that carries it, its name, its distance
/// function, and how many items the table already holds for it to read.
struct Row {
    case: &'static str,
    table: &'static str,
    index: &'static str,
    distance: &'static str,
    items: usize,
}

/// The rows, over what the table holds and the forms the request's names take.
const ROWS: &[Row] = &[
    Row {
        case: "an index over four items the table already holds",
        table: "VecAllocPhaseFilled",
        index: "emb-euclidean-index",
        distance: "EUCLIDEAN",
        items: 4,
    },
    Row {
        case: "an index over one item the table already holds",
        table: "vec_alloc_phase_one",
        index: "e_1",
        distance: "COSINE",
        items: 1,
    },
    Row {
        case: "an index over a table holding nothing",
        table: "VecAllocPhaseEmpty",
        index: "Emb.Dot",
        distance: "DOT_PRODUCT",
        items: 0,
    },
];

/// The fixed text AWS words this refusal with, up to the table it names.
const ALLOCATION_PHASE: &str = "Attempt to change a resource which is still in use: Index \
                                creation is in resource allocation phase. Retry deletion during \
                                backfilling phase or when the index is active.";

/// The whole sentence the refusal of a delete of `index` on `table` carries.
fn allocation_phase_message(table: &str, index: &str) -> String {
    format!("{ALLOCATION_PHASE} Table: {table} Index: {index}")
}

/// One vector index declaration over the `emb` attribute, with four dimensions.
fn vector_index(index: &str, distance: &str) -> Value {
    json!({
        "IndexName": index,
        "VectorAttribute": {"AttributeName": "emb"},
        "Dimensions": 4,
        "DistanceFunction": distance,
        "Projection": {"ProjectionType": "ALL"},
    })
}

/// The `UpdateTable` body that gives `table` the vector index `index`.
fn add(table: &str, index: &str, distance: &str) -> Value {
    json!({"TableName": table, "VectorIndexUpdates": [{"Create": vector_index(index, distance)}]})
}

/// The `UpdateTable` body that asks for the vector index `index` of `table` to be deleted.
fn remove(table: &str, index: &str) -> Value {
    json!({"TableName": table, "VectorIndexUpdates": [{"Delete": {"IndexName": index}}]})
}

/// Create an on-demand table keyed on `pk`, poll it to `ACTIVE`, and write `items` items
/// carrying the vector attribute — the items an index added afterwards has to read.
async fn on_demand_table(router: &MultiServiceRouter, row: &Row) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": row.table,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
        }),
    )
    .await;
    describe_when_active(router, row.case, row.table).await;
    for item in 0..row.items {
        ok(
            router,
            "PutItem",
            json!({
                "TableName": row.table,
                "Item": {
                    "pk": {"S": format!("k{item}")},
                    "emb": {"L": [{"N": "1"}, {"N": "0"}, {"N": "0"}, {"N": "0"}]},
                },
            }),
        )
        .await;
    }
}

/// The description a table reports for the vector index `index`, or `Value::Null` where it
/// carries no index by that name.
fn vector_index_entry(description: &Value, index: &str) -> Value {
    description["VectorIndexes"]
        .as_array()
        .and_then(|indexes| {
            indexes
                .iter()
                .find(|reported| reported["IndexName"] == json!(index))
                .cloned()
        })
        .unwrap_or(Value::Null)
}

/// Whether the description `entry` publishes the index as past its resource-allocation
/// phase: the pair the documented delete rule is stated over, where an absent `Backfilling`
/// member is no backfill — which is how a client that gates on the member reads it.
fn past_allocation(entry: &Value) -> bool {
    entry["IndexStatus"] == json!("ACTIVE") || entry["Backfilling"].as_bool().unwrap_or(false)
}

#[tokio::test]
async fn a_delete_is_served_exactly_when_the_description_publishes_the_index_as_deletable() {
    let router = emulator();

    for row in ROWS {
        on_demand_table(&router, row).await;
        let created = ok(&router, "UpdateTable", add(row.table, row.index, row.distance)).await;
        let entry = vector_index_entry(&created["TableDescription"], row.index);
        assert_eq!(
            entry["IndexStatus"],
            json!("CREATING"),
            "case {:?}: the added index must report CREATING for this row to be about its \
             build, got {created}",
            row.case
        );
        // The rule is read off the description the add answered: an index with items to read
        // is already published as backfilling, and one with nothing to read is not.
        assert_eq!(
            past_allocation(&entry),
            row.items > 0,
            "case {:?}: expected the backfill reported to follow what the table held, got \
             {created}",
            row.case
        );

        let (status, body) = call(&router, "UpdateTable", remove(row.table, row.index)).await;
        if past_allocation(&entry) {
            // Published as backfilling, so the delete the refusal's own sentence tells a
            // caller to retry "during backfilling phase" is served here and now.
            assert_eq!(
                status, 200,
                "case {:?}: expected the backfilling index's delete served, got {status} with \
                 {body}",
                row.case
            );
            assert_eq!(
                vector_index_entry(&body["TableDescription"], row.index)["IndexStatus"],
                json!("DELETING"),
                "case {:?}: the served delete must report the index on its way out, got {body}",
                row.case
            );
            continue;
        }

        // Not published as past the allocation, which is the one phase AWS refuses — with the
        // fixed sentence of its class and the names this request carried.
        assert_eq!(
            (status, error_code(&body), message(&body)),
            (
                400,
                "ResourceInUseException".to_string(),
                allocation_phase_message(row.table, row.index)
            ),
            "case {:?}: expected the allocating index's delete refused in use, got {status} \
             with {body}",
            row.case
        );
        // And the refusal wrote nothing: the table still carries that index, still CREATING.
        let described = ok(&router, "DescribeTable", json!({"TableName": row.table})).await;
        let entry = vector_index_entry(&described["Table"], row.index);
        assert_eq!(
            (entry["IndexName"].clone(), entry["IndexStatus"].clone()),
            (json!(row.index), json!("CREATING")),
            "case {:?}: the refused delete must leave the index in place and CREATING, got \
             {described}",
            row.case
        );
    }
}

#[tokio::test]
async fn the_refused_delete_is_served_once_the_index_is_past_that_phase() {
    let router = emulator();

    // The complement of the refusal, over the same rows: the allocation ends when the table's
    // own update settles, and from there the delete the message told the caller to retry is
    // served and cancels the build. Each CONDITION is polled rather than waited out.
    for row in ROWS {
        on_demand_table(&router, row).await;
        ok(&router, "UpdateTable", add(row.table, row.index, row.distance)).await;
        table_when(&router, row.case, REGION, row.table, |described| {
            described["TableStatus"] == json!("ACTIVE")
        })
        .await;

        let answered = ok(&router, "UpdateTable", remove(row.table, row.index)).await;
        assert_eq!(
            vector_index_entry(&answered["TableDescription"], row.index)["IndexStatus"],
            json!("DELETING"),
            "case {:?}: the retried delete must cancel the build, got {answered}",
            row.case
        );
        let settled = table_when(&router, row.case, REGION, row.table, |described| {
            vector_index_entry(described, row.index) == Value::Null
        })
        .await;
        assert_eq!(
            vector_index_entry(&settled, row.index),
            Value::Null,
            "case {:?}: the cancelled index is gone once the removal falls due, got {settled}",
            row.case
        );
    }
}
