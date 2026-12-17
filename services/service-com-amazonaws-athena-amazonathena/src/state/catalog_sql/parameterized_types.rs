// SPDX-License-Identifier: CC0-1.0

//! The PARAMETERIZED COLLECTION TYPE a statement names, written in the form the reader under
//! this crate has a production for.
//!
//! Athena's SQL is Trino's, which writes a collection type with its element types in
//! PARENTHESES — `array(integer)`, `map(varchar, integer)`, `row(id integer, note varchar)` —
//! and such a type stands wherever a type does: in a `CAST`, and inside another collection
//! type. The reader this crate reads a submitted statement with has a production of its own for
//! the word `array`, and none at all for a parenthesised element list after it, so it stopped
//! reading at the `(` and the whole submission was refused as text that is not a statement of
//! the language — before the query ever started.
//!
//! The same reader DOES read that type with its element list in ANGLE BRACKETS, which is how
//! the Data Catalog's own DDL writes it (`array<integer>`,
//! [`super::hive_types`]) — the same type, written the other way. So the element list is moved
//! into the brackets the reader has a production for, on the TOKENS the submitted text lexes
//! as: a token stream carries a string literal and a comment as ONE token each, so nothing
//! inside either is ever read as a type name.
//!
//! This is the same seam a snapshot clause is read off the submitted text at
//! ([`super::iceberg_time_travel`]): the text is made readable BEFORE the parse, and what the
//! statement MEANS is decided from the parse alone.

use ::sqlparser::dialect::GenericDialect;
use ::sqlparser::keywords::Keyword;
use ::sqlparser::tokenizer::{Token, Tokenizer};

/// The collection type whose element list this reader moves: the one whose name the reader has
/// a production of its own for, so a parenthesised list after it is read as no type at all.
///
/// The other collection type names (`map`, `row`) carry no production of their own there — the
/// reader takes any other name with a parenthesised list as a type it does not know, which is a
/// type it READS — so a statement naming one of those is left exactly as it was written.
const BRACKETED_TYPE: &str = "array";

/// What is written in place of the parentheses an element list was written in: the brackets the
/// reader has a production for, with a space in front of the closing one so a list inside
/// another list closes with two separate tokens rather than the shift operator `>>`.
const ELEMENTS_OPEN: &str = "<";
/// The closing counterpart of [`ELEMENTS_OPEN`].
const ELEMENTS_CLOSE: &str = " >";

/// `sql` with every parameterized collection type the reader has no production for written in
/// the form it has one for, or `None` when the statement names none — in which case the
/// submitted text is what is read.
#[must_use]
pub fn angle_bracketed(sql: &str) -> Option<String> {
    // The name has to appear at all before the text is lexed for it.
    if !sql.to_ascii_lowercase().contains(BRACKETED_TYPE) {
        return None;
    }
    // Lexed WITH its whitespace, so the tokens written back are the submitted text again
    // except where this reading changed it.
    let tokens = Tokenizer::new(&GenericDialect {}, sql).tokenize().ok()?;
    let mut written: Vec<String> = tokens.iter().map(ToString::to_string).collect();
    // The positions the element lists this reading opened close at, innermost last.
    let mut closers: Vec<usize> = Vec::new();
    let mut rewritten = false;
    for index in 0..tokens.len() {
        if closers.last() == Some(&index) {
            closers.pop();
        }
        if !names_the_type(&tokens[index]) {
            continue;
        }
        // A type stands after the `AS` of a cast, and inside an element list this reading has
        // already opened — the two places a parenthesised element list is one. Inside such a
        // list the opening bracket is still the parenthesis the submitted text wrote, because
        // what this reading changed is the text it writes back and not the tokens it reads.
        let opens_a_type = match significant(&tokens, index, Step::Back) {
            Some(Token::Word(word)) => word.keyword == Keyword::AS,
            Some(Token::Lt | Token::Comma | Token::LParen) => !closers.is_empty(),
            _ => false,
        };
        if !opens_a_type {
            continue;
        }
        let Some(open) = position(&tokens, index, Step::Forward) else {
            continue;
        };
        if tokens.get(open) != Some(&Token::LParen) {
            continue;
        }
        let Some(close) = closes_at(&tokens, open) else {
            continue;
        };
        // Written through a CHECKED reach into the text being built, which is as long as the
        // token list it was built from.
        for (at, bracket) in [(open, ELEMENTS_OPEN), (close, ELEMENTS_CLOSE)] {
            if let Some(written) = written.get_mut(at) {
                *written = bracket.to_string();
            }
        }
        closers.push(close);
        rewritten = true;
    }
    rewritten.then(|| written.concat())
}

/// Whether `token` is the name of the type whose element list is moved.
fn names_the_type(token: &Token) -> bool {
    match token {
        Token::Word(word) => word.value.eq_ignore_ascii_case(BRACKETED_TYPE),
        _ => false,
    }
}

/// Which way a reading of the tokens beside one looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Toward the start of the statement.
    Back,
    /// Toward its end.
    Forward,
}

/// The first token either side of `index` that the grammar reads: whitespace and comments carry
/// no production, so neither is what stands beside a type.
fn significant(tokens: &[Token], index: usize, step: Step) -> Option<&Token> {
    position(tokens, index, step).and_then(|at| tokens.get(at))
}

/// Where that token is; see [`significant`].
fn position(tokens: &[Token], index: usize, step: Step) -> Option<usize> {
    let mut at = index;
    loop {
        at = match step {
            Step::Back => at.checked_sub(1)?,
            Step::Forward => at.saturating_add(1),
        };
        match tokens.get(at)? {
            Token::Whitespace(..) => continue,
            _ => return Some(at),
        }
    }
}

/// Where the parenthesis opened at `open` closes, or `None` for one the statement never closes.
fn closes_at(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (at, token) in tokens.iter().enumerate().skip(open) {
        match token {
            Token::LParen => depth = depth.saturating_add(1),
            Token::RParen => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a parameterized collection type the reader has no production for is written with
    /// its element list in the brackets it does read, wherever such a type stands; every other
    /// text is left exactly as it was submitted.
    ///
    /// The rows differ along the type named, where it stands, how its element list is written,
    /// whether a list nests inside another, and the texts that name no such type at all.
    #[test]
    fn a_parameterized_collection_type_is_written_in_the_form_the_reader_reads() {
        // (case, the submitted text, what is read: `None` for the text as written)
        let cases: Vec<(&str, &str, Option<&str>)> = vec![
            ("no type at all", "SELECT 1 AS one", None),
            (
                "a cast to an array of a scalar type",
                "SELECT CAST(NULL AS array(integer)) AS a",
                Some("SELECT CAST(NULL AS array<integer >) AS a"),
            ),
            (
                "the same type written in another case",
                "SELECT CAST(NULL AS ARRAY(INTEGER)) AS a",
                Some("SELECT CAST(NULL AS ARRAY<INTEGER >) AS a"),
            ),
            (
                "an array of arrays",
                "SELECT CAST(NULL AS array(array(integer))) AS a",
                Some("SELECT CAST(NULL AS array<array<integer > >) AS a"),
            ),
            (
                "a map, whose name the reader has no production of its own for",
                "SELECT CAST(NULL AS map(varchar, integer)) AS m",
                None,
            ),
            (
                "a row, for the same reason",
                "SELECT CAST(NULL AS row(id integer)) AS r",
                None,
            ),
            (
                "a column named like the type, which stands in no type position",
                "SELECT array FROM t",
                None,
            ),
            (
                "the word inside a string literal",
                "SELECT 'array(integer)' AS text_value",
                None,
            ),
            (
                "an array of a type written with its own parameters",
                "SELECT CAST(NULL AS array(decimal(4, 1))) AS a",
                Some("SELECT CAST(NULL AS array<decimal(4, 1) >) AS a"),
            ),
        ];

        for (case, sql, expected) in &cases {
            let actual = angle_bracketed(sql);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: what this reading writes is text the reader READS, so the statement that was
    /// refused is a statement of the language again.
    #[test]
    fn what_is_written_is_a_statement_the_reader_reads() {
        for sql in [
            "SELECT CAST(NULL AS array(integer)) AS a",
            "SELECT CAST(NULL AS array(array(integer))) AS a",
            "SELECT CAST(NULL AS array(varchar)) AS a, CAST(NULL AS decimal(4, 1)) AS d",
        ] {
            let written = angle_bracketed(sql)
                .unwrap_or_else(|| panic!("case {sql:?}: expected the type to be rewritten"));
            let parsed = super::super::statement::parse_statements(&written);
            assert!(
                parsed.is_some_and(|statements| statements.len() == 1),
                "case {sql:?}: expected {written:?} to read as one statement"
            );
        }
    }
}
