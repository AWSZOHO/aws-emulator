// SPDX-License-Identifier: CC0-1.0

//! The UNDERLYING TABLE a configured table points at: the dataset behind a
//! `TableReference`, and which of its columns this service can resolve.
//!
//! `ConfiguredTable$allowedColumns` is "the columns of the underlying table that can be
//! used by collaborations or analysis rules", so a column named there has to be a column
//! that table HAS. Which columns it has is resolved where the referenced dataset's schema
//! lives, one arm per member of the `TableReference` union:
//!
//! * `glue` names a Data Catalog table, whose columns (the ones its storage descriptor
//!   declares, plus its partition keys, which are columns of the dataset too) are read
//!   from that catalog's own store — the same read the rows of a protected query are
//!   planned from ([`super::protected_query_run`]);
//! * `snowflake` carries the schema itself, in `SnowflakeTableReference$tableSchema`, so
//!   the columns it declares are the table's columns as this service is told them;
//! * `athena` and `databricks` name a dataset in a store this emulator holds nothing of,
//!   so its columns are unknown here and nothing can be diffed against them.
//!
//! An unknown schema is [`None`] rather than an empty column list: "this service cannot
//! say" is not "the table has no columns", and only a resolved schema can refuse anything.

use super::*;

/// What a column list is diffed against: the underlying table's NAME, as the reference
/// carries it, and the columns it declares.
#[derive(Debug, Clone)]
pub struct UnderlyingTable {
    /// `GlueTableReference$tableName` / `SnowflakeTableReference$tableName` — the name the
    /// refusal reports the table by.
    pub name: String,
    /// The column names the referenced dataset declares, in the order it declares them.
    pub columns: Vec<String>,
}

impl UnderlyingTable {
    /// The columns of `allowed` this table does NOT declare, each named once, in the order
    /// `allowed` names them.
    ///
    /// Column names are matched without regard to ASCII case, the way the columns of a
    /// catalog relation are matched when a query's statement is planned over it
    /// ([`super::protected_query_run`]), so a list that differs from the catalog only in
    /// case names the same columns. Each side is case-folded ONCE into a set, so the work is
    /// linear in the two lists rather than their product — the same shape as
    /// [`super::analysis_rule_columns_outside_allowed`]. An empty answer is a consistent
    /// list — "nothing to refuse".
    pub fn columns_outside(&self, allowed: &[String]) -> Vec<String> {
        let declared: HashSet<String> = self
            .columns
            .iter()
            .map(|column| column.to_ascii_lowercase())
            .collect();
        let mut outside = Vec::new();
        let mut seen = HashSet::new();
        for column in allowed {
            let folded = column.to_ascii_lowercase();
            if !declared.contains(&folded) && seen.insert(folded) {
                outside.push(column.clone());
            }
        }
        outside
    }
}

/// The underlying table `reference` points at, where this service can resolve its
/// columns, and `None` where it cannot (see the module docs).
pub fn underlying_table<Eng: Send + Sync + 'static>(
    engine: &Eng,
    reference: &TableReference,
) -> Option<UnderlyingTable> {
    match reference {
        TableReference::Glue(glue) => {
            let columns = catalog_table_columns(engine, &glue.database_name, &glue.table_name)?;
            Some(UnderlyingTable {
                name: glue.table_name.clone(),
                columns,
            })
        }
        TableReference::Snowflake(snowflake) => {
            let SnowflakeTableSchema::V1(declared) = &snowflake.table_schema;
            Some(UnderlyingTable {
                name: snowflake.table_name.clone(),
                columns: declared
                    .iter()
                    .map(|column| column.column_name.clone())
                    .collect(),
            })
        }
        // Nothing here holds the schema of an Athena or a Databricks dataset.
        TableReference::Athena(_) | TableReference::Databricks(_) => None,
    }
}

/// The columns the Data Catalog table `database_name`.`table_name` declares, read from the
/// catalog's own store, and `None` when the catalog holds no such table or the table
/// declares no column at all — neither of which says a column does not exist.
fn catalog_table_columns<Eng: Send + Sync + 'static>(
    engine: &Eng,
    database_name: &str,
    table_name: &str,
) -> Option<Vec<String>> {
    let catalog = ::service_com_amazonaws_glue_awsglue::state::service_state(engine)?;
    // What the catalog holds for this table is read under ITS guard only, and nothing of
    // this service's store is touched while that guard is held.
    let held = {
        let store = catalog.lock();
        store
            .database_in_any_region(caller_account_id(), database_name)
            .and_then(|database| {
                database
                    .tables
                    .get(&::service_com_amazonaws_glue_awsglue::state::fold_name(
                        table_name,
                    ))
            })
            .cloned()
    }?;
    let columns: Vec<String> = held
        .storage_descriptor
        .as_ref()
        .and_then(|storage| storage.columns.clone())
        .unwrap_or_default()
        .into_iter()
        .chain(held.partition_keys.clone().unwrap_or_default())
        .map(|column| column.name)
        .collect();
    (!columns.is_empty()).then_some(columns)
}

/// What the service says when a configured table's `allowedColumns` would name columns the
/// underlying table does not have.
///
/// The sentence states which columns of the list the table does not have and the remedy.
/// Its two variable parts are the underlying table's name ([`UnderlyingTable::name`]) and
/// the offending column names, as the request spelled them, rendered bracketed and comma
/// separated ([`UnderlyingTable::columns_outside`]).
pub fn allowed_columns_outside_underlying_table_message(
    table_name: &str,
    columns: &[String],
) -> String {
    format!(
        "The following columns in the allowedColumns list do not exist in the underlying \
         table {table_name}: [{}]. Review the schema and try again.",
        columns.join(", ")
    )
}
