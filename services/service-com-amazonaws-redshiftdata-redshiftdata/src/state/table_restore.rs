// SPDX-License-Identifier: CC0-1.0

//! Restoring ONE TABLE of a captured warehouse into a live one.
//!
//! `RestoreTableFromClusterSnapshot` "creates a new table from a table in an
//! Amazon Redshift cluster snapshot" and "you must create the new table within
//! the Amazon Redshift cluster that the snapshot was taken from"
//! (`smithy_query(query="doc", operation="RestoreTableFromClusterSnapshot")`), so
//! the work is a copy from a [`WarehouseCapture`] into the databases of a live
//! warehouse — one table of one database, not the whole warehouse
//! [`restore_warehouse`] writes back.
//!
//! It lives HERE, beside the capture and the budget, for the same reason the
//! whole-warehouse pair does: the SQL engine the databases live in belongs to
//! this crate, so a control plane that restores a table asks for it through this
//! seam and holds an opaque capture. Nothing is reported as restored unless the
//! engine really wrote it — the answer says which of the four things the request
//! named was not there, and a control plane turns that into its own modelled
//! fault.

use super::*;

/// How many rows one table restore copies before it is given up on, unless the
/// control plane asking for the restore holds it to fewer.
///
/// The emulator's own bound, like [`MAX_DATABASE_PAGES`] around it: the copy
/// streams a row at a time, so this bounds the WORK one request can ask for
/// rather than the memory it holds, and it is far above any table an emulator
/// serves.
///
/// PUBLIC so the control plane that asks for a restore passes it in as the bound
/// the copy is held to (`redshift`'s `state/cluster_data.rs` does), which keeps
/// the bound stated at the call it governs rather than only here.
pub const MAX_RESTORED_TABLE_ROWS: i64 = 200_000;

/// How often the copy checks its deadline while streaming rows.
const ROWS_PER_DEADLINE_CHECK: i64 = 1_000;

/// Which table of which databases a restore moves, and what to call the copy.
///
/// The members are `RestoreTableFromClusterSnapshot`'s own: the source database,
/// schema and table the snapshot holds, and the database, schema and name the new
/// table is created under.
#[derive(Debug, Clone)]
pub struct TableRestoreRequest {
    /// "The name of the source database that contains the table to restore from."
    pub source_database: String,
    /// "The name of the source schema that contains the table to restore from",
    /// and `None` for a request that named none — which is the default schema.
    pub source_schema: Option<String>,
    /// "The name of the source table to restore from."
    pub source_table: String,
    /// "The name of the database to restore the table to", and `None` for a
    /// request that named none — which is the source database.
    pub target_database: Option<String>,
    /// "The name of the schema to restore the table to", and `None` for a request
    /// that named none — which is the source schema.
    pub target_schema: Option<String>,
    /// "The name of the table to create as a result of the current request."
    pub new_table: String,
}

/// What a table restore did, or which of the names the request carried resolved
/// to nothing.
///
/// The negative answers are the things a restore can fail on that are about the
/// REQUEST rather than about the engine — one per NAME it carried, so the control
/// plane that asked for it can answer each with its own modelled fault and say
/// which value was wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableRestored {
    /// The new table is in the target database, holding this many rows.
    Restored {
        /// How many rows the copy wrote.
        rows: i64,
        /// How many bytes of VALUES those rows carry, as the engine stores
        /// them: the volume of data the copy moved, for a control plane that
        /// reports a restore's progress
        /// (`redshift`'s `TableRestoreStatus$TotalDataInMegaBytes`).
        bytes: i64,
    },
    /// The capture holds no database of that name, so there is no table to copy.
    SourceDatabaseAbsent,
    /// The captured database holds no schema of that name, so the name reaches
    /// no table of it at all.
    SourceSchemaAbsent,
    /// The captured database holds no such table, under the schema the request
    /// named.
    SourceTableAbsent {
        /// The tables that schema DOES hold, in the catalogue's own order — the
        /// names a `SourceTableName` could have named. The control plane that
        /// asked for the restore is what turns them into the suggestion its
        /// refusal carries, so nothing here decides which of them is the nearest
        /// to the name the request sent.
        candidates: Vec<String>,
    },
    /// The live warehouse holds no database of that name to restore into.
    TargetDatabaseAbsent,
    /// The target database holds no schema of that name, so the new table has
    /// nowhere to be created.
    TargetSchemaAbsent,
    /// The target database already holds a table under the new name, and a
    /// restore creates a NEW table rather than replacing one.
    NewTableExists,
    /// The source table holds more rows than this restore copies (the bound the
    /// asking control plane set, capped by [`MAX_RESTORED_TABLE_ROWS`]).
    SourceTableTooLarge {
        /// The bound the table is past.
        limit: i64,
    },
}

/// Copy one table of `capture` into the live databases of `target`, writing at
/// most `row_limit` rows.
///
/// BLOCKING, deliberately, exactly as [`restore_warehouse`] is: it drives the SQL
/// engine, so the CALLER must put it on a blocking pool
/// (`tokio::task::spawn_blocking`) and bound the wait for it, which is what the
/// control plane's own seam does. Its own deadline is [`COPY_TIMEOUT`], checked
/// while waiting for a database and between batches of rows, so it always gives
/// up before a request that waits [`COPY_REQUEST_BUDGET`] for it does.
///
/// `row_limit` is the row bound the asking control plane holds this copy to,
/// capped by [`MAX_RESTORED_TABLE_ROWS`] so no caller can ask for an unbounded
/// one.
///
/// The copy is made with SQL on the two connections, because the two ends are
/// different databases and the engine's page-level copy moves a whole database:
/// the new table is created with the source table's COLUMNS, declared as the
/// source declares them, and the source rows are streamed into it, so the values
/// keep the storage class the engine held them under and the copy's columns are
/// described exactly as the source's are. Nothing else of the target database is
/// touched, and a copy that cannot be completed leaves no half-written table
/// behind — the whole write is one engine transaction.
pub fn restore_table<Eng: Send + Sync + 'static>(
    engine: &Eng,
    capture: &WarehouseCapture,
    target: &ConnectionTarget,
    request: &TableRestoreRequest,
    row_limit: i64,
) -> Result<TableRestored, WarehouseUnavailable> {
    let Some(state) = service_state(engine) else {
        return Err(WarehouseUnavailable::StoreUnreachable);
    };
    let deadline = Instant::now() + COPY_TIMEOUT;

    let Some(source) = capture.database(&request.source_database) else {
        return Ok(TableRestored::SourceDatabaseAbsent);
    };
    // "If you omit the TargetDatabaseName, the table is restored to the source
    // database": the target database defaults to the source's.
    let target_database = request
        .target_database
        .clone()
        .unwrap_or_else(|| request.source_database.clone());
    let handles = state.lock().warehouse_handles(target);
    let Some((_, destination)) = handles
        .into_iter()
        .find(|(database, _)| database == &target_database)
    else {
        return Ok(TableRestored::TargetDatabaseAbsent);
    };

    let source = lock_database_until(&source, deadline)
        .ok_or(WarehouseUnavailable::TimedOut(COPY_TIMEOUT))?;
    let mut destination = lock_database_until(&destination, deadline)
        .ok_or(WarehouseUnavailable::TimedOut(COPY_TIMEOUT))?;

    // Which ENGINE relation each name addresses, under its own database's
    // catalogue of schemas — the one rule a statement's table name is resolved by
    // ([`redshift_sql::engine_table_name`]), so a restore reaches exactly the
    // table a `SELECT` of the same name would.
    let Some(source_relation) = relation_in(&source, request.source_schema.as_deref(), &request.source_table)
    else {
        return Ok(TableRestored::SourceSchemaAbsent);
    };
    // "If you omit the TargetSchemaName, the table is restored to the source
    // schema."
    let target_schema = request
        .target_schema
        .clone()
        .or_else(|| request.source_schema.clone());
    let Some(new_relation) = relation_in(&destination, target_schema.as_deref(), &request.new_table)
    else {
        return Ok(TableRestored::TargetSchemaAbsent);
    };

    let columns = match table_columns(&source, &source_relation) {
        Ok(Some(columns)) => columns,
        // The name reaches a schema the captured database holds but no table of
        // it, so the answer carries that schema's own tables: which of them the
        // caller is told to consider is the asking control plane's decision.
        Ok(None) => {
            return match tables_under(&source, request.source_schema.as_deref()) {
                Ok(candidates) => Ok(TableRestored::SourceTableAbsent { candidates }),
                Err(error) => Err(engine_failure(error)),
            }
        }
        Err(error) => return Err(engine_failure(error)),
    };
    match table_columns(&destination, &new_relation) {
        // A restore creates a NEW table, so a name the target database already
        // holds is not one it can create.
        Ok(Some(_)) => return Ok(TableRestored::NewTableExists),
        Ok(None) => {}
        Err(error) => return Err(engine_failure(error)),
    }

    copy_rows(
        &source,
        &mut destination,
        &source_relation,
        &new_relation,
        &columns,
        deadline,
        row_limit.clamp(0, MAX_RESTORED_TABLE_ROWS),
    )
}

/// The engine relation `schema`.`table` addresses in `database`, or `None` when
/// that database holds no such schema — in which case the name reaches no table of
/// it at all.
///
/// A request that names no schema addresses the database's default schema, which
/// is where an unqualified name lives.
fn relation_in(database: &Database, schema: Option<&str>, table: &str) -> Option<String> {
    let Some(schema) = schema else {
        return Some(redshift_sql::engine_table_name(
            &[table.to_string()],
            &database.schemas,
        ));
    };
    if !schema.eq_ignore_ascii_case(DEFAULT_SCHEMA)
        && !redshift_sql::holds_schema(&database.schemas, schema)
    {
        return None;
    }
    Some(redshift_sql::engine_table_name(
        &[schema.to_string(), table.to_string()],
        &database.schemas,
    ))
}

/// The tables `database` holds under `schema`, by the name a request would have
/// named one of them, in the catalogue's own order.
///
/// A request that names no schema addresses the database's default schema, whose
/// tables the engine holds under their bare names; any other schema's tables are
/// held under the qualified name ([`redshift_sql::engine_table_name`]), so the
/// name a request would use is what follows that prefix.
fn tables_under(database: &Database, schema: Option<&str>) -> rusqlite::Result<Vec<String>> {
    let qualifier = schema
        .filter(|name| !name.eq_ignore_ascii_case(DEFAULT_SCHEMA))
        .map(|name| format!("{name}."));
    let mut listing = database.connection.prepare(
        "SELECT name FROM sqlite_master WHERE type IN ('table', 'view') \
         AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )?;
    let mut held: Vec<String> = Vec::new();
    let mut rows = listing.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(0)?;
        match &qualifier {
            // `get` answers None for an index that is not a character boundary,
            // so a name whose bytes do not split there is simply not this
            // schema's.
            Some(prefix) => {
                if name
                    .get(..prefix.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
                {
                    if let Some(table) = name.get(prefix.len()..) {
                        held.push(table.to_string());
                    }
                }
            }
            None => {
                if !name.contains('.') {
                    held.push(name);
                }
            }
        }
    }
    Ok(held)
}

/// One column of the table a restore copies: the name the engine holds it under,
/// and the declaration the copy repeats for it.
#[derive(Debug, Clone)]
struct CopiedColumn {
    /// The column's name, which the copy reads and writes the values under.
    name: String,
    /// How the NEW table declares this column, in the engine's own SQL: the
    /// source table's own declaration for it — its name, its type and the
    /// options it carries.
    declaration: String,
}

/// The columns of `relation`, or `None` when the database holds no such table.
///
/// The names are read off the engine's own prepared statement rather than from a
/// catalogue query: preparing `SELECT * FROM <relation>` is what decides whether
/// the table is there, and the statement it compiles carries the columns it would
/// report.
///
/// What each column is DECLARED as comes from the `CREATE` the relation was made
/// with, as the engine's catalog holds it, read by the one reader of a relation's
/// definition ([`super::column_origins::column_declarations`]) — so a copy declares
/// exactly what the source declares. A column whose declaration cannot be read is
/// declared with the type the engine reports for it, and one the engine reports
/// no type for is declared by name alone, which is all there is to repeat.
fn table_columns(
    database: &Database,
    relation: &str,
) -> rusqlite::Result<Option<Vec<CopiedColumn>>> {
    let statement = match database
        .connection
        .prepare(&format!("SELECT * FROM {} LIMIT 0", quoted(relation)))
    {
        Ok(statement) => statement,
        // The engine reports a name it cannot resolve as an error on PREPARE,
        // which is this question's negative answer rather than a failure.
        Err(rusqlite::Error::SqliteFailure(_, Some(ref message)))
            if message.contains("no such table") =>
        {
            return Ok(None)
        }
        Err(error) => return Err(error),
    };
    let declared = super::column_origins::column_declarations(
        super::column_origins::relation_definition(&database.connection, relation).as_deref(),
    );
    Ok(Some(
        statement
            .columns()
            .map(|column| {
                let name = column.name().to_string();
                let declaration = declared
                    .get(&name.to_ascii_lowercase())
                    .cloned()
                    .unwrap_or_else(|| declared_as(&name, column.decl_type()));
                CopiedColumn { name, declaration }
            })
            .collect(),
    ))
}

/// How a column with no declaration to repeat is declared in the copy: with the
/// type the engine reports for it, and by name alone when the engine reports
/// none — a column the source itself declares no type for.
///
/// The engine reports a declared type as the TEXT its own `CREATE` carried
/// between the column's name and the next column, so only a plain type token
/// ([`is_type_token`]) is repeated: anything else is not a type name, and the
/// copy declares that column by name alone rather than carrying unread text into
/// the statement that creates it.
fn declared_as(name: &str, declared_type: Option<&str>) -> String {
    match declared_type.filter(|declared_type| is_type_token(declared_type)) {
        Some(declared_type) => format!("{} {declared_type}", quoted(name)),
        None => quoted(name),
    }
}

/// Whether `declared` is a plain type token: a type NAME, and the size that type
/// declares — a `(n)` or a `(p,s)` — and nothing else.
fn is_type_token(declared: &str) -> bool {
    let (name, size) = match declared.split_once('(') {
        Some((name, rest)) => match rest.strip_suffix(')') {
            Some(size) => (name, Some(size)),
            None => return false,
        },
        None => (declared, None),
    };
    let named = !name.trim().is_empty()
        && name
            .chars()
            .all(|character| character.is_ascii_alphabetic() || character == ' ' || character == '_');
    let sized = size.is_none_or(|size| {
        !size.trim().is_empty()
            && size.split(',').all(|part| {
                let part = part.trim();
                !part.is_empty() && part.chars().all(|digit| digit.is_ascii_digit())
            })
    });
    named && sized
}

/// Create `new_relation` with `columns` in `destination` and stream the rows of
/// `source_relation` into it.
///
/// One engine transaction, so a copy that cannot be completed leaves the target
/// database exactly as it found it. The deadline is checked every
/// [`ROWS_PER_DEADLINE_CHECK`] rows, which is the cancellation point a bounded
/// request needs, and the row count is bounded by `row_limit` before any further
/// row is written.
fn copy_rows(
    source: &Database,
    destination: &mut Database,
    source_relation: &str,
    new_relation: &str,
    columns: &[CopiedColumn],
    deadline: Instant,
    row_limit: i64,
) -> Result<TableRestored, WarehouseUnavailable> {
    // The new table declares the columns the SOURCE table declares: a restore
    // "creates a new table from a table in an Amazon Redshift cluster snapshot",
    // so the copy holds the source's columns as the source declares them — their
    // types and the options those declarations carry — and every reader
    // afterwards describes a column of the copy exactly as it describes the
    // source's.
    let declared = columns
        .iter()
        .map(|column| column.declaration.clone())
        .collect::<Vec<_>>()
        .join(", ");
    // The columns the values are written under, which is the engine's own name
    // for each of them.
    let named = columns
        .iter()
        .map(|column| quoted(&column.name))
        .collect::<Vec<_>>()
        .join(", ");
    let placeholders = (0..columns.len())
        .map(|_| "?")
        .collect::<Vec<_>>()
        .join(", ");

    let (rows_written, bytes_written) = {
        let transaction = destination
            .connection
            .unchecked_transaction()
            .map_err(engine_failure)?;
        transaction
            .execute(
                &format!("CREATE TABLE {} ({declared})", quoted(new_relation)),
                [],
            )
            .map_err(engine_failure)?;

        let mut read = source
            .connection
            .prepare(&format!("SELECT * FROM {}", quoted(source_relation)))
            .map_err(engine_failure)?;
        let mut rows = read.query([]).map_err(engine_failure)?;
        let mut insert = transaction
            .prepare(&format!(
                "INSERT INTO {} ({named}) VALUES ({placeholders})",
                quoted(new_relation)
            ))
            .map_err(engine_failure)?;

        let mut written: i64 = 0;
        let mut bytes: i64 = 0;
        while let Some(row) = rows.next().map_err(engine_failure)? {
            if written % ROWS_PER_DEADLINE_CHECK == 0 && Instant::now() >= deadline {
                return Err(WarehouseUnavailable::TimedOut(COPY_TIMEOUT));
            }
            if written >= row_limit {
                // The transaction is dropped unfinished, so the table this copy
                // created is not in the target database: a restore the emulator
                // will not make leaves nothing behind.
                return Ok(TableRestored::SourceTableTooLarge { limit: row_limit });
            }
            let values: Vec<rusqlite::types::Value> = (0..columns.len())
                .map(|index| row.get(index))
                .collect::<rusqlite::Result<_>>()
                .map_err(engine_failure)?;
            bytes = bytes.saturating_add(values.iter().map(stored_bytes).sum::<i64>());
            insert
                .execute(rusqlite::params_from_iter(values))
                .map_err(engine_failure)?;
            written += 1;
        }
        drop(insert);
        transaction.commit().map_err(engine_failure)?;
        (written, bytes)
    };

    Ok(TableRestored::Restored {
        rows: rows_written,
        bytes: bytes_written,
    })
}

/// How many bytes one copied value occupies, as the engine stores it.
///
/// A number is stored in the engine's own eight-byte storage class, a text or
/// blob value in the bytes it carries, and a null value in none — so the sum
/// over a copy is the volume of data that copy really moved.
fn stored_bytes(value: &rusqlite::types::Value) -> i64 {
    match value {
        rusqlite::types::Value::Null => 0,
        rusqlite::types::Value::Integer(_) | rusqlite::types::Value::Real(_) => 8,
        rusqlite::types::Value::Text(text) => i64::try_from(text.len()).unwrap_or(i64::MAX),
        rusqlite::types::Value::Blob(bytes) => i64::try_from(bytes.len()).unwrap_or(i64::MAX),
    }
}

/// One identifier as the engine reads it: double-quoted, with an embedded quote
/// doubled, so a name carrying a quote or a dot cannot change the statement it
/// travels in.
fn quoted(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

/// The engine failure a copy could not be made through, with any host path
/// scrubbed out of it exactly as every other engine error of this crate is.
fn engine_failure(error: rusqlite::Error) -> WarehouseUnavailable {
    WarehouseUnavailable::Engine(scrub_paths(&error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the declaration table: a source table's own `CREATE`, and the
    /// rows seeded into it.
    ///
    /// The rows differ along what the rule generalises over — the kinds of
    /// declaration a column can carry: a type with no size, one with a declared
    /// length, one with a declared precision and scale, a datetime type, the
    /// `NOT NULL` and `DEFAULT` options, a delimited column name, a column with
    /// no declared type at all, and a table of several columns at once.
    struct DeclarationCase {
        /// What this row varies, named in every assertion.
        case: &'static str,
        /// The `CREATE` the source table is made with.
        create: &'static str,
        /// A statement seeding the source table, so the copy is of a table with
        /// rows in it.
        insert: &'static str,
        /// How many rows that seeding writes.
        rows: i64,
    }

    /// The source table every row creates, and the copy made of it.
    const SOURCE: &str = "source_table";
    const COPY: &str = "copied_table";

    /// Each column of `relation` as the ENGINE reports it: its name and the type
    /// its declaration gives it, which is what `ColumnMetadata` is built from.
    fn reported_columns(database: &Database, relation: &str) -> Vec<(String, Option<String>)> {
        let statement = database
            .connection
            .prepare(&format!("SELECT * FROM {} LIMIT 0", quoted(relation)))
            .expect("the engine must describe a relation it holds");
        statement
            .columns()
            .map(|column| {
                (
                    column.name().to_string(),
                    column.decl_type().map(str::to_ascii_lowercase),
                )
            })
            .collect()
    }

    /// What `relation` DECLARES about each of its columns, read the one way
    /// every reader of a relation's definition reads it.
    fn declared_columns_of(
        database: &Database,
        relation: &str,
    ) -> std::collections::BTreeMap<String, super::super::column_metadata::DeclaredColumn> {
        super::super::column_origins::declared_columns(
            super::super::column_origins::relation_definition(&database.connection, relation)
                .as_deref(),
        )
    }

    /// Every row of `relation`, in the engine's own order.
    fn rows_of(database: &Database, relation: &str) -> Vec<Vec<rusqlite::types::Value>> {
        let mut statement = database
            .connection
            .prepare(&format!("SELECT * FROM {}", quoted(relation)))
            .expect("the engine must read a relation it holds");
        let count = statement.column_count();
        let mut rows = statement.query([]).expect("the read must run");
        let mut held = Vec::new();
        while let Some(row) = rows.next().expect("every row must be readable") {
            held.push(
                (0..count)
                    .map(|index| row.get(index).expect("every value must be readable"))
                    .collect(),
            );
        }
        held
    }

    /// A copied table DECLARES the columns the source table declares.
    ///
    /// The rule: a restore creates a new table FROM a table, so the copy holds
    /// the source's columns as the source declares them — the engine reports the
    /// same type for a column of the copy as for the source's, and the copy's own
    /// definition carries the same nullability and default — and a reader that
    /// describes a column of the copy (a result set's `ColumnMetadata`, the
    /// catalogue) answers exactly what it answers for the source's.
    #[test]
    fn a_copied_table_declares_the_columns_the_source_declares() {
        let cases = [
            DeclarationCase {
                case: "a type with no declared size",
                create: "CREATE TABLE source_table (id INTEGER)",
                insert: "INSERT INTO source_table (id) VALUES (1), (2)",
                rows: 2,
            },
            DeclarationCase {
                case: "a character type with a declared length",
                create: "CREATE TABLE source_table (code VARCHAR(16))",
                insert: "INSERT INTO source_table (code) VALUES ('ada')",
                rows: 1,
            },
            DeclarationCase {
                case: "a fixed-length character type",
                create: "CREATE TABLE source_table (region CHAR(4))",
                insert: "INSERT INTO source_table (region) VALUES ('euw1')",
                rows: 1,
            },
            DeclarationCase {
                case: "an exact-numeric type with a precision and a scale",
                create: "CREATE TABLE source_table (amount NUMERIC(10,2))",
                insert: "INSERT INTO source_table (amount) VALUES ('10.25')",
                rows: 1,
            },
            DeclarationCase {
                case: "a datetime type",
                create: "CREATE TABLE source_table (seen TIMESTAMP)",
                insert: "INSERT INTO source_table (seen) VALUES ('2024-01-01 00:00:00')",
                rows: 1,
            },
            DeclarationCase {
                case: "a column declared NOT NULL",
                create: "CREATE TABLE source_table (id BIGINT NOT NULL)",
                insert: "INSERT INTO source_table (id) VALUES (7)",
                rows: 1,
            },
            DeclarationCase {
                case: "a column declaring a default",
                create: "CREATE TABLE source_table (hits INTEGER DEFAULT 0)",
                insert: "INSERT INTO source_table (hits) VALUES (3)",
                rows: 1,
            },
            DeclarationCase {
                case: "a delimited column name",
                create: "CREATE TABLE source_table (\"Order Id\" INTEGER)",
                insert: "INSERT INTO source_table (\"Order Id\") VALUES (11)",
                rows: 1,
            },
            DeclarationCase {
                // A name carrying the engine's own quote character: the copy's
                // declaration has to name exactly this column and nothing else,
                // whatever the name carries.
                case: "a column name carrying a quote",
                create: "CREATE TABLE source_table (\"od\"\"d\" VARCHAR(8))",
                insert: "INSERT INTO source_table (\"od\"\"d\") VALUES ('here')",
                rows: 1,
            },
            DeclarationCase {
                case: "a column with no declared type at all",
                create: "CREATE TABLE source_table (anything)",
                insert: "INSERT INTO source_table (anything) VALUES ('text')",
                rows: 1,
            },
            DeclarationCase {
                // A relation CONSTRAINT, which describes the table rather than
                // the column's values: the copy carries the column's type and
                // the rows, and declares no key of its own.
                case: "a column carrying a key constraint",
                create: "CREATE TABLE source_table (id INTEGER PRIMARY KEY, code VARCHAR(8))",
                insert: "INSERT INTO source_table (id, code) VALUES (1, 'a'), (2, 'b')",
                rows: 2,
            },
            DeclarationCase {
                // A column whose values the relation COMPUTES: a copy made by
                // writing the source's rows cannot declare one — a generated
                // column takes no written value — so it holds those values as a
                // column of the same type.
                case: "a column the source computes",
                create: "CREATE TABLE source_table (a INTEGER, b INTEGER GENERATED ALWAYS AS (a + 1))",
                insert: "INSERT INTO source_table (a) VALUES (1), (2)",
                rows: 2,
            },
            DeclarationCase {
                case: "several columns of different declarations",
                create: "CREATE TABLE source_table (id INTEGER NOT NULL, name VARCHAR(16), \
                         amount NUMERIC(12,4) DEFAULT 0, seen TIMESTAMP)",
                insert: "INSERT INTO source_table (id, name, amount, seen) VALUES \
                         (1, 'ada', '2.5000', '2024-01-01 00:00:00'), \
                         (2, 'alan', '3.0000', '2024-01-02 00:00:00')",
                rows: 2,
            },
        ];

        for DeclarationCase {
            case,
            create,
            insert,
            rows,
        } in cases
        {
            let source = Database::open().expect("the engine must open a database");
            source
                .connection
                .execute_batch(create)
                .unwrap_or_else(|error| panic!("case {case:?}: the source table must be created, got {error}"));
            source
                .connection
                .execute_batch(insert)
                .unwrap_or_else(|error| panic!("case {case:?}: the source rows must be written, got {error}"));
            let mut destination = Database::open().expect("the engine must open a database");

            let columns = table_columns(&source, SOURCE)
                .unwrap_or_else(|error| panic!("case {case:?}: the source columns must be read, got {error}"))
                .unwrap_or_else(|| panic!("case {case:?}: the source table must be there"));
            let copied = copy_rows(
                &source,
                &mut destination,
                SOURCE,
                COPY,
                &columns,
                Instant::now() + COPY_TIMEOUT,
                MAX_RESTORED_TABLE_ROWS,
            )
            .unwrap_or_else(|error| panic!("case {case:?}: the copy must be made, got {error:?}"));
            match copied {
                TableRestored::Restored { rows: written, .. } => assert_eq!(
                    written, rows,
                    "case {case:?}: expected {rows} rows copied, got {written}"
                ),
                ref other => {
                    panic!("case {case:?}: expected the copy to be made, got {other:?}")
                }
            }

            // The engine reports the SAME type for every column of the copy as
            // for the source's, which is what a column's reported precision,
            // scale and type name are built from.
            let declared_in_source = reported_columns(&source, SOURCE);
            let declared_in_copy = reported_columns(&destination, COPY);
            assert_eq!(
                declared_in_copy, declared_in_source,
                "case {case:?}: expected the copy to declare {declared_in_source:?}, got \
                 {declared_in_copy:?}"
            );

            // … and the copy's own definition carries the same nullability and
            // default for each of them, which is what a column's reported
            // nullability and default are built from.
            let options_in_source = declared_columns_of(&source, SOURCE);
            let options_in_copy = declared_columns_of(&destination, COPY);
            assert_eq!(
                options_in_copy, options_in_source,
                "case {case:?}: expected the copy to carry the source's column options \
                 {options_in_source:?}, got {options_in_copy:?}"
            );

            // The VALUES are still the source's: declaring the columns changes
            // nothing about what the copy holds.
            let values_in_source = rows_of(&source, SOURCE);
            let values_in_copy = rows_of(&destination, COPY);
            assert_eq!(
                values_in_copy, values_in_source,
                "case {case:?}: expected the copy to hold the source's rows \
                 {values_in_source:?}, got {values_in_copy:?}"
            );
        }
    }

    /// The type a copy repeats for a column it has no declaration to read is a
    /// plain type TOKEN — a type name and the size that type declares — and text
    /// that is not one is not repeated at all, so nothing but a type can reach
    /// the statement that creates the copy.
    ///
    /// The rows span what the engine reports as a declared type: a bare name, a
    /// name of two words, a declared length, a declared precision and scale, and
    /// the forms that are not a type — an unclosed or non-numeric size, a quoted
    /// name, text carrying the punctuation of a column list, and nothing at all.
    #[test]
    fn only_a_plain_type_token_is_repeated_as_a_columns_type() {
        let cases = [
            ("a bare type name", "INTEGER", true),
            ("a type name of two words", "double precision", true),
            ("a declared length", "varchar(16)", true),
            ("a declared precision and scale", "numeric(10,2)", true),
            ("an unclosed size", "varchar(16", false),
            ("a size that is not a number", "varchar(sixteen)", false),
            ("text carrying a column list's punctuation", "x) , b INT )--", false),
            ("a quoted type name", "\"int\"", false),
            ("nothing at all", "", false),
        ];
        for (case, declared, token) in cases {
            assert_eq!(
                is_type_token(declared),
                token,
                "case {case:?}: expected is_type_token({declared:?}) to be {token}"
            );
            let declaration = declared_as("col", Some(declared));
            let expected = if token {
                format!("\"col\" {declared}")
            } else {
                "\"col\"".to_string()
            };
            assert_eq!(
                declaration, expected,
                "case {case:?}: expected the declaration {expected:?}, got {declaration:?}"
            );
        }
    }
}
