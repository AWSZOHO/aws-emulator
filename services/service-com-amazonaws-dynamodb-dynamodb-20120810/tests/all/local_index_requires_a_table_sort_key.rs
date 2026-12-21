// SPDX-License-Identifier: CC0-1.0

//! The TABLE key schema a LOCAL secondary index needs under it.
//!
//! RULE: a local secondary index "has the same partition key as the table, but a different sort
//! key" (the `LocalSecondaryIndex` doc), so it can only be declared on a table whose own
//! primary key states a sort key for the index's to differ from. A `CreateTable` that declares
//! one over a table keyed on its partition key ALONE is refused `400 ValidationException` with
//! the fixed sentence "One or more parameter values were invalid: Table KeySchema does not have
//! a range key, which is required when specifying a LocalSecondaryIndex", and nothing of the
//! request is stored — the table the create would have made is not there to find.
//!
//! The rows span what the rule generalises over: how many local indexes the declaration
//! carries, which attribute each of them sorts on, and what else it declares beside them (a
//! global secondary index, which needs no sort key of the table's). The controls are the same
//! declarations over a table whose key schema DOES state a sort key, and a table keyed on its
//! partition key alone that declares no local index at all — both served.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The sentence a declaration of a local index over a sort-keyless table is refused with.
const WITHOUT_A_RANGE_KEY: &str = "One or more parameter values were invalid: Table KeySchema \
                                   does not have a range key, which is required when specifying \
                                   a LocalSecondaryIndex";

/// One local secondary index keyed on the table's partition key and `sort_key`.
fn local_index(name: &str, sort_key: &str) -> Value {
    json!({
        "IndexName": name,
        "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"},
                      {"AttributeName": sort_key, "KeyType": "RANGE"}],
        "Projection": {"ProjectionType": "KEYS_ONLY"},
    })
}

/// One global secondary index, which needs no sort key of the table's.
fn global_index(name: &str) -> Value {
    json!({
        "IndexName": name,
        "KeySchema": [{"AttributeName": "gk", "KeyType": "HASH"}],
        "Projection": {"ProjectionType": "KEYS_ONLY"},
    })
}

/// Every attribute `key_schema` lists, in the order it lists them.
fn keyed_attributes(key_schema: &Value) -> Vec<String> {
    key_schema
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|element| {
            element["AttributeName"]
                .as_str()
                .map(std::string::ToString::to_string)
        })
        .collect()
}

/// A create of `name` keyed on `key_schema`, carrying `members` beside it, whose
/// `AttributeDefinitions` are exactly the attributes the table and its indexes key on — the
/// list a declaration has to state, no wider ("some AttributeDefinitions are not used" is the
/// refusal for a wider one).
fn create(name: &str, key_schema: Value, members: Value) -> Value {
    let mut keyed: Vec<String> = keyed_attributes(&key_schema);
    for member in ["LocalSecondaryIndexes", "GlobalSecondaryIndexes"] {
        for index in members[member].as_array().cloned().unwrap_or_default() {
            keyed.extend(keyed_attributes(&index["KeySchema"]));
        }
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let definitions: Vec<Value> = keyed
        .into_iter()
        .filter(|name| seen.insert(name.clone()))
        .map(|name| json!({"AttributeName": name, "AttributeType": "S"}))
        .collect();
    let mut request = json!({
        "TableName": name,
        "BillingMode": "PAY_PER_REQUEST",
        "KeySchema": key_schema,
        "AttributeDefinitions": definitions,
    });
    for (member, value) in members.as_object().cloned().unwrap_or_default() {
        request[member] = value;
    }
    request
}

/// The key schema of a table keyed on its partition key alone.
fn partition_key_only() -> Value {
    json!([{"AttributeName": "pk", "KeyType": "HASH"}])
}

/// The key schema of a table whose primary key states a sort key too.
fn with_a_sort_key() -> Value {
    json!([{"AttributeName": "pk", "KeyType": "HASH"},
           {"AttributeName": "sk", "KeyType": "RANGE"}])
}

/// The declarations the rows drive, each as the members they carry beside the key schema.
fn declarations() -> Vec<(&'static str, Value)> {
    vec![
        (
            "one local index",
            json!({"LocalSecondaryIndexes": [local_index("by-lk", "lk")]}),
        ),
        (
            "two local indexes sorting on different attributes",
            json!({"LocalSecondaryIndexes": [
                local_index("by-lk", "lk"),
                local_index("by-mk", "mk"),
            ]}),
        ),
        (
            "a local index beside a global one",
            json!({
                "LocalSecondaryIndexes": [local_index("by-lk", "lk")],
                "GlobalSecondaryIndexes": [global_index("by-gk")],
            }),
        ),
    ]
}

#[tokio::test]
async fn a_local_index_over_a_table_with_no_sort_key_is_refused_and_stores_nothing() {
    let router = emulator();
    for (row, (case, members)) in declarations().into_iter().enumerate() {
        let name = format!("lsi-no-range-{row}");
        let (status, refused) = call(
            &router,
            "CreateTable",
            create(&name, partition_key_only(), members),
        )
        .await;
        assert_eq!(
            (status, error_code(&refused), message(&refused)),
            (
                400,
                "ValidationException".to_string(),
                WITHOUT_A_RANGE_KEY.to_string()
            ),
            "case {case:?}: expected the sort-key refusal, got {status} with {refused}"
        );

        let (status, described) = call(&router, "DescribeTable", json!({"TableName": name})).await;
        assert_eq!(
            (status, error_code(&described), message(&described)),
            (
                400,
                "ResourceNotFoundException".to_string(),
                format!("Requested resource not found: Table: {name} not found")
            ),
            "case {case:?}: expected no table to have been created, got {status} with \
             {described}"
        );
    }
}

#[tokio::test]
async fn the_same_declarations_over_a_table_with_a_sort_key_are_served() {
    // The CONTROL: the same declarations over a key schema that DOES state a sort key, so the
    // refusals above are about the table's key schema and not about the indexes themselves.
    let router = emulator();
    for (row, (case, members)) in declarations().into_iter().enumerate() {
        let name = format!("lsi-with-range-{row}");
        let created = ok(
            &router,
            "CreateTable",
            create(&name, with_a_sort_key(), members),
        )
        .await;
        assert!(
            created["TableDescription"]["LocalSecondaryIndexes"]
                .as_array()
                .is_some_and(|indexes| !indexes.is_empty()),
            "case {case:?}: the create reports the local indexes it declared, got {created}"
        );
        let described = describe_when_active(&router, case, &name).await;
        assert!(
            described["LocalSecondaryIndexes"]
                .as_array()
                .is_some_and(|indexes| !indexes.is_empty()),
            "case {case:?}: a later read reports them too, got {described}"
        );
    }
}

#[tokio::test]
async fn a_table_with_no_sort_key_and_no_local_index_is_served() {
    // The other control: the sort key is required by the LOCAL index alone, so a table keyed
    // on its partition key with a GLOBAL index — or with no index at all — is created.
    let router = emulator();
    for (row, (case, members)) in [
        ("no index at all", json!({})),
        (
            "a global secondary index",
            json!({"GlobalSecondaryIndexes": [global_index("by-gk")]}),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("lsi-absent-{row}");
        let created = ok(
            &router,
            "CreateTable",
            create(&name, partition_key_only(), members),
        )
        .await;
        assert_eq!(
            created["TableDescription"]["TableName"],
            json!(name),
            "case {case:?}: expected the table to be created, got {created}"
        );
    }
}
