// SPDX-License-Identifier: CC0-1.0

//! An inline table whose ROWS are written without parentheses.
//!
//! Athena's query language is Trino's, in which a row of an inline table may be written as a
//! single expression rather than as a parenthesised list: `VALUES 1, 2, 3` is a relation of
//! one column holding one row per expression, exactly as `VALUES (1), (2), (3)` is. The
//! general parser this crate reads a submitted statement with has no production for that
//! form at all — it reads a row only where a row is parenthesised — so a statement carrying
//! one reached it as written and was no statement of this language.
//!
//! What this module does is name the SAME rows in the production both the parser and the
//! engine under [`super::super::query_engine`] do have: each row written as one expression is
//! parenthesised, so the relation keeps its rows, its one column and their order. The rows are
//! read off the SUBMITTED TOKENS, the way the clause that pins a relation to a snapshot is
//! ([`super::iceberg_time_travel`]), and a statement this parser reads AS WRITTEN is handed on
//! byte for byte: nothing is rewritten for a statement whose rows are already written as a
//! parenthesised list.
//!
//! Every reading of the rewritten text is checked before it is handed on — each row has to be
//! an expression of this grammar, and the whole text has to parse — so text this reader cannot
//! account for is text it claims nothing about.
//!
//! BOUNDED like every other reading of a submitted statement in this crate: the token count is
//! taken on a flat pass FIRST and text past [`MAX_STATEMENT_TOKENS`] is not read here at all —
//! the clamp [`parse_as_written`] and [`parse_expression`] apply, which this reader stands in
//! FRONT of rather than behind — and the scan walks the tokens ONCE: a list this reader
//! declines advances the walk past the span it examined, so no part of the submitted text is
//! scanned, rendered or re-read a second time.

use ::sqlparser::dialect::GenericDialect;
use ::sqlparser::tokenizer::{Token, Tokenizer};

use super::statement::{parse_as_written, parse_expression, token_count, MAX_STATEMENT_TOKENS};

/// The word an inline table is written with.
const VALUES: &str = "VALUES";

/// The word that states a row EXPLICITLY, which the general parser reads as the opening of a
/// parenthesised row and so already has a production for.
const ROW: &str = "ROW";

/// The words a query body may follow another query body after: the set operators, and the
/// `ALL`/`DISTINCT` that qualifies one. A `VALUES` written after one of them opens the rows of
/// the second body rather than standing in the first.
const SET_OPERATORS: &[&str] = &["UNION", "INTERSECT", "EXCEPT", "ALL", "DISTINCT"];

/// The words that CLOSE a list of rows: the clauses the grammar attaches to a query body
/// after its rows, and the set operators that start another body. A word outside this set, at
/// the depth the rows are written at, is part of a row.
const BODY_CLAUSES: &[&str] = &[
    "ORDER", "LIMIT", "OFFSET", "FETCH", "UNION", "INTERSECT", "EXCEPT",
];

/// `sql` with every inline table's bare rows parenthesised, or `None` when it carries none —
/// in which case the submitted text is what is parsed and run.
#[must_use]
pub fn parenthesised(sql: &str) -> Option<String> {
    // The bound in front of every reading of a submitted statement here: the count is taken on
    // a FLAT pass, and text past it is not scanned, rendered or parsed at all — so the work
    // this reader can be made to do is capped by the same token bound the parsers are held to,
    // whatever the length of the submitted text.
    if token_count(sql)? > MAX_STATEMENT_TOKENS {
        return None;
    }
    let tokens = Tokenizer::new(&GenericDialect {}, sql).tokenize().ok()?;
    // The tokens put back together ARE the submitted text, which is what makes replacing a
    // span of them a change to nothing else.
    let rendered: String = tokens.iter().map(Token::to_string).collect();
    if rendered != sql {
        return None;
    }
    // A statement this parser reads as written is handed on as written: the only statements
    // this reader claims are the ones that grammar has no production for.
    if parse_as_written(sql).is_some() {
        return None;
    }
    let significant: Vec<usize> = tokens
        .iter()
        .enumerate()
        .filter(|(_, token)| !matches!(token, Token::Whitespace(..)))
        .map(|(at, _)| at)
        .collect();
    // Each list, as the span of tokens it holds and the rows to write in its place.
    let mut lists: Vec<(usize, usize, String)> = Vec::new();
    let mut at = 0usize;
    while at < significant.len() {
        // ONE walk over the tokens: a position that opens no list moves on by a token, and a
        // list this reader declines moves the walk PAST the span it examined, so no part of the
        // text is examined twice however many inline tables it writes.
        if !opens_rows(&tokens, &significant, at) {
            at = at.saturating_add(1);
            continue;
        }
        let Some((rows, after)) = row_spans(&tokens, &significant, at) else {
            at = at.saturating_add(1);
            continue;
        };
        let next = after.max(at.saturating_add(1));
        let Some(rows) = claimed(&tokens, &significant, &rows) else {
            at = next;
            continue;
        };
        let written: Option<Vec<String>> = rows
            .iter()
            .map(|(from, to)| row_text(&tokens, &significant, *from, *to))
            .collect();
        let Some(written) = written else {
            at = next;
            continue;
        };
        let (first, last) = (rows.first()?, rows.last()?);
        lists.push((
            *significant.get(first.0)?,
            *significant.get(last.1.checked_sub(1)?)? + 1,
            written
                .iter()
                .map(|row| format!("({row})"))
                .collect::<Vec<_>>()
                .join(", "),
        ));
        at = after;
    }
    if lists.is_empty() {
        return None;
    }
    let mut written = String::new();
    let mut held = 0usize;
    for (from, to, rows) in &lists {
        written.push_str(&render(tokens.get(held..*from)?));
        written.push_str(rows);
        held = *to;
    }
    written.push_str(&render(tokens.get(held..)?));
    // What is handed on has to be a statement of this grammar: a rewrite whose reading this
    // reader cannot confirm is one it does not make.
    parse_as_written(&written).map(|_| written)
}

/// `rows` where they are rows this reader CLAIMS, and `None` otherwise.
///
/// It claims a list whose rows are ALL written as one expression each: a row written as a
/// parenthesised list is one both parsers already read, and a list mixing the two forms is
/// left to the grammar to read or refuse rather than rewritten on a guess at which form it is
/// in.
fn claimed<'r>(
    tokens: &[Token],
    significant: &[usize],
    rows: &'r [(usize, usize)],
) -> Option<&'r [(usize, usize)]> {
    rows.iter()
        .all(|(from, to)| !wraps_one_group(tokens, significant, *from, *to))
        .then_some(rows)
}

/// Whether the row the significant positions `from..to` hold is ONE parenthesised group —
/// the form both parsers read a row by, as against an expression that merely begins with a
/// parenthesis.
fn wraps_one_group(tokens: &[Token], significant: &[usize], from: usize, to: usize) -> bool {
    let token = |at: usize| significant.get(at).and_then(|at| tokens.get(*at));
    if !matches!(token(from), Some(Token::LParen)) {
        return false;
    }
    let mut depth = 0usize;
    for held in from..to {
        match token(held) {
            Some(Token::LParen) => depth = depth.saturating_add(1),
            Some(Token::RParen) => {
                depth = depth.saturating_sub(1);
                // The group the row opens with closes here: a row that is that group and
                // nothing else ends on this very token.
                if depth == 0 {
                    return held.saturating_add(1) == to;
                }
            }
            _ => {}
        }
    }
    false
}

/// Whether the significant token at `at` opens the rows of an inline table.
///
/// It is the word an inline table is written with, standing where the grammar reads a QUERY
/// BODY — the start of the submitted text, inside a parenthesised relation or subquery, or
/// after a set operator — and followed by something at all. A row stated with the word the
/// grammar reads a row by is one it reads as written.
fn opens_rows(tokens: &[Token], significant: &[usize], at: usize) -> bool {
    let token = |at: usize| significant.get(at).and_then(|at| tokens.get(*at));
    if !token(at).is_some_and(|token| word_is(token, VALUES)) {
        return false;
    }
    let next = token(at.saturating_add(1));
    if next.is_none() || next.is_some_and(|next| word_is(next, ROW)) {
        return false;
    }
    match at.checked_sub(1).and_then(token) {
        None => true,
        Some(Token::LParen) => true,
        Some(before) => SET_OPERATORS.iter().any(|named| word_is(before, named)),
    }
}

/// The rows the list opened at `at` holds, as half-open spans of significant positions, and
/// the position just past the list.
///
/// The list runs to the token that closes the query body the rows stand in — the parenthesis
/// that closes the relation they are read as, a statement separator, a clause the grammar
/// attaches after the rows, or the end of the submitted text — and the rows inside it are
/// what the commas written at the list's own depth separate. `None` where any row holds no
/// token at all, which is text this reader claims nothing about.
fn row_spans(
    tokens: &[Token],
    significant: &[usize],
    at: usize,
) -> Option<(Vec<(usize, usize)>, usize)> {
    let mut rows: Vec<(usize, usize)> = Vec::new();
    let mut depth = 0usize;
    let mut start = at.checked_add(1)?;
    let mut held = start;
    let closed = loop {
        let Some(token) = significant.get(held).and_then(|at| tokens.get(*at)) else {
            break held;
        };
        match token {
            Token::LParen | Token::LBracket => depth = depth.saturating_add(1),
            Token::RParen | Token::RBracket => {
                if depth == 0 {
                    break held;
                }
                depth -= 1;
            }
            Token::SemiColon if depth == 0 => break held,
            Token::Comma if depth == 0 => {
                rows.push((start, held));
                start = held.saturating_add(1);
            }
            Token::Word(..)
                if depth == 0 && BODY_CLAUSES.iter().any(|named| word_is(token, named)) =>
            {
                break held;
            }
            _ => {}
        }
        held = held.saturating_add(1);
    };
    rows.push((start, closed));
    // A row written with no token at all — a list that closes on a comma, or opens on one —
    // is no row this reader can name.
    rows.iter()
        .all(|(from, to)| to > from)
        .then_some((rows, closed))
}

/// The text of the row the significant positions `from..to` hold, which has to be an
/// EXPRESSION of this grammar: a row is one expression, so text that is not one is no row and
/// this reader claims the statement holding it not at all.
fn row_text(
    tokens: &[Token],
    significant: &[usize],
    from: usize,
    to: usize,
) -> Option<String> {
    let first = *significant.get(from)?;
    let last = *significant.get(to.checked_sub(1)?)?;
    let text = render(tokens.get(first..=last)?);
    parse_expression(&text).map(|_| text)
}

/// Tokens put back together as the text they were written as.
fn render(tokens: &[Token]) -> String {
    tokens.iter().map(Token::to_string).collect()
}

/// Whether one token is the WORD `named`, whatever case it is written in — and never a name
/// the statement QUOTED, which is an identifier rather than one of the grammar's words.
fn word_is(token: &Token, named: &str) -> bool {
    match token {
        Token::Word(word) => word.quote_style.is_none() && word.value.eq_ignore_ascii_case(named),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row written as one expression is parenthesised, and every statement this parser reads
    /// as written is handed on as written. The rows differ along where the inline table stands
    /// (the statement itself, a relation, a set operation), how many rows and columns it
    /// holds, what a row is written as, the clauses written after the rows, and the forms that
    /// are already rows of this grammar.
    #[test]
    fn a_row_written_as_one_expression_is_parenthesised() {
        // (case, the submitted text, the text handed on: `None` for the text as written)
        let cases: Vec<(&str, &str, Option<&str>)> = vec![
            (
                "an inline table read as a relation, with its columns named",
                "SELECT n, n * 2 AS doubled FROM (VALUES 1, 2, 3) AS t(n)",
                Some("SELECT n, n * 2 AS doubled FROM (VALUES (1), (2), (3)) AS t(n)"),
            ),
            (
                "the whole statement, in the case it was written in",
                "values 1, 2",
                Some("values (1), (2)"),
            ),
            (
                "rows that are expressions rather than literals",
                "SELECT * FROM (VALUES 1 + 1, length('abc')) AS t(n)",
                Some("SELECT * FROM (VALUES (1 + 1), (length('abc'))) AS t(n)"),
            ),
            (
                "a row whose expression merely begins with a parenthesis",
                "SELECT * FROM (VALUES (1 + 2) * 3, 4) AS t(n)",
                Some("SELECT * FROM (VALUES ((1 + 2) * 3), (4)) AS t(n)"),
            ),
            (
                "rows of mixed form, which the grammar reads or refuses as written",
                "SELECT * FROM (VALUES (1, 'a'), 2) AS t(n)",
                None,
            ),
            (
                "rows closed by a clause the grammar attaches after them",
                "VALUES 3, 1, 2 ORDER BY 1 LIMIT 2",
                Some("VALUES (3), (1), (2) ORDER BY 1 LIMIT 2"),
            ),
            (
                "an inline table as the second body of a set operation",
                "SELECT 1 UNION ALL VALUES 2, 3",
                Some("SELECT 1 UNION ALL VALUES (2), (3)"),
            ),
            (
                "one statement carrying two inline tables",
                "SELECT a.n FROM (VALUES 1) AS a(n), (VALUES 2, 3) AS b(m)",
                Some("SELECT a.n FROM (VALUES (1)) AS a(n), (VALUES (2), (3)) AS b(m)"),
            ),
            (
                "rows already written as this grammar writes them",
                "SELECT * FROM (VALUES (1), (2)) AS t(n)",
                None,
            ),
            (
                "rows of several columns",
                "SELECT * FROM (VALUES (1, 'a'), (2, 'b')) AS t(id, name)",
                None,
            ),
            (
                "a row stated with the word the grammar reads a row by",
                "SELECT * FROM (VALUES ROW(1), ROW(2)) AS t(n)",
                None,
            ),
            (
                "an insert whose rows are written as this grammar writes them",
                "INSERT INTO shop.orders VALUES (1, 'desk')",
                None,
            ),
            (
                "a relation NAMED values, which is an identifier and not an inline table",
                "SELECT values FROM shop.orders",
                None,
            ),
            (
                "text that is no statement of this grammar at all",
                "SELEKT 1",
                None,
            ),
        ];

        for (case, sql, expected) in cases {
            let actual = parenthesised(sql);
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// An inline table of `count` bare rows, each one the same literal.
    fn bare_rows(count: usize) -> String {
        let rows: Vec<&str> = ::std::iter::repeat_n("1", count).collect();
        format!("VALUES {}", rows.join(", "))
    }

    /// A statement reading `count` inline tables of one bare row each.
    fn many_tables(count: usize) -> String {
        let relations: Vec<String> = (0..count)
            .map(|at| format!("(VALUES {at}) AS t{at}"))
            .collect();
        format!("SELECT 1 FROM {}", relations.join(", "))
    }

    /// RULE (the bound in FRONT of this reader): text past the token bound this crate reads a
    /// submitted statement under is not read here at all, so what a submission can ask of this
    /// reader is capped whatever the length of the text — and every occurrence inside the bound
    /// is examined once. The rows differ along how the tokens are spent: the rows of one inline
    /// table, and many inline tables in one statement, each inside the bound and past it.
    #[test]
    fn text_past_the_token_bound_is_not_read_here() {
        // (case, the submitted text, whether this reader claims it)
        let cases: Vec<(&str, String, bool)> = vec![
            (
                "bare rows well inside the bound",
                bare_rows(MAX_STATEMENT_TOKENS / 4),
                true,
            ),
            (
                "the same form past the bound",
                bare_rows(MAX_STATEMENT_TOKENS),
                false,
            ),
            (
                "many inline tables in one statement, inside the bound",
                many_tables(MAX_STATEMENT_TOKENS / 32),
                true,
            ),
            (
                "the same statement past the bound",
                many_tables(MAX_STATEMENT_TOKENS),
                false,
            ),
        ];

        for (case, sql, claimed) in cases {
            let actual = parenthesised(&sql);
            assert_eq!(
                actual.is_some(),
                claimed,
                "case {case:?}: expected the reader to claim it: {claimed}, got {:?}",
                actual.as_deref().map(str::len)
            );
        }
    }
}
