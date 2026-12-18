// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the UNDERLYING TABLE a configured table's `allowedColumns` are
//! judged against.
//!
//! The rule under test: `ConfiguredTable$allowedColumns` are "the columns of the
//! underlying table that can be used by collaborations or analysis rules", so every column
//! the list names has to be a column the referenced dataset HAS. A create, or an update,
//! that names a column the dataset does not declare is refused with a
//! `ValidationException` (400, `reason` INVALID_CONFIGURATION) that names the underlying
//! table and the offending columns, and persists nothing — while a list naming only
//! columns it does have is accepted, whichever of them and however many it names. Where
//! this service cannot resolve the referenced dataset's schema at all it refuses no column:
//! "unknown" is not "absent".
//!
//! The rows vary what the rule generalises over — how many columns are absent, where in
//! the list they stand, whether one is repeated, whether a column differs from the
//! declared one only in case, and which `TableReference` member the table points at — so no
//! row is privileged. The `snowflake` member is what carries the dataset's schema in the
//! request itself (`SnowflakeTableReference$tableSchema`); the Data Catalog table a `glue`
//! member names is a second service's resource, so the catalog-resolved half of the rule is
//! proved by the router suite `cleanrooms_configured_table_underlying_schema`.
//!
//! Every request goes over the wire through the same `MultiServiceRouter` the production
//! router uses.

use serde_json::{json, Value};

use super::cleanrooms_collaboration_lifecycle::{error_code, error_message, Emulator};
use super::cleanrooms_configured_table::table_reference;

/// The name the Snowflake reference below carries
/// (`SnowflakeTableReference$tableName`), which is the underlying table a refusal names.
const SNOWFLAKE_TABLE: &str = "ORDERS";

/// The columns that reference DECLARES, as `(name, Snowflake type)` pairs: these are the
/// columns the underlying table has, so these are the ones `allowedColumns` may name. Both
/// `ColumnName` and `SnowflakeTableSchemaV1$columnName` admit lower case only (pattern
/// `^[a-z0-9_](([a-z0-9_ ]+-)*([a-z0-9_ ]+))?$`), so a declaration in another case is a row
/// of the Data Catalog arm of this rule (the router suite named above).
const DECLARED: [(&str, &str); 3] = [
    ("order_id", "BIGINT"),
    ("amount", "DECIMAL"),
    ("customer_region", "VARCHAR"),
];

/// The spellings of [`DECLARED`] an `allowedColumns` list carries: the declared names.
const STORED_COLUMNS: [&str; 3] = ["order_id", "amount", "customer_region"];

/// A `snowflake` `TableReference` over [`DECLARED`], built to the model's patterns
/// (`secretArn` matches `^arn:aws:secretsmanager:[a-z]{2}-[a-z]+-[0-9]:\d{12}:secret:.*$`).
fn snowflake_reference() -> Value {
    let schema: Vec<Value> = DECLARED
        .iter()
        .map(|(name, column_type)| json!({ "columnName": name, "columnType": column_type }))
        .collect();
    json!({
        "snowflake": {
            "secretArn": "arn:aws:secretsmanager:us-east-1:123456789012:secret:snowflake-creds",
            "accountIdentifier": "xy12345",
            "databaseName": "SALES_DB",
            "schemaName": "PUBLIC",
            "tableName": SNOWFLAKE_TABLE,
            "tableSchema": { "v1": schema },
        }
    })
}

/// The sentence the service answers a list naming absent columns with: fixed text around
/// the underlying table's name and the offending columns, bracketed and comma separated in
/// the order the request named them.
fn absent_columns_message(columns: &[&str]) -> String {
    format!(
        "The following columns in the allowedColumns list do not exist in the underlying \
         table {SNOWFLAKE_TABLE}: [{}]. Review the schema and try again.",
        columns.join(", ")
    )
}

/// One row: the `allowedColumns` a call carries, and the columns the refusal must name
/// (empty where the list is accepted).
struct Case {
    label: &'static str,
    allowed_columns: &'static [&'static str],
    absent: &'static [&'static str],
}

/// The table: accepted lists (every column, one column, the columns in another order) and
/// refused ones (one absent column at the end, one in the middle, two of them, the same one
/// twice, and a list of nothing but absent columns).
const CASES: [Case; 8] = [
    Case {
        label: "every declared column",
        allowed_columns: &STORED_COLUMNS,
        absent: &[],
    },
    Case {
        label: "one declared column",
        allowed_columns: &["amount"],
        absent: &[],
    },
    Case {
        label: "the declared columns in another order",
        allowed_columns: &["customer_region", "order_id"],
        absent: &[],
    },
    Case {
        label: "an absent column after the declared ones",
        allowed_columns: &["order_id", "amount", "loyalty_tier"],
        absent: &["loyalty_tier"],
    },
    Case {
        label: "an absent column between two declared ones",
        allowed_columns: &["order_id", "loyalty_tier", "amount"],
        absent: &["loyalty_tier"],
    },
    Case {
        label: "two absent columns",
        allowed_columns: &["order_id", "loyalty_tier", "lifetime_value"],
        absent: &["loyalty_tier", "lifetime_value"],
    },
    Case {
        label: "the same absent column twice",
        allowed_columns: &["loyalty_tier", "amount", "loyalty_tier"],
        absent: &["loyalty_tier"],
    },
    Case {
        label: "nothing but absent columns",
        allowed_columns: &["loyalty_tier", "lifetime_value"],
        absent: &["loyalty_tier", "lifetime_value"],
    },
];

/// Assert the answer to a call that named absent columns: the modelled refusal, its
/// sentence and its reason.
fn assert_refusal(label: &str, status: u16, error_type: &str, body: &Value, absent: &[&str]) {
    assert_eq!(
        status, 400,
        "case {label:?}: a list naming columns the underlying table does not have is \
         refused, got {status} with {body}"
    );
    assert_eq!(
        error_code(body),
        "ValidationException",
        "case {label:?}: expected a ValidationException, got {body}"
    );
    assert!(
        error_type.contains("ValidationException"),
        "case {label:?}: expected x-amzn-errortype to name ValidationException, got \
         {error_type:?}"
    );
    assert_eq!(
        error_message(body),
        absent_columns_message(absent),
        "case {label:?}: expected the absent-column sentence, got {body}"
    );
    assert_eq!(
        body["reason"].as_str(),
        Some("INVALID_CONFIGURATION"),
        "case {label:?}: expected reason INVALID_CONFIGURATION, got {body}"
    );
}

#[tokio::test]
async fn create_configured_table_refuses_columns_the_underlying_table_does_not_have() {
    for case in CASES.iter() {
        let label = case.label;
        let emulator = Emulator::new();
        let (status, error_type, created) = emulator
            .call_with_error_type(
                "POST",
                "/configuredTables",
                Some(json!({
                    "name": "underlying_create",
                    "tableReference": snowflake_reference(),
                    "allowedColumns": case.allowed_columns.to_vec(),
                    "analysisMethod": "DIRECT_QUERY",
                })),
            )
            .await;

        if case.absent.is_empty() {
            assert_eq!(
                status, 200,
                "case {label:?}: a list of columns the underlying table has is accepted, got \
                 {status} with {created}"
            );
            assert_eq!(
                created["configuredTable"]["allowedColumns"],
                json!(case.allowed_columns.to_vec()),
                "case {label:?}: the create must persist the list it carried, got {created}"
            );
            continue;
        }

        assert_refusal(label, status, &error_type, &created, case.absent);
        // A refused create persists nothing: the store holds no configured table at all.
        let store = emulator.store();
        let store = store.lock();
        assert!(
            store.configured_tables.is_empty() && store.configured_table_order.is_empty(),
            "case {label:?}: a refused create leaves no configured table behind, got {} table(s)",
            store.configured_tables.len()
        );
    }
}

#[tokio::test]
async fn update_configured_table_refuses_columns_the_underlying_table_does_not_have() {
    // The stored list every row starts from: the declared columns, so a refusal is about
    // the list the request carried rather than about the one it replaces.
    let stored: Vec<&str> = STORED_COLUMNS.to_vec();
    for case in CASES.iter() {
        let label = case.label;
        let emulator = Emulator::new();
        let (status, created) = emulator
            .create_configured_table(json!({
                "name": "underlying_update",
                "tableReference": snowflake_reference(),
                "allowedColumns": stored.clone(),
                "analysisMethod": "DIRECT_QUERY",
            }))
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: CreateConfiguredTable must succeed to set up the row, got {status} \
             with {created}"
        );
        let id = created["configuredTable"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label:?}: no configuredTable.id in {created}"))
            .to_string();

        let (status, error_type, updated) = emulator
            .call_with_error_type(
                "PATCH",
                &format!("/configuredTables/{id}"),
                Some(json!({ "allowedColumns": case.allowed_columns.to_vec() })),
            )
            .await;

        let (read_status, read) = emulator.get_configured_table(&id).await;
        assert_eq!(
            read_status, 200,
            "case {label:?}: expected GetConfiguredTable 200, got {read_status} with {read}"
        );

        if case.absent.is_empty() {
            assert_eq!(
                status, 200,
                "case {label:?}: a list of columns the underlying table has is accepted, got \
                 {status} with {updated}"
            );
            assert_eq!(
                read["configuredTable"]["allowedColumns"],
                json!(case.allowed_columns.to_vec()),
                "case {label:?}: the read must report the list the update carried, got {read}"
            );
            continue;
        }

        assert_refusal(label, status, &error_type, &updated, case.absent);
        // A refused update writes nothing: the read still serves the stored list.
        assert_eq!(
            read["configuredTable"]["allowedColumns"],
            json!(stored.clone()),
            "case {label:?}: a refused update must leave the stored list alone, got {read}"
        );
    }
}

#[tokio::test]
async fn a_reference_whose_schema_this_service_cannot_resolve_refuses_no_column() {
    // A `glue` reference names a Data Catalog table (nothing registers one here, so its
    // columns are unknown), and an `athena` or `databricks` reference names a dataset in a
    // store this emulator holds nothing of.
    for table_type in ["GLUE", "ATHENA", "DATABRICKS"] {
        let label = format!("tableReference={table_type}");
        let emulator = Emulator::new();
        let (status, created) = emulator
            .create_configured_table(json!({
                "name": "unresolved_schema",
                "tableReference": table_reference(table_type),
                "allowedColumns": ["loyalty_tier", "lifetime_value"],
                "analysisMethod": "DIRECT_QUERY",
            }))
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: a column list is not refused against a schema this service \
             cannot resolve, got {status} with {created}"
        );
        let id = created["configuredTable"]["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {label:?}: no configuredTable.id in {created}"))
            .to_string();

        let (status, updated) = emulator
            .call(
                "PATCH",
                &format!("/configuredTables/{id}"),
                Some(json!({ "allowedColumns": ["another_unknown_column"] })),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: nor is the list an update carries, got {status} with {updated}"
        );
        let (status, read) = emulator.get_configured_table(&id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetConfiguredTable 200, got {status} with {read}"
        );
        assert_eq!(
            read["configuredTable"]["allowedColumns"],
            json!(["another_unknown_column"]),
            "case {label:?}: the read must report the list the update carried, got {read}"
        );
    }
}
