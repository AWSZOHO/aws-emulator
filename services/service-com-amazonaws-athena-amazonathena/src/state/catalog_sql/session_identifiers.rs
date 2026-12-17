// SPDX-License-Identifier: CC0-1.0

//! The SESSION IDENTIFIERS a statement reads: which catalog and which schema the query it
//! belongs to is running in.
//!
//! Athena's SQL is Trino's, whose session-information chapter carries `current_catalog` and
//! `current_schema` — "the current catalog name" and "the current schema name". A submission
//! names those two in its `QueryExecutionContext`, and one that names neither runs in the
//! defaults Athena resolves against (`crate::state::GLUE_DATA_CATALOG_NAME`,
//! `crate::state::DEFAULT_QUERY_DATABASE`), so the two names are always settled by the time a
//! statement runs — but they are settled HERE, in the service, and the engine under
//! [`crate::state::query_engine`] knows nothing of either: it resolved `current_catalog` as a
//! COLUMN of the relations the statement reads and refused the statement as naming no such
//! column.
//!
//! So the two are resolved where the question is answerable, exactly as the type of an
//! expression is ([`super::expression_types`]): each one is replaced in the PARSE by a
//! character literal of the name this submission resolved, before anything is handed to the
//! engine — so nothing is spliced into the submitted text and the value a row carries is the
//! name the execution really ran under.

use ::sqlparser::ast::{Expr, FunctionArguments, ObjectName, Value as SqlValue};

use super::statement::{self as parse, parse_statements, QueryContext};

/// `current_catalog`: "the current catalog name", which is the data catalog this submission
/// resolved.
const CURRENT_CATALOG: &str = "current_catalog";

/// `current_schema`: "the current schema name", which is the database this submission resolved.
const CURRENT_SCHEMA: &str = "current_schema";

/// `sql` with each session identifier it reads replaced by the name this submission is running
/// under, or `None` when the statement reads neither — in which case the submitted text is what
/// runs.
#[must_use]
pub fn resolved(sql: &str, context: &QueryContext) -> Option<String> {
    // Parsed through the one reader this crate reads a submitted statement with, so the bounds
    // it holds a parse to (the token count, the recursion limit) hold here too.
    let mut statements = parse_statements(sql)?;
    if statements.len() != 1 {
        return None;
    }
    let mut statement = statements.remove(0);
    // Walked through the one walk over a statement's expressions in this crate.
    let rewritten = parse::replace_expressions(&mut statement, &mut |expression| {
        name_read(expression, context)
            .map(|named| Expr::Value(SqlValue::SingleQuotedString(named).with_empty_span()))
    });
    rewritten.then(|| statement.to_string())
}

/// The name `expression` reads, when it is one of the two session identifiers, and `None` for
/// every other expression — which is left exactly as the statement wrote it.
///
/// Either form the reader takes for such an identifier is one: a bare name, and a call of no
/// arguments at all, which is how a KEYWORD of this grammar parses.
fn name_read(expression: &Expr, context: &QueryContext) -> Option<String> {
    let named = match expression {
        Expr::Identifier(ident) => folded(&ident.value),
        Expr::Function(function) if matches!(function.args, FunctionArguments::None) => {
            folded_object(&function.name)?
        }
        _ => return None,
    };
    match named.as_str() {
        // FOLDED: this grammar folds an identifier that is not quoted to lower case, and a
        // catalog or schema NAME is such an identifier — so the session reports the name it
        // resolved the statement against in the case that grammar holds it under, whatever
        // case the request wrote it in.
        CURRENT_CATALOG => Some(context.catalog.to_ascii_lowercase()),
        CURRENT_SCHEMA => Some(context.database.to_ascii_lowercase()),
        _ => None,
    }
}

/// One name as an identifier of this grammar is matched: without its quoting and folded,
/// because a name is matched without regard to case.
fn folded(name: &str) -> String {
    name.trim_matches('"').to_ascii_lowercase()
}

/// The LAST part of `object`, folded the same way — a qualified name names the same reading.
fn folded_object(object: &ObjectName) -> Option<String> {
    Some(folded(&object.0.last()?.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The context a statement of these cases runs in.
    fn context() -> QueryContext {
        QueryContext {
            catalog: "AwsDataCatalog".to_string(),
            database: "default".to_string(),
        }
    }

    /// RULE: each session identifier a statement reads is replaced by the name the submission
    /// resolved, wherever it stands; every other name is left as written.
    ///
    /// The rows differ along which identifier is read, the case it is written in, where in the
    /// statement it stands, and whether the statement reads one at all.
    #[test]
    fn each_session_identifier_is_replaced_by_the_name_the_submission_runs_under() {
        // (case, the statement submitted, what runs: `None` for the text as written)
        let cases: Vec<(&str, &str, Option<&str>)> = vec![
            ("no session identifier at all", "SELECT 1 AS one", None),
            (
                "the current catalog",
                "SELECT current_catalog AS cat",
                Some("SELECT 'awsdatacatalog' AS cat"),
            ),
            (
                "the current schema",
                "SELECT current_schema AS sch",
                Some("SELECT 'default' AS sch"),
            ),
            (
                "both of them, in the case they were written in",
                "SELECT CURRENT_CATALOG AS cat, Current_Schema AS sch",
                Some("SELECT 'awsdatacatalog' AS cat, 'default' AS sch"),
            ),
            (
                "one read inside a predicate",
                "SELECT x FROM t WHERE current_schema = 'default'",
                Some("SELECT x FROM t WHERE 'default' = 'default'"),
            ),
            (
                "one read inside a call",
                "SELECT upper(current_catalog) AS cat",
                Some("SELECT upper('awsdatacatalog') AS cat"),
            ),
            (
                "a column whose name is not one of them",
                "SELECT current_catalogue AS cat FROM t",
                None,
            ),
        ];

        for (case, sql, expected) in &cases {
            let actual = resolved(sql, &context());
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the names resolved are the submission's own, not one pair written down here, and
    /// each is folded the way this grammar folds an unquoted identifier.
    #[test]
    fn the_names_resolved_are_the_ones_the_submission_carries() {
        let named = QueryContext {
            catalog: "Ledger_Catalog".to_string(),
            database: "Shop".to_string(),
        };
        let actual = resolved("SELECT current_catalog AS c, current_schema AS s", &named);
        assert_eq!(
            actual.as_deref(),
            Some("SELECT 'ledger_catalog' AS c, 'shop' AS s"),
            "case a submission with a context of its own: got {actual:?}"
        );
    }
}
