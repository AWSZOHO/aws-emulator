// SPDX-License-Identifier: CC0-1.0

//! The SET-RETURNING FUNCTIONS a statement reads ROWS from, rendered as the query the engine
//! behind this data plane answers them with.
//!
//! PostgreSQL's `generate_series(start, stop [, step])` "generates a series of values from
//! start to stop, with a step size of step" and is read in the `FROM` clause like a relation:
//! a client builds a series of rows with it (to fill a table, to number anything, to size a
//! result). The engine behind this data plane has no such function, but it has the one thing
//! the series IS — a recursive query over the values between those bounds — so a call of it is
//! rendered as that query rather than refused as a relation the database does not hold.
//!
//! The relation a bare call puts in scope carries ONE column named after the function itself,
//! which is what PostgreSQL names it, so `SELECT generate_series FROM generate_series(1, 3)`
//! reads the same column there and here; an alias on the call renames the relation and its
//! column exactly as it renames any other derived table's.
//!
//! BOUNDS: the query this builds carries its OWN ceiling on how many rows the series may
//! generate ([`MAX_SERIES_ROWS`], counted inside the recursive term), because the rows a series
//! produces are the caller's to choose through its bounds and its step: a span of a billion, or
//! a step of a millionth, asks for a recursion no wall clock should have to stop. Beside that
//! ceiling the request's own deadline and the engine's page and heap ceilings hold as they do
//! for every other statement, and nothing here reads or writes anything outside the database
//! the call addressed.

use std::ops::ControlFlow;

use sqlparser::ast::{
    Expr, FunctionArg, FunctionArgExpr, Ident, TableAlias, TableFactor, VisitMut, VisitorMut,
};

use super::{parse_query, Statement};

/// PostgreSQL's own name for the function, which is also the name the relation and its column
/// are in scope under.
const GENERATE_SERIES: &str = "generate_series";

/// The step a call that names none takes: PostgreSQL's series "from start to stop" steps by one.
const DEFAULT_STEP: &str = "1";

/// The most rows ONE call's series may generate.
///
/// The rows a series produces are the caller's to choose — from its bounds and its step, in a
/// statement of a few characters — so the generated query counts them and stops, rather than
/// leaving a recursion of any length to a deadline. Set above the rows a RESULT of this API
/// could carry at all (the response cap is 1 MB, so a result of one byte per row is about a
/// million of them), so a series a client builds a result or an aggregate from is served whole,
/// and far below the recursion a wide span or a tiny step would otherwise ask for.
const MAX_SERIES_ROWS: i64 = 2_000_000;

/// The column the generated query counts its rows in, which the series' own column is read
/// beside and which nothing outside that query sees.
const ROW_NUMBER_COLUMN: &str = "rds_data_series_row";

/// Render every set-returning function `statement` reads rows from as the query that answers
/// it.
///
/// DEPTH: the walk descends the statement tree, which [`super::plan`] has already bounded
/// before a tree exists at all, exactly as the walks beside it are ([`super::names`]).
pub(super) fn plan_set_returning_functions(statement: &mut Statement) {
    let mut walk = SetReturning;
    // The visitor cannot break, so the walk always completes.
    let _ = statement.visit(&mut walk);
}

/// The walk that rewrites those calls. It visits the WHOLE statement, so a call inside a
/// subquery or a common table expression is rendered like one in the statement's own clauses.
struct SetReturning;

impl VisitorMut for SetReturning {
    type Break = ();

    /// A relation the statement READS FROM: a call of a set-returning function becomes the
    /// query that answers it, under the name the call is in scope by.
    fn pre_visit_table_factor(&mut self, factor: &mut TableFactor) -> ControlFlow<Self::Break> {
        let TableFactor::Table {
            name, alias, args, ..
        } = factor
        else {
            return ControlFlow::Continue(());
        };
        let called = name
            .0
            .last()
            .map(|part| part.to_string())
            .unwrap_or_default()
            .trim_matches('"')
            .to_string();
        if !called.eq_ignore_ascii_case(GENERATE_SERIES) {
            return ControlFlow::Continue(());
        }
        let Some(bounds) = series_bounds(args.as_ref()) else {
            return ControlFlow::Continue(());
        };
        // A derived table is addressed by the alias the caller gave it, else by the function's
        // own name — which is what a reference to `generate_series` names. The COLUMN is named
        // the same way: a function in the `FROM` clause whose result is a base type carries one
        // column, named after the function, and "if an alias is written, the column is named by
        // the alias too" — by its column list where it has one, else by the alias itself. The
        // engine's own grammar has no place for a column list in an alias, so the query below
        // projects the column under that name instead.
        let (named, column) = match alias.take() {
            Some(mut given) => {
                let column = given
                    .columns
                    .first()
                    .map(|column| column.name.value.clone())
                    .unwrap_or_else(|| given.name.value.clone());
                given.columns = Vec::new();
                (given, Some(column))
            }
            None => (
                TableAlias {
                    name: Ident::new(GENERATE_SERIES),
                    columns: Vec::new(),
                },
                None,
            ),
        };
        let column = column.unwrap_or_else(|| GENERATE_SERIES.to_string());
        let Some(query) = parse_query(&series_query(&bounds, &column)) else {
            // The text is this module's own, so a failure to parse it is a defect here rather
            // than a fault of the statement: the call is left as the caller wrote it, for the
            // engine to answer.
            ::tracing::error!("the series query this emulator builds does not parse");
            return ControlFlow::Continue(());
        };
        *factor = TableFactor::Derived {
            lateral: false,
            subquery: query,
            alias: Some(named),
        };
        ControlFlow::Continue(())
    }
}

/// What a call of the series function was given: the first value, the last one, and the step
/// between them as the call wrote them.
struct Bounds {
    start: String,
    stop: String,
    step: String,
}

/// The bounds one call names, and `None` for a call that is not two or three arguments long —
/// which is no series this module renders, and is left for the engine to answer.
fn series_bounds(args: Option<&sqlparser::ast::TableFunctionArgs>) -> Option<Bounds> {
    let args = args?;
    let written: Option<Vec<String>> = args
        .args
        .iter()
        .map(|argument| match argument {
            FunctionArg::Unnamed(FunctionArgExpr::Expr(expr)) => Some(rendered(expr)),
            _ => None,
        })
        .collect();
    match written?.as_slice() {
        [start, stop] => Some(Bounds {
            start: start.clone(),
            stop: stop.clone(),
            step: DEFAULT_STEP.to_string(),
        }),
        [start, stop, step] => Some(Bounds {
            start: start.clone(),
            stop: stop.clone(),
            step: step.clone(),
        }),
        _ => None,
    }
}

/// One argument as the call wrote it, parenthesised so it is ONE operand of the arithmetic the
/// query below writes around it.
fn rendered(expr: &Expr) -> String {
    format!("({expr})")
}

/// The query that answers a series between those bounds, carrying its one column under the
/// name `column`: the first value, then each value a step further while the series has not
/// passed the last one and the rows it has generated are inside [`MAX_SERIES_ROWS`].
///
/// A step of either SIGN is served, as PostgreSQL's own function is: the series runs up to the
/// last value for a positive step and down to it for a negative one, and a series whose first
/// value is already past the last one — or whose step is zero, which would reach nothing —
/// carries no row at all, which is what the outer filter says.
fn series_query(bounds: &Bounds, column: &str) -> String {
    let Bounds { start, stop, step } = bounds;
    let within = |value: &str| {
        format!("(({step} > 0 AND {value} <= {stop}) OR ({step} < 0 AND {value} >= {stop}))")
    };
    format!(
        "WITH RECURSIVE {GENERATE_SERIES}({GENERATE_SERIES}, {ROW_NUMBER_COLUMN}) AS (\
           SELECT {start}, 1 \
           UNION ALL \
           SELECT {GENERATE_SERIES} + {step}, {ROW_NUMBER_COLUMN} + 1 FROM {GENERATE_SERIES} \
           WHERE {ROW_NUMBER_COLUMN} < {MAX_SERIES_ROWS} AND {stepped}\
         ) SELECT {GENERATE_SERIES} AS {column} FROM {GENERATE_SERIES} WHERE {here}",
        stepped = within(&format!("{GENERATE_SERIES} + {step}")),
        here = within(GENERATE_SERIES),
        column = super::quoted(column),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a call of a set-returning function in the `FROM` clause is rendered as the query
    /// that answers it, so the rows it generates are the values between its bounds — under the
    /// name PostgreSQL puts the relation and its column in scope by, or under the alias the
    /// call was given.
    ///
    /// The rows span the arities the function has, both signs of step, a series whose bounds
    /// cross, bounds the statement computes rather than writes, and the two names the column is
    /// read under. Each case is run by the engine itself, which is what decides the rows.
    #[test]
    fn a_series_is_rendered_as_the_query_that_answers_it() {
        // (case, the statement, the values it must answer with)
        let rows: &[(&str, &str, Vec<i64>)] = &[
            (
                "a series between two bounds",
                "SELECT generate_series FROM generate_series(1, 4)",
                vec![1, 2, 3, 4],
            ),
            (
                "a series with a step of its own",
                "SELECT generate_series FROM generate_series(1, 7, 3)",
                vec![1, 4, 7],
            ),
            (
                "a descending series",
                "SELECT generate_series FROM generate_series(3, 1, -1)",
                vec![3, 2, 1],
            ),
            (
                "a series whose bounds cross",
                "SELECT generate_series FROM generate_series(5, 1)",
                Vec::new(),
            ),
            (
                "a series of one value",
                "SELECT generate_series FROM generate_series(2, 2)",
                vec![2],
            ),
            (
                "a series under an alias of its own",
                "SELECT t.i FROM generate_series(1, 3) AS t(i)",
                vec![1, 2, 3],
            ),
            (
                "a series whose alias names no column",
                "SELECT g FROM generate_series(1, 3) AS g",
                vec![1, 2, 3],
            ),
            (
                "a series whose alias names the relation and the column",
                "SELECT g.g FROM generate_series(2, 3) AS g",
                vec![2, 3],
            ),
            (
                "a series whose bounds the statement computes",
                "SELECT generate_series FROM generate_series(1 + 1, 2 * 2)",
                vec![2, 3, 4],
            ),
            (
                "a series a statement counts the rows of",
                "SELECT count(*) AS n FROM generate_series(1, 10)",
                vec![10],
            ),
            (
                "a series past the rows one call may generate",
                "SELECT count(*) AS n FROM generate_series(1, 9223372036854775807)",
                vec![MAX_SERIES_ROWS],
            ),
            (
                "a series whose step would reach that ceiling before its last value",
                "SELECT count(*) AS n FROM generate_series(0, 1, 0.0000001)",
                vec![MAX_SERIES_ROWS],
            ),
        ];
        for (case, sql, expected) in rows {
            let mut statement = one_statement(sql);
            plan_set_returning_functions(&mut statement);
            let rendered = statement.to_string();
            let conn = ::rusqlite::Connection::open_in_memory().expect("the engine opens");
            let mut prepared = conn
                .prepare(&rendered)
                .unwrap_or_else(|error| panic!("case {case:?}: {rendered:?} does not prepare: {error}"));
            let answered: Vec<i64> = prepared
                .query_map([], |row| row.get::<_, i64>(0))
                .unwrap_or_else(|error| panic!("case {case:?}: {rendered:?} does not run: {error}"))
                .filter_map(Result::ok)
                .collect();
            assert_eq!(
                &answered, expected,
                "case {case:?}: expected {expected:?} from {sql:?} (rendered {rendered:?}), got \
                 {answered:?}"
            );
        }
    }

    /// The one statement `sql` is, parsed as the dialect this front end reads.
    fn one_statement(sql: &str) -> Statement {
        let mut statements = sqlparser::parser::Parser::new(&sqlparser::dialect::PostgreSqlDialect {})
            .try_with_sql(sql)
            .expect("the statement tokenizes")
            .parse_statements()
            .expect("the statement parses");
        assert_eq!(statements.len(), 1, "one statement: {sql:?}");
        statements.remove(0)
    }
}
