// SPDX-License-Identifier: CC0-1.0

//! What a table answers a SECOND online index operation while one of its indexes is still
//! being built, driven over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<Operation>`).
//!
//! RULE: a table admits ONE online index operation at a time, so an `UpdateTable` that asks
//! for another index to be created or for another index to be deleted while one index of
//! that table is still `CREATING` is refused the modelled `LimitExceededException` (HTTP
//! 400, "Too many operations for a given subscriber") with that limit's own fixed sentence,
//! and writes nothing: the table is left carrying exactly the indexes it had, the build
//! among them untouched. The limit counts the index BUILD and not the kind of index nor the
//! table's own update, so it is in force in either phase of that build — while the index's
//! resources are being allocated and while it is backfilling — and over indexes of either
//! kind. The one lifecycle action it does NOT bar is the one aimed at the build itself: the
//! delete of the very index being built cancels it, and from then on the table has no such
//! index to search.
//!
//! The rows span what the rule generalises over: the PHASE the running build is in, and
//! WHICH second action the call asks for (another vector index, the delete of another vector
//! index, an index of the other kind).
//!
//! Sources: `UpdateTable`'s `LimitExceededException`
//! (`smithy_query(query="operation",operation="UpdateTable")`),
//! `VectorIndexDescription$IndexStatus`
//! (`smithy_query(query="shape",shape="VectorIndexDescription")`) and
//! `SearchVectors$IndexName` ("the index must be in the ACTIVE state"); both sentences are
//! the recorded refusals' own fixed text.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{
    call, describe_when_active, emulator, error_code, message, ok, table_when, REGION,
};

/// AWS's fixed sentence for the limit on how many of a table's indexes may be created or
/// deleted at once. It carries no request- or state-derived value at all.
const ONLINE_INDEX_LIMIT_MESSAGE: &str =
    "Subscriber limit exceeded: Only 1 online index can be created or deleted simultaneously \
     per table";

/// AWS's fixed sentence for an `IndexName` member naming no index the addressed table can be
/// searched by, which the refusal echoes the submitted name after.
const UNKNOWN_INDEX_SENTENCE: &str = "The table does not have the specified index";

/// The index the table carries from the start, settled with the table's own creation.
const SETTLED_INDEX: &str = "vidx-settled";

/// The index the table is given afterwards, the one whose BUILD the rows run against.
const BUILDING_INDEX: &str = "vidx-a";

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
fn add_vector_index(table: &str, index: &str) -> Value {
    json!({
        "TableName": table,
        "VectorIndexUpdates": [{"Create": vector_index(index, "COSINE")}],
    })
}

/// The `UpdateTable` body that asks for the vector index `index` of `table` to be removed.
fn remove_vector_index(table: &str, index: &str) -> Value {
    json!({
        "TableName": table,
        "VectorIndexUpdates": [{"Delete": {"IndexName": index}}],
    })
}

/// The `UpdateTable` body that gives `table` a GLOBAL secondary index — the same limit asked
/// over the other kind of index.
fn add_secondary_index(table: &str) -> Value {
    json!({
        "TableName": table,
        "AttributeDefinitions": [{"AttributeName": "gsk", "AttributeType": "S"}],
        "GlobalSecondaryIndexUpdates": [{"Create": {
            "IndexName": "gsi-b",
            "KeySchema": [{"AttributeName": "gsk", "KeyType": "HASH"}],
            "Projection": {"ProjectionType": "ALL"},
        }}],
    })
}

/// The second call a row makes while the table is building an index.
struct SecondCall {
    case: &'static str,
    body: fn(&str) -> Value,
}

/// The second calls the rows are driven over: another vector index to build, the delete of
/// the table's OTHER (settled) vector index, and an index of the other kind — each of them a
/// second online index operation on a table already running one.
const SECOND_CALLS: &[SecondCall] = &[
    SecondCall {
        case: "a create of a second vector index",
        body: |table| add_vector_index(table, "vidx-b"),
    },
    SecondCall {
        case: "a delete of the table's other, settled vector index",
        body: |table| remove_vector_index(table, SETTLED_INDEX),
    },
    SecondCall {
        case: "a create of a global secondary index",
        body: add_secondary_index,
    },
];

/// One phase of the running build the rows are asked in: whether the row waits for the
/// table's own update to settle first, which is what moves the index from allocating its
/// resources to reading the items the table already held.
struct Phase {
    case: &'static str,
    table: &'static str,
    await_the_tables_update: bool,
}

const PHASES: &[Phase] = &[
    Phase {
        case: "while the new index's resources are being allocated",
        table: "OnlineIndexLimitAllocating",
        await_the_tables_update: false,
    },
    Phase {
        case: "while the new index is backfilling",
        table: "OnlineIndexLimitBackfilling",
        await_the_tables_update: true,
    },
];

/// Every vector index name a table description lists, sorted so the assertion is about the
/// SET the table carries rather than the order it reports them in.
fn vector_index_names(description: &Value) -> Vec<String> {
    let mut names: Vec<String> = description["VectorIndexes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|index| index["IndexName"].as_str().map(str::to_string))
        .collect();
    names.sort();
    names
}

/// The status a table description reports for the vector index `index`, or `None` when it
/// carries no index by that name.
fn vector_index_status(description: &Value, index: &str) -> Option<String> {
    description["VectorIndexes"]
        .as_array()?
        .iter()
        .find(|reported| reported["IndexName"] == json!(index))
        .and_then(|reported| reported["IndexStatus"].as_str())
        .map(str::to_string)
}

/// Every global secondary index name a table description lists.
fn secondary_index_names(description: &Value) -> Vec<String> {
    description["GlobalSecondaryIndexes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|index| index["IndexName"].as_str().map(str::to_string))
        .collect()
}

/// An on-demand table carrying one vector index declared WITH it and holding items for an
/// index added later to read, waited out through the harness's bounded poll.
async fn table_with_a_settled_index(router: &MultiServiceRouter, case: &str, table: &str) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": table,
            "BillingMode": "PAY_PER_REQUEST",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "VectorIndexes": [vector_index(SETTLED_INDEX, "EUCLIDEAN")],
        }),
    )
    .await;
    describe_when_active(router, case, table).await;
    for item in 0..2 {
        ok(
            router,
            "PutItem",
            json!({
                "TableName": table,
                "Item": {
                    "pk": {"S": format!("k{item}")},
                    "emb": {"L": [{"N": "1"}, {"N": "0"}, {"N": "0"}, {"N": "0"}]},
                },
            }),
        )
        .await;
    }
}

/// RULE: every second online index operation is refused the limit's own sentence while one
/// index of the table is being built, in either phase of that build, and the refusal leaves
/// the table's index set exactly as it was.
#[tokio::test]
async fn a_second_online_index_operation_is_refused_while_one_index_is_building() {
    let router = emulator();

    for phase in PHASES {
        table_with_a_settled_index(&router, phase.case, phase.table).await;
        let created = ok(
            &router,
            "UpdateTable",
            add_vector_index(phase.table, BUILDING_INDEX),
        )
        .await;
        assert_eq!(
            vector_index_status(&created["TableDescription"], BUILDING_INDEX).as_deref(),
            Some("CREATING"),
            "case {:?}: the added index must report CREATING for this row to be about its \
             build, got {created}",
            phase.case
        );
        if phase.await_the_tables_update {
            // The CONDITION that starts the backfilling phase — the table's own update
            // settling — polled through the harness's bounded poll, never waited out.
            table_when(&router, phase.case, REGION, phase.table, |table| {
                table["TableStatus"] == json!("ACTIVE")
            })
            .await;
            let described = ok(
                &router,
                "DescribeTable",
                json!({"TableName": phase.table}),
            )
            .await;
            assert_eq!(
                vector_index_status(&described["Table"], BUILDING_INDEX).as_deref(),
                Some("CREATING"),
                "case {:?}: the index added over items the table already held is still \
                 building once the table's own update has settled, got {described}",
                phase.case
            );
        }

        for second in SECOND_CALLS {
            let case = format!("{} {}", second.case, phase.case);
            let (status, body) = call(&router, "UpdateTable", (second.body)(phase.table)).await;
            assert_eq!(
                (status, error_code(&body).as_str(), message(&body).as_str()),
                (
                    400,
                    "LimitExceededException",
                    ONLINE_INDEX_LIMIT_MESSAGE
                ),
                "case {case:?}: expected the per-table online index limit, got {status} with \
                 {body}"
            );

            // The refusal wrote nothing: the table carries exactly the two vector indexes it
            // had, the added one still being built, and no index of the other kind.
            let described =
                ok(&router, "DescribeTable", json!({"TableName": phase.table})).await;
            assert_eq!(
                vector_index_names(&described["Table"]),
                vec![BUILDING_INDEX.to_string(), SETTLED_INDEX.to_string()],
                "case {case:?}: the refused call must leave the table's index set unchanged, \
                 got {described}"
            );
            assert_eq!(
                vector_index_status(&described["Table"], BUILDING_INDEX).as_deref(),
                Some("CREATING"),
                "case {case:?}: the refused call must leave the build running, got {described}"
            );
            assert!(
                secondary_index_names(&described["Table"]).is_empty(),
                "case {case:?}: the refused call must leave the table carrying no secondary \
                 index, got {described}"
            );
        }
    }
}

/// RULE, the action the limit does NOT bar: the delete of the very index being built cancels
/// that build — served from the backfilling phase on — and the table then has no such index
/// to search, which a search through that name is answered with.
#[tokio::test]
async fn the_building_indexs_own_delete_is_served_and_leaves_no_index_to_search() {
    let router = emulator();
    let table = "OnlineIndexLimitSelfDelete";
    table_with_a_settled_index(&router, "the build's own delete", table).await;
    ok(&router, "UpdateTable", add_vector_index(table, BUILDING_INDEX)).await;
    // The index leaves its resource-allocation phase when the table's own update settles,
    // which is the CONDITION polled for here.
    table_when(&router, "the build's own delete", REGION, table, |described| {
        described["TableStatus"] == json!("ACTIVE")
    })
    .await;

    let answered = ok(
        &router,
        "UpdateTable",
        remove_vector_index(table, BUILDING_INDEX),
    )
    .await;
    assert_eq!(
        vector_index_status(&answered["TableDescription"], BUILDING_INDEX).as_deref(),
        Some("DELETING"),
        "the cancelled build must be reported on its way out, got {answered}"
    );

    let (status, body) = call(
        &router,
        "SearchVectors",
        json!({
            "TableName": table,
            "IndexName": BUILDING_INDEX,
            "SearchVector": [{"N": "1"}, {"N": "0"}, {"N": "0"}, {"N": "0"}],
            "TopK": 1,
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str(), message(&body).as_str()),
        (
            400,
            "ValidationException",
            format!("{UNKNOWN_INDEX_SENTENCE}: {BUILDING_INDEX}").as_str()
        ),
        "a cancelled index is no source the table can be searched by, got {status} with {body}"
    );
}
