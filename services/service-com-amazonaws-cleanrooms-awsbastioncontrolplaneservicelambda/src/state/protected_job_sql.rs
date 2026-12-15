// SPDX-License-Identifier: CC0-1.0

//! The SQL a protected job's own Spark SESSION runs: the statements its `spark.sql` submits,
//! planned and run over the configured tables the collaboration associates.
//!
//! A Spark driver does not interpret a statement in the Python client it was submitted from: it
//! resolves the names the statement carries, reads the data those relations point at and runs
//! the statement over it — none of which the client does. The relations of a Clean Rooms
//! analysis are the configured table associations of the submitting membership, so the engine
//! this session is given is the one a protected query's statement of the same collaboration is
//! run on ([`super::protected_query_run::statement_answer`]), reached through the seam the
//! Spark runtime registers for a program ([`::service_common::spark_runtime::SessionSql`]).
//!
//! So one statement an analysis submits is answered exactly as the same statement submitted
//! through `StartProtectedQuery` is: every relation it names is resolved to the configured
//! table associated under that name, only the columns the analysis rules of that table expose
//! are loaded, the objects at the catalog table's location are read out of this emulator's own
//! object store, and the statement is run over them by the in-process SQL engine. What the
//! analysis reads back is what that engine answered — never a value read off the statement's
//! own text — and a statement the resolution or the engine refused is raised as the failure
//! class that refusal is, so the driver raises what a client branches on.
//!
//! A statement nothing here ran — one carrying no statement at all, one past a bound below — is
//! answered by the refusal that says so, never with an empty result, which would tell the
//! analysis its statement ran and found nothing.

use ::service_common::spark_runtime::{SessionSql, ANALYSIS_FAILURE_CLASS, ENGINE_FAILURE_CLASS};
use ::service_common::sql_wire_planes::sql_engine::{Cell, ResultSet};

use super::protected_query_run::{
    statement_answer, PROTECTED_QUERY_ERROR_CODE_INSUFFICIENT_COMPUTE,
    PROTECTED_QUERY_ERROR_CODE_INTERNAL_ERROR,
};

/// How many bytes of statement text ONE submission may carry.
///
/// CHOSEN: an analysis BUILDS the statement it submits, so the bound is stated here rather than
/// taken from any modelled member — generous beside any statement an analysis writes out, and
/// held where no analysis code can reach it.
const MAX_STATEMENT_BYTES: usize = 64 * 1024;

/// How many rows of one answer are handed back to the analysis, beside the engine's own ceiling
/// on the rows and bytes one answer may hold at all.
///
/// CHOSEN: the rows travel into the interpreter as one document, so what one statement hands an
/// analysis is bounded here as well as by the memory ceiling the run itself is given.
const MAX_ROWS_HANDED: usize = 10_000;

/// How many bytes that document may hold, for the same reason.
const MAX_ANSWER_BYTES: usize = 8 * 1024 * 1024;

/// The ENGINE one protected job's Spark session runs its statements on.
///
/// Built per job ([`protected_job_session_sql`]), carrying the shared engine this service's
/// store, the Data Catalog and the object store all live in, and the MEMBERSHIP that submitted
/// the job — which is what every relation a statement names is resolved under, so an analysis
/// reads exactly what that membership's own associations expose and nothing else.
#[derive(Clone)]
pub struct ProtectedJobSessionSql<Eng> {
    engine: ::std::sync::Arc<Eng>,
    membership_id: String,
}

/// Written by hand rather than derived: the seam requires it and the shared engine carries
/// none. It names the membership and nothing of the store behind it.
impl<Eng> ::std::fmt::Debug for ProtectedJobSessionSql<Eng> {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("ProtectedJobSessionSql")
            .field("membership_id", &self.membership_id)
            .finish()
    }
}

/// The engine the session of ONE protected job gets.
#[must_use]
pub fn protected_job_session_sql<Eng: Send + Sync + 'static>(
    engine: ::std::sync::Arc<Eng>,
    membership_id: &str,
) -> ProtectedJobSessionSql<Eng> {
    ProtectedJobSessionSql {
        engine,
        membership_id: membership_id.to_string(),
    }
}

impl<Eng: Send + Sync + 'static> SessionSql for ProtectedJobSessionSql<Eng> {
    fn answered(&self, document: &str) -> String {
        let Some(query) = submitted_statement(document) else {
            // The seam carries a document; one this engine cannot read is no statement, so
            // nothing ran.
            return refused(ENGINE_FAILURE_CLASS, NOT_RUN_MESSAGE);
        };
        if query.len() > MAX_STATEMENT_BYTES {
            return refused(ENGINE_FAILURE_CLASS, NOT_RUN_MESSAGE);
        }
        match statement_answer(&*self.engine, &self.membership_id, &query) {
            Ok(answered) => rendered_answer(&answered)
                .unwrap_or_else(|| refused(ENGINE_FAILURE_CLASS, NOT_RUN_MESSAGE)),
            // What the resolution or the engine said about the statement, raised as the class
            // that failure is: a failure about the statement's own text or about a name it
            // carries is the statement's own, which is what an analysis failure names; one of
            // this emulator's own bounds, or a store it could not reach, is not.
            Err(error) => {
                let class = match error.code.as_str() {
                    PROTECTED_QUERY_ERROR_CODE_INTERNAL_ERROR
                    | PROTECTED_QUERY_ERROR_CODE_INSUFFICIENT_COMPUTE => ENGINE_FAILURE_CLASS,
                    _ => ANALYSIS_FAILURE_CLASS,
                };
                refused(class, &error.message)
            }
        }
    }
}

/// What a statement NOTHING RAN is reported with, so an analysis is told what did not happen
/// rather than handed an empty answer.
const NOT_RUN_MESSAGE: &str =
    "this emulator did not run the statement submitted, so it has no answer for it";

/// The statement `document` carries, or `None` for a document that is no submission.
///
/// The session's current database travels with it and is not read: a relation of a Clean Rooms
/// analysis is a configured table association of the submitting membership, which no database
/// qualifies.
fn submitted_statement(document: &str) -> Option<String> {
    let held: ::serde_json::Value = ::serde_json::from_str(document).ok()?;
    Some(held.get("query")?.as_str()?.to_string())
}

/// The answer the engine gave, as the seam carries it — `None` for one past a bound of this
/// emulator, which is an answer no analysis is handed part of.
///
/// Each column carries the type the catalog declared for it where it has one, and none for a
/// column the statement computed — whose type is then what the values the engine answered are,
/// as a dataset built from values reads it. Every value is carried in the storage class the
/// engine answered it in, so a number reaches the analysis as a number.
fn rendered_answer(answered: &ResultSet) -> Option<String> {
    if answered.rows.len() > MAX_ROWS_HANDED {
        return None;
    }
    let columns: Vec<::serde_json::Value> = answered
        .columns
        .iter()
        .map(|column| {
            ::serde_json::json!({
                "name": column.name,
                "type": column.declared_type.as_deref().and_then(spark_type),
            })
        })
        .collect();
    let rows: Vec<::serde_json::Value> = answered
        .rows
        .iter()
        .map(|row| ::serde_json::Value::Array(row.iter().map(cell_value).collect()))
        .collect();
    let rendered = ::serde_json::json!({ "columns": columns, "rows": rows }).to_string();
    (rendered.len() <= MAX_ANSWER_BYTES).then_some(rendered)
}

/// One answered value as the seam carries it: the storage class the engine holds it in, as the
/// JSON value of that class.
fn cell_value(cell: &Cell) -> ::serde_json::Value {
    match cell {
        Cell::Null => ::serde_json::Value::Null,
        Cell::Integer(number) => ::serde_json::json!(number),
        Cell::Real(number) => ::serde_json::json!(number),
        Cell::Text(text) => ::serde_json::Value::String(text.clone()),
        // A value the engine answered as bytes reaches the analysis as the text those bytes
        // spell, which is how every other reader of this service's results reads one
        // (`super::protected_query_run::cell_text`).
        Cell::Blob(bytes) => ::serde_json::Value::String(String::from_utf8_lossy(bytes).to_string()),
    }
}

/// The Spark type a column whose catalog DECLARATION names `declared` carries, and `None` for a
/// declaration this mapping does not name — the dataset then reads the type off the values
/// themselves.
///
/// The declarations are the Hive type names a Data Catalog table's columns carry, and each is
/// named here by the Spark type of the same values.
fn spark_type(declared: &str) -> Option<&'static str> {
    let base = declared
        .split_once('(')
        .map_or(declared, |(base, _)| base)
        .trim()
        .to_ascii_lowercase();
    match base.as_str() {
        "tinyint" | "smallint" | "integer" | "int" | "bigint" => Some("bigint"),
        "real" | "float" | "double" | "decimal" => Some("double"),
        "char" | "varchar" | "string" => Some("string"),
        "boolean" => Some("boolean"),
        "date" => Some("date"),
        "timestamp" => Some("timestamp"),
        _ => None,
    }
}

/// The refusal the seam carries: the class the driver raises it as, and the message that
/// refusal's own.
fn refused(class: &str, message: &str) -> String {
    ::serde_json::json!({ "error": { "class": class, "message": message } }).to_string()
}
