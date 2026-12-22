// SPDX-License-Identifier: CC0-1.0

//! The PLAN a query execution's stage reports: what the stage did with the statement, as a
//! tree of nodes.
//!
//! `QueryStage$QueryStagePlan` is "stage plan information such as name, identifier, sub
//! plans, and source stages", and one `QueryStagePlanNode` carries the NAME of the operation
//! it performs, an IDENTIFIER describing that operation, and the nodes under it. So the
//! plan is read from the one thing that decides what the stage did: the STATEMENT the
//! execution ran, whose own tree says what the result was computed from.
//!
//! The tree this module builds is the statement's: the node that hands the result to the
//! client, naming the columns it hands over ([`OUTPUT_NODE`]), over one node per relation the
//! statement reads — the rows a `VALUES` list writes out ([`VALUES_NODE`]), or a relation the
//! data catalog resolves ([`TABLE_SCAN_NODE`]), which carries the name the statement reads it
//! under. A relation the statement DEFINES, with a `WITH` clause or as a subquery it selects
//! from, is not a relation of the catalog: what appears under the output node is what that
//! definition itself reads.
//!
//! Nothing here re-runs or re-plans anything, and nothing is synthesised: the nodes come from
//! the parse of the submitted text, through the ONE walk of a parse this crate states
//! ([`super::sql_walk`]), so a client reading the plan reads what its own statement said.
//! Where the statement names a relation in a form this reader cannot place, or names more
//! relations than one plan carries, NO plan is reported rather than one that would claim the
//! statement read something else.
//!
//! Each node's identifier is the JSON object of what that node is about, which is how the
//! engine publishes one: the output node names its columns under `columnNames`, a relation
//! node the relation it reads, and a node with nothing to say carries the empty object.

use std::ops::ControlFlow;

use ::serde_json::json;
use ::sqlparser::ast::{Query, SetExpr, Statement as SqlStatement, TableFactor};

use super::catalog_sql::statement::parse_statements;
use super::query_engine::StoredResultSet;
use super::sql_walk::{self, SqlReader};
use crate::ops::types::QueryStagePlanNode;

/// The node that hands a query's result to its caller: the root of every plan, under which
/// the nodes that computed the rows hang.
pub const OUTPUT_NODE: &str = "Output";

/// The node that produces the rows a statement writes out ITSELF — a `VALUES` list, and a
/// projection of literals, which reads no relation at all.
pub const VALUES_NODE: &str = "Values";

/// The node that reads a relation the data catalog resolves.
pub const TABLE_SCAN_NODE: &str = "TableScan";

/// The identifier of a node that has nothing of its own to say.
const NO_IDENTIFIER: &str = "{}";

/// How many relation nodes one plan carries at most.
///
/// The EMULATOR's own bound: how many relations a statement names is the caller's to decide,
/// so the walk stops here — and a plan that stopped is reported as NO plan, so a truncated
/// tree can never be read as the whole one.
const MAX_PLAN_NODES: usize = 64;

/// The plan the stage of the execution that ran `sql` and produced `result` reports, or
/// `None` for a statement there is no query stage plan for.
///
/// A statement whose result is the engine's TEXT output rather than rows — what Athena
/// classifies as DDL or UTILITY — is performed by the catalog rather than planned as a query,
/// so it has no stage plan; neither has text that is no single statement at all, nor one
/// whose relations this reader cannot place ([`PlanReading::unplaceable`]).
#[must_use]
pub fn query_stage_plan(sql: &str, result: &StoredResultSet) -> Option<QueryStagePlanNode> {
    if result.column_info.is_empty() {
        return None;
    }
    let mut statements = parse_statements(sql)?;
    if statements.len() != 1 {
        return None;
    }
    let SqlStatement::Query(query) = statements.remove(0) else {
        return None;
    };

    let mut reading = PlanReading::default();
    sql_walk::walk(query.as_ref(), &mut reading);
    if reading.unplaceable {
        return None;
    }
    let mut children = reading.nodes;
    // A statement that reads no relation at all computes its rows from its own literals,
    // which is what the node for rows a statement writes out stands for.
    if children.is_empty() {
        children.push(node(VALUES_NODE, NO_IDENTIFIER.to_string()));
    }

    // The columns the output node hands over, named as the result set reports them.
    let columns: Vec<&str> = result
        .column_info
        .iter()
        .map(|column| column.label.as_deref().unwrap_or(column.name.as_str()))
        .collect();
    Some(QueryStagePlanNode {
        name: Some(OUTPUT_NODE.to_string()),
        identifier: Some(json!({ "columnNames": format!("[{}]", columns.join(", ")) }).to_string()),
        children: Some(children),
        // A node names a remote source only where its rows come from ANOTHER stage, and
        // this plan runs as one stage, so no node of it names one.
        remote_sources: None,
    })
}

/// One plan node with no nodes under it.
fn node(name: &str, identifier: String) -> QueryStagePlanNode {
    QueryStagePlanNode {
        name: Some(name.to_string()),
        identifier: Some(identifier),
        children: Some(Vec::new()),
        remote_sources: None,
    }
}

/// The reading of a parse that collects the relation nodes of one plan, in the order the
/// statement names them.
#[derive(Debug, Default)]
struct PlanReading {
    /// The names the statement DEFINES for itself, which name no relation of the catalog:
    /// what a `WITH` clause declares. The walk reads the definition itself, so its own
    /// relations are the nodes that stand for it.
    defined: Vec<String>,
    /// The nodes collected so far.
    nodes: Vec<QueryStagePlanNode>,
    /// Whether the statement names a relation this reader cannot place — a form of relation
    /// it does not name a node for, or more relations than one plan carries. No plan is
    /// reported for such a statement.
    unplaceable: bool,
}

impl PlanReading {
    /// Whether `read` names a relation the STATEMENT defined rather than one of the catalog.
    ///
    /// Compared against the whole name the statement reads and against its last part, so a
    /// definition is recognised however the read of it is qualified, and without regard to
    /// ASCII case, which is how the catalog's own names compare.
    fn defines(&self, read: &str, last: Option<String>) -> bool {
        self.defined.iter().any(|defined| {
            defined.eq_ignore_ascii_case(read)
                || last
                    .as_deref()
                    .is_some_and(|part| defined.eq_ignore_ascii_case(part))
        })
    }
}

impl SqlReader for PlanReading {
    /// Every query carries the names its own `WITH` clause defines, and the outer query is
    /// entered before anything inside it, so a definition is known by the time the read of
    /// it is walked.
    fn enter_query(&mut self, query: &Query) -> ControlFlow<()> {
        if let Some(with) = query.with.as_ref() {
            self.defined
                .extend(with.cte_tables.iter().map(|cte| cte.alias.name.value.clone()));
        }
        ControlFlow::Continue(())
    }

    fn read_table_factor(&mut self, factor: &TableFactor) -> ControlFlow<()> {
        if self.nodes.len() >= MAX_PLAN_NODES {
            self.unplaceable = true;
            return ControlFlow::Break(());
        }
        match factor {
            TableFactor::Table { name, .. } => {
                let read = name.to_string();
                if !self.defines(&read, name.0.last().map(ToString::to_string)) {
                    self.nodes
                        .push(node(TABLE_SCAN_NODE, json!({ "table": read }).to_string()));
                }
            }
            // A relation the statement COMPUTES: the rows a `VALUES` list writes out are a
            // node of their own, and every other computed relation is read through its own
            // body, which the walk descends into.
            TableFactor::Derived { subquery, .. } => {
                if matches!(subquery.body.as_ref(), SetExpr::Values(_)) {
                    self.nodes.push(node(VALUES_NODE, NO_IDENTIFIER.to_string()));
                }
            }
            // A join nested inside a relation: the walk descends into the relations it joins.
            TableFactor::NestedJoin { .. } => {}
            // Every other form of relation — a table function, an unnesting, a pivot — is one
            // this reader names no node for, so the statement is left with no plan rather
            // than with a node claiming it read something else.
            _ => {
                self.unplaceable = true;
                return ControlFlow::Break(());
            }
        }
        ControlFlow::Continue(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::ColumnInfo;

    /// A result set of the columns `names`, which is what the output node names.
    fn result(names: &[&str]) -> StoredResultSet {
        StoredResultSet {
            column_info: names
                .iter()
                .map(|name| ColumnInfo {
                    name: (*name).to_string(),
                    r#type: "integer".to_string(),
                    ..ColumnInfo::default()
                })
                .collect(),
            rows: Vec::new(),
        }
    }

    /// The `(name, identifier)` of one node and of each node under it, depth first.
    fn walk(node: &QueryStagePlanNode) -> Vec<(String, String)> {
        let mut flat = vec![(
            node.name.clone().unwrap_or_default(),
            node.identifier.clone().unwrap_or_default(),
        )];
        for child in node.children.iter().flatten() {
            flat.extend(walk(child));
        }
        flat
    }

    /// One row of the plan table: what it is about, the statement, the columns the result
    /// carries, and the `(name, identifier)` of each node of the plan, depth first.
    type PlanCase = (
        &'static str,
        &'static str,
        Vec<&'static str>,
        Vec<(&'static str, &'static str)>,
    );

    /// RULE: the plan is the statement's own tree — the output node naming the columns the
    /// result hands over, over one node per relation the statement reads, a relation the
    /// statement defines standing as what that definition itself reads.
    ///
    /// The rows differ along what the rule generalises over: how many columns the result
    /// carries, whether the statement reads a relation of the catalog, rows it writes out
    /// itself, several relations, a relation it computes from another, and one a `WITH`
    /// clause defines.
    #[test]
    fn the_plan_is_the_statement_over_the_relations_it_reads() {
        let cases: Vec<PlanCase> = vec![
            (
                // The recorded shape: a projection over the rows the statement writes out.
                "a projection over an inline relation",
                "SELECT n, n * 2 AS doubled FROM (VALUES 1, 2, 3) AS t(n)",
                vec!["n", "doubled"],
                vec![
                    (OUTPUT_NODE, r#"{"columnNames":"[n, doubled]"}"#),
                    (VALUES_NODE, "{}"),
                ],
            ),
            (
                "a projection of literals, which reads no relation",
                "SELECT 1 AS one",
                vec!["one"],
                vec![
                    (OUTPUT_NODE, r#"{"columnNames":"[one]"}"#),
                    (VALUES_NODE, "{}"),
                ],
            ),
            (
                "a read of a relation the catalog resolves",
                "SELECT id FROM shop.events WHERE id = 1",
                vec!["id"],
                vec![
                    (OUTPUT_NODE, r#"{"columnNames":"[id]"}"#),
                    (TABLE_SCAN_NODE, r#"{"table":"shop.events"}"#),
                ],
            ),
            (
                "a join of two relations, each read under its own node",
                "SELECT a.id, b.id FROM shop.events a JOIN shop.orders b ON a.id = b.id",
                vec!["id", "id"],
                vec![
                    (OUTPUT_NODE, r#"{"columnNames":"[id, id]"}"#),
                    (TABLE_SCAN_NODE, r#"{"table":"shop.events"}"#),
                    (TABLE_SCAN_NODE, r#"{"table":"shop.orders"}"#),
                ],
            ),
            (
                "a union of a relation and rows the statement writes out",
                "SELECT id FROM shop.events UNION ALL SELECT 7",
                vec!["id"],
                vec![
                    (OUTPUT_NODE, r#"{"columnNames":"[id]"}"#),
                    (TABLE_SCAN_NODE, r#"{"table":"shop.events"}"#),
                ],
            ),
            (
                "a relation the statement computes from one the catalog resolves",
                "SELECT total FROM (SELECT SUM(id) AS total FROM shop.events) AS s",
                vec!["total"],
                vec![
                    (OUTPUT_NODE, r#"{"columnNames":"[total]"}"#),
                    (TABLE_SCAN_NODE, r#"{"table":"shop.events"}"#),
                ],
            ),
            (
                // The definition is what the read of `s` stands for, so the catalog relation
                // the definition reads is the node under the output — not a relation named
                // `s`, which the catalog does not hold, and not rows the statement wrote.
                "a relation a WITH clause defines, read under the nodes of its definition",
                "WITH s AS (SELECT id FROM shop.events) SELECT id FROM s",
                vec!["id"],
                vec![
                    (OUTPUT_NODE, r#"{"columnNames":"[id]"}"#),
                    (TABLE_SCAN_NODE, r#"{"table":"shop.events"}"#),
                ],
            ),
            (
                "two definitions, each read under the relations it reads",
                "WITH a AS (SELECT id FROM shop.events), b AS (SELECT id FROM shop.orders) \
                 SELECT a.id FROM a JOIN b ON a.id = b.id",
                vec!["id"],
                vec![
                    (OUTPUT_NODE, r#"{"columnNames":"[id]"}"#),
                    (TABLE_SCAN_NODE, r#"{"table":"shop.events"}"#),
                    (TABLE_SCAN_NODE, r#"{"table":"shop.orders"}"#),
                ],
            ),
            (
                "a definition over rows the statement writes out",
                "WITH s AS (SELECT * FROM (VALUES 1, 2) AS v(n)) SELECT n FROM s",
                vec!["n"],
                vec![
                    (OUTPUT_NODE, r#"{"columnNames":"[n]"}"#),
                    (VALUES_NODE, "{}"),
                ],
            ),
        ];

        for (case, sql, columns, expected) in cases {
            let plan = query_stage_plan(sql, &result(&columns))
                .unwrap_or_else(|| panic!("case {case:?}: expected a plan for {sql:?}"));
            let actual = walk(&plan);
            let expected: Vec<(String, String)> = expected
                .iter()
                .map(|(name, identifier)| ((*name).to_string(), (*identifier).to_string()))
                .collect();
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the nodes {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a statement there is no query stage plan for carries none — one whose result is
    /// the engine's text output, text that is no single statement, and one naming a relation
    /// in a form this reader cannot place, which is answered with no plan rather than with a
    /// node claiming the statement read something else.
    #[test]
    fn a_statement_that_is_no_query_carries_no_plan() {
        // (case, the statement, the result's columns)
        let cases: Vec<(&str, &str, Vec<&str>)> = vec![
            (
                "a catalog task, whose result is text",
                "CREATE DATABASE d",
                vec![],
            ),
            (
                "a write, which returns no rows",
                "INSERT INTO shop.events VALUES (1)",
                vec![],
            ),
            ("text that is no statement at all", "not a statement", vec![]),
            ("two statements at once", "SELECT 1; SELECT 2", vec!["one"]),
            (
                "a relation produced by unnesting, which names no node here",
                "SELECT n FROM UNNEST(ARRAY[1, 2]) AS t(n)",
                vec!["n"],
            ),
        ];

        for (case, sql, columns) in cases {
            let plan = query_stage_plan(sql, &result(&columns));
            assert!(
                plan.is_none(),
                "case {case:?}: expected no plan for {sql:?}, got {plan:?}"
            );
        }
    }
}
