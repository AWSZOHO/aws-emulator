// SPDX-License-Identifier: CC0-1.0

//! WHERE a key condition's operands may stand, and WHICH sentence a condition that writes a
//! value where the key attribute belongs earns.
//!
//! THE RULE: `KeyConditionExpression` states its forms over the key ATTRIBUTE and the values
//! it is tested against — "`sortKeyName BETWEEN :sortkeyval1 AND :sortkeyval2`",
//! "`begins_with (sortKeyName, :sortkeyval)`" (`Query$KeyConditionExpression`, which spells
//! both with the attribute FIRST) — while the plain comparisons `= < <= > >=` read either way
//! round, as the mirror image of the operator written. A condition that writes a `:value`
//! where the attribute belongs is READABLE text stating a form the member has no reading for,
//! so it is refused by the rule it broke rather than reported as the position a parse stopped
//! at:
//!
//! * a value as `begins_with`'s or `BETWEEN`'s FIRST operand earns
//!   "Invalid condition in KeyConditionExpression: `<operator>` operator must have the key
//!   attribute as its first operand", with the operator as this grammar writes it;
//! * a comparison whose BOTH sides are values names no key at all and earns
//!   "Invalid KeyConditionExpression: No key attribute specified".
//!
//! Both are the member's own named rules, as the two already recorded for it are (a condition
//! between two attribute names, and an operand that is itself an operation).
//!
//! The rows differ along what the rule generalises over: the OPERATOR whose first operand the
//! value took, WHERE in the condition that clause sits (the only one, and behind the partition
//! equality), the FORM the mis-placed operand takes, and WHICH key schema is being read (the
//! table's own and a secondary index's) — because the position is the member's grammar
//! whichever schema the query selects. The controls are the legal forms, which the same table
//! serves: the attribute first, and a value-first plain COMPARISON, which this member does
//! read.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::emulator::{call, describe_when_active, emulator, error_code, message, ok};

/// The table every row queries: a composite primary key and a global secondary index with a
/// composite key space of its own.
const TABLE: &str = "KeyConditionOperands";

/// That index: `gpk` (S) HASH, `gsk` (S) RANGE — a STRING sort key, which is the only kind
/// `begins_with` means anything for.
const INDEX: &str = "ByGpk";

/// The sentence a value written where an operator's key attribute belongs earns.
fn key_attribute_first(operator: &str) -> String {
    format!(
        "Invalid condition in KeyConditionExpression: {operator} operator must have the key \
         attribute as its first operand"
    )
}

/// The sentence a comparison that names no key attribute at all earns.
const NO_KEY_ATTRIBUTE: &str = "Invalid KeyConditionExpression: No key attribute specified";

/// An emulator holding that table, ACTIVE, with one item in it.
async fn seeded() -> MultiServiceRouter {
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
                {"AttributeName": "gpk", "AttributeType": "S"},
                {"AttributeName": "gsk", "AttributeType": "S"},
            ],
            "GlobalSecondaryIndexes": [{
                "IndexName": INDEX,
                "KeySchema": [
                    {"AttributeName": "gpk", "KeyType": "HASH"},
                    {"AttributeName": "gsk", "KeyType": "RANGE"},
                ],
                "Projection": {"ProjectionType": "ALL"},
            }],
            "BillingMode": "PAY_PER_REQUEST",
        }),
    )
    .await;
    describe_when_active(&router, "the key-condition table", TABLE).await;
    ok(
        &router,
        "PutItem",
        json!({
            "TableName": TABLE,
            "Item": {"pk": {"S": "one"}, "sk": {"S": "a1"},
                     "gpk": {"S": "g"}, "gsk": {"S": "b1"}},
        }),
    )
    .await;
    router
}

/// The key schema a row reads: the member that selects it, the names of its two key
/// attributes, and the value its partition equality compares against.
struct Schema {
    case: &'static str,
    index: Option<&'static str>,
    partition: &'static str,
    sort: &'static str,
}

/// Both schemas the table declares.
fn schemas() -> Vec<Schema> {
    vec![
        Schema {
            case: "the table's own key schema",
            index: None,
            partition: "pk",
            sort: "sk",
        },
        Schema {
            case: "a global secondary index's key schema",
            index: Some(INDEX),
            partition: "gpk",
            sort: "gsk",
        },
    ]
}

/// A `Query` of `schema` stating `condition`, with every placeholder THE CONDITION USES
/// defined — and no other, since a substitution the expression never reads is a refusal of its
/// own — so a refusal is about the operand's POSITION and not about a substitution nothing
/// bound.
fn query(schema: &Schema, condition: &str) -> Value {
    let partition = if schema.index.is_some() { "g" } else { "one" };
    let sort = if schema.index.is_some() { "b" } else { "a" };
    let declared: Vec<(&str, Value)> = vec![
        (":p", json!({"S": partition})),
        (":v", json!({"S": sort})),
        (":w", json!({"S": format!("{sort}9")})),
        (":lo", json!({"S": format!("{sort}0")})),
        (":hi", json!({"S": format!("{sort}9")})),
    ];
    let used: serde_json::Map<String, Value> = declared
        .into_iter()
        .filter(|(placeholder, _)| condition.contains(placeholder))
        .map(|(placeholder, value)| (placeholder.to_string(), value))
        .collect();
    let mut request = json!({
        "TableName": TABLE,
        "KeyConditionExpression": condition,
        "ExpressionAttributeValues": Value::Object(used),
    });
    if let Some(index) = schema.index {
        request["IndexName"] = json!(index);
    }
    request
}

/// One row of the refusal table: the case, the condition written over the schema's own
/// attribute names, and the whole message it earns.
type Row = (&'static str, fn(&Schema) -> String, String);

#[tokio::test]
async fn a_value_where_the_key_attribute_belongs_earns_the_members_own_rule() {
    let router = seeded().await;

    // (case, the condition over the schema's own attribute names, the whole message). The
    // conditions are written per schema below, so one row drives both key spaces.
    let rows: Vec<Row> = vec![
        (
            "a value as begins_with's first operand, the only clause",
            |_| "begins_with(:v, :w)".to_string(),
            key_attribute_first("begins_with"),
        ),
        (
            "a value as begins_with's first operand, behind the partition equality",
            |schema| format!("{} = :p AND begins_with(:v, :w)", schema.partition),
            key_attribute_first("begins_with"),
        ),
        (
            "a value as BETWEEN's first operand, the only clause",
            |_| ":v BETWEEN :lo AND :hi".to_string(),
            key_attribute_first("BETWEEN"),
        ),
        (
            "a value as BETWEEN's first operand, behind the partition equality",
            |schema| format!("{} = :p AND :v BETWEEN :lo AND :hi", schema.partition),
            key_attribute_first("BETWEEN"),
        ),
        (
            "values on both sides of a comparison, the only clause",
            |_| ":v = :w".to_string(),
            NO_KEY_ATTRIBUTE.to_string(),
        ),
        (
            "values on both sides of a comparison, behind the partition equality",
            |schema| format!("{} = :p AND :v <= :w", schema.partition),
            NO_KEY_ATTRIBUTE.to_string(),
        ),
        (
            "a value on both sides of the partition equality itself",
            |_| ":v = :w AND :lo = :hi".to_string(),
            NO_KEY_ATTRIBUTE.to_string(),
        ),
    ];

    for schema in schemas() {
        for (case, condition, expected) in &rows {
            let condition = condition(&schema);
            let case = format!("{case}, over {}", schema.case);
            let (status, body) = call(&router, "Query", query(&schema, &condition)).await;
            assert_eq!(
                (status, error_code(&body).as_str(), message(&body).as_str()),
                (400, "ValidationException", expected.as_str()),
                "case {case:?} ({condition}): expected {expected:?}, got {status} with {body}"
            );
        }
    }
}

#[tokio::test]
async fn the_forms_the_member_does_read_are_served() {
    let router = seeded().await;

    // The CONTROLS: the same operators with the attribute in the position the member states
    // it in, and the value-first PLAIN comparison this member does read — so the refusals
    // above are about the position and not about the operator or the operands.
    for schema in schemas() {
        let served: Vec<(&str, String)> = vec![
            (
                "the partition equality alone",
                format!("{} = :p", schema.partition),
            ),
            (
                "begins_with with the attribute first",
                format!("{} = :p AND begins_with({}, :v)", schema.partition, schema.sort),
            ),
            (
                "BETWEEN with the attribute first",
                format!(
                    "{} = :p AND {} BETWEEN :lo AND :hi",
                    schema.partition, schema.sort
                ),
            ),
            (
                "a value-first plain comparison on the sort key",
                format!("{} = :p AND :hi >= {}", schema.partition, schema.sort),
            ),
        ];
        for (case, condition) in served {
            let case = format!("{case}, over {}", schema.case);
            let answered = ok(&router, "Query", query(&schema, &condition)).await;
            assert_eq!(
                answered["Count"],
                json!(1),
                "case {case:?} ({condition}): expected the one stored item, got {answered}"
            );
        }
    }
}
