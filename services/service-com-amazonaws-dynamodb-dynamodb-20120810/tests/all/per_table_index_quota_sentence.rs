// SPDX-License-Identifier: CC0-1.0

//! The SENTENCE a per-table index quota is refused with, end to end over the wire, for
//! every kind of index a table carries.
//!
//! RULE: a request declaring more indexes of one KIND than a table may carry is refused
//! HTTP 400 `ValidationException` with this service's parameter-value clause over the
//! sentence AWS words for that kind of index, whose only variable part is the quota in
//! force. The wording is the kind's own and is never borrowed from another kind: the local
//! secondary quota counts the indexes (`Number of LocalSecondaryIndexes exceeds per-table
//! limit of <limit>`), while the global secondary and vector quotas state that kind's own
//! count (`<Kind> count exceeds the per-table limit of <limit>`). Nothing of how many the
//! request sent, nothing of which declaration was the one too many, and nothing stored: the
//! table the refused create named is still absent.
//!
//! The rows span the three kinds of index a table carries, each with its own published
//! per-table quota, and each is driven one past that quota and well past it — the sentence
//! states the quota, so it reads the same however far past the list went. Every row is also
//! driven AT the quota, which is not this refusal at all, so the rows are about the bound
//! and not about declaring indexes.
//!
//! The members a RESTORE declares the same indexes in are covered by
//! `secondary_index_declaration_limits`, and a vector index's search-schema and dimension
//! rules by `vector_index_declaration_limits`; what is pinned here is that each kind states
//! ITS OWN sentence for the one quota rule.

use serde_json::{json, Value};

use crate::emulator::{call, emulator, error_code, message};

/// The clause every refusal of a parameter value in this service opens with.
const INVALID_PARAMETER: &str = "One or more parameter values were invalid";

/// The part of every one of these sentences that is the quota itself, which a declaration
/// AT the limit must not earn.
const QUOTA_CLAUSE: &str = "per-table limit";

/// The sentence the LOCAL secondary quota is stated in.
fn local_exceeds_limit(limit: usize) -> String {
    format!("{INVALID_PARAMETER}: Number of LocalSecondaryIndexes exceeds {QUOTA_CLAUSE} of {limit}")
}

/// The sentence the GLOBAL secondary quota is stated in.
fn global_exceeds_limit(limit: usize) -> String {
    format!(
        "{INVALID_PARAMETER}: GlobalSecondaryIndex count exceeds the {QUOTA_CLAUSE} of {limit}"
    )
}

/// The sentence the VECTOR index quota is stated in.
fn vector_exceeds_limit(limit: usize) -> String {
    format!("{INVALID_PARAMETER}: VectorIndex count exceeds the {QUOTA_CLAUSE} of {limit}")
}

/// The `AttributeDefinitions` a table keyed `pk`/`sk` needs for `spares` spare attributes.
fn definitions(spares: usize) -> Value {
    let mut declared = vec![
        json!({"AttributeName": "pk", "AttributeType": "S"}),
        json!({"AttributeName": "sk", "AttributeType": "S"}),
    ];
    declared.extend((0..spares).map(|which| {
        json!({"AttributeName": format!("alt{which}"), "AttributeType": "S"})
    }));
    Value::Array(declared)
}

/// `count` global secondary index declarations, each keyed on a spare attribute.
fn global_indexes(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|which| {
                json!({
                    "IndexName": format!("gsi{which}"),
                    "KeySchema": [{"AttributeName": format!("alt{which}"), "KeyType": "HASH"}],
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                })
            })
            .collect(),
    )
}

/// `count` local secondary index declarations over the table's own partition key.
fn local_indexes(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|which| {
                json!({
                    "IndexName": format!("lsi{which}"),
                    "KeySchema": [
                        {"AttributeName": "pk", "KeyType": "HASH"},
                        {"AttributeName": format!("alt{which}"), "KeyType": "RANGE"},
                    ],
                    "Projection": {"ProjectionType": "ALL"},
                })
            })
            .collect(),
    )
}

/// `count` vector index declarations, each over a vector attribute of its own.
fn vector_indexes(count: usize) -> Value {
    Value::Array(
        (0..count)
            .map(|which| {
                json!({
                    "IndexName": format!("vec{which}"),
                    "VectorAttribute": {"AttributeName": format!("emb{which}")},
                    "Dimensions": 8,
                    "DistanceFunction": "COSINE",
                    "Projection": {"ProjectionType": "KEYS_ONLY"},
                })
            })
            .collect(),
    )
}

/// One row of the quota table: the member a table's indexes of this kind are declared in,
/// the sentence that kind states its quota in, the published per-table quota, and how the
/// declarations are built.
struct QuotaCase {
    case: &'static str,
    member: &'static str,
    stated: fn(usize) -> String,
    limit: usize,
    declarations: fn(usize) -> Value,
}

/// Every kind of index a table carries, with the per-table quota each one has: "You can
/// define a maximum of 5 local secondary indexes per table" and 20 global secondary indexes
/// ("Service, Account, and Table Quotas" in the Amazon DynamoDB Developer Guide), and the 5
/// vector indexes this service holds `CreateTable$VectorIndexes` to.
const QUOTA_CASES: &[QuotaCase] = &[
    QuotaCase {
        case: "a table's global secondary indexes",
        member: "GlobalSecondaryIndexes",
        stated: global_exceeds_limit,
        limit: 20,
        declarations: global_indexes,
    },
    QuotaCase {
        case: "a table's local secondary indexes",
        member: "LocalSecondaryIndexes",
        stated: local_exceeds_limit,
        limit: 5,
        declarations: local_indexes,
    },
    QuotaCase {
        case: "a table's vector indexes",
        member: "VectorIndexes",
        stated: vector_exceeds_limit,
        limit: 5,
        declarations: vector_indexes,
    },
];

/// A `CreateTable` body for `name`, keyed `pk` HASH / `sk` RANGE, declaring `count` indexes
/// in this row's member and the spare attributes they key on.
fn create_with(name: &str, row: &QuotaCase, count: usize) -> Value {
    let mut request = json!({
        "TableName": name,
        "BillingMode": "PAY_PER_REQUEST",
        "KeySchema": [
            {"AttributeName": "pk", "KeyType": "HASH"},
            {"AttributeName": "sk", "KeyType": "RANGE"},
        ],
        "AttributeDefinitions": definitions(count),
    });
    request[row.member] = (row.declarations)(count);
    request
}

#[tokio::test]
async fn an_index_list_past_the_per_table_quota_states_that_kinds_own_sentence() {
    let router = emulator();

    for row in QUOTA_CASES {
        // One past the quota and well past it: the sentence states the quota, so it reads
        // the same however far past the list went.
        for count in [row.limit + 1, row.limit * 3] {
            let name = format!("Quota{}{count}", row.member);
            let (status, body) = call(&router, "CreateTable", create_with(&name, row, count)).await;
            let (code, stated) = (error_code(&body), message(&body));
            assert_eq!(
                (status, code.as_str()),
                (400, "ValidationException"),
                "case {:?} with {count} indexes: expected 400 ValidationException, got {status} \
                 {code} with {stated:?}",
                row.case
            );
            assert_eq!(
                stated,
                (row.stated)(row.limit),
                "case {:?} with {count} indexes: expected this kind's own quota sentence, got \
                 {stated:?}",
                row.case
            );
            // A refused declaration stores nothing: the name it named is still free.
            let (described, missed) =
                call(&router, "DescribeTable", json!({"TableName": name})).await;
            assert_eq!(
                (described, error_code(&missed).as_str()),
                (400, "ResourceNotFoundException"),
                "case {:?} with {count} indexes: a refused create stores no table, got \
                 {described} with {missed}",
                row.case
            );
        }

        // AT the quota the declaration is not refused for its COUNT at all, whatever else
        // the request answers — which is what makes the rows above about the bound.
        let name = format!("AtQuota{}", row.member);
        let (status, body) = call(&router, "CreateTable", create_with(&name, row, row.limit)).await;
        let stated = message(&body);
        assert!(
            !stated.contains(QUOTA_CLAUSE),
            "case {:?} with {} indexes: a list AT the quota is not past it, got {status} with \
             {stated:?}",
            row.case,
            row.limit
        );
    }
}
