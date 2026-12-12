// SPDX-License-Identifier: CC0-1.0

//! The rule the `AWS::DynamoDB::Table` resource handler holds a declaration's capacity MODE and
//! its capacity FIGURES to, and the diagnosis it refuses a declaration that breaks it with.
//!
//! RULE under test: **a declaration whose capacity mode is the on-demand one
//! (`BillingMode: PAY_PER_REQUEST`) states no `ProvisionedThroughput` anywhere — neither on the
//! table itself nor on any secondary index it declares, since the mode is the table's and the
//! provisioned pair is the capacity a `PROVISIONED` table is charged for. The handler holds the
//! declaration to that rule itself, before the owning service is called at all, so the resource
//! fails with the handler's own sentence naming the property and the mode
//! (`Property ProvisionedThroughput can't be used with PAY_PER_REQUEST BillingMode.`, entirely
//! fixed text, naming neither the index nor the figures) under
//! `HandlerErrorCode: InvalidRequest`, and no table is created.**
//!
//! Why it matters: the `ResourceStatusReason` is what a template author, a CI gate and a
//! SAM/CDK error matcher read to tell a template defect from a throttle or a permission
//! failure. Amazon DynamoDB's own `CreateTable` refusal of the same estate is worded about ONE
//! INDEX, which names neither the property a template author removes nor the mode that rules it
//! out — and for a declaration whose fault is the table's own pair it names an index the
//! template may not even have.
//!
//! The rows differ along what the rule generalises over: WHERE the declaration states the pair
//! (the table itself, a global secondary index, the second of two indexes, both at once), how
//! the capacity mode is stated, and how many indexes the declaration carries. The controls are
//! the declarations the rule ADMITS — an on-demand table with the ceiling its own mode takes, a
//! provisioned table whose table and index each state a pair, and one that states no mode at all
//! — each created and read back through Amazon DynamoDB's own `DescribeTable`, so the suite
//! cannot pass by refusing everything.
//!
//! Nothing here waits out a span: every stack is polled to its terminal status.

use serde_json::{json, Value};

use crate::dynamodb_table_resources::describe_table;
use crate::stack_lifecycle::{create_stack, resource_event_reason, router, settled_stack, xml_text};
use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

/// The logical id every row declares its table under.
const TABLE: &str = "Table";

/// The handler's own sentence for the rule, as the reason quotes it. Entirely fixed text.
/// Source: `state::provisioning::dynamodb_table`'s
/// `PROVISIONED_THROUGHPUT_IN_ON_DEMAND_MODE`.
const STATES_THE_RULE: &str =
    "Property ProvisionedThroughput can't be used with PAY_PER_REQUEST BillingMode.";

/// The class a declaration the handler itself found the fault in is reported under.
const INVALID_REQUEST: &str = "HandlerErrorCode: InvalidRequest";

/// The index-oriented sentence Amazon DynamoDB words its OWN `CreateTable` refusal of such a
/// declaration with, which the reason must not be: it states the rule about one index, which a
/// declaration whose fault is the table's own pair does not have.
const DYNAMODBS_OWN_WORDING: &str = "should not be specified for index";

/// A provisioned pair, as both the table and an index state one.
fn pair(read: u64, write: u64) -> Value {
    json!({"ReadCapacityUnits": read, "WriteCapacityUnits": write})
}

/// One global secondary index over the attribute `key`, carrying `capacity` as its
/// `ProvisionedThroughput` where the row states one.
fn index(name: &str, key: &str, capacity: Option<Value>) -> Value {
    let mut index = json!({
        "IndexName": name,
        "KeySchema": [{"AttributeName": key, "KeyType": "HASH"}],
        "Projection": {"ProjectionType": "KEYS_ONLY"},
    });
    if let Some(capacity) = capacity {
        index["ProvisionedThroughput"] = capacity;
    }
    index
}

/// The `AttributeDefinitions` a declaration over the table's own key and `extra` index keys
/// carries: every attribute a key schema names, each as a string.
fn definitions(extra: &[&str]) -> Value {
    let mut defined = vec![json!({"AttributeName": "pk", "AttributeType": "S"})];
    for attribute in extra {
        defined.push(json!({"AttributeName": attribute, "AttributeType": "S"}));
    }
    json!(defined)
}

/// One row: the estate a stack declares, and whether the handler must refuse it.
struct Row {
    case: &'static str,
    stack: &'static str,
    table: &'static str,
    /// The `AWS::DynamoDB::Table` properties the template declares, beside the name.
    properties: Value,
    refused: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an on-demand table that states a provisioned pair of its own",
            stack: "ddb-mode-table-pair",
            table: "ddb-mode-table-pair-table",
            properties: json!({
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": definitions(&[]),
                "BillingMode": "PAY_PER_REQUEST",
                "ProvisionedThroughput": pair(5, 5),
            }),
            refused: true,
        },
        Row {
            case: "an on-demand table whose one index states a provisioned pair",
            stack: "ddb-mode-index-pair",
            table: "ddb-mode-index-pair-table",
            properties: json!({
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": definitions(&["tag"]),
                "BillingMode": "PAY_PER_REQUEST",
                "GlobalSecondaryIndexes": [index("by-tag", "tag", Some(pair(2, 3)))],
            }),
            refused: true,
        },
        Row {
            case: "an on-demand table whose SECOND index states one, the first carrying none",
            stack: "ddb-mode-second-index-pair",
            table: "ddb-mode-second-index-pair-table",
            properties: json!({
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": definitions(&["tag", "note"]),
                "BillingMode": "PAY_PER_REQUEST",
                "GlobalSecondaryIndexes": [
                    index("by-tag", "tag", None),
                    index("by-note", "note", Some(pair(1, 1))),
                ],
            }),
            refused: true,
        },
        Row {
            case: "an on-demand table that states one on itself and on its index",
            stack: "ddb-mode-both-pairs",
            table: "ddb-mode-both-pairs-table",
            properties: json!({
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": definitions(&["tag"]),
                "BillingMode": "PAY_PER_REQUEST",
                "ProvisionedThroughput": pair(1, 1),
                "GlobalSecondaryIndexes": [index("by-tag", "tag", Some(pair(1, 1)))],
            }),
            refused: true,
        },
        Row {
            // The CONTROL for the on-demand mode: the ceiling that mode DOES take, and an index
            // carrying no pair — the declaration the rule admits.
            case: "an on-demand table with the ceiling its own mode takes",
            stack: "ddb-mode-on-demand-ceiling",
            table: "ddb-mode-on-demand-ceiling-table",
            properties: json!({
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": definitions(&["tag"]),
                "BillingMode": "PAY_PER_REQUEST",
                "OnDemandThroughput": {"MaxReadRequestUnits": 10, "MaxWriteRequestUnits": 20},
                "GlobalSecondaryIndexes": [index("by-tag", "tag", None)],
            }),
            refused: false,
        },
        Row {
            // ...and for the other mode: the pair belongs to it, on the table and on its index.
            case: "a provisioned table whose table and index each state a pair",
            stack: "ddb-mode-provisioned-pairs",
            table: "ddb-mode-provisioned-pairs-table",
            properties: json!({
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": definitions(&["tag"]),
                "BillingMode": "PROVISIONED",
                "ProvisionedThroughput": pair(3, 4),
                "GlobalSecondaryIndexes": [index("by-tag", "tag", Some(pair(2, 2)))],
            }),
            refused: false,
        },
        Row {
            // ...and the mode a declaration stating NONE resolves to, which takes the pair too.
            case: "a table that states no mode at all, carrying a pair",
            stack: "ddb-mode-defaulted",
            table: "ddb-mode-defaulted-table",
            properties: json!({
                "KeySchema": [{"AttributeName": "pk", "KeyType": "HASH"}],
                "AttributeDefinitions": definitions(&[]),
                "ProvisionedThroughput": pair(1, 2),
            }),
            refused: false,
        },
    ]
}

/// The template one row deploys: its properties, under the table name it declares.
fn template(table: &str, properties: &Value) -> String {
    let mut declared = properties.clone();
    declared
        .as_object_mut()
        .expect("a row's properties are an object")
        .insert("TableName".to_string(), json!(table));
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {TABLE: {"Type": "AWS::DynamoDB::Table", "Properties": declared}},
    })
    .to_string()
}

#[tokio::test]
async fn a_provisioned_pair_outside_its_mode_fails_the_table_with_the_handlers_own_rule() {
    for row in rows() {
        let case = row.case;
        // A router of its own per row: what each case is about is its own declaration, not what
        // another row left behind.
        let router = router();
        let (code, body) = create_stack(
            &router,
            row.stack,
            &template(row.table, &row.properties),
            &[],
        )
        .await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted — the request is valid — got {code} \
             {body}"
        );
        let described = settled_stack(&router, case, row.stack).await;
        let settled = xml_text(&described, "StackStatus").unwrap_or_default();

        if !row.refused {
            assert_eq!(
                settled,
                status::CREATE_COMPLETE,
                "case {case:?}: a declaration the rule admits must deploy, got {described}"
            );
            // ...and the table is really there, in the service that owns it.
            let table = describe_table(&router, row.table).await;
            assert!(
                table.is_some(),
                "case {case:?}: expected Amazon DynamoDB to hold the table {:?} the completed \
                 stack published, got nothing",
                row.table
            );
            continue;
        }

        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: a declaration the handler refuses must roll the stack back, got \
             {described}"
        );
        // The diagnosis the resource's own event carries: the handler's sentence stating the
        // rule, under the class a declaration the handler found the fault in falls in — and
        // never the owning service's index-oriented wording.
        let reason =
            resource_event_reason(&router, row.stack, TABLE, resource_status::CREATE_FAILED).await;
        assert!(
            reason.contains(STATES_THE_RULE),
            "case {case:?}: expected the reason to state the rule as {STATES_THE_RULE:?}, got \
             {reason:?}"
        );
        assert!(
            reason.contains(INVALID_REQUEST),
            "case {case:?}: expected the reason to classify the failure as {INVALID_REQUEST:?}, \
             got {reason:?}"
        );
        assert!(
            !reason.contains(DYNAMODBS_OWN_WORDING),
            "case {case:?}: expected the reason not to carry the owning service's own \
             {DYNAMODBS_OWN_WORDING:?} wording, got {reason:?}"
        );
        // ...and nothing was created: the handler refused the declaration before it called
        // Amazon DynamoDB at all, so that service holds no table of the declared name.
        let table = describe_table(&router, row.table).await;
        assert!(
            table.is_none(),
            "case {case:?}: expected Amazon DynamoDB to hold no table {:?} for a declaration the \
             handler refused, got {table:?}",
            row.table
        );
    }
}
