// SPDX-License-Identifier: CC0-1.0

//! ONE walk of a parsed statement, shared by every reader and rewriter of one in this crate.
//!
//! The SQL parser's own walk is generic over the visitor it is handed, so each reader of a
//! parse — the relations a statement names, the columns it reads, the predicate it filters by,
//! the rewrites the engine's dialect needs — would otherwise make the parser generate the whole
//! walk again, once per reader and for every node type of the grammar. What a reader does with
//! a node is a handful of lines; the walk around it is the grammar, so this module states the
//! walk ONCE and hands each node to the reader through a trait object.
//!
//! So a reader of a parse implements [`SqlReader`] (and a rewriter [`SqlRewriter`]) rather
//! than the parser's own visitor traits, and reaches the parse through [`walk`] /
//! [`walk_mut`]. The behaviour is the parser's unchanged — each callback is the visitor
//! callback of the same name, with the same `ControlFlow`, so a reader that breaks still stops
//! the walk — and only the number of copies of it changes.
//!
//! The callbacks are the ones this crate's readers use. One that needs another node of the
//! grammar adds it here, beside them, rather than implementing the parser's visitor again.

use std::ops::ControlFlow;

use ::sqlparser::ast::{Expr, ObjectName, Query, TableFactor, Visit, VisitMut, Visitor, VisitorMut};

/// What a READER of a parsed node implements: the nodes it wants to be handed, each with the
/// parser's own `ControlFlow` answer, so returning `Break` stops the walk exactly as it does
/// for the parser's own visitor.
///
/// Every callback defaults to walking on, so a reader states only the nodes it reads.
pub trait SqlReader {
    /// One expression, before the expressions inside it.
    fn read_expr(&mut self, _expr: &Expr) -> ControlFlow<()> {
        ControlFlow::Continue(())
    }

    /// One query, before anything inside it.
    fn enter_query(&mut self, _query: &Query) -> ControlFlow<()> {
        ControlFlow::Continue(())
    }

    /// The same query, once everything inside it has been walked.
    fn leave_query(&mut self, _query: &Query) -> ControlFlow<()> {
        ControlFlow::Continue(())
    }

    /// One relation name, wherever the grammar admits one.
    fn read_relation(&mut self, _relation: &ObjectName) -> ControlFlow<()> {
        ControlFlow::Continue(())
    }

    /// One table factor — a relation, a derived table, a join nested inside one, a table
    /// function — before anything inside it. The read half of
    /// [`SqlRewriter::enter_table_factor`], for a reader that has to tell the FORMS of a
    /// relation apart rather than only read its name.
    fn read_table_factor(&mut self, _factor: &TableFactor) -> ControlFlow<()> {
        ControlFlow::Continue(())
    }
}

/// The ONE visitor the parser's read walk is generated for in this crate: it forwards each
/// node to the reader behind it.
struct Reading<'r>(&'r mut dyn SqlReader);

impl Visitor for Reading<'_> {
    type Break = ();

    fn pre_visit_expr(&mut self, expr: &Expr) -> ControlFlow<Self::Break> {
        self.0.read_expr(expr)
    }

    fn pre_visit_query(&mut self, query: &Query) -> ControlFlow<Self::Break> {
        self.0.enter_query(query)
    }

    fn post_visit_query(&mut self, query: &Query) -> ControlFlow<Self::Break> {
        self.0.leave_query(query)
    }

    fn pre_visit_relation(&mut self, relation: &ObjectName) -> ControlFlow<Self::Break> {
        self.0.read_relation(relation)
    }

    fn pre_visit_table_factor(&mut self, factor: &TableFactor) -> ControlFlow<Self::Break> {
        self.0.read_table_factor(factor)
    }
}

/// Walk `node`, handing every node [`SqlReader`] names to `reader`.
pub fn walk<N: Visit>(node: &N, reader: &mut dyn SqlReader) {
    let _ = node.visit(&mut Reading(reader));
}

/// A reader that hands every EXPRESSION of a parse to one closure, for a caller whose reading
/// is a closure rather than a type of its own.
pub struct Expressions<'f>(pub &'f mut dyn FnMut(&Expr) -> ControlFlow<()>);

impl SqlReader for Expressions<'_> {
    fn read_expr(&mut self, expr: &Expr) -> ControlFlow<()> {
        (self.0)(expr)
    }
}

/// What a REWRITER of a parsed node implements; see [`SqlReader`], which it is the mutable
/// half of.
pub trait SqlRewriter {
    /// One expression, before the expressions inside it.
    fn rewrite_expr(&mut self, _expr: &mut Expr) -> ControlFlow<()> {
        ControlFlow::Continue(())
    }

    /// One relation name, wherever the grammar admits one.
    fn rewrite_relation(&mut self, _relation: &mut ObjectName) -> ControlFlow<()> {
        ControlFlow::Continue(())
    }

    /// One query, before anything inside it.
    fn enter_query(&mut self, _query: &mut Query) -> ControlFlow<()> {
        ControlFlow::Continue(())
    }

    /// One table factor — a relation, a derived table, a table function — before anything
    /// inside it.
    fn enter_table_factor(&mut self, _factor: &mut TableFactor) -> ControlFlow<()> {
        ControlFlow::Continue(())
    }
}

/// The ONE visitor the parser's rewrite walk is generated for in this crate; see [`Reading`].
struct Rewriting<'r>(&'r mut dyn SqlRewriter);

impl VisitorMut for Rewriting<'_> {
    type Break = ();

    fn pre_visit_expr(&mut self, expr: &mut Expr) -> ControlFlow<Self::Break> {
        self.0.rewrite_expr(expr)
    }

    fn pre_visit_relation(&mut self, relation: &mut ObjectName) -> ControlFlow<Self::Break> {
        self.0.rewrite_relation(relation)
    }

    fn pre_visit_query(&mut self, query: &mut Query) -> ControlFlow<Self::Break> {
        self.0.enter_query(query)
    }

    fn pre_visit_table_factor(&mut self, factor: &mut TableFactor) -> ControlFlow<Self::Break> {
        self.0.enter_table_factor(factor)
    }
}

/// A rewriter that hands every EXPRESSION of a parse to one closure; see [`Expressions`].
pub struct ExpressionsMut<'f>(pub &'f mut dyn FnMut(&mut Expr) -> ControlFlow<()>);

impl SqlRewriter for ExpressionsMut<'_> {
    fn rewrite_expr(&mut self, expr: &mut Expr) -> ControlFlow<()> {
        (self.0)(expr)
    }
}

/// A rewriter that hands every RELATION NAME of a parse to one closure; see [`Expressions`].
pub struct RelationsMut<'f>(pub &'f mut dyn FnMut(&mut ObjectName) -> ControlFlow<()>);

impl SqlRewriter for RelationsMut<'_> {
    fn rewrite_relation(&mut self, relation: &mut ObjectName) -> ControlFlow<()> {
        (self.0)(relation)
    }
}

/// Walk `node`, handing every node [`SqlRewriter`] names to `rewriter`.
pub fn walk_mut<N: VisitMut>(node: &mut N, rewriter: &mut dyn SqlRewriter) {
    let _ = node.visit(&mut Rewriting(rewriter));
}
