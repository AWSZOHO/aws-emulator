// SPDX-License-Identifier: CC0-1.0

//! A Clean Rooms configured table's `allowedColumns` are judged against the DATA CATALOG
//! table its `glue` reference names — driven across the two services the question spans,
//! mounted on ONE engine exactly as `core/router/src/lib.rs` mounts them.
//!
//! RULE: `ConfiguredTable$allowedColumns` are "the columns of the underlying table that can
//! be used by collaborations or analysis rules", so every column the list names has to be a
//! column the referenced dataset HAS. For a `glue` reference the dataset is a Data Catalog
//! table, and its columns are the ones Glue's own store holds for it — the columns its
//! storage descriptor declares and its partition keys, which are columns of the dataset too.
//! A create, or an update, whose list names a column that table does not declare is refused
//! with a 400 `ValidationException` naming the table and those columns, and persists
//! nothing; a list naming only columns it declares is accepted, whatever case each is
//! spelled in. A reference naming a table the catalog does not hold refuses nothing:
//! "unknown" is not "absent".
//!
//! Two crates have to agree for that to hold (Clean Rooms judges the list, Glue holds the
//! catalog entry it is judged against), so the suite lives here rather than in either of
//! them. The `snowflake` arm of the same rule — the one reference member that carries the
//! schema in the request itself — is pinned in the Clean Rooms crate's own suite
//! `configured_table_underlying_columns`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cleanrooms_protected_query_execution::{
    cleanrooms, cleanrooms_try, emulator, glue, DATABASE,
};

/// The catalog table the configured tables below reference, and the columns it declares:
/// one spelled in mixed case, because a Data Catalog column name is not constrained to one
/// case and a column list naming it in another case names the same column.
const CATALOG_TABLE: &str = "purchases";
const DECLARED_COLUMNS: [(&str, &str); 2] = [("customer_id", "bigint"), ("Segment", "string")];

/// The partition key that table declares: "the partition keys for the dataset underlying
/// this schema" are columns of the dataset, so `allowedColumns` may name them.
const PARTITION_KEY: &str = "event_day";

/// The sentence the service refuses a list naming absent columns with.
fn absent_columns_message(columns: &[&str]) -> String {
    format!(
        "The following columns in the allowedColumns list do not exist in the underlying \
         table {CATALOG_TABLE}: [{}]. Review the schema and try again.",
        columns.join(", ")
    )
}

/// Register [`CATALOG_TABLE`] in the Data Catalog, with its declared columns and its
/// partition key.
async fn given_catalog_table(router: &MultiServiceRouter, case: &str) {
    glue(
        router,
        case,
        "CreateDatabase",
        &json!({ "DatabaseInput": { "Name": DATABASE } }),
    )
    .await;
    let columns: Vec<Value> = DECLARED_COLUMNS
        .iter()
        .map(|(name, data_type)| json!({ "Name": name, "Type": data_type }))
        .collect();
    glue(
        router,
        case,
        "CreateTable",
        &json!({
            "DatabaseName": DATABASE,
            "TableInput": {
                "Name": CATALOG_TABLE,
                "TableType": "EXTERNAL_TABLE",
                "StorageDescriptor": { "Columns": columns },
                "PartitionKeys": [{ "Name": PARTITION_KEY, "Type": "string" }],
            },
        }),
    )
    .await;
}

/// A `CreateConfiguredTable` body over the catalog table `table`, allowing `columns`.
fn create_body(name: &str, table: &str, columns: &[&str]) -> Value {
    json!({
        "name": name,
        "tableReference": { "glue": { "tableName": table, "databaseName": DATABASE } },
        "allowedColumns": columns,
        "analysisMethod": "DIRECT_QUERY",
    })
}

/// Assert the modelled refusal and its sentence.
fn assert_refusal(case: &str, status: u16, body: &Value, absent: &[&str]) {
    assert_eq!(
        status, 400,
        "case {case:?}: a list naming columns the catalog table does not declare is refused, \
         got {status} with {body}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(absent_columns_message(absent).as_str()),
        "case {case:?}: expected the absent-column sentence, got {body}"
    );
    assert_eq!(
        body["reason"].as_str(),
        Some("INVALID_CONFIGURATION"),
        "case {case:?}: expected reason INVALID_CONFIGURATION, got {body}"
    );
}

#[tokio::test]
async fn allowed_columns_are_judged_against_the_catalog_table_the_reference_names() {
    let case = "catalog-judged allowed columns";
    let router = emulator();
    given_catalog_table(&router, case).await;

    // Every column the catalog table holds — the declared ones in the case the list may
    // spell them in, and its partition key — is a column the list may name.
    let accepted = ["customer_id", "segment", PARTITION_KEY];
    let created = cleanrooms(
        &router,
        case,
        "POST",
        "/configuredTables",
        Some(&create_body("catalog_table", CATALOG_TABLE, &accepted)),
    )
    .await;
    assert_eq!(
        created["configuredTable"]["allowedColumns"],
        json!(accepted),
        "case {case:?}: the create must persist the list it carried, got {created}"
    );
    let id = created["configuredTable"]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no configuredTable.id in {created}"))
        .to_string();

    // An update naming a column the catalog table does not declare is refused, and writes
    // nothing: the read still serves the stored list.
    let (status, refused) = cleanrooms_try(
        &router,
        "PATCH",
        &format!("/configuredTables/{id}"),
        Some(&json!({ "allowedColumns": ["customer_id", "loyalty_tier"] })),
    )
    .await;
    assert_refusal(case, status, &refused, &["loyalty_tier"]);
    let read = cleanrooms(
        &router,
        case,
        "GET",
        &format!("/configuredTables/{id}"),
        None,
    )
    .await;
    assert_eq!(
        read["configuredTable"]["allowedColumns"],
        json!(accepted),
        "case {case:?}: a refused update must leave the stored list alone, got {read}"
    );

    // An update that narrows the list to columns the table declares is applied.
    let narrowed = ["segment"];
    cleanrooms(
        &router,
        case,
        "PATCH",
        &format!("/configuredTables/{id}"),
        Some(&json!({ "allowedColumns": narrowed })),
    )
    .await;
    let read = cleanrooms(
        &router,
        case,
        "GET",
        &format!("/configuredTables/{id}"),
        None,
    )
    .await;
    assert_eq!(
        read["configuredTable"]["allowedColumns"],
        json!(narrowed),
        "case {case:?}: the read must report the list the update carried, got {read}"
    );

    // A create naming columns the table does not declare is refused the same way, and
    // persists nothing: the configured table it would have minted is not there to read.
    let (status, refused) = cleanrooms_try(
        &router,
        "POST",
        "/configuredTables",
        Some(&create_body(
            "absent_columns",
            CATALOG_TABLE,
            &["loyalty_tier", "segment", "lifetime_value"],
        )),
    )
    .await;
    assert_refusal(case, status, &refused, &["loyalty_tier", "lifetime_value"]);
    assert!(
        refused.get("configuredTable").is_none(),
        "case {case:?}: a refused create answers with no configured table, got {refused}"
    );
}

#[tokio::test]
async fn a_reference_to_a_table_the_catalog_does_not_hold_refuses_no_column() {
    let case = "no catalog entry";
    let router = emulator();
    given_catalog_table(&router, case).await;

    // The columns of a table the catalog holds nothing for are unknown here, so no column
    // list can be diffed against them.
    let allowed = ["loyalty_tier", "lifetime_value"];
    let created = cleanrooms(
        &router,
        case,
        "POST",
        "/configuredTables",
        Some(&create_body("absent_table", "no_such_table", &allowed)),
    )
    .await;
    assert_eq!(
        created["configuredTable"]["allowedColumns"],
        json!(allowed),
        "case {case:?}: the create must persist the list it carried, got {created}"
    );
}
