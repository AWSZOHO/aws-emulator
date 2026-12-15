// SPDX-License-Identifier: CC0-1.0

//! The set this service's own check NAMES for the legacy combining member, against the set
//! that member ACCEPTS.
//!
//! One rule, pinned over every operation that carries the member rather than over one
//! recorded request: the clause that check words states the member's set with the combining
//! value spelled `ALL` — the legacy spelling of the operator — and that spelling is FIXED
//! TEXT of the clause rather than a value the API takes. So the same spelling the clause
//! names is itself refused by it, while every value the member's own enum declares is
//! served, whichever of the five surfaces carried it and whichever form that surface states
//! its clause in (`legacy_conditional_operator_refusals.rs` reads the forms back).
//!
//! It is the shape the service's other self-checked enumerated member already has — a
//! single-item write's report member, whose clause names `UPDATE_NEW` where the model
//! declares `UPDATED_NEW` — so what the clause publishes is read here as the service's own
//! rendering and never as the admissible set.
//!
//! Everything is driven over the wire, so nothing is asserted that a client could not
//! observe.

use serde_json::{json, Value};

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table every row below drives: a composite key, so a `Query` can state a key
/// condition, and the non-key attributes the legacy maps name.
const TABLE: &str = "StatedOperatorSet";

/// The set the service's own check of the member names, as that clause spells it.
const STATED_SET: &str = "[ALL, OR]";

/// The values the member's enum DECLARES — the ones the API accepts
/// (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#ConditionalOperator")` gives
/// `AND OR`).
const DECLARED: [&str; 2] = ["AND", "OR"];

/// The spellings [`STATED_SET`] names that [`DECLARED`] does not: the clause's own rendering
/// of the combining value, which no request may carry.
const STATED_ONLY: [&str; 1] = ["ALL"];

/// The clause's fixed requirement, which every refusal of the member below ends with.
fn requirement() -> String {
    format!("Member must satisfy enum value set: {STATED_SET}")
}

/// One surface the member arrives on: the operation, and a request of it carrying `operator`
/// beside a legacy map of two entries for the operator to combine. `suffix` keeps the rows
/// of one operation on keys of their own, so a served row cannot decide a later one.
type Carrier = (&'static str, fn(&str, &str) -> Value);

/// The legacy filter map a paged read narrows its result with: two entries, so the member
/// has something to combine.
fn filter_entries() -> Value {
    json!({
        "a": {"ComparisonOperator": "EQ", "AttributeValueList": [{"S": "x"}]},
        "b": {"ComparisonOperator": "EQ", "AttributeValueList": [{"S": "y"}]},
    })
}

/// The legacy `Expected` map a single-item write states its intent through: two entries,
/// each holding for an absent item, so a served row is served on its condition and not on a
/// condition nothing could meet.
fn expected_entries() -> Value {
    json!({"a": {"Exists": false}, "b": {"Exists": false}})
}

fn scan_request(operator: &str, _suffix: &str) -> Value {
    json!({"TableName": TABLE, "ConditionalOperator": operator, "ScanFilter": filter_entries()})
}

fn query_request(operator: &str, _suffix: &str) -> Value {
    json!({
        "TableName": TABLE,
        "ConditionalOperator": operator,
        "KeyConditions": {
            "pk": {"ComparisonOperator": "EQ", "AttributeValueList": [{"S": "k1"}]},
        },
        "QueryFilter": filter_entries(),
    })
}

fn put_request(operator: &str, suffix: &str) -> Value {
    json!({
        "TableName": TABLE,
        "Item": {"pk": {"S": format!("p{suffix}")}, "sk": {"S": "s"}},
        "ConditionalOperator": operator,
        "Expected": expected_entries(),
    })
}

fn delete_request(operator: &str, suffix: &str) -> Value {
    json!({
        "TableName": TABLE,
        "Key": {"pk": {"S": format!("d{suffix}")}, "sk": {"S": "s"}},
        "ConditionalOperator": operator,
        "Expected": expected_entries(),
    })
}

fn update_request(operator: &str, suffix: &str) -> Value {
    json!({
        "TableName": TABLE,
        "Key": {"pk": {"S": format!("u{suffix}")}, "sk": {"S": "s"}},
        "AttributeUpdates": {"c": {"Action": "PUT", "Value": {"S": "z"}}},
        "ConditionalOperator": operator,
        "Expected": expected_entries(),
    })
}

/// Every surface the member arrives on: the table WALK and the KEYED read, which carry it
/// beside the filter map they narrow their result with, and the three single-item writes,
/// which carry it beside the `Expected` map they state their intent through.
const CARRIERS: [Carrier; 5] = [
    ("Scan", scan_request),
    ("Query", query_request),
    ("PutItem", put_request),
    ("DeleteItem", delete_request),
    ("UpdateItem", update_request),
];

/// The suffix the refused rows build their keys from, so the key the read-back below names is
/// the one those rows really sent rather than a second spelling of it.
const REFUSED_SUFFIX: &str = "no";

/// An emulator holding one active table and one item for the keyed read to find.
async fn seeded() -> smithy_server_runtime::MultiServiceRouter {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [
                {"AttributeName": "pk", "KeyType": "HASH"},
                {"AttributeName": "sk", "KeyType": "RANGE"},
            ],
            "AttributeDefinitions": [
                {"AttributeName": "pk", "AttributeType": "S"},
                {"AttributeName": "sk", "AttributeType": "S"},
            ],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "the stated-set table", TABLE).await;
    ok(
        &router,
        "PutItem",
        json!({
            "TableName": TABLE,
            "Item": {"pk": {"S": "k1"}, "sk": {"S": "s1"}, "a": {"S": "x"}, "b": {"S": "y"}},
        }),
    )
    .await;
    router
}

#[tokio::test]
async fn the_set_the_clause_names_is_not_the_set_the_member_accepts() {
    let router = seeded().await;

    for (operation, request) in CARRIERS {
        // The spelling the clause itself names is a value of no enum, so the clause refuses
        // it — naming the same set it named the spelling in.
        for value in STATED_ONLY {
            let case = format!("{operation} carrying {value:?}, a spelling only the clause names");
            let (status, answered) = call(&router, operation, request(value, REFUSED_SUFFIX)).await;
            let stated = message(&answered);
            assert_eq!(
                (status, error_code(&answered).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected the value-set refusal, got {status} with {answered}"
            );
            assert!(
                stated.ends_with(&requirement()),
                "case {case:?}: expected a clause naming {STATED_SET}, got {stated:?}"
            );
        }
        // Every value the member's enum declares is served, however the clause spells the
        // set — the rendering above is the message's and not the admission rule's.
        for (index, value) in DECLARED.iter().enumerate() {
            let case = format!("{operation} carrying the declared {value:?}");
            let suffix = index.to_string();
            let (status, answered) = call(&router, operation, request(value, &suffix)).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected it served, got {status} with {answered}"
            );
        }
    }

    // The refused write above stored nothing: the key its rejected request named holds no
    // item, so the refusal is a refusal and not a write carrying a message. The key is read out
    // of that very request, so the two cannot name different ones.
    let refused_put = put_request(STATED_ONLY[0], REFUSED_SUFFIX);
    let answered = ok(
        &router,
        "GetItem",
        json!({ "TableName": TABLE, "Key": refused_put["Item"].clone() }),
    )
    .await;
    assert!(
        answered.get("Item").is_none(),
        "case \"the key the refused PutItem named\": expected no stored item, got {answered}"
    );
}
