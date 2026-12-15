// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHAT a write of a Glue integration table property record answers
//! with, as opposed to what it stores: the record it leaves behind.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is the HTTP behaviour and not a direct call into a handler.
//!
//! The rule under test: each write of ONE integration table property record — the create that
//! opens it and the update that applies an override to it — answers with the whole record the
//! write left behind, so the document a write answers is, member for member, the document the
//! read of the same `(ResourceArn, TableName)` pair serves right after it: no member fewer (an
//! empty body is not the record) and no member more.
//!
//! The two writes and the read each report that record from the same stored entry, so this
//! suite is what holds them to ONE answer: a write and the read of what it wrote are asserted
//! against each other rather than each against its own expectation, which is how the three can
//! drift apart while every member-by-member assertion still passes.
//!
//! The rows differ along what the rule generalises over: which resource kind the ARN names and
//! so which leg of the integration the record configures, which members the configuration
//! states (none, one, every modelled member of the side), the published value each enumerated
//! member takes, how many elements a list member carries, and the form and the length of the
//! table name.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::integration_table_properties::{
    connection_arn, create_connection, create_database, database_arn, get_properties,
};
use crate::integration_table_property_update_before_create::{
    padded, write_for, MAX_NAME_LENGTH, UNNEST_SPECS,
};
use crate::wire::{assert_echoed, emulator, ok, ACCOUNT_ID, REGION};

/// The members of `created` the override does not restate, side by side: what the record must
/// still carry once the override has landed, since "each MEMBER of the side the request states
/// replaces the stored one, and a member the request leaves out — like the whole side it
/// leaves out — is left as stored" (`UpdateIntegrationTableProperties`: "The override will be
/// reflected across all the integrations using same ResourceArn and source table").
fn members_the_override_leaves_alone(created: &Value, overridden: &Value) -> Value {
    let mut standing = serde_json::Map::new();
    if let Value::Object(sides) = created {
        for (side, config) in sides {
            let Value::Object(members) = config else {
                continue;
            };
            let restated = overridden.get(side);
            let left_alone: serde_json::Map<String, Value> = members
                .iter()
                .filter(|(member, _)| {
                    restated
                        .and_then(|config| config.get(member))
                        .is_none()
                })
                .map(|(member, value)| (member.clone(), value.clone()))
                .collect();
            if !left_alone.is_empty() {
                standing.insert(side.clone(), Value::Object(left_alone));
            }
        }
    }
    Value::Object(standing)
}

/// Assert that `answered` is the whole record the write left behind: it names the pair the
/// record is held under, and it is the document the read of that same pair serves.
async fn assert_answers_the_record(
    case: &str,
    router: &MultiServiceRouter,
    resource_arn: &str,
    table: &str,
    answered: &Value,
) {
    assert_eq!(
        answered.get("ResourceArn").and_then(Value::as_str),
        Some(resource_arn),
        "case {case}: the write must answer the record it wrote, which names the resource the \
         record is held under, got {answered}"
    );
    assert_eq!(
        answered.get("TableName").and_then(Value::as_str),
        Some(table),
        "case {case}: the write must answer the record it wrote, which names the table the \
         record is held under, got {answered}"
    );

    let read = get_properties(router, resource_arn, table).await;
    assert_eq!(
        answered, &read,
        "case {case}: the write must answer the document the read of the same pair serves, \
         expected {read}, got {answered}"
    );
}

/// Both writes of a record answer with the record they leave behind: the create's answer is
/// the document the read serves for the pair it opened, and the update's answer is the
/// document the read serves once the override has landed.
#[tokio::test]
async fn each_write_of_a_record_answers_with_the_record_the_read_serves() {
    let router = emulator();

    // (case, whether the ARN names the source connection, the table the record is held under,
    //  what the create states, what the override then states)
    let mut rows: Vec<(String, bool, String, Value, Value)> = vec![
        (
            "the target leg, every modelled member of the side".to_string(),
            false,
            "sap-orders".to_string(),
            json!({
                "TargetTableConfig": {
                    "UnnestSpec": UNNEST_SPECS[0],
                    "TargetTableName": "orders_replica",
                    "IntegrationArn": format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:integration/zero-etl"),
                    "PartitionSpec": [
                        { "FieldName": "created_at", "FunctionSpec": "day", "ConversionSpec": "iso" },
                        { "FieldName": "region", "FunctionSpec": "identity" },
                    ],
                },
            }),
            json!({
                "TargetTableConfig": {
                    "UnnestSpec": UNNEST_SPECS[2],
                    "TargetTableName": "orders_out",
                },
            }),
        ),
        (
            "the target leg, an override stating no member at all".to_string(),
            false,
            "sap/EntityOf/invoices".to_string(),
            json!({ "TargetTableConfig": { "TargetTableName": "invoices_replica" } }),
            json!({ "TargetTableConfig": {} }),
        ),
        (
            "the target leg, both names at the modelled length bound".to_string(),
            false,
            padded("long-", MAX_NAME_LENGTH),
            json!({ "TargetTableConfig": { "TargetTableName": "short" } }),
            json!({
                "TargetTableConfig": {
                    "TargetTableName": padded("long_target_", MAX_NAME_LENGTH),
                },
            }),
        ),
        (
            "the target leg, a table name of one character, the other bound".to_string(),
            false,
            "t".to_string(),
            json!({ "TargetTableConfig": {} }),
            json!({ "TargetTableConfig": { "TargetTableName": "r" } }),
        ),
        (
            "the source leg, the one source member the service processes".to_string(),
            true,
            "sap-events".to_string(),
            json!({ "SourceTableConfig": { "PrimaryKey": ["id"] } }),
            json!({ "SourceTableConfig": { "PrimaryKey": ["tenant", "id", "line_item"] } }),
        ),
    ];
    // One row per published `UnnestSpec`, the member whose value list the model states: the
    // create settles on it and the override moves the record to the next published value.
    for (index, spec) in UNNEST_SPECS.iter().enumerate() {
        rows.push((
            format!("the target leg, a record created unnesting with {spec}"),
            false,
            format!("unnested-{spec}"),
            json!({ "TargetTableConfig": { "UnnestSpec": spec } }),
            json!({
                "TargetTableConfig": {
                    "UnnestSpec": UNNEST_SPECS[(index + 1) % UNNEST_SPECS.len()],
                },
            }),
        ));
    }

    for (index, (case, is_connection, table, created, overridden)) in rows.iter().enumerate() {
        let name = format!("answered-{index}");
        let resource_arn = if *is_connection {
            create_connection(&router, &name).await;
            connection_arn(&name)
        } else {
            create_database(&router, &name).await;
            database_arn(&name)
        };

        // The create OPENS the record, and answers with it.
        let opened = ok(
            &router,
            "CreateIntegrationTableProperties",
            &write_for(&resource_arn, table, created),
        )
        .await;
        let opened_case = format!("{case}, the create");
        assert_echoed(&opened_case, created, &opened);
        assert_answers_the_record(&opened_case, &router, &resource_arn, table, &opened).await;

        // The update applies the override to that same record, and answers with what it left
        // behind rather than with what it was sent.
        let overrode = ok(
            &router,
            "UpdateIntegrationTableProperties",
            &write_for(&resource_arn, table, overridden),
        )
        .await;
        let overrode_case = format!("{case}, the update");
        assert_echoed(&overrode_case, overridden, &overrode);
        // A member the override leaves out is left as stored, so the answer is the whole
        // record and not just the override: the row whose override states no member at all is
        // held to the record the create left behind.
        assert_echoed(
            &overrode_case,
            &members_the_override_leaves_alone(created, overridden),
            &overrode,
        );
        assert_answers_the_record(&overrode_case, &router, &resource_arn, table, &overrode).await;
    }
}
