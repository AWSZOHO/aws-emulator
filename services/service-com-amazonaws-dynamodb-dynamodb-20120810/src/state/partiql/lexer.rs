// SPDX-License-Identifier: CC0-1.0

//! The SCANNER of the statement surface: the run that turns one statement's text into the
//! tokens its grammar is read over ([`super::Token`], [`super::Position`]).
//!
//! Split from [`super`] so the text's own level — the characters, the runs a literal spans and
//! the line and column each token stands at — lives beside itself rather than inside the
//! grammar that reads those tokens.

use super::*;

/// Split one statement into tokens, refusing a token count past
/// [`MAX_STATEMENT_TOKENS`] before any parsing starts.
pub(super) fn tokenize(statement: &str) -> Result<Lexemes, RequestError> {
    if statement.len() > MAX_STATEMENT_BYTES {
        return Err(statement_refused(&format!(
            "a statement may hold at most {MAX_STATEMENT_BYTES} bytes"
        )));
    }
    let characters: Vec<char> = statement.chars().collect();
    let mut tokens = Vec::new();
    let mut positions: Vec<Position> = Vec::new();
    let mut at = 0;
    // Where the scan stands in the TEXT: which line it is on, and the character the
    // line starts at, so a column is counted from the line rather than from the
    // statement.
    let mut line = 1;
    let mut line_start = 0;
    while at < characters.len() {
        if tokens.len() >= MAX_STATEMENT_TOKENS {
            return Err(statement_refused(&format!(
                "a statement may hold at most {MAX_STATEMENT_TOKENS} tokens"
            )));
        }
        let character = characters[at];
        let start = at;
        let (token_line, token_column) = (line, start + 1 - line_start);
        match character {
            c if c.is_whitespace() => at += 1,
            // The two comments the language states, each read as the TEXT it is and
            // passed over: a `--` comment runs to the end of its line, a `/* … */` one to
            // the delimiter that closes it, and neither becomes a token, so the statement
            // around a comment is the statement that parses.
            '-' if characters.get(at + 1) == Some(&'-') => {
                at += 2;
                while at < characters.len() && characters[at] != '\n' {
                    at += 1;
                }
            }
            '/' if characters.get(at + 1) == Some(&'*') => {
                at = block_comment_end(&characters, at)?;
            }
            '\'' | '"' => {
                let (text, next) = quoted(&characters, at, character)?;
                tokens.push(if character == '\'' {
                    Token::Text(text)
                } else {
                    Token::Quoted(text)
                });
                at = next;
            }
            // A `` ` `` opens an ION literal — the embedding PartiQL defines for a value of
            // Ion's own type system — read as the run it is so the refusal can name the
            // type that run denotes ([`ion_literal_unsupported`]); a run the text never
            // closes stops the scan inside it, like every other quoted run.
            '`' => {
                let (text, next) = ion_literal(&characters, at)?;
                tokens.push(Token::Ion(text));
                at = next;
            }
            c if c.is_ascii_digit() => {
                let (lexeme, next) = number(&characters, at)?;
                tokens.push(Token::Number(lexeme));
                at = next;
            }
            // A number may open with its decimal point (`.5`), so a `.` with a digit
            // behind it opens one LEXEME; everywhere else the same character is the step
            // separator of a document path, which never steps into a digit.
            '.' if characters
                .get(at + 1)
                .copied()
                .is_some_and(|next| next.is_ascii_digit()) =>
            {
                let (lexeme, next) = number(&characters, at)?;
                tokens.push(Token::Number(lexeme));
                at = next;
            }
            c if is_word_char(c) => {
                let start = at;
                while at < characters.len() && is_word_char(characters[at]) {
                    at += 1;
                }
                tokens.push(Token::Word(characters[start..at].iter().collect()));
            }
            '?' => {
                tokens.push(Token::Parameter);
                at += 1;
            }
            '*' => {
                tokens.push(Token::Star);
                at += 1;
            }
            '=' => {
                tokens.push(Token::Compare(CompareOp::Equal));
                at += 1;
            }
            '!' if characters.get(at + 1) == Some(&'=') => {
                tokens.push(Token::Compare(CompareOp::NotEqual));
                at += 2;
            }
            '<' => {
                let (token, width) = match characters.get(at + 1) {
                    Some('<') => (Token::OpenBag, 2),
                    Some('=') => (Token::Compare(CompareOp::LessOrEqual), 2),
                    Some('>') => (Token::Compare(CompareOp::NotEqual), 2),
                    _ => (Token::Compare(CompareOp::Less), 1),
                };
                tokens.push(token);
                at += width;
            }
            '>' => {
                let (token, width) = match characters.get(at + 1) {
                    Some('>') => (Token::CloseBag, 2),
                    Some('=') => (Token::Compare(CompareOp::GreaterOrEqual), 2),
                    _ => (Token::Compare(CompareOp::Greater), 1),
                };
                tokens.push(token);
                at += width;
            }
            '(' => {
                tokens.push(Token::Open);
                at += 1;
            }
            ')' => {
                tokens.push(Token::Close);
                at += 1;
            }
            '[' => {
                tokens.push(Token::OpenBracket);
                at += 1;
            }
            ']' => {
                tokens.push(Token::CloseBracket);
                at += 1;
            }
            '{' => {
                tokens.push(Token::OpenBrace);
                at += 1;
            }
            '}' => {
                tokens.push(Token::CloseBrace);
                at += 1;
            }
            ',' => {
                tokens.push(Token::Comma);
                at += 1;
            }
            '.' => {
                tokens.push(Token::Dot);
                at += 1;
            }
            ':' => {
                tokens.push(Token::Colon);
                at += 1;
            }
            ';' => {
                tokens.push(Token::Semicolon);
                at += 1;
            }
            '-' => {
                tokens.push(Token::Minus);
                at += 1;
            }
            '+' => {
                tokens.push(Token::Plus);
                at += 1;
            }
            '/' => {
                tokens.push(Token::Slash);
                at += 1;
            }
            // A character the language spells nothing with: the text never became
            // tokens, so the defect is the LEXICAL one, which names no grammar position
            // ([`ParseDefect::Lexeme`]).
            _ => return Err(statement_parse_error(ParseDefect::Lexeme)),
        }
        // Every arm above reads ONE run of text and pushes at most one token for it, so
        // the position of whatever it pushed is the run it read.
        while positions.len() < tokens.len() {
            positions.push(Position {
                line: token_line,
                column: token_column,
                width: at - start,
            });
        }
        // A run the scan has passed may itself hold line breaks — a quoted literal can
        // — so the line the NEXT token sits on is counted off the text that was read.
        for (offset, character) in characters[start..at].iter().enumerate() {
            if *character == '\n' {
                line += 1;
                line_start = start + offset + 1;
            }
        }
    }
    if tokens.is_empty() {
        return Err(statement_parse_error(ParseDefect::NotDataManipulation));
    }
    Ok(Lexemes { tokens, positions })
}
