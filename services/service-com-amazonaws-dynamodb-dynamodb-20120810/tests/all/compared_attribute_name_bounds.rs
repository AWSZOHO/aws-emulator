// SPDX-License-Identifier: CC0-1.0

//! WHICH attribute names a request may only COMPARE against, and what a filter naming one
//! answers.
//!
//! RULE: an attribute name a request names for COMPARISON ALONE — nothing is stored under it —
//! is admitted at every length the model declares for one (`smithy_query(query="shape",
//! shape="com.amazonaws.dynamodb#AttributeName")` gives `@length` 0..65535), the name of NO
//! BYTES included, and a read whose filter names it is SERVED: no item carries an attribute of
//! that name, so the filter matches nothing and the read answers the items it walked
//! (`Count` 0, `Items` empty, `ScannedCount` the items scanned). Only a name PAST that maximum
//! is refused, with the bound's own sentence — `Attribute name is too large, must be less than
//! 65536 bytes` — which states the first size that is too large and nothing of the name.
//!
//! Where the same name would hold a STORED attribute, the name of no bytes names no attribute
//! anything could be held at and the request is refused `Empty attribute name`
//! (`tests/all/attribute_name_bounds_across_surfaces.rs` drives that half over every write
//! surface); this suite drives the comparison half and the cross-check that a write under the
//! same name is still refused.
//!
//! The rows are a TABLE over what the rule generalises over: the POSITION the compared name
//! sits in (the key of a legacy filter map, a map key inside a value such a filter compares, a
//! map key inside a value a filter EXPRESSION binds), the operation that carries it (a table
//! walk, a keyed read's paged twin, a filtered export), and the LENGTH of the name — no bytes,
//! one byte, the maximum in ASCII, the maximum in two-byte characters, and one byte past it, so
//! the unit the bound is counted in is pinned as BYTES rather than characters.
//!
//! Every call is driven over the wire (`POST /` with
//! `X-Amz-Target: DynamoDB_20120810.<OperationName>`) through the same `MultiServiceRouter` the
//! emulator's front doors use.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_dynamodb_dynamodb_20120810::state;

use crate::emulator::{
    call, call_in, describe_when_active, emulator, error_code, message, ok, ok_in, REGION,
};

/// The longest an attribute NAME may be, in bytes (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#AttributeName")` gives `@length` 0..65535).
const MAX_ATTRIBUTE_NAME_BYTES: usize = 65535;

/// The table every row filters, and the three items it holds — so a served read reports a
/// `ScannedCount` the store decided rather than a constant.
const TABLE: &str = "ComparedNames";
const ITEMS: usize = 3;

/// AWS's sentence for a name past the bound: the first size that is too large, with no member
/// path and nothing of the name it refused.
fn too_large() -> String {
    format!(
        "Attribute name is too large, must be less than {} bytes",
        MAX_ATTRIBUTE_NAME_BYTES + 1
    )
}

/// The head of a message, so no assertion prints 64 KB of name.
fn head_of(text: &str) -> String {
    let head: String = text.chars().take(160).collect();
    if head.len() < text.len() {
        format!("{head}… [{} bytes]", text.len())
    } else {
        head
    }
}

/// Every length a compared name is driven at: the two ends of the declared bound, a short
/// name, and the first length past it — in both units, so the bound is counted in bytes.
fn lengths() -> Vec<(String, String)> {
    vec![
        ("no bytes at all".to_string(), String::new()),
        ("one byte".to_string(), "a".to_string()),
        (
            "the maximum in ASCII".to_string(),
            "m".repeat(MAX_ATTRIBUTE_NAME_BYTES),
        ),
        (
            "the maximum in two-byte characters".to_string(),
            // 'é' is two bytes in UTF-8, so half as many characters reach the same byte count.
            "é".repeat(MAX_ATTRIBUTE_NAME_BYTES / 2),
        ),
        (
            "one byte past the maximum".to_string(),
            "m".repeat(MAX_ATTRIBUTE_NAME_BYTES + 1),
        ),
    ]
}

/// Whether `name` is past the bound the model declares, counted in BYTES.
fn past_the_bound(name: &str) -> bool {
    name.len() > MAX_ATTRIBUTE_NAME_BYTES
}

/// The table the rows filter, with [`ITEMS`] items written into it.
async fn seeded(router: &MultiServiceRouter) {
    ok(
        router,
        "CreateTable",
        json!({
            "TableName": TABLE,
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(router, "the filtered table", TABLE).await;
    for at in 0..ITEMS {
        ok(
            router,
            "PutItem",
            json!({"TableName": TABLE,
                   "Item": {"pk": {"S": format!("item-{at}")}, "doc": {"M": {"held": {"S": "v"}}}}}),
        )
        .await;
    }
}

/// Every READ position a compared name sits in, as the request that carries it there.
fn reads(name: &str) -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "the key of a legacy scan filter",
            "Scan",
            json!({"TableName": TABLE,
                   "ScanFilter": {name: {"ComparisonOperator": "EQ",
                                         "AttributeValueList": [{"S": "v"}]}}}),
        ),
        (
            "a map key inside a value a legacy scan filter compares",
            "Scan",
            json!({"TableName": TABLE,
                   "ScanFilter": {"doc": {"ComparisonOperator": "EQ",
                                          "AttributeValueList": [{"M": {name: {"S": "v"}}}]}}}),
        ),
        (
            "a map key inside a value a filter expression binds",
            "Scan",
            json!({"TableName": TABLE,
                   "FilterExpression": "doc = :compared",
                   "ExpressionAttributeValues": {":compared": {"M": {name: {"S": "v"}}}}}),
        ),
        (
            "the key of a legacy query filter",
            "Query",
            json!({"TableName": TABLE,
                   "KeyConditions": {"pk": {"ComparisonOperator": "EQ",
                                            "AttributeValueList": [{"S": "item-0"}]}},
                   "QueryFilter": {name: {"ComparisonOperator": "EQ",
                                          "AttributeValueList": [{"S": "v"}]}}}),
        ),
        (
            "a map key inside a value a query's filter expression binds",
            "Query",
            json!({"TableName": TABLE,
                   "KeyConditionExpression": "pk = :pk",
                   "FilterExpression": "doc = :compared",
                   "ExpressionAttributeValues": {":pk": {"S": "item-0"},
                                                 ":compared": {"M": {name: {"S": "v"}}}}}),
        ),
    ]
}

#[tokio::test]
async fn a_filter_naming_an_admitted_attribute_name_is_served_and_matches_nothing() {
    let router = emulator();
    seeded(&router).await;

    for (case, name) in lengths() {
        for (position, operation, request) in reads(&name) {
            let case = format!("{case}: {position} ({operation})");
            let (status, answered) = call(&router, operation, request).await;
            if past_the_bound(&name) {
                assert_eq!(
                    (status, error_code(&answered), head_of(&message(&answered))),
                    (400, "ValidationException".to_string(), head_of(&too_large())),
                    "case {case:?}: expected the bound's own sentence, got {status} with \
                     {head:?}",
                    head = head_of(&answered.to_string())
                );
                continue;
            }
            // Inside the bound the read is SERVED: the filter names an attribute no item
            // carries, so nothing matches and the walk still reports what it scanned.
            assert_eq!(
                (status, answered["Count"].clone(), answered["Items"].clone()),
                (200, json!(0), json!([])),
                "case {case:?}: expected the read to be served and match nothing, got {status} \
                 with {head:?}",
                head = head_of(&answered.to_string())
            );
            assert!(
                answered["ScannedCount"].as_u64().is_some_and(|scanned| scanned >= 1),
                "case {case:?}: expected the read to report the entries it scanned, got {head:?}",
                head = head_of(&answered.to_string())
            );
        }
    }

    // A table walk with no filter at all still answers every item, so the rows above matched
    // nothing because of the attribute they named and not because the store was emptied.
    let walked = ok(&router, "Scan", json!({"TableName": TABLE})).await;
    assert_eq!(
        walked["Count"].clone(),
        json!(ITEMS),
        "case \"the unfiltered walk\": expected every item, got {walked}"
    );
}

#[tokio::test]
async fn a_write_under_the_same_name_of_no_bytes_is_still_refused() {
    let router = emulator();
    seeded(&router).await;

    // The cross-check that makes the rule above about COMPARING rather than about the name:
    // the same empty name, in the positions a request STORES an attribute under, is refused.
    let stored: Vec<(&str, &str, Value)> = vec![
        (
            "an item's own attribute",
            "PutItem",
            json!({"TableName": TABLE, "Item": {"pk": {"S": "stored"}, "": {"S": "v"}}}),
        ),
        (
            "a map key inside a stored item",
            "PutItem",
            json!({"TableName": TABLE,
                   "Item": {"pk": {"S": "stored"}, "doc": {"M": {"": {"S": "v"}}}}}),
        ),
        (
            "a legacy per-attribute update's name",
            "UpdateItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": "stored"}},
                   "AttributeUpdates": {"": {"Action": "PUT", "Value": {"S": "v"}}}}),
        ),
    ];
    for (case, operation, request) in stored {
        let (status, answered) = call(&router, operation, request).await;
        assert_eq!(
            (status, error_code(&answered)),
            (400, "ValidationException".to_string()),
            "case {case:?}: expected a write under a name of no bytes to be refused, got \
             {status} with {answered}"
        );
        assert!(
            message(&answered).ends_with("Empty attribute name"),
            "case {case:?}: expected the sentence for a name nothing can be held at, got {:?}",
            message(&answered)
        );
    }

    // Nothing the refused writes asked for was written.
    let read = ok(
        &router,
        "GetItem",
        json!({"TableName": TABLE, "Key": {"pk": {"S": "stored"}}, "ConsistentRead": true}),
    )
    .await;
    assert!(
        read.get("Item").is_none(),
        "case \"the refused writes\": expected nothing stored, got {read}"
    );
}

/// One `FilterSpecification` whose bound value carries `name` as a map key, referenced by a
/// filter so the token it defines is one the expression uses.
fn export_filter(name: &str) -> Value {
    json!({
        "FilterExpression": "doc = :compared",
        "ExpressionAttributeValues": {":compared": {"M": {name: {"S": "v"}}}},
    })
}

#[tokio::test]
async fn the_export_surface_states_a_compared_name_refusal_under_its_own_opening() {
    let router = emulator();
    seeded(&router).await;

    // The export reads the same criteria languages a read does, so the same rule holds for
    // the names its filter compares — and the SENTENCE it states them under is the opening
    // this surface states its own request refusals with.
    let refused = format!("Invalid Request: {}", too_large());
    for (case, name, expected) in [
        (
            "a map key past the bound",
            "m".repeat(MAX_ATTRIBUTE_NAME_BYTES + 1),
            Some(refused.clone()),
        ),
        ("a map key of no bytes", String::new(), None),
        (
            "a map key at the bound",
            "m".repeat(MAX_ATTRIBUTE_NAME_BYTES),
            None,
        ),
    ] {
        let (status, answered) = call_in(
            &router,
            REGION,
            "ExportTableToPointInTime",
            json!({
                "TableArn": state::table_arn(REGION, "ComparedNames.Absent"),
                "S3Bucket": "compared-names",
                "ClientToken": format!("compared-{}", name.len()),
                "FilterSpecification": export_filter(&name),
            }),
        )
        .await;
        let (code, stated) = match expected {
            Some(stated) => ("ValidationException".to_string(), stated),
            // A name the criteria only compare against is admitted, so what answers the
            // request is the TABLE it addressed — which this account does not hold.
            None => (
                "TableNotFoundException".to_string(),
                format!(
                    "Table not found: {}",
                    state::table_arn(REGION, "ComparedNames.Absent")
                ),
            ),
        };
        assert_eq!(
            (status, error_code(&answered), head_of(&message(&answered))),
            (400, code, head_of(&stated)),
            "case {case:?}: expected {want:?}, got {status} with {head:?}",
            want = head_of(&stated),
            head = head_of(&answered.to_string())
        );
    }

    // No row started an export: every refusal and every miss recorded nothing.
    let listed = ok_in(&router, REGION, "ListExports", json!({})).await;
    assert_eq!(
        listed["ExportSummaries"],
        json!([]),
        "case \"the rows recorded nothing\": expected an empty catalogue, got {listed}"
    );
}
