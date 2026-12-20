// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the PROPERTIES a crawl of an Amazon DynamoDB target records on the
//! catalog table it writes.
//!
//! The rule under test: **a crawl whose dataset is the items of another store's table records,
//! on the catalog table it writes, every property a reader needs to go back to that data — what
//! the data was classified as, how many records the crawl read, which crawler wrote the
//! definition, where the data sits, and WHICH attribute addresses an item there, the one the
//! source table's own key schema marks as its partition key**. Every one of those values is read
//! off this crawl's own reading of the source table: none of them is a fixed string except the
//! property names themselves and the name of the store the data sits in.
//!
//! Glue and Amazon DynamoDB are mounted on ONE engine the way `core/router/src/lib.rs` mounts
//! them, and every table and item is staged through the OWNING service's own API — so what the
//! crawl classifies is what that store persisted and never anything this suite handed Glue.
//!
//! The rows differ along what the rule generalises over: which attribute the source table's
//! partition key is and where it sorts among the item's attributes, the scalar type that key
//! holds (text, number, binary), whether the table also declares a sort key, how many items sit
//! behind it, the form of the table's name, and whether the crawler carries a `TablePrefix` that
//! renames the catalog table.
//!
//! Nothing here sleeps for a span: the crawl's owed finish is made due by moving its stored
//! instant, and the only wait is the shared table helper's look at the status the store reports.

use std::collections::HashMap;
use std::sync::Arc;

use aws_sdk_dynamodb::primitives::Blob;
use aws_sdk_dynamodb::types::{AttributeValue, KeyType, ScalarAttributeType};
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::crawler_runs::{
    already_past, dynamodb_in, emulator_with_dynamodb, given_database, given_dynamodb_table,
    set_due_instant, DATABASE, ROLE,
};
use crate::wire::{ok, ACCOUNT_ID, REGION};

/// The table properties the recorded behaviour of a DynamoDB-target crawl writes, spelled out
/// here rather than taken from the crate so a wrong constant in the implementation cannot make
/// this suite pass.
///
/// `Table$Parameters` is modelled only as "These key-value pairs define properties associated
/// with the table" (`smithy_query shape=Table member=Parameters`), so the names come from the
/// crawler's recorded behaviour: what the data was classified as, which attribute is the source
/// table's partition key, how many records were read, which crawler owns the definition, and
/// that the data sits in a table rather than in files.
const CLASSIFICATION: &str = "classification";
/// See [`CLASSIFICATION`].
const HASH_KEY: &str = "hashKey";
/// See [`CLASSIFICATION`].
const RECORD_COUNT: &str = "recordCount";
/// See [`CLASSIFICATION`].
const UPDATED_BY_CRAWLER: &str = "UPDATED_BY_CRAWLER";
/// See [`CLASSIFICATION`].
const TYPE_OF_DATA: &str = "typeOfData";

/// The value [`CLASSIFICATION`] carries for data that sits in Amazon DynamoDB: the store that
/// holds it, which is the one fixed value of the set.
const CLASSIFICATION_DYNAMODB: &str = "dynamodb";

/// The value [`TYPE_OF_DATA`] carries for data that sits in another store's table.
const TYPE_OF_DATA_TABLE: &str = "table";

/// One row: a source table, the items staged in it, the crawler that crawls it, and the
/// properties the catalog table must then carry.
struct ParameterRow {
    /// What the row is about.
    case: &'static str,
    /// The DynamoDB table the items live in.
    table: &'static str,
    /// Its key schema, as `(attribute, key type, attribute type)`, in the order `CreateTable`
    /// declares it.
    keys: Vec<(&'static str, KeyType, ScalarAttributeType)>,
    /// The items staged in it.
    items: Vec<HashMap<String, AttributeValue>>,
    /// The name of the crawler that crawls it, which is what the written table must record as
    /// its owner.
    crawler: &'static str,
    /// Whatever the create adds to the crawler beside its target — a `TablePrefix`, say.
    extra: Value,
    /// The name of the catalog table the crawl must write.
    catalog_table: &'static str,
    /// The attribute the source table's key schema marks `HASH`, which is what the written
    /// table must report as the key an item is addressed by.
    hash_key: &'static str,
}

/// An item from `(attribute, value)` pairs.
fn item(attributes: Vec<(&str, AttributeValue)>) -> HashMap<String, AttributeValue> {
    attributes
        .into_iter()
        .map(|(attribute, value)| (attribute.to_string(), value))
        .collect()
}

/// A string attribute.
fn text(value: &str) -> AttributeValue {
    AttributeValue::S(value.to_string())
}

/// A number attribute, which DynamoDB carries as the text of the number.
fn number(value: &str) -> AttributeValue {
    AttributeValue::N(value.to_string())
}

/// The rows: see the module docs for what they vary along.
fn rows() -> Vec<ParameterRow> {
    vec![
        ParameterRow {
            case: "a text partition key that sorts after the other attributes",
            table: "ddbp-orders",
            keys: vec![("order_id", KeyType::Hash, ScalarAttributeType::S)],
            items: vec![item(vec![
                ("order_id", text("o-1")),
                ("amount", number("10")),
            ])],
            crawler: "orders-crawler",
            extra: json!({}),
            catalog_table: "ddbp_orders",
            hash_key: "order_id",
        },
        ParameterRow {
            case: "a sort key beside the partition key, and two items",
            table: "DdbpSessions",
            keys: vec![
                ("user_id", KeyType::Hash, ScalarAttributeType::S),
                ("started_at", KeyType::Range, ScalarAttributeType::N),
            ],
            items: vec![
                item(vec![
                    ("user_id", text("u-1")),
                    ("started_at", number("1700000000")),
                ]),
                item(vec![
                    ("user_id", text("u-2")),
                    ("started_at", number("1700000600")),
                ]),
            ],
            crawler: "sessions-crawler",
            extra: json!({}),
            catalog_table: "ddbpsessions",
            hash_key: "user_id",
        },
        ParameterRow {
            case: "a numeric partition key, three items, and a table prefix",
            table: "ddbp_meters",
            keys: vec![("meter", KeyType::Hash, ScalarAttributeType::N)],
            items: vec![
                item(vec![("meter", number("1")), ("zone", text("north"))]),
                item(vec![("meter", number("2")), ("zone", text("south"))]),
                item(vec![("meter", number("3")), ("zone", text("east"))]),
            ],
            crawler: "meters-crawler",
            extra: json!({ "TablePrefix": "staging_" }),
            catalog_table: "staging_ddbp_meters",
            hash_key: "meter",
        },
        ParameterRow {
            case: "a binary partition key",
            table: "ddbp_digests",
            keys: vec![("digest", KeyType::Hash, ScalarAttributeType::B)],
            items: vec![item(vec![
                ("digest", AttributeValue::B(Blob::new("abc".as_bytes()))),
                ("seen", AttributeValue::Bool(true)),
            ])],
            crawler: "digests-crawler",
            extra: json!({}),
            catalog_table: "ddbp_digests",
            hash_key: "digest",
        },
    ]
}

/// Stage `items` in the DynamoDB table `name` through that service's own data plane.
async fn put_items(
    client: &aws_sdk_dynamodb::Client,
    name: &str,
    items: &[HashMap<String, AttributeValue>],
) {
    for item in items {
        client
            .put_item()
            .table_name(name)
            .set_item(Some(item.clone()))
            .send()
            .await
            .unwrap_or_else(|error| panic!("the item must be stored in {name}, got {error:?}"));
    }
}

/// Create the crawler `name` over the one DynamoDB target `table`.
async fn given_crawler(router: &MultiServiceRouter, name: &str, table: &str, extra: &Value) {
    let mut body = json!({
        "Name": name,
        "Role": ROLE,
        "DatabaseName": DATABASE,
        "Targets": { "DynamoDBTargets": [{ "Path": table }] },
    });
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            body[member] = value.clone();
        }
    }
    ok(router, "CreateCrawler", &body).await;
}

/// Start the crawl of `name`, make the finish the clock owes it due, and answer the `Crawler`
/// the read that brought it to rest reported — the read that also puts what the walk found into
/// the catalog.
async fn crawl(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
) -> Value {
    ok(router, "StartCrawler", &json!({ "Name": name })).await;
    set_due_instant(engine, already_past());
    let body = ok(router, "GetCrawler", &json!({ "Name": name })).await;
    body.get("Crawler")
        .cloned()
        .unwrap_or_else(|| panic!("GetCrawler must report a Crawler, got {body}"))
}

/// Every table the catalog holds in `database`, as `GetTables` reports them — the reader a
/// client that reads what a crawl produced uses.
async fn tables_of(router: &MultiServiceRouter, database: &str) -> Vec<Value> {
    let body = ok(router, "GetTables", &json!({ "DatabaseName": database })).await;
    body.get("TableList")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// One table property, or `None` when the table carries none of that name.
fn parameter_of(table: &Value, name: &str) -> Option<String> {
    table
        .pointer("/Parameters")
        .and_then(Value::as_object)
        .and_then(|parameters| parameters.get(name))
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// The names of the columns one table declares, in the order it declares them.
fn column_names(table: &Value) -> Vec<String> {
    table
        .pointer("/StorageDescriptor/Columns")
        .and_then(Value::as_array)
        .map(|columns| {
            columns
                .iter()
                .filter_map(|column| column.get("Name").and_then(Value::as_str))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// A crawl of a DynamoDB target writes a catalog table carrying the whole property set the
/// crawler records for such a dataset, every value of it read off this crawl's own reading.
#[tokio::test]
async fn a_dynamodb_crawl_records_the_properties_of_the_table_it_read() {
    for row in rows() {
        let case = row.case;
        let (router, engine) = emulator_with_dynamodb();
        let client = dynamodb_in(&router, REGION);
        given_dynamodb_table(&client, row.table, &row.keys).await;
        put_items(&client, row.table, &row.items).await;
        given_database(&router, DATABASE).await;
        given_crawler(&router, row.crawler, row.table, &row.extra).await;

        let crawler = crawl(&router, &engine, row.crawler).await;
        assert_eq!(
            crawler.pointer("/LastCrawl/Status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: the crawl must read its target, got {crawler}"
        );

        let listed = tables_of(&router, DATABASE).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: the crawl writes one table for the one target, got {listed:?}"
        );
        let table = &listed[0];
        assert_eq!(
            table.get("Name").and_then(Value::as_str),
            Some(row.catalog_table),
            "case {case:?}: expected the table {}, got {table}",
            row.catalog_table
        );

        // The whole property set, each value read off what the crawl itself read: the store the
        // data sits in, the attribute that addresses an item there, the records scanned, the
        // crawler that owns the definition, and that the data sits in a table.
        let expected: Vec<(&str, String)> = vec![
            (CLASSIFICATION, CLASSIFICATION_DYNAMODB.to_string()),
            (HASH_KEY, row.hash_key.to_string()),
            (RECORD_COUNT, row.items.len().to_string()),
            (UPDATED_BY_CRAWLER, row.crawler.to_string()),
            (TYPE_OF_DATA, TYPE_OF_DATA_TABLE.to_string()),
        ];
        for (property, value) in expected {
            assert_eq!(
                parameter_of(table, property).as_deref(),
                Some(value.as_str()),
                "case {case:?}: expected {property} = {value:?}, got {table}"
            );
        }

        // The key it names is one of the table's OWN columns, so a reader can drive a read of
        // the source table with it, and the location is the table the items sit in.
        let columns = column_names(table);
        assert!(
            columns.iter().any(|column| column == row.hash_key),
            "case {case:?}: the key {} must be one of the columns {columns:?}",
            row.hash_key
        );
        assert_eq!(
            table
                .pointer("/StorageDescriptor/Location")
                .and_then(Value::as_str),
            Some(format!("arn:aws:dynamodb:{REGION}:{ACCOUNT_ID}:table/{}", row.table).as_str()),
            "case {case:?}: the location is the table the items sit in, got {table}"
        );
    }
}

/// The property set does not depend on how the table is READ: `GetTable` reports the same
/// properties `GetTables` listed, because they are the definition's own.
#[tokio::test]
async fn the_properties_are_the_tables_own_however_it_is_read() {
    let (router, engine) = emulator_with_dynamodb();
    let client = dynamodb_in(&router, REGION);
    let keys = [("tenant", KeyType::Hash, ScalarAttributeType::S)];
    given_dynamodb_table(&client, "ddbp_tenants", &keys).await;
    put_items(
        &client,
        "ddbp_tenants",
        &[item(vec![("tenant", text("t-1")), ("plan", text("free"))])],
    )
    .await;
    given_database(&router, DATABASE).await;
    given_crawler(&router, "tenants-crawler", "ddbp_tenants", &json!({})).await;

    crawl(&router, &engine, "tenants-crawler").await;

    let listed = tables_of(&router, DATABASE).await;
    let listed = listed
        .first()
        .unwrap_or_else(|| panic!("the crawl must write a table, got {listed:?}"));
    let read = ok(
        &router,
        "GetTable",
        &json!({ "DatabaseName": DATABASE, "Name": "ddbp_tenants" }),
    )
    .await;
    let read = read
        .get("Table")
        .unwrap_or_else(|| panic!("GetTable must report the table, got {read}"));
    assert_eq!(
        read.get("Parameters"),
        listed.get("Parameters"),
        "one definition carries one property set, got {read} and {listed}"
    );
    assert_eq!(
        parameter_of(read, HASH_KEY).as_deref(),
        Some("tenant"),
        "the read table names the source table's partition key, got {read}"
    );
}
