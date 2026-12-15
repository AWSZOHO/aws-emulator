// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ORDER the two writes of a Glue integration table property record
//! stand in: `UpdateIntegrationTableProperties` applies an override to a record
//! `CreateIntegrationTableProperties` has already opened, so the update of a pair no record
//! exists for is a refusal and not the first write of one.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is
//! asserted is the HTTP behaviour and not a direct call into a handler.
//!
//! The rule under test: an operation that addresses ONE integration table property record by
//! the `(ResourceArn, TableName)` pair it was given refuses a pair this account holds no
//! record for with the modelled `EntityNotFoundException`, in the wording the resolved ARN
//! kind earns, and writes nothing for it — so the read of the same pair after a refused update
//! is refused with the same code and the same sentence, while after the create the identical
//! update is served, answers with the record it left behind, and the read reports every member
//! as last written.
//!
//! The rows differ along what the rule generalises over: which resource kind the ARN names,
//! which Region and account the ARN carries, whether that resource is registered here at all,
//! the form and the length of the table name, which members the override states, and the
//! published value each enumerated member takes.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_glue_awsglue::state::ComAmazonawsGlueAwsglueState;
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, emulator_on, error_code, error_message, ok, ACCOUNT_ID, REGION};

/// The longest `TableName` or `TargetTableName` the model admits: "len 1..128" on `String128`
/// (`smithy_query operation=UpdateIntegrationTableProperties`,
/// `shape=TargetTableConfig`).
///
/// Shared with [`crate::integration_table_properties_write_answers_the_record`], so both suites
/// sit on the one reading of the bound.
pub(crate) const MAX_NAME_LENGTH: usize = 128;

/// Every published `UnnestSpec` value: "Valid values are: \"TOPLEVEL\", \"FULL\", or
/// \"NOUNNEST\"" (`smithy_query shape=UnnestSpec`). Shared the same way as
/// [`MAX_NAME_LENGTH`].
pub(crate) const UNNEST_SPECS: [&str; 3] = ["TOPLEVEL", "FULL", "NOUNNEST"];

/// The ARN of the Glue database `name` in `region` under `account`, the resource an
/// integration's TARGET leg is addressed by.
fn database_arn_in(region: &str, account: &str, name: &str) -> String {
    format!("arn:aws:glue:{region}:{account}:database/{name}")
}

/// The ARN of a Glue database of this endpoint's own Region and account.
fn database_arn(name: &str) -> String {
    database_arn_in(REGION, ACCOUNT_ID, name)
}

/// The ARN of the Glue connection `name`, the resource an integration's SOURCE leg is
/// addressed by.
fn connection_arn(name: &str) -> String {
    format!("arn:aws:glue:{REGION}:{ACCOUNT_ID}:connection/{name}")
}

/// Register a Glue database, the resource a target leg's properties belong to.
async fn create_database(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": name } }),
    )
    .await;
}

/// Register a Glue connection, the resource a source leg's properties belong to.
async fn create_connection(router: &MultiServiceRouter, name: &str) {
    ok(
        router,
        "CreateConnection",
        &json!({
            "ConnectionInput": {
                "Name": name,
                "ConnectionType": "SAPODATA",
                "ConnectionProperties": { "HOST": "sap.internal" },
            },
        }),
    )
    .await;
}

/// A string of exactly `length` characters starting with `prefix`, for the rows that sit on a
/// modelled length bound. Shared the same way as [`MAX_NAME_LENGTH`].
pub(crate) fn padded(prefix: &str, length: usize) -> String {
    let mut value = prefix.to_string();
    while value.chars().count() < length {
        value.push('x');
    }
    value
}

/// The sentence a call that reaches no record carries, written here independently of the
/// handler so the suite pins the wording and not the code.
///
/// A Glue DATABASE ARN addresses the integration's TARGET — "the same API need to be invoked
/// with the Glue connection ARN as ResourceArn with SourceTableConfig, and the Glue database
/// ARN as ResourceArn with TargetTableConfig respectively" — and its miss reports that target
/// resource around its one variable part, the ARN the request sent; every other kind earns the
/// miss of the stored record, named by the two members the request addressed it by.
fn miss_message(resource_arn: &str, table: &str) -> String {
    if resource_arn.contains(":database/") {
        return format!("The target resource {resource_arn} is not found.");
    }
    format!(
        "Failed to find the sourceTableProperties with sourceArn {resource_arn} and tableName \
         {table}"
    )
}

/// The request body addressing one pair, with the configuration under test merged onto the two
/// members that address the record.
///
/// Shared with [`crate::integration_table_properties_write_answers_the_record`], so every suite
/// that writes one record addresses it the one way.
pub(crate) fn write_for(resource_arn: &str, table: &str, config: &Value) -> Value {
    let mut request = config.clone();
    request["ResourceArn"] = json!(resource_arn);
    request["TableName"] = json!(table);
    request
}

/// The status and body of one `UpdateIntegrationTableProperties` call.
async fn update(router: &MultiServiceRouter, body: &Value) -> (u16, Value) {
    call(router, "UpdateIntegrationTableProperties", body).await
}

/// The status and body of one `GetIntegrationTableProperties` call.
async fn read(router: &MultiServiceRouter, resource_arn: &str, table: &str) -> (u16, Value) {
    call(
        router,
        "GetIntegrationTableProperties",
        &json!({ "ResourceArn": resource_arn, "TableName": table }),
    )
    .await
}

/// Assert that `body` is the modelled miss of the pair, with the sentence that pair earns.
fn assert_miss(case: &str, status: u16, body: &Value, resource_arn: &str, table: &str) {
    assert_eq!(
        status, 400,
        "case {case}: the pair must be refused, got {status} with {body}"
    );
    assert!(
        error_code(body).contains("EntityNotFoundException"),
        "case {case}: expected EntityNotFoundException, got {} in {body}",
        error_code(body)
    );
    assert_eq!(
        error_message(body),
        miss_message(resource_arn, table),
        "case {case}: expected the wording this miss earns, got {}",
        error_message(body)
    );
}

// ---------------------------------------------------------------------------
// The update of a pair no create has opened a record for
// ---------------------------------------------------------------------------

/// An update of a pair this account holds no record for is refused with the modelled
/// `EntityNotFoundException` and writes nothing, so a read of the same pair is refused with the
/// same code and the same sentence.
#[tokio::test]
async fn an_update_before_the_create_is_refused_and_the_read_of_the_pair_agrees() {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let router = emulator_on(engine.clone());

    // The resources the first rows address exist; the record namespace is still empty, which
    // is what every row below addresses.
    create_database(&router, "zero-etl-target").await;
    create_connection(&router, "zero-etl-source").await;

    // (case, the ARN the call addresses, the table it names)
    let rows: Vec<(&str, String, String)> = vec![
        (
            "the target database of an integration this account holds",
            database_arn("zero-etl-target"),
            "sap-orders".to_string(),
        ),
        (
            "a target database this account never registered",
            database_arn("never-registered"),
            "sap-orders".to_string(),
        ),
        (
            // The variable part of the sentence is the value the request sent, so another
            // Region's and another account's ARN comes back verbatim.
            "a target database ARN of another Region and account",
            database_arn_in("eu-west-2", "210987654321", "elsewhere"),
            "sap/invoices".to_string(),
        ),
        (
            "a table name in the qualified form a source entity carries",
            database_arn("zero-etl-target"),
            "sap/EntityOf/orders".to_string(),
        ),
        (
            "a table name at the modelled length bound",
            database_arn("zero-etl-target"),
            padded("long-", MAX_NAME_LENGTH),
        ),
        (
            "a table name of one character, the other modelled bound",
            database_arn("zero-etl-target"),
            "t".to_string(),
        ),
        (
            // The other resource kind an integration's legs are addressed by, which words the
            // miss of the stored record rather than of the target resource.
            "the source connection of an integration this account holds",
            connection_arn("zero-etl-source"),
            "sap-orders".to_string(),
        ),
        (
            "a source connection this account never registered",
            connection_arn("never-registered"),
            "sap-orders".to_string(),
        ),
    ];

    for (case, resource_arn, table) in &rows {
        let (status, body) = update(
            &router,
            &write_for(
                resource_arn,
                table,
                &json!({
                    "TargetTableConfig": {
                        "UnnestSpec": "NOUNNEST",
                        "TargetTableName": "orders_out",
                    },
                }),
            ),
        )
        .await;
        assert_miss(case, status, &body, resource_arn, table);

        // The refused update created nothing, so the read of the same pair is the same
        // refusal.
        let (status, body) = read(&router, resource_arn, table).await;
        assert_miss(
            &format!("{case}, read back"),
            status,
            &body,
            resource_arn,
            table,
        );
    }

    // No refused update opened a record anywhere in the namespace.
    let records = engine
        .state::<ComAmazonawsGlueAwsglueState>()
        .lock()
        .integration_table_properties
        .len();
    assert_eq!(
        records, 0,
        "case the record namespace: a refused update must write nothing, got {records} records"
    );
}

// ---------------------------------------------------------------------------
// The same update once the create has opened the record
// ---------------------------------------------------------------------------

/// Once `CreateIntegrationTableProperties` has opened the record, the update the pair was
/// refused is served, answers with the record it left behind, and the read reports every
/// member as last written.
#[tokio::test]
async fn after_the_create_the_same_update_is_served_and_read_back() {
    let router = emulator();

    // (case, whether the ARN names the source connection, the table it names, what the create
    //  stored, what the update then states)
    let rows: Vec<(&str, bool, String, Value, Value)> = vec![
        (
            "the target leg, both members of the override restated",
            false,
            "sap-orders".to_string(),
            json!({ "TargetTableConfig": { "UnnestSpec": UNNEST_SPECS[0] } }),
            json!({
                "TargetTableConfig": {
                    "UnnestSpec": UNNEST_SPECS[2],
                    "TargetTableName": "orders_out",
                },
            }),
        ),
        (
            "the target leg, the middle published unnest value",
            false,
            "sap/EntityOf/invoices".to_string(),
            json!({
                "TargetTableConfig": {
                    "UnnestSpec": UNNEST_SPECS[2],
                    "TargetTableName": "invoices_first",
                },
            }),
            json!({
                "TargetTableConfig": {
                    "UnnestSpec": UNNEST_SPECS[1],
                    "TargetTableName": "invoices_out",
                },
            }),
        ),
        (
            "the target leg, a target table name at the modelled length bound",
            false,
            padded("long-", MAX_NAME_LENGTH),
            json!({ "TargetTableConfig": { "TargetTableName": "short" } }),
            json!({
                "TargetTableConfig": {
                    "UnnestSpec": UNNEST_SPECS[0],
                    "TargetTableName": padded("long_target_", MAX_NAME_LENGTH),
                },
            }),
        ),
        (
            "the source leg, the one source member the service processes",
            true,
            "sap-events".to_string(),
            json!({ "SourceTableConfig": { "PrimaryKey": ["id"] } }),
            json!({ "SourceTableConfig": { "PrimaryKey": ["tenant", "id"] } }),
        ),
    ];

    for (index, (case, is_connection, table, created, override_sent)) in rows.iter().enumerate() {
        let name = format!("served-{index}");
        let resource_arn = if *is_connection {
            create_connection(&router, &name).await;
            connection_arn(&name)
        } else {
            create_database(&router, &name).await;
            database_arn(&name)
        };

        // Before the create, this very pair is the refusal the first test pins.
        let (status, body) = update(&router, &write_for(&resource_arn, table, override_sent)).await;
        assert_miss(case, status, &body, &resource_arn, table);

        let created_body = ok(
            &router,
            "CreateIntegrationTableProperties",
            &write_for(&resource_arn, table, created),
        )
        .await;
        // The write answers with the RECORD it wrote — the pair it is held under and the
        // configuration the write left on it — which is what
        // `CreateIntegrationTablePropertiesResponse` carries as this crate's overlay model
        // declares it (`src/ops/types/create_integration_table_properties_types.rs`), from the
        // recorded wire traffic of that write.
        assert_eq!(
            created_body.get("ResourceArn").and_then(Value::as_str),
            Some(resource_arn.as_str()),
            "case {case}: the create must answer the resource it wrote under, got {created_body}"
        );
        assert_eq!(
            created_body.get("TableName").and_then(Value::as_str),
            Some(table.as_str()),
            "case {case}: the create must answer the table it wrote, got {created_body}"
        );
        for side in ["SourceTableConfig", "TargetTableConfig"] {
            let Some(Value::Object(members)) = created.get(side) else {
                continue;
            };
            for (member, value) in members {
                assert_eq!(
                    created_body.get(side).and_then(|config| config.get(member)),
                    Some(value),
                    "case {case}: the create must report {side}.{member} as it wrote it, \
                     expected {value}, got {created_body}"
                );
            }
        }

        // The identical update now lands, and answers with the record it left behind, as this
        // crate's overlay model declares `UpdateIntegrationTablePropertiesResponse` from the
        // recorded wire traffic of that write.
        let (status, answered) =
            update(&router, &write_for(&resource_arn, table, override_sent)).await;
        assert_eq!(
            status, 200,
            "case {case}: the update of an opened record must be served, got {status} with \
             {answered}"
        );
        assert_eq!(
            answered.get("ResourceArn").and_then(Value::as_str),
            Some(resource_arn.as_str()),
            "case {case}: the update must answer the resource it wrote under, got {answered}"
        );
        assert_eq!(
            answered.get("TableName").and_then(Value::as_str),
            Some(table.as_str()),
            "case {case}: the update must answer the table it wrote, got {answered}"
        );
        for side in ["SourceTableConfig", "TargetTableConfig"] {
            let Some(Value::Object(members)) = override_sent.get(side) else {
                continue;
            };
            for (member, value) in members {
                assert_eq!(
                    answered.get(side).and_then(|config| config.get(member)),
                    Some(value),
                    "case {case}: the update must report {side}.{member} as it wrote it, \
                     expected {value}, got {answered}"
                );
            }
        }

        let (status, read_back) = read(&router, &resource_arn, table).await;
        assert_eq!(
            status, 200,
            "case {case}: the read of the written record must be served, got {status} with \
             {read_back}"
        );
        assert_eq!(
            read_back.get("ResourceArn").and_then(Value::as_str),
            Some(resource_arn.as_str()),
            "case {case}: the read must report the resource it was asked for, got {read_back}"
        );
        assert_eq!(
            read_back.get("TableName").and_then(Value::as_str),
            Some(table.as_str()),
            "case {case}: the read must report the table it was asked for, got {read_back}"
        );
        // Every member the override stated is reported as the update last wrote it.
        for side in ["SourceTableConfig", "TargetTableConfig"] {
            let Some(Value::Object(members)) = override_sent.get(side) else {
                continue;
            };
            for (member, value) in members {
                assert_eq!(
                    read_back.get(side).and_then(|config| config.get(member)),
                    Some(value),
                    "case {case}: {side}.{member} must read back as last written, expected \
                     {value}, got {read_back}"
                );
            }
        }
    }
}
