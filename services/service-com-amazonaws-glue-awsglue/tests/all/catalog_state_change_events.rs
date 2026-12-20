// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the EventBridge events a DATA CATALOG change publishes.
//!
//! The rule under test: every call that CHANGES the Data Catalog publishes one state-change
//! event onto the account's default EventBridge bus under the `source` `aws.glue`, so a rule
//! on that bus delivers it to that rule's targets:
//!
//! * a change to a database itself, or to WHICH TABLES it holds, as `Glue Data Catalog
//!   Database State Change`, whose `detail` names the Data Catalog and the database
//!   (`catalogId`, `databaseName`), the call
//!   that made the change (`typeOfChange`) and the tables it changed (`changedTables`, empty
//!   where the change was to the database itself);
//! * a change WITHIN one table — its own definition, or its partitions — as `Glue Data
//!   Catalog Table State Change`, whose `detail` names the Data Catalog, the database and the
//!   table (`catalogId`, `databaseName`, `tableName`), the call that made the change
//!   (`typeOfChange`) and the
//!   partitions it changed, each as the bracketed list of the values that address it
//!   (`changedPartitions`, empty where the change was to the table's own definition).
//!
//! The recorded cases — a database and its tables changing, and a partition change carrying
//! its partition values — are TWO rows of the table below; the rows differ along what the
//! rule generalises over: which catalog member changed (a database, a table, a partition),
//! which call changed it (a create, an update, a delete, and the batch form of each), how
//! many members one call changed, and how many values address a changed partition.
//!
//! The second test is the other half of the rule: only what a call REALLY changed is
//! published, so a refused write and a batch whose every item missed publish nothing. The
//! third is that publication is BEST EFFORT — a catalog mounted with no event bus to publish
//! onto still serves and records the write.
//!
//! EventBridge and SQS are mounted BESIDE Glue on the SAME engine, so each publication
//! travels the real in-process callback, through the real bus, to a real SQS target: nothing
//! here reads the publisher's own queue. Each delivery is waited for as a CONDITION on a
//! generous deadline, so no case asserts on how fast the host runs.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::job_run_state_change_events::{
    delivered_event, drain, given_queue, given_rule, grant_delivery,
};
use crate::wire::{call, ok, ACCOUNT_ID, REGION};

/// The `source` and the two `detail-type` values a Data Catalog change is published under —
/// spelled out here rather than imported, so a wrong constant in the implementation cannot
/// make a test pass.
const EVENT_SOURCE: &str = "aws.glue";
const DATABASE_STATE_CHANGE: &str = "Glue Data Catalog Database State Change";
const TABLE_STATE_CHANGE: &str = "Glue Data Catalog Table State Change";

/// The rule that matches a Glue catalog event, and the rule that cannot.
const MATCHING_RULE: &str = "glue-catalog-state-change";
const OTHER_RULE: &str = "unrelated-catalog-events";

/// The database every row of the table below changes, and the table inside it.
const DATABASE: &str = "catalog_events_db";
const TABLE: &str = "orders";

/// An emulator with Glue, EventBridge AND SQS on one shared engine.
///
/// EventBridge and SQS are mounted because the publication goes onto the account's default
/// bus and a rule on that bus delivers it to a queue.
fn emulator_with_a_bus() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = crate::wire::emulator_on(Arc::clone(&engine));
    router.register_service(
        service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(service_com_amazonaws_sqs_amazonsqs::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// The ARN a Glue DATABASE is addressed by, which is what an event about the database itself
/// names as the resource it was made on.
fn database_arn(database: &str) -> String {
    format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:database/{database}")
}

/// The ARN a Glue TABLE is addressed by — a table is addressed under the database that holds
/// it — which is what an event about that table or its partitions names.
fn table_arn(database: &str, table: &str) -> String {
    format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:table/{database}/{table}")
}

/// One row: a catalog call, and the event it must publish.
struct Row {
    /// The case name every assertion of the row reports.
    case: &'static str,
    /// The operation the row calls, which is also the `typeOfChange` its event must carry.
    operation: &'static str,
    /// The request body it calls with.
    body: Value,
    /// The `detail-type` the published event must carry.
    detail_type: &'static str,
    /// The `detail` it must carry, member for member.
    detail: Value,
    /// The `resources` its envelope must name.
    resources: Vec<String>,
}

/// The table: one row per kind of catalog change, in the order they can be made.
///
/// The partition values differ in COUNT as well as in value, because the table carries two
/// partition keys and a change names one value per key: a one-key table's partition would be
/// named by one value, so the bracketed list is built from the values and not from a shape.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a database created",
            operation: "CreateDatabase",
            body: json!({ "DatabaseInput": { "Name": DATABASE } }),
            detail_type: DATABASE_STATE_CHANGE,
            detail: json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "typeOfChange": "CreateDatabase",
                "changedTables": [],
            }),
            resources: vec![database_arn(DATABASE)],
        },
        Row {
            case: "the same database updated",
            operation: "UpdateDatabase",
            body: json!({
                "Name": DATABASE,
                "DatabaseInput": { "Name": DATABASE, "Description": "the orders catalog" },
            }),
            detail_type: DATABASE_STATE_CHANGE,
            detail: json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "typeOfChange": "UpdateDatabase",
                "changedTables": [],
            }),
            resources: vec![database_arn(DATABASE)],
        },
        Row {
            case: "a table created in it",
            operation: "CreateTable",
            body: json!({
                "DatabaseName": DATABASE,
                "TableInput": {
                    "Name": TABLE,
                    "PartitionKeys": [
                        { "Name": "dt", "Type": "string" },
                        { "Name": "region", "Type": "string" },
                    ],
                },
            }),
            detail_type: DATABASE_STATE_CHANGE,
            detail: json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "typeOfChange": "CreateTable",
                "changedTables": [TABLE],
            }),
            resources: vec![table_arn(DATABASE, TABLE)],
        },
        Row {
            case: "that table updated",
            operation: "UpdateTable",
            body: json!({
                "DatabaseName": DATABASE,
                "TableInput": {
                    "Name": TABLE,
                    "Description": "orders by day and region",
                    "PartitionKeys": [
                        { "Name": "dt", "Type": "string" },
                        { "Name": "region", "Type": "string" },
                    ],
                },
            }),
            detail_type: TABLE_STATE_CHANGE,
            detail: json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "tableName": TABLE,
                "typeOfChange": "UpdateTable",
                "changedPartitions": [],
            }),
            resources: vec![table_arn(DATABASE, TABLE)],
        },
        Row {
            case: "one partition created on it",
            operation: "CreatePartition",
            body: json!({
                "DatabaseName": DATABASE,
                "TableName": TABLE,
                "PartitionInput": { "Values": ["2024-01-01", "eu"] },
            }),
            detail_type: TABLE_STATE_CHANGE,
            detail: json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "tableName": TABLE,
                "typeOfChange": "CreatePartition",
                "changedPartitions": ["[2024-01-01, eu]"],
            }),
            resources: vec![table_arn(DATABASE, TABLE)],
        },
        Row {
            case: "two more partitions created in one batch",
            operation: "BatchCreatePartition",
            body: json!({
                "DatabaseName": DATABASE,
                "TableName": TABLE,
                "PartitionInputList": [
                    { "Values": ["2024-02-01", "eu"] },
                    { "Values": ["2024-02-02", "us"] },
                ],
            }),
            detail_type: TABLE_STATE_CHANGE,
            detail: json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "tableName": TABLE,
                "typeOfChange": "BatchCreatePartition",
                "changedPartitions": ["[2024-02-01, eu]", "[2024-02-02, us]"],
            }),
            resources: vec![table_arn(DATABASE, TABLE)],
        },
        Row {
            case: "one partition updated",
            operation: "UpdatePartition",
            body: json!({
                "DatabaseName": DATABASE,
                "TableName": TABLE,
                "PartitionValueList": ["2024-01-01", "eu"],
                "PartitionInput": {
                    "Values": ["2024-01-01", "eu"],
                    "Parameters": { "rows": "17" },
                },
            }),
            detail_type: TABLE_STATE_CHANGE,
            detail: json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "tableName": TABLE,
                "typeOfChange": "UpdatePartition",
                "changedPartitions": ["[2024-01-01, eu]"],
            }),
            resources: vec![table_arn(DATABASE, TABLE)],
        },
        Row {
            case: "two partitions updated in one batch",
            operation: "BatchUpdatePartition",
            body: json!({
                "DatabaseName": DATABASE,
                "TableName": TABLE,
                "Entries": [
                    {
                        "PartitionValueList": ["2024-02-01", "eu"],
                        "PartitionInput": {
                            "Values": ["2024-02-01", "eu"],
                            "Parameters": { "rows": "3" },
                        },
                    },
                    {
                        "PartitionValueList": ["2024-02-02", "us"],
                        "PartitionInput": {
                            "Values": ["2024-02-02", "us"],
                            "Parameters": { "rows": "4" },
                        },
                    },
                ],
            }),
            detail_type: TABLE_STATE_CHANGE,
            detail: json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "tableName": TABLE,
                "typeOfChange": "BatchUpdatePartition",
                "changedPartitions": ["[2024-02-01, eu]", "[2024-02-02, us]"],
            }),
            resources: vec![table_arn(DATABASE, TABLE)],
        },
        Row {
            case: "one partition deleted",
            operation: "DeletePartition",
            body: json!({
                "DatabaseName": DATABASE,
                "TableName": TABLE,
                "PartitionValues": ["2024-01-01", "eu"],
            }),
            detail_type: TABLE_STATE_CHANGE,
            detail: json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "tableName": TABLE,
                "typeOfChange": "DeletePartition",
                "changedPartitions": ["[2024-01-01, eu]"],
            }),
            resources: vec![table_arn(DATABASE, TABLE)],
        },
        Row {
            case: "the remaining partitions deleted in one batch",
            operation: "BatchDeletePartition",
            body: json!({
                "DatabaseName": DATABASE,
                "TableName": TABLE,
                "PartitionsToDelete": [
                    { "Values": ["2024-02-01", "eu"] },
                    { "Values": ["2024-02-02", "us"] },
                ],
            }),
            detail_type: TABLE_STATE_CHANGE,
            detail: json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "tableName": TABLE,
                "typeOfChange": "BatchDeletePartition",
                "changedPartitions": ["[2024-02-01, eu]", "[2024-02-02, us]"],
            }),
            resources: vec![table_arn(DATABASE, TABLE)],
        },
        Row {
            case: "the table deleted",
            operation: "DeleteTable",
            body: json!({ "DatabaseName": DATABASE, "Name": TABLE }),
            detail_type: DATABASE_STATE_CHANGE,
            detail: json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "typeOfChange": "DeleteTable",
                "changedTables": [TABLE],
            }),
            resources: vec![table_arn(DATABASE, TABLE)],
        },
        Row {
            case: "a second table created",
            operation: "CreateTable",
            body: json!({
                "DatabaseName": DATABASE,
                "TableInput": { "Name": "items" },
            }),
            detail_type: DATABASE_STATE_CHANGE,
            detail: json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "typeOfChange": "CreateTable",
                "changedTables": ["items"],
            }),
            resources: vec![table_arn(DATABASE, "items")],
        },
        Row {
            case: "a third table created",
            operation: "CreateTable",
            body: json!({
                "DatabaseName": DATABASE,
                "TableInput": { "Name": "shipments" },
            }),
            detail_type: DATABASE_STATE_CHANGE,
            detail: json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "typeOfChange": "CreateTable",
                "changedTables": ["shipments"],
            }),
            resources: vec![table_arn(DATABASE, "shipments")],
        },
        Row {
            case: "both of those tables deleted in one batch",
            operation: "BatchDeleteTable",
            body: json!({
                "DatabaseName": DATABASE,
                "TablesToDelete": ["items", "shipments"],
            }),
            detail_type: DATABASE_STATE_CHANGE,
            detail: json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "typeOfChange": "BatchDeleteTable",
                "changedTables": ["items", "shipments"],
            }),
            resources: vec![
                table_arn(DATABASE, "items"),
                table_arn(DATABASE, "shipments"),
            ],
        },
        Row {
            case: "the database deleted",
            operation: "DeleteDatabase",
            body: json!({ "Name": DATABASE }),
            detail_type: DATABASE_STATE_CHANGE,
            detail: json!({
                "catalogId": ACCOUNT_ID,
                "databaseName": DATABASE,
                "typeOfChange": "DeleteDatabase",
                "changedTables": [],
            }),
            resources: vec![database_arn(DATABASE)],
        },
    ]
}

/// Assert the envelope and the `detail` of one published catalog state change.
fn assert_event(case: &str, event: &Value, row: &Row) {
    assert_eq!(
        event["source"],
        json!(EVENT_SOURCE),
        "case {case:?}: expected source {EVENT_SOURCE:?}, got {event}"
    );
    assert_eq!(
        event["detail-type"],
        json!(row.detail_type),
        "case {case:?}: expected detail-type {:?}, got {event}",
        row.detail_type
    );
    assert_eq!(
        event["detail"], row.detail,
        "case {case:?}: expected the detail {}, got {event}",
        row.detail
    );
    let resources: Vec<String> = event["resources"]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|arn| arn.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        resources, row.resources,
        "case {case:?}: expected the resources {:?}, got {event}",
        row.resources
    );
}

/// Every Data Catalog change publishes its own state-change event, delivered to the matching
/// rule's granted target — and withheld from the rule that does not match it.
#[tokio::test]
async fn every_data_catalog_change_publishes_its_state_change_event() {
    let router = emulator_with_a_bus();
    let (url, arn) = given_queue(&router, "glue-catalog-events").await;
    let (unrelated_url, unrelated_arn) = given_queue(&router, "unrelated-catalog-events").await;
    grant_delivery(&router, &url, &arn).await;
    grant_delivery(&router, &unrelated_url, &unrelated_arn).await;
    given_rule(
        &router,
        MATCHING_RULE,
        json!({
            "source": [EVENT_SOURCE],
            "detail-type": [DATABASE_STATE_CHANGE, TABLE_STATE_CHANGE],
        }),
        &[arn],
    )
    .await;
    given_rule(
        &router,
        OTHER_RULE,
        json!({ "source": ["aws.ecs"], "detail-type": ["ECS Task State Change"] }),
        &[unrelated_arn],
    )
    .await;

    for row in rows() {
        let case = row.case;
        ok(&router, row.operation, &row.body).await;
        let event = delivered_event(&router, case, &url).await;
        assert_event(case, &event, &row);
    }

    // The negative half of the delivery contract: the rule that does not match these events
    // received none of them.
    let unrelated = drain(&router, &unrelated_url).await;
    assert!(
        unrelated.is_empty(),
        "a rule that does not match receives nothing, got {unrelated:?}"
    );
}

/// Only what a call REALLY changed is published: a write the catalog refused changed nothing,
/// and a batch whose every item addressed nothing changed nothing either — so neither
/// publishes an event, while the write that follows each of them still does.
#[tokio::test]
async fn a_call_that_changed_nothing_publishes_nothing() {
    let router = emulator_with_a_bus();
    let (url, arn) = given_queue(&router, "glue-catalog-events-unchanged").await;
    grant_delivery(&router, &url, &arn).await;
    given_rule(
        &router,
        MATCHING_RULE,
        json!({ "source": [EVENT_SOURCE] }),
        &[arn],
    )
    .await;

    // The ground this test stands on: a database with one table, each publishing its own
    // event, drained so the queue is empty before the first unchanged call.
    ok(
        &router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": "unchanged_db" } }),
    )
    .await;
    delivered_event(&router, "the database the rows change", &url).await;
    ok(
        &router,
        "CreateTable",
        &json!({
            "DatabaseName": "unchanged_db",
            "TableInput": {
                "Name": "held",
                "PartitionKeys": [{ "Name": "dt", "Type": "string" }],
            },
        }),
    )
    .await;
    delivered_event(&router, "the table the rows change", &url).await;

    // (case, operation, body, whether the call itself is refused)
    let rows: Vec<(&str, &str, Value, bool)> = vec![
        (
            "a create of a table the database already holds",
            "CreateTable",
            json!({
                "DatabaseName": "unchanged_db",
                "TableInput": { "Name": "held" },
            }),
            true,
        ),
        (
            "a delete of a partition the table does not hold",
            "DeletePartition",
            json!({
                "DatabaseName": "unchanged_db",
                "TableName": "held",
                "PartitionValues": ["2024-01-01"],
            }),
            true,
        ),
        (
            "a batch delete whose every item addresses no partition",
            "BatchDeletePartition",
            json!({
                "DatabaseName": "unchanged_db",
                "TableName": "held",
                "PartitionsToDelete": [
                    { "Values": ["2024-01-01"] },
                    { "Values": ["2024-01-02"] },
                ],
            }),
            false,
        ),
        (
            "a batch delete whose every item names no table",
            "BatchDeleteTable",
            json!({
                "DatabaseName": "unchanged_db",
                "TablesToDelete": ["absent_one", "absent_two"],
            }),
            false,
        ),
        (
            "a batch create carrying no partition at all",
            "BatchCreatePartition",
            json!({
                "DatabaseName": "unchanged_db",
                "TableName": "held",
                "PartitionInputList": [],
            }),
            false,
        ),
    ];

    for (case, operation, body, refused) in rows {
        let (status, answer) = call(&router, operation, &body).await;
        if refused {
            assert_eq!(
                status, 400,
                "case {case:?}: the call itself must be refused, got {status} with {answer}"
            );
        } else {
            assert_eq!(
                status, 200,
                "case {case:?}: the call itself must be served, got {status} with {answer}"
            );
        }
        // The publication is made by the answering call itself, so a call that published
        // nothing has left the queue empty by the time it answered.
        let published = drain(&router, &url).await;
        assert!(
            published.is_empty(),
            "case {case:?}: a call that changed nothing publishes nothing, got {published:?}"
        );
    }

    // ... and a change that really is made after all of them still publishes: nothing above
    // has broken the publisher.
    ok(
        &router,
        "CreatePartition",
        &json!({
            "DatabaseName": "unchanged_db",
            "TableName": "held",
            "PartitionInput": { "Values": ["2024-03-01"] },
        }),
    )
    .await;
    let event = delivered_event(&router, "a change really made", &url).await;
    assert_eq!(
        event["detail"],
        json!({
            "catalogId": ACCOUNT_ID,
            "databaseName": "unchanged_db",
            "tableName": "held",
            "typeOfChange": "CreatePartition",
            "changedPartitions": ["[2024-03-01]"],
        }),
        "a change really made publishes its own event, got {event}"
    );
}

/// A catalog write is performed and reported whatever becomes of the event it publishes: Glue
/// is mounted alone here, so there is no event bus to publish onto, and every write still
/// answers from the record it wrote.
#[tokio::test]
async fn a_catalog_write_is_served_with_no_event_bus_to_publish_onto() {
    let router = crate::wire::emulator();
    let case = "a catalog with nowhere to publish";
    ok(
        &router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": "no_bus_db" } }),
    )
    .await;
    ok(
        &router,
        "CreateTable",
        &json!({
            "DatabaseName": "no_bus_db",
            "TableInput": {
                "Name": "orders",
                "PartitionKeys": [{ "Name": "dt", "Type": "string" }],
            },
        }),
    )
    .await;
    ok(
        &router,
        "CreatePartition",
        &json!({
            "DatabaseName": "no_bus_db",
            "TableName": "orders",
            "PartitionInput": { "Values": ["2024-01-01"] },
        }),
    )
    .await;

    // The round trip: every write above is readable back through this service's own readers.
    let read = ok(
        &router,
        "GetTable",
        &json!({ "DatabaseName": "no_bus_db", "Name": "orders" }),
    )
    .await;
    assert_eq!(
        read.pointer("/Table/Name").and_then(Value::as_str),
        Some("orders"),
        "case {case:?}: the created table must be readable back, got {read}"
    );
    let partition = ok(
        &router,
        "GetPartition",
        &json!({
            "DatabaseName": "no_bus_db",
            "TableName": "orders",
            "PartitionValues": ["2024-01-01"],
        }),
    )
    .await;
    assert_eq!(
        partition
            .pointer("/Partition/Values/0")
            .and_then(Value::as_str),
        Some("2024-01-01"),
        "case {case:?}: the created partition must be readable back, got {partition}"
    );
}
