// SPDX-License-Identifier: CC0-1.0

//! The delimiters a stage OPENS, and whether the stage closes them.
//!
//! A query is read as text before it is read as commands: a bracket, a quoted string and a
//! regular-expression literal each open a span the parser reads to its closing delimiter, so a
//! stage that never writes that delimiter runs the parser off the end of what it has — and a
//! closing bracket nothing opened is a symbol the parser reaches where no clause is open. Either
//! way the text is not a query, whatever the commands inside it say, so this is judged as a
//! SYNTAX fault, reported the way the reader that found it reports one: a bracket is a TOKEN the
//! parser stopped on, so the compiler names the symbol standing where the pairing broke and where
//! it sits ([`super::stopped_at`]); a literal the query never closed is text the LEXER could not
//! read as a token at all, so it names that text instead ([`unterminated_literal`]).
//!
//! The spans a stage may open, and where each is closed:
//!
//! * a call's, a grouping's and a list's brackets (`(`/`)`, `[`/`]`), which nest — so a stage
//!   closes every one it opened, in the order it opened them;
//! * a quoted string (`'…'`, `"…"`), whose closing quote the stage owes;
//! * the regular-expression literal a `filter` command matches against, which opens where that
//!   command writes its pattern ([`super::opens_a_pattern`], the one place a `/` is a delimiter
//!   rather than the division operator) and is closed by the delimiter that ends it. A `parse`
//!   command's pattern is REQUIRED, so an unclosed literal there is still the pattern that
//!   command carries and is judged as an expression instead ([`super::check_regex_pattern`]).
//!
//! Inside a call's brackets it also judges the one keyword the grammar admits no clause for
//! there: an `as` clause names what the COMMAND's item computed, so it stands where that item
//! ends and never between a call's arguments — which is where a call the query never closed runs
//! into it, and so is where the parse stops.
//!
//! WHAT BOUNDS IT: one left-to-right pass over a stage of a query string the model constrains
//! to `@length(0..10000)` (`QueryString`), with no state but the brackets still open.

use super::QueryCompileFailure;

/// The failure a stage whose delimiters do not pair is refused with — `None` for a stage that
/// closes every span it opens, which is every stage that opens none.
///
/// `command` is the stage's command word, lowercased; `stage` is the stage's whole text, the
/// command word included, trimmed of the blanks around it, and `stage_offset` is where that
/// text starts in `query`, which is the text every offset a failure carries is an offset into.
pub(super) fn unpaired_delimiter(
    query: &str,
    command: &str,
    stage: &str,
    stage_offset: usize,
) -> Option<QueryCompileFailure> {
    let characters: Vec<char> = stage.chars().collect();
    // Where the parse runs out when a span is left open: the end of the stage's own text, which
    // is where the symbol that stands in the closing delimiter's place is read from — the
    // separator opening the next stage, or the end of the query when the stage ends it.
    let ran_out = stage_offset + characters.len();
    // The text read so far, which is what decides whether a `/` opens this command's pattern.
    let mut read = String::new();
    let mut open: Vec<(usize, char)> = Vec::new();
    let mut index = 0usize;
    while index < characters.len() {
        let character = characters[index];
        if character == '\'' || character == '"' {
            let Some(close) = closing_quote(&characters, index, character) else {
                return Some(unterminated_literal(query, stage_offset + index));
            };
            read.extend(characters[index..=close].iter());
            index = close + 1;
            continue;
        }
        if character == super::REGEX_DELIMITER && super::opens_a_pattern(&read) {
            match super::closing_slash(&characters, index) {
                Some(close) => {
                    read.extend(characters[index..=close].iter());
                    index = close + 1;
                    continue;
                }
                // The one command whose pattern is required carries this literal all the same,
                // and its expression is judged where that command's pattern is read.
                None if command == super::PARSE => {}
                None => return Some(unterminated_literal(query, stage_offset + index)),
            }
        }
        // A WORD travels whole, so a keyword is recognised as the keyword it is and a name that
        // merely opens with its letters is not mistaken for one.
        if super::is_name_character(character) {
            let mut end = index;
            while end < characters.len() && super::is_name_character(characters[end]) {
                end += 1;
            }
            // An `as` clause names what the COMMAND's own item computed, so it is written where
            // that item ends — outside the brackets of any call the item makes. Inside them the
            // grammar admits the next argument or the bracket that closes the call and nothing
            // else, so the parse stops ON the keyword, which is where a call the query never
            // closed is read as going wrong.
            if !open.is_empty()
                && characters[index..end]
                    .iter()
                    .collect::<String>()
                    .eq_ignore_ascii_case(super::AS)
            {
                return Some(QueryCompileFailure {
                    message: ALIAS_INSIDE_A_CALL_MESSAGE.to_string(),
                    refusal: None,
                    start_char_offset: stage_offset + index,
                    end_char_offset: stage_offset + end,
                });
            }
            read.extend(characters[index..end].iter());
            index = end;
            continue;
        }
        match character {
            '(' | '[' => open.push((index, character)),
            ')' | ']' => match open.pop() {
                Some((_, opened)) if closes(opened, character) => {}
                // A closing delimiter with no span open — or one closing a span of the other
                // kind — is a symbol the parse reaches where the grammar admits none, so it
                // stops ON that one character.
                _ => {
                    return Some(QueryCompileFailure {
                        message: unbalanced_message(character).to_string(),
                        refusal: None,
                        start_char_offset: stage_offset + index,
                        end_char_offset: stage_offset + index + 1,
                    })
                }
            },
            _ => {}
        }
        read.push(character);
        index += 1;
    }
    // A span still open when the stage ends is a delimiter the query never wrote: the parse ran
    // out of input looking for it, which is reported where the stage ran out.
    let (_, opened) = open.pop()?;
    Some(super::stopped_at(
        query,
        unbalanced_message(opened).to_string(),
        ran_out,
    ))
}

/// The failure a LITERAL the query never closed is refused with.
///
/// A literal is a TOKEN, and one whose closing delimiter the query never writes is text the lexer
/// cannot read as a token at all — so the diagnostic is the lexer's, naming the text it could not
/// tokenise (everything from the opening delimiter to the end of the input, which is how far it
/// read looking for the delimiter that closes it) and the place that text opens at, rather than a
/// symbol a parser stopped on. The located span is that same text.
fn unterminated_literal(query: &str, at: usize) -> QueryCompileFailure {
    let text: String = query.chars().skip(at).collect();
    let (line, position) = super::line_and_position(query, at);
    let end_char_offset = at + text.chars().count();
    QueryCompileFailure {
        message: UNTERMINATED_LITERAL_MESSAGE.to_string(),
        refusal: Some(format!(
            "{TOKEN_RECOGNITION_PREFIX}'{text}' at line {line} and position {position}"
        )),
        start_char_offset: at,
        end_char_offset,
    }
}

/// The fixed text such a diagnostic opens with, the text the lexer could not read as a token
/// following it in quotes.
const TOKEN_RECOGNITION_PREFIX: &str = "token recognition error at: ";

/// The index of the quote that closes the string opening at `open`, or `None` when nothing in
/// the stage closes it. A quote the string ESCAPES is a character of the string rather than its
/// end, which is how the pipeline splitter reads one ([`super::scan_quoted`]).
fn closing_quote(characters: &[char], open: usize, delimiter: char) -> Option<usize> {
    let mut index = open + 1;
    while index < characters.len() {
        match characters[index] {
            '\\' => index += 2,
            character if character == delimiter => return Some(index),
            _ => index += 1,
        }
    }
    None
}

/// Whether `closed` closes a span `opened` opened: a bracket is closed by the delimiter of its
/// own pair and by no other.
fn closes(opened: char, closed: char) -> bool {
    matches!((opened, closed), ('(', ')') | ('[', ']'))
}

/// What the compile error states for a stage whose brackets do not pair, read off the delimiter
/// the pairing broke on: the pair it belongs to, named as the query syntax names it.
fn unbalanced_message(bracket: char) -> &'static str {
    match bracket {
        '[' | ']' => UNBALANCED_BRACKETS_MESSAGE,
        _ => UNBALANCED_PARENTHESES_MESSAGE,
    }
}

/// See [`unbalanced_message`]. Fixed text — it names nothing of the query, the offending symbol
/// and its place being what the refusal states.
const UNBALANCED_PARENTHESES_MESSAGE: &str = "The query has unbalanced parentheses.";

/// See [`unbalanced_message`].
const UNBALANCED_BRACKETS_MESSAGE: &str = "The query has unbalanced brackets.";

/// What the compile error states for a literal — a quoted string, a regular expression — the query
/// never closed.
const UNTERMINATED_LITERAL_MESSAGE: &str = "The query has an unterminated literal.";

/// What the compile error states for an `as` clause written inside the brackets of a call.
const ALIAS_INSIDE_A_CALL_MESSAGE: &str = "The query names an alias inside a function call.";

#[cfg(test)]
mod tests {
    use super::super::compile;

    /// A stage that leaves a span open does not compile, whichever span it is.
    #[test]
    fn an_unclosed_span_does_not_compile() {
        // (case, the query string) — the rows span which delimiter is left unpaired and where
        // in the pipeline the stage stands.
        let cases: Vec<(&str, &str)> = vec![
            ("an unclosed call", "fields r, coalesce(primary, backup as pick"),
            ("an unclosed call in a later stage", "fields @message | filter isempty(note"),
            ("an alias inside a call the query did close", "fields coalesce(a as x, b) as pick"),
            ("a nested call left open", "fields abs(floor(ms) as rounded"),
            ("an unclosed list", "filterIndex level in [1, 2"),
            ("a closing bracket nothing opened", "fields ms) as n"),
            ("a bracket closing a call", "fields coalesce(a, b]"),
            (
                "an unterminated string literal",
                "fields pos, concat(svc, '.v2) as tagged | sort pos asc",
            ),
            (
                "an unterminated regular expression",
                "fields @message | filter @message like /ERROR",
            ),
        ];
        for (case, query) in cases {
            let failure = compile(query)
                .err()
                .unwrap_or_else(|| panic!("case {case}: {query:?} must not compile"));
            assert!(
                !failure.message.is_empty(),
                "case {case}: the failure says what is wrong, got {failure:?}"
            );
        }
    }

    /// What the rule does not refuse: a stage that closes every span it opens.
    #[test]
    fn a_stage_that_closes_what_it_opens_compiles() {
        // (case, the query string)
        let cases: Vec<(&str, &str)> = vec![
            ("a call", "fields coalesce(primary, backup) as pick"),
            ("nested calls", "fields abs(floor(ms)) as rounded"),
            ("a list", "filterIndex level in [1, 2]"),
            ("a quoted string carrying a bracket", "filter svc = 'a(b'"),
            (
                "a pattern carrying brackets and quotes",
                r#"filter @message like /"tag": "(?<tg>[^"]+)"/"#,
            ),
            ("a division", "fields (ms / 1000) as seconds"),
            (
                "a source selection",
                r#"SOURCE logGroups(namePrefix: ["/a/"]) | fields @message"#,
            ),
        ];
        for (case, query) in cases {
            assert!(
                compile(query).is_ok(),
                "case {case}: {query:?} compiles, got {:?}",
                compile(query)
            );
        }
    }
}
