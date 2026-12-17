// SPDX-License-Identifier: CC0-1.0

//! Where a SORT puts the rows whose sort key is NULL, which the engine under [`super`] and
//! Athena put at opposite ends.
//!
//! Athena's SQL is Trino's, whose ordering chapter states the default plainly: "null values are
//! considered larger than any other value by default", so a query that writes `ORDER BY x`
//! answers the values first and the NULLs last — and `ORDER BY x DESC` does the same, because
//! the default is NULLS LAST in BOTH directions rather than the reverse of the direction. The
//! engine under [`super`] (SQLite) sorts a NULL as the SMALLEST value, so an ascending sort
//! answered the NULLs first: a caller reading the first page of a sorted result, or the top N
//! rows of one, was handed rows AWS puts at the other end of the result.
//!
//! What this module does is write that default down where the statement left it open: every
//! sort key of a query's own `ORDER BY` that states no null ordering of its own is given the
//! one Athena states for it, and a key that states one (`NULLS FIRST`, `NULLS LAST`) is left
//! exactly as the statement wrote it. The rewrite is on the PARSE — the statement is
//! re-rendered from the tree it changed, so nothing is spliced into the submitted text — and
//! the production it writes is one the engine itself reads, so the ordering is the ENGINE's and
//! not a re-sort of the rows here.

use ::sqlparser::ast::{OrderByKind, Query, VisitMut, VisitorMut};
use ::std::ops::ControlFlow;

use crate::state::catalog_sql::statement::parse_statements;

/// Where Athena's own default puts the rows whose sort key is NULL: LAST, whichever direction
/// the key is sorted in — which is `nulls_first = false` in the production the engine reads.
const NULLS_FIRST_BY_DEFAULT: bool = false;

/// `sql` with every sort key that states no null ordering carrying Athena's own default, or
/// `None` when the statement states one for each of them — in which case the submitted text is
/// what the engine runs.
pub(super) fn ordered(sql: &str) -> Option<String> {
    // Parsed through the one reader this crate reads a submitted statement with, so the bounds
    // it holds a parse to (the token count, the recursion limit) hold here too.
    let mut statements = parse_statements(sql)?;
    if statements.len() != 1 {
        return None;
    }
    let mut statement = statements.remove(0);
    let mut defaulted = Defaulted { rewritten: false };
    let _ = statement.visit(&mut defaulted);
    defaulted.rewritten.then(|| statement.to_string())
}

/// The walk that writes the default down: every query of the parse, however deeply it is nested
/// inside another, so a sort inside a subquery or a view's own body is ordered the same way.
struct Defaulted {
    /// Whether any sort key was given the default, which is what decides whether the engine is
    /// handed a rewritten statement at all.
    rewritten: bool,
}

impl VisitorMut for Defaulted {
    type Break = ();

    fn pre_visit_query(&mut self, query: &mut Query) -> ControlFlow<Self::Break> {
        let Some(order_by) = query.order_by.as_mut() else {
            return ControlFlow::Continue(());
        };
        let OrderByKind::Expressions(keys) = &mut order_by.kind else {
            return ControlFlow::Continue(());
        };
        for key in keys.iter_mut() {
            if key.options.nulls_first.is_none() {
                key.options.nulls_first = Some(NULLS_FIRST_BY_DEFAULT);
                self.rewritten = true;
            }
        }
        ControlFlow::Continue(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a sort key that states no null ordering is sorted with its NULLs last, in either
    /// direction, and one that states an ordering of its own keeps it.
    ///
    /// The rows differ along the direction the key is sorted in, whether the statement states a
    /// null ordering, how many keys the sort has, where the sort stands (the query itself, a
    /// subquery) and whether the statement sorts at all.
    #[test]
    fn a_sort_key_that_states_no_null_ordering_carries_athenas_own_default() {
        // (case, the statement submitted, what the engine must be handed: `None` for the text
        // as written)
        let cases: Vec<(&str, &str, Option<&str>)> = vec![
            ("no sort at all", "SELECT x FROM t", None),
            (
                "an ascending sort",
                "SELECT x FROM t ORDER BY x",
                Some("SELECT x FROM t ORDER BY x NULLS LAST"),
            ),
            (
                "a descending sort, which defaults the same way",
                "SELECT x FROM t ORDER BY x DESC",
                Some("SELECT x FROM t ORDER BY x DESC NULLS LAST"),
            ),
            (
                "a sort on several keys",
                "SELECT x, y FROM t ORDER BY x, y DESC",
                Some("SELECT x, y FROM t ORDER BY x NULLS LAST, y DESC NULLS LAST"),
            ),
            (
                "a sort on a projected position",
                "SELECT x FROM t ORDER BY 1",
                Some("SELECT x FROM t ORDER BY 1 NULLS LAST"),
            ),
            (
                "a key that states its own null ordering",
                "SELECT x FROM t ORDER BY x NULLS FIRST",
                None,
            ),
            (
                "one key of its own and one without",
                "SELECT x, y FROM t ORDER BY x NULLS FIRST, y",
                Some("SELECT x, y FROM t ORDER BY x NULLS FIRST, y NULLS LAST"),
            ),
            (
                "a sort inside a subquery",
                "SELECT x FROM (SELECT x FROM t ORDER BY x) AS inner_rows",
                Some(
                    "SELECT x FROM (SELECT x FROM t ORDER BY x NULLS LAST) AS inner_rows",
                ),
            ),
        ];

        for (case, sql, expected) in &cases {
            let actual = ordered(sql);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the production this writes is one the ENGINE reads, so the rows come back values
    /// first and NULLs last in either direction.
    #[test]
    fn the_engine_sorts_the_nulls_last_under_the_production_this_writes() {
        let connection = ::rusqlite::Connection::open_in_memory().expect("an engine to run on");
        connection
            .execute_batch(
                "CREATE TABLE t (x integer);
                 INSERT INTO t VALUES (2), (NULL), (1);",
            )
            .expect("the rows to sort");

        // (case, the sort, the values in the order they come back)
        let cases: Vec<(&str, &str, Vec<Option<i64>>)> = vec![
            (
                "ascending",
                "SELECT x FROM t ORDER BY x NULLS LAST",
                vec![Some(1), Some(2), None],
            ),
            (
                "descending",
                "SELECT x FROM t ORDER BY x DESC NULLS LAST",
                vec![Some(2), Some(1), None],
            ),
        ];

        for (case, sql, expected) in &cases {
            let mut statement = connection.prepare(sql).expect("the engine to read the sort");
            let answered: Vec<Option<i64>> = statement
                .query_map([], |row| row.get::<_, Option<i64>>(0))
                .expect("the sort to run")
                .map(|value| value.expect("one sorted value"))
                .collect();
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
