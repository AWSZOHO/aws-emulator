// SPDX-License-Identifier: CC0-1.0

//! The tokens a Flux source is read as.
//!
//! Flux's lexical grammar: identifiers and keywords, string literals, integer and float
//! literals, DURATION literals (a number followed by its unit, repeated — `1h30m`), TIME
//! literals (RFC 3339), the operators a read uses and the pipe-forward `|>` that joins a
//! pipeline's stages. Comments run from `//` to the end of the line.
//!
//! Only what a READ is written with is tokenised; a character the language uses nowhere in
//! a read is reported as the lexical error it is, so nothing further down has to guess.

use super::FluxFault;
use super::instants;

/// The longest Flux source this endpoint reads.
///
/// An EMULATOR bound rather than an InfluxDB one: a query is read into this process and
/// parsed there, so the text a client may hand it is bounded. It is far longer than any
/// read a client writes by hand or an InfluxDB client library generates.
pub const MAX_SOURCE_BYTES: usize = 64 * 1024;

/// One token of a Flux source.
#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    /// A name: a function, a parameter, a column or one of the keywords below.
    Identifier(String),
    /// A string literal, with its escapes resolved.
    Text(String),
    /// An integer literal.
    Integer(i64),
    /// A float literal.
    Float(f64),
    /// A duration literal, in nanoseconds.
    Duration(i64),
    /// A time literal, in nanoseconds since the Unix epoch.
    Time(i64),
    /// `|>`
    Pipe,
    /// `=>`
    Arrow,
    /// `==`
    Equal,
    /// `!=`
    NotEqual,
    /// `<`
    Less,
    /// `<=`
    LessEqual,
    /// `>`
    Greater,
    /// `>=`
    GreaterEqual,
    /// `,`
    Comma,
    /// `:`
    Colon,
    /// `.`
    Dot,
    /// `(`
    LeftParen,
    /// `)`
    RightParen,
    /// `[`
    LeftBracket,
    /// `]`
    RightBracket,
    /// `-`
    Minus,
}

/// The tokens of `source`, or the lexical error that stopped the read.
pub fn tokens(source: &str) -> Result<Vec<Token>, FluxFault> {
    if source.len() > MAX_SOURCE_BYTES {
        return Err(FluxFault::Invalid(format!(
            "the query is {} bytes long; this endpoint reads at most {MAX_SOURCE_BYTES}",
            source.len()
        )));
    }
    let chars: Vec<char> = source.chars().collect();
    let mut read = Vec::new();
    let mut at = 0_usize;
    while at < chars.len() {
        let current = chars[at];
        let next = chars.get(at + 1).copied();
        match (current, next) {
            (character, _) if character.is_whitespace() => at += 1,
            ('/', Some('/')) => {
                while at < chars.len() && chars[at] != '\n' {
                    at += 1;
                }
            }
            ('"', _) => {
                let (text, after) = text_literal(&chars, at)?;
                read.push(Token::Text(text));
                at = after;
            }
            ('|', Some('>')) => {
                read.push(Token::Pipe);
                at += 2;
            }
            ('=', Some('>')) => {
                read.push(Token::Arrow);
                at += 2;
            }
            ('=', Some('=')) => {
                read.push(Token::Equal);
                at += 2;
            }
            ('!', Some('=')) => {
                read.push(Token::NotEqual);
                at += 2;
            }
            ('<', Some('=')) => {
                read.push(Token::LessEqual);
                at += 2;
            }
            ('>', Some('=')) => {
                read.push(Token::GreaterEqual);
                at += 2;
            }
            ('<', _) => {
                read.push(Token::Less);
                at += 1;
            }
            ('>', _) => {
                read.push(Token::Greater);
                at += 1;
            }
            (',', _) => {
                read.push(Token::Comma);
                at += 1;
            }
            (':', _) => {
                read.push(Token::Colon);
                at += 1;
            }
            ('.', _) => {
                read.push(Token::Dot);
                at += 1;
            }
            ('(', _) => {
                read.push(Token::LeftParen);
                at += 1;
            }
            (')', _) => {
                read.push(Token::RightParen);
                at += 1;
            }
            ('[', _) => {
                read.push(Token::LeftBracket);
                at += 1;
            }
            (']', _) => {
                read.push(Token::RightBracket);
                at += 1;
            }
            ('-', _) => {
                read.push(Token::Minus);
                at += 1;
            }
            (character, _) if character.is_ascii_digit() => {
                let (token, after) = number(&chars, at)?;
                read.push(token);
                at = after;
            }
            (character, _) if character.is_alphabetic() || character == '_' => {
                let start = at;
                while at < chars.len()
                    && (chars[at].is_alphanumeric() || chars[at] == '_')
                {
                    at += 1;
                }
                read.push(Token::Identifier(chars[start..at].iter().collect()));
            }
            (character, _) => {
                return Err(FluxFault::Invalid(format!(
                    "the query carries {character:?}, which this endpoint reads nowhere in a \
                     Flux read"
                )))
            }
        }
    }
    Ok(read)
}

/// The string literal starting at the opening quote `at`, and the index just past its
/// closing quote. The escapes are the language's own (`\"`, `\\`, `\n`, `\r`, `\t`).
fn text_literal(chars: &[char], at: usize) -> Result<(String, usize), FluxFault> {
    let mut text = String::new();
    let mut index = at + 1;
    while index < chars.len() {
        match chars[index] {
            '"' => return Ok((text, index + 1)),
            '\\' => {
                let escaped = chars.get(index + 1).copied().ok_or_else(|| {
                    FluxFault::Invalid("the query ends inside a string literal".to_string())
                })?;
                text.push(match escaped {
                    'n' => '\n',
                    'r' => '\r',
                    't' => '\t',
                    other => other,
                });
                index += 2;
            }
            character => {
                text.push(character);
                index += 1;
            }
        }
    }
    Err(FluxFault::Invalid(
        "the query ends inside a string literal".to_string(),
    ))
}

/// The numeric token starting at `at` — an integer, a float, a duration or a time literal,
/// told apart by what follows the leading digits — and the index just past it.
fn number(chars: &[char], at: usize) -> Result<(Token, usize), FluxFault> {
    let mut index = at;
    while index < chars.len() && chars[index].is_ascii_digit() {
        index += 1;
    }
    // A four-digit run followed by `-` begins an RFC-3339 time literal.
    if index - at == 4 && chars.get(index) == Some(&'-') {
        return time_literal(chars, at);
    }
    // A fraction makes it a float, which no unit may follow.
    if chars.get(index) == Some(&'.')
        && chars.get(index + 1).is_some_and(char::is_ascii_digit)
    {
        index += 1;
        while index < chars.len() && chars[index].is_ascii_digit() {
            index += 1;
        }
        let text: String = chars[at..index].iter().collect();
        let parsed = text.parse::<f64>().map_err(|_| {
            FluxFault::Invalid(format!("{text} is not a number this endpoint reads"))
        })?;
        return Ok((Token::Float(parsed), index));
    }
    // A unit makes it a duration.
    if chars
        .get(index)
        .is_some_and(|character| character.is_alphabetic() || *character == 'µ')
    {
        return duration(chars, at);
    }
    let text: String = chars[at..index].iter().collect();
    let parsed = text.parse::<i64>().map_err(|_| {
        FluxFault::Invalid(format!("{text} is larger than an integer this endpoint reads"))
    })?;
    Ok((Token::Integer(parsed), index))
}

/// The RFC-3339 time literal starting at `at`, and the index just past it.
fn time_literal(chars: &[char], at: usize) -> Result<(Token, usize), FluxFault> {
    let mut index = at;
    while index < chars.len() && is_timestamp_character(chars[index]) {
        index += 1;
    }
    let text: String = chars[at..index].iter().collect();
    let nanos = instants::parsed(&text).ok_or_else(|| {
        FluxFault::Invalid(format!("{text} is not an RFC 3339 timestamp"))
    })?;
    Ok((Token::Time(nanos), index))
}

/// Whether `character` can occur inside an RFC-3339 timestamp.
fn is_timestamp_character(character: char) -> bool {
    character.is_ascii_digit() || matches!(character, '-' | ':' | 'T' | 't' | '.' | '+' | 'Z' | 'z')
}

/// The duration literal starting at `at`, and the index just past it. A literal is one or
/// more number-and-unit pairs (`1h30m`), and its value is their sum in nanoseconds.
fn duration(chars: &[char], at: usize) -> Result<(Token, usize), FluxFault> {
    let mut index = at;
    let mut total: i64 = 0;
    while index < chars.len() && chars[index].is_ascii_digit() {
        let digits_from = index;
        while index < chars.len() && chars[index].is_ascii_digit() {
            index += 1;
        }
        let digits: String = chars[digits_from..index].iter().collect();
        let unit_from = index;
        while index < chars.len()
            && (chars[index].is_alphabetic() || chars[index] == 'µ')
        {
            index += 1;
        }
        let unit: String = chars[unit_from..index].iter().collect();
        if unit.is_empty() {
            return Err(FluxFault::Invalid(format!(
                "the duration {digits} carries no unit"
            )));
        }
        let scale = unit_nanos(&unit)?;
        let magnitude = digits.parse::<i64>().map_err(|_| {
            FluxFault::Invalid(format!("the duration {digits}{unit} is out of range"))
        })?;
        total = total.saturating_add(magnitude.saturating_mul(scale));
    }
    Ok((Token::Duration(total), index))
}

/// How many nanoseconds one `unit` is, for the fixed-length units of the language's
/// duration literals.
///
/// The calendar units (`mo`, `y`) are a duration only against a particular instant, which
/// is arithmetic this endpoint does not do, so a query written with one is told so rather
/// than answered over a span this emulator chose.
fn unit_nanos(unit: &str) -> Result<i64, FluxFault> {
    match unit {
        "ns" => Ok(1),
        "us" | "µs" => Ok(1_000),
        "ms" => Ok(1_000_000),
        "s" => Ok(instants::NANOS_PER_SECOND),
        "m" => Ok(60 * instants::NANOS_PER_SECOND),
        "h" => Ok(3_600 * instants::NANOS_PER_SECOND),
        "d" => Ok(86_400 * instants::NANOS_PER_SECOND),
        "w" => Ok(604_800 * instants::NANOS_PER_SECOND),
        "mo" | "y" => Err(FluxFault::Unsupported(format!(
            "the calendar duration unit {unit} is not evaluated by this endpoint; the \
             fixed-length units ns, us, ms, s, m, h, d and w are"
        ))),
        other => Err(FluxFault::Invalid(format!(
            "{other} is not a duration unit"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: each lexical form of the language is read as the one token it is.
    #[test]
    fn every_lexical_form_is_read_as_its_token() {
        for (case, source, expected) in [
            (
                "a pipeline's punctuation",
                "from(bucket:\"b\") |> range()",
                vec![
                    Token::Identifier("from".to_string()),
                    Token::LeftParen,
                    Token::Identifier("bucket".to_string()),
                    Token::Colon,
                    Token::Text("b".to_string()),
                    Token::RightParen,
                    Token::Pipe,
                    Token::Identifier("range".to_string()),
                    Token::LeftParen,
                    Token::RightParen,
                ],
            ),
            (
                "a predicate's operators",
                "(r) => r._value >= 1 and r.host != \"a\"",
                vec![
                    Token::LeftParen,
                    Token::Identifier("r".to_string()),
                    Token::RightParen,
                    Token::Arrow,
                    Token::Identifier("r".to_string()),
                    Token::Dot,
                    Token::Identifier("_value".to_string()),
                    Token::GreaterEqual,
                    Token::Integer(1),
                    Token::Identifier("and".to_string()),
                    Token::Identifier("r".to_string()),
                    Token::Dot,
                    Token::Identifier("host".to_string()),
                    Token::NotEqual,
                    Token::Text("a".to_string()),
                ],
            ),
            (
                "a negative duration",
                "-5m",
                vec![Token::Minus, Token::Duration(300_000_000_000)],
            ),
            (
                "a compound duration",
                "1h30m",
                vec![Token::Duration(5_400_000_000_000)],
            ),
            (
                "a time literal",
                "2026-01-01T00:00:00Z",
                vec![Token::Time(1_767_225_600_000_000_000)],
            ),
            ("a float", "1.5", vec![Token::Float(1.5)]),
            (
                "a string with escapes",
                "\"a\\\"b\"",
                vec![Token::Text("a\"b".to_string())],
            ),
            (
                "a comment to the end of the line",
                "from // the bucket\n(",
                vec![Token::Identifier("from".to_string()), Token::LeftParen],
            ),
            (
                "an indexed column",
                "r[\"host\"]",
                vec![
                    Token::Identifier("r".to_string()),
                    Token::LeftBracket,
                    Token::Text("host".to_string()),
                    Token::RightBracket,
                ],
            ),
        ] {
            let read = tokens(source).unwrap_or_else(|fault| {
                panic!("case {case:?}: {source:?} must tokenise, got {fault:?}")
            });
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: text the language's lexical grammar does not admit is reported as the error it
    /// is, and a calendar duration is reported as a unit this endpoint does not evaluate.
    #[test]
    fn text_the_grammar_does_not_admit_is_reported() {
        for (case, source, unsupported) in [
            ("an unclosed string", "\"abc", false),
            ("a character no read uses", "from@bucket", false),
            ("a unit that is not one", "5fortnights", false),
            ("a timestamp that is not one", "2026-99-99T00:00:00Z", false),
            ("a calendar month", "1mo", true),
            ("a calendar year", "1y", true),
        ] {
            let fault = tokens(source).expect_err(&format!(
                "case {case:?}: {source:?} must not tokenise"
            ));
            assert_eq!(
                fault.is_unsupported(),
                unsupported,
                "case {case:?}: expected unsupported={unsupported}, got {fault:?}"
            );
        }
    }

    /// RULE: a source longer than this endpoint reads is refused before it is read at all.
    #[test]
    fn a_source_past_the_bound_is_refused() {
        let source = "a".repeat(MAX_SOURCE_BYTES + 1);
        let fault = tokens(&source).expect_err("a source past the bound must be refused");
        assert!(
            !fault.is_unsupported() && fault.message().contains(&MAX_SOURCE_BYTES.to_string()),
            "case \"past the bound\": the refusal must name the bound, got {fault:?}"
        );
    }
}
