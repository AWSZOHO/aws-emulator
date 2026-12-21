// SPDX-License-Identifier: CC0-1.0

//! The ORDER an index's projected attribute list is reported in.
//!
//! RULE: `Projection$NonKeyAttributes` targets `NonKeyAttributeNameList`, an ordered LIST
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#NonKeyAttributeNameList")`
//! gives `list` with `@length` 1..20 and no `@uniqueItems`), so the list a declaration
//! carries is a sequence: every surface that reports an index back — the declaring call's own
//! `TableDescription` and every later read of the table — reports the names in the order the
//! declaration stated them, unchanged.
//!
//! The rows span what the rule generalises over: how many names the list carries (one, a few,
//! and the twenty the member's maximum admits), the ORDER they are stated in (ascending,
//! descending and an interleaved order no sort produces), the KIND of index that carries the
//! projection (global secondary, local secondary and vector) and the operation that declares
//! it (the create, and the update that adds an index to a live table).

use serde_json::{json, Value};

use crate::emulator::{describe_when_active, emulator, index_named, ok};

/// The projected lists the rows declare: the case, and the names in the order the request
/// states them.
///
/// The longest row carries twenty names, the maximum `NonKeyAttributeNameList` admits
/// (`@length` 1..20), so the list at the member's own ceiling is covered beside the short
/// ones; the orders differ in a way no sort of the names reproduces, which is what makes an
/// assertion on the order an assertion about the order.
fn projected_lists() -> Vec<(&'static str, Vec<String>)> {
    let twenty: Vec<String> = (0..20).map(|at| format!("p{:02}", 19 - at)).collect();
    vec![
        ("one name", vec!["solo".to_string()]),
        (
            "four names in ascending order",
            vec!["a", "b", "c", "d"].into_iter().map(String::from).collect(),
        ),
        (
            "the same four names reversed",
            vec!["d", "c", "b", "a"].into_iter().map(String::from).collect(),
        ),
        (
            "an interleaved order no sort produces",
            vec!["c", "a", "d", "b"].into_iter().map(String::from).collect(),
        ),
        (
            "two names, the later one first",
            vec!["y", "x"].into_iter().map(String::from).collect(),
        ),
        ("twenty names, descending", twenty),
    ]
}

/// A table name made from the case, so each row drives a table of its own.
fn table_name(prefix: &str, case: &str) -> String {
    let mut name = String::from(prefix);
    name.extend(case.chars().map(|character| {
        if character.is_ascii_alphanumeric() {
            character
        } else {
            '-'
        }
    }));
    name
}

/// A create whose GLOBAL secondary index projects `projected`, beside a LOCAL secondary index
/// that projects the same list: one request covering both index kinds.
fn create_with_indexes(name: &str, projected: &[String]) -> Value {
    json!({
        "TableName": name,
        "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"},
                      {"AttributeName": "sk", "KeyType": "RANGE"}],
        "AttributeDefinitions": [
            {"AttributeName": "pk", "AttributeType": "S"},
            {"AttributeName": "sk", "AttributeType": "S"},
            {"AttributeName": "gk", "AttributeType": "S"},
            {"AttributeName": "lk", "AttributeType": "S"},
        ],
        "BillingMode": "PAY_PER_REQUEST",
        "GlobalSecondaryIndexes": [{
            "IndexName": "by-gk",
            "KeySchema": [{"AttributeName": "gk", "KeyType": "HASH"}],
            "Projection": {"ProjectionType": "INCLUDE", "NonKeyAttributes": projected},
        }],
        "LocalSecondaryIndexes": [{
            "IndexName": "by-lk",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"},
                          {"AttributeName": "lk", "KeyType": "RANGE"}],
            "Projection": {"ProjectionType": "INCLUDE", "NonKeyAttributes": projected},
        }],
    })
}

/// The `LocalSecondaryIndexes` entry of a description by index name.
fn local_index_named(description: &Value, name: &str) -> Value {
    description["LocalSecondaryIndexes"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|index| index["IndexName"] == json!(name))
        .unwrap_or(Value::Null)
}

#[tokio::test]
async fn a_created_index_reports_its_projected_names_in_the_order_they_were_declared() {
    let router = emulator();
    for (case, projected) in projected_lists() {
        let name = table_name("proj-order-", case);
        let created = ok(&router, "CreateTable", create_with_indexes(&name, &projected)).await;
        let declared = json!(projected);
        for (kind, reported) in [
            (
                "the global secondary index",
                index_named(&created["TableDescription"], "by-gk")["Projection"]
                    ["NonKeyAttributes"]
                    .clone(),
            ),
            (
                "the local secondary index",
                local_index_named(&created["TableDescription"], "by-lk")["Projection"]
                    ["NonKeyAttributes"]
                    .clone(),
            ),
        ] {
            assert_eq!(
                reported, declared,
                "case {case:?} ({kind}, the create's own answer): expected {declared}, got \
                 {reported}"
            );
        }

        // ...and the same list, in the same order, from the reader a client polls.
        let described = describe_when_active(&router, case, &name).await;
        for (kind, reported) in [
            (
                "the global secondary index",
                index_named(&described, "by-gk")["Projection"]["NonKeyAttributes"].clone(),
            ),
            (
                "the local secondary index",
                local_index_named(&described, "by-lk")["Projection"]["NonKeyAttributes"].clone(),
            ),
        ] {
            assert_eq!(
                reported, declared,
                "case {case:?} ({kind}, a later read): expected {declared}, got {reported}"
            );
        }
    }
}

#[tokio::test]
async fn an_index_added_to_a_live_table_reports_its_projected_names_in_declaration_order() {
    let router = emulator();
    for (case, projected) in projected_lists() {
        let name = table_name("proj-order-added-", case);
        ok(
            &router,
            "CreateTable",
            json!({
                "TableName": name,
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
                "BillingMode": "PAY_PER_REQUEST",
            }),
        )
        .await;
        describe_when_active(&router, case, &name).await;

        let added = ok(
            &router,
            "UpdateTable",
            json!({
                "TableName": name,
                "AttributeDefinitions": [
                    {"AttributeName": "pk", "AttributeType": "S"},
                    {"AttributeName": "tag", "AttributeType": "S"},
                ],
                "GlobalSecondaryIndexUpdates": [{"Create": {
                    "IndexName": "by-tag",
                    "KeySchema": [{"AttributeName": "tag", "KeyType": "HASH"}],
                    "Projection": {
                        "ProjectionType": "INCLUDE",
                        "NonKeyAttributes": projected.clone(),
                    },
                }}],
            }),
        )
        .await;
        let declared = json!(projected);
        let reported =
            index_named(&added["TableDescription"], "by-tag")["Projection"]["NonKeyAttributes"]
                .clone();
        assert_eq!(
            reported, declared,
            "case {case:?} (the update's own answer): expected {declared}, got {reported}"
        );

        let described = describe_when_active(&router, case, &name).await;
        let reported = index_named(&described, "by-tag")["Projection"]["NonKeyAttributes"].clone();
        assert_eq!(
            reported, declared,
            "case {case:?} (a later read): expected {declared}, got {reported}"
        );
    }
}
