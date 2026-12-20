// SPDX-License-Identifier: CC0-1.0

//! WHAT a request may name an ATTRIBUTE: every member whose key or map key is an attribute
//! name is held to one rule, whichever operation carried it.
//!
//! RULE: an attribute name is at most [`MAX_ATTRIBUTE_NAME_BYTES`] bytes long — the bound the
//! model declares on the shape every member carrying a name targets
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#AttributeName")` gives
//! `@length` 0..65535) — and, where an attribute is HELD at the name (an item's own attribute,
//! a member of a map the request carries, wherever that value stands), is never empty, because
//! nothing can be held at a name of no bytes. A request breaking either
//! is refused `ValidationException` (HTTP 400) with the sentence for the rule it broke — the
//! bound's own sentence, which states the first size that is too large, or `Empty attribute
//! name` — and nothing is written. Where the member the name arrived in is one a single-item
//! WRITE states its intent through, the sentence carries the counting envelope
//! (`1 validation error detected: `); a member a READ narrows its result with, and a
//! statement the PartiQL surface answers for, states the sentence bare.
//!
//! A name a request only NAMES — the key of a read's legacy filter map — holds nothing at the
//! name, so the empty name is inside the bound the model declares and the read is SERVED: no
//! item carries an attribute of that name, so the filter matches nothing. Those rows are
//! driven here beside the held ones, so the difference is visible rather than silent.
//!
//! The rows are a TABLE spanning what the rule generalises over: the position the name sits
//! in (an item's own attribute, the key of a map nested inside a value, the key of a legacy
//! condition map, the name of a legacy per-attribute update, the key of a map a statement
//! binds as a parameter), the operation that carried it, and HOW the name breaks the rule —
//! empty, one byte over the bound in ASCII, and one byte over it in two-byte UTF-8, so the
//! unit the bound is counted in is pinned as BYTES rather than characters. The bound itself
//! is served on each write surface and the stored item reads back whole, which is what makes
//! the refusals above about the name and not about the request's shape.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The longest an attribute NAME may be, in bytes (`smithy_query(query="shape",
/// shape="com.amazonaws.dynamodb#AttributeName")` gives `@length` 0..65535).
const MAX_ATTRIBUTE_NAME_BYTES: usize = 65535;

/// The table every row addresses.
const TABLE: &str = "AttributeNameBounds";

/// AWS's sentence for a name past the bound: the first size that is too large, with no
/// member path and nothing of the name it refused.
fn too_large() -> String {
    format!(
        "Attribute name is too large, must be less than {} bytes",
        MAX_ATTRIBUTE_NAME_BYTES + 1
    )
}

/// AWS's sentence for a name of no bytes at all: fixed text with no variable part.
const EMPTY_NAME: &str = "Empty attribute name";

/// The counting envelope a single-item WRITE states a refusal about the members it writes
/// through in.
const ENVELOPE: &str = "1 validation error detected: ";

/// One name that breaks the rule: how it breaks it, and the sentence it earns.
struct BadName {
    case: &'static str,
    name: String,
    sentence: String,
}

/// The three ways a name breaks the rule, in the order the table drives them: no bytes at
/// all, one byte past the bound in ASCII, and one byte past it spelled in a two-byte
/// character, so the bound is pinned in BYTES and not in characters.
fn bad_names() -> Vec<BadName> {
    vec![
        BadName {
            case: "an empty name",
            name: String::new(),
            sentence: EMPTY_NAME.to_string(),
        },
        BadName {
            case: "one ASCII byte past the bound",
            name: "m".repeat(MAX_ATTRIBUTE_NAME_BYTES + 1),
            sentence: too_large(),
        },
        BadName {
            case: "one byte past the bound in two-byte characters",
            // 'é' is two bytes in UTF-8, so half as many characters reach the same byte count.
            name: "é".repeat(MAX_ATTRIBUTE_NAME_BYTES / 2 + 1),
            sentence: too_large(),
        },
    ]
}

/// The head of a message: a refusal that echoed a 64 KB value back is no text to print whole.
fn head_of(text: &str) -> String {
    let head: String = text.chars().take(160).collect();
    if head.len() < text.len() {
        format!("{head}… [{} bytes]", text.len())
    } else {
        head
    }
}

/// Call `operation`, require 400 `ValidationException`, and answer the message it stated.
async fn refusal(
    router: &MultiServiceRouter,
    case: &str,
    operation: &str,
    request: Value,
) -> String {
    let (status, body) = call(router, operation, request).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?} ({operation}): expected 400 ValidationException, got {status} with \
         {code:?} {head:?}",
        code = error_code(&body),
        head = head_of(&message(&body))
    );
    message(&body)
}

/// Create the table the rows address and wait out the `CREATING` span the clock owes it.
async fn table(router: &MultiServiceRouter) {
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
    describe_when_active(router, TABLE, TABLE).await;
}

/// Every surface one name is driven through: the case, the operation, the envelope that
/// surface states its sentence in, the request carrying `name`, and whether the request only
/// NAMES the attribute instead of carrying a member held at the name — which is what decides
/// whether the EMPTY name is refused at all. A map KEY inside a value names a member OF that
/// value, so it is held at the name whichever member carried the value.
fn surfaces(name: &str, key: &str) -> Vec<(String, &'static str, &'static str, Value, bool)> {
    vec![
        (
            "an item's own attribute".to_string(),
            "PutItem",
            ENVELOPE,
            json!({"TableName": TABLE, "Item": {"pk": {"S": key}, name: {"S": "v"}}}),
            false,
        ),
        (
            "the key of a map nested in an item".to_string(),
            "PutItem",
            ENVELOPE,
            json!({"TableName": TABLE,
                   "Item": {"pk": {"S": key}, "doc": {"M": {name: {"S": "v"}}}}}),
            false,
        ),
        (
            "a legacy per-attribute update's name".to_string(),
            "UpdateItem",
            ENVELOPE,
            json!({"TableName": TABLE, "Key": {"pk": {"S": key}},
                   "AttributeUpdates": {name: {"Action": "PUT", "Value": {"S": "v"}}}}),
            false,
        ),
        (
            "the key of a map a legacy update writes".to_string(),
            "UpdateItem",
            ENVELOPE,
            json!({"TableName": TABLE, "Key": {"pk": {"S": key}},
                   "AttributeUpdates": {"doc": {"Action": "PUT",
                                                "Value": {"M": {name: {"S": "v"}}}}}}),
            false,
        ),
        (
            "a legacy scan filter's key".to_string(),
            "Scan",
            "",
            json!({"TableName": TABLE,
                   "ScanFilter": {name: {"ComparisonOperator": "EQ",
                                         "AttributeValueList": [{"S": "v"}]}}}),
            true,
        ),
        (
            "the key of a map a legacy scan filter compares against".to_string(),
            "Scan",
            "",
            json!({"TableName": TABLE,
                   "ScanFilter": {"doc": {"ComparisonOperator": "EQ",
                                          "AttributeValueList": [{"M": {name: {"S": "v"}}}]}}}),
            false,
        ),
        (
            "a legacy query filter's key".to_string(),
            "Query",
            "",
            json!({"TableName": TABLE,
                   "KeyConditions": {"pk": {"ComparisonOperator": "EQ",
                                            "AttributeValueList": [{"S": key}]}},
                   "QueryFilter": {name: {"ComparisonOperator": "EQ",
                                          "AttributeValueList": [{"S": "v"}]}}}),
            true,
        ),
        (
            "the key of a map a statement binds as a parameter".to_string(),
            "ExecuteStatement",
            "",
            json!({"Statement": format!("INSERT INTO \"{TABLE}\" VALUE {{'pk': ?, 'doc': ?}}"),
                   "Parameters": [{"S": key}, {"M": {name: {"S": "v"}}}]}),
            false,
        ),
        (
            "the key of a map a transaction's statement binds".to_string(),
            "ExecuteTransaction",
            "",
            json!({"TransactStatements": [
                {"Statement": format!("INSERT INTO \"{TABLE}\" VALUE {{'pk': ?, 'doc': ?}}"),
                 "Parameters": [{"S": key}, {"M": {name: {"S": "v"}}}]}]}),
            false,
        ),
    ]
}

#[tokio::test]
async fn a_name_outside_the_bound_is_refused_on_every_surface_that_carries_one() {
    let router = emulator();
    table(&router).await;

    for (at, bad) in bad_names().into_iter().enumerate() {
        for (position, operation, envelope, request, compares_only) in
            surfaces(&bad.name, &format!("k{at}"))
        {
            let case = format!("{}: {position} ({operation})", bad.case);
            // A name the request only NAMES stores nothing and holds nothing, so the one
            // length the model admits that no held name may take — no bytes at all — is served
            // there: no item carries an attribute of that name, so the read answers no match.
            if compares_only && bad.name.is_empty() {
                let (status, answered) = call(&router, operation, request).await;
                assert_eq!(
                    (status, answered["Count"].clone()),
                    (200, json!(0)),
                    "case {case:?}: a name the request only compares against is admitted at \
                     every length the model declares, got {status} with {head:?}",
                    head = head_of(&answered.to_string())
                );
                continue;
            }
            let stated = refusal(&router, &case, operation, request).await;
            let expected = format!("{envelope}{}", bad.sentence);
            assert_eq!(
                head_of(&stated),
                head_of(&expected),
                "case {case:?}: expected the sentence for the rule the name broke, got {got:?}",
                got = head_of(&stated)
            );
        }
    }

    // Nothing any of those requests asked for was written: every key they addressed is empty.
    for at in 0..bad_names().len() {
        let key = format!("k{at}");
        let read = ok(
            &router,
            "GetItem",
            json!({"TableName": TABLE, "Key": {"pk": {"S": &key}}, "ConsistentRead": true}),
        )
        .await;
        assert!(
            read.get("Item").is_none(),
            "case {key:?}: a refused write leaves nothing behind, it reads back as {read}"
        );
    }
}

#[tokio::test]
async fn a_name_at_the_bound_is_stored_and_reads_back() {
    let router = emulator();
    ok(
        &router,
        "CreateTable",
        json!({
            "TableName": "AttributeNameAtBound",
            "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
            "AttributeDefinitions": [{"AttributeName": "pk", "AttributeType": "S"}],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "the bound", "AttributeNameAtBound").await;

    // The bound itself, in both units the rows above drive it in: a name of exactly the
    // maximum in ASCII, and one of exactly the maximum spelled in two-byte characters.
    let rows = [
        ("ASCII at the bound", "m".repeat(MAX_ATTRIBUTE_NAME_BYTES)),
        (
            "two-byte characters at the bound",
            "é".repeat(MAX_ATTRIBUTE_NAME_BYTES / 2),
        ),
        ("one character", "a".to_string()),
    ];
    for (case, name) in rows {
        let key = format!("at-{}", name.len());
        let (status, written) = call(
            &router,
            "PutItem",
            json!({"TableName": "AttributeNameAtBound",
                   "Item": {"pk": {"S": &key}, "doc": {"M": {&name: {"S": "v"}}}}}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a name inside the bound is stored, got {status} with {head:?}",
            head = head_of(&written.to_string())
        );
        let read = ok(
            &router,
            "GetItem",
            json!({"TableName": "AttributeNameAtBound", "Key": {"pk": {"S": &key}},
                   "ConsistentRead": true}),
        )
        .await;
        assert_eq!(
            read["Item"]["doc"]["M"][&name]["S"],
            json!("v"),
            "case {case:?}: the stored item reads back whole under the name it was written \
             with, got {head:?}",
            head = head_of(&read.to_string())
        );
    }
}
