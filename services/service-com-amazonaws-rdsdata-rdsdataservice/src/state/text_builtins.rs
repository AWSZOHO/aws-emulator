// SPDX-License-Identifier: CC0-1.0

//! The STRING and DIGEST built-ins of the engine a DB cluster RUNS, defined on the engine
//! behind this data plane.
//!
//! The same rule as the built-ins beside them ([`super::dialect_builtins`]): `ExecuteStatement`
//! "runs a SQL statement against a database" of the cluster the call addresses, so a function
//! that cluster's engine documents as a built-in is a function the statement may call, and the
//! engine behind this data plane — which is neither of those products — has only its own
//! library. This module gives it the STRING and DIGEST ones that library is missing, and
//! nothing else: every value below is computed by the engine from the arguments the statement
//! passed, and nothing from the statement's text.
//!
//! A function belongs to a DIALECT. Most of the ones here are documented by BOTH engines this
//! API serves (`left`, `right`, `md5`, `lpad`, `rpad`, `reverse`, `ascii`), while `btrim`,
//! `split_part`, `strpos`, `initcap`, `chr` and `to_hex` are PostgreSQL's alone and `locate`
//! and `space` are the MySQL family's alone. A call of the OTHER family's function is refused
//! as the engine refuses an undefined function, and the caller is told it in the words of the
//! engine the cluster runs ([`super::Database::in_the_engines_words`]).
//!
//! Sources: the PostgreSQL documentation's "String Functions and Operators" chapter (`left`,
//! `right`, `lpad`, `rpad`, `reverse`, `ascii`, `btrim`, `split_part`, `strpos`, `initcap`,
//! `chr`, `to_hex`) and its "Binary String Functions" entry for `md5` ("MD5 hash of the
//! argument, with the result written in hexadecimal"), beside the MySQL Reference Manual's
//! "String Functions and Operators" (`LEFT`, `RIGHT`, `LPAD`, `RPAD`, `REVERSE`, `ASCII`,
//! `LOCATE`, `SPACE`) and `MD5` ("calculates an MD5 128-bit checksum … as a string of 32
//! hexadecimal digits").

use ::rusqlite::functions::{Context, FunctionFlags};
use ::rusqlite::types::{Value, ValueRef};
use ::rusqlite::Connection;
use ::service_common::sql_dialect_time::{SqlEngineFamily, UNDEFINED_FUNCTION_PREFIX};

use super::{EngineFamily, ENGINE_VALUE_TOO_BIG, MAX_VALUE_BYTES};

/// One built-in: the name a client calls, how many arguments that call carries, which family
/// documents it (`None` for one BOTH families document) and the value it computes.
struct Builtin {
    name: &'static str,
    arguments: i32,
    family: Option<SqlEngineFamily>,
    compute: fn(&Context<'_>, SqlEngineFamily) -> ::rusqlite::Result<Value>,
}

/// Every string and digest built-in this module defines, with the arities each engine's own
/// reference gives it: a function both families document under one arity is defined once for
/// both, and an arity only one of them has is that family's.
const TEXT_BUILTINS: &[Builtin] = &[
    Builtin {
        name: "left",
        arguments: 2,
        family: None,
        compute: left,
    },
    Builtin {
        name: "right",
        arguments: 2,
        family: None,
        compute: right,
    },
    Builtin {
        name: "md5",
        arguments: 1,
        family: None,
        compute: md5_hex,
    },
    Builtin {
        name: "reverse",
        arguments: 1,
        family: None,
        compute: reverse,
    },
    Builtin {
        name: "ascii",
        arguments: 1,
        family: None,
        compute: ascii,
    },
    // `LPAD`/`RPAD` take the fill string in both families; the two-argument form, whose fill
    // is a space, is PostgreSQL's alone.
    Builtin {
        name: "lpad",
        arguments: 3,
        family: None,
        compute: lpad,
    },
    Builtin {
        name: "rpad",
        arguments: 3,
        family: None,
        compute: rpad,
    },
    Builtin {
        name: "lpad",
        arguments: 2,
        family: Some(SqlEngineFamily::PostgreSql),
        compute: lpad,
    },
    Builtin {
        name: "rpad",
        arguments: 2,
        family: Some(SqlEngineFamily::PostgreSql),
        compute: rpad,
    },
    Builtin {
        name: "btrim",
        arguments: 1,
        family: Some(SqlEngineFamily::PostgreSql),
        compute: btrim,
    },
    Builtin {
        name: "btrim",
        arguments: 2,
        family: Some(SqlEngineFamily::PostgreSql),
        compute: btrim,
    },
    Builtin {
        name: "split_part",
        arguments: 3,
        family: Some(SqlEngineFamily::PostgreSql),
        compute: split_part,
    },
    Builtin {
        name: "strpos",
        arguments: 2,
        family: Some(SqlEngineFamily::PostgreSql),
        compute: strpos,
    },
    Builtin {
        name: "initcap",
        arguments: 1,
        family: Some(SqlEngineFamily::PostgreSql),
        compute: initcap,
    },
    Builtin {
        name: "chr",
        arguments: 1,
        family: Some(SqlEngineFamily::PostgreSql),
        compute: chr,
    },
    Builtin {
        name: "to_hex",
        arguments: 1,
        family: Some(SqlEngineFamily::PostgreSql),
        compute: to_hex,
    },
    Builtin {
        name: "locate",
        arguments: 2,
        family: Some(SqlEngineFamily::MySql),
        compute: locate,
    },
    Builtin {
        name: "locate",
        arguments: 3,
        family: Some(SqlEngineFamily::MySql),
        compute: locate,
    },
    Builtin {
        name: "space",
        arguments: 1,
        family: Some(SqlEngineFamily::MySql),
        compute: space,
    },
];

/// Whether `function` is one of the built-ins this module defines, whichever family documents
/// it — which is what admits it through the data plane's own function allow-list
/// ([`super::confine_to_data_plane`]), a call the family does not document being refused by
/// the definition itself rather than by that list.
#[must_use]
pub(super) fn is_text_builtin(function: &str) -> bool {
    TEXT_BUILTINS
        .iter()
        .any(|builtin| builtin.name.eq_ignore_ascii_case(function))
}

/// Define every string and digest built-in of the engine `engine` on `conn`.
///
/// Called where a database's connection is opened and again when the control plane answers
/// which engine the cluster runs ([`super::Database::runs_engine`]), through the one entry
/// point every family's built-ins are defined from
/// ([`super::dialect_builtins::register_engine_builtins`]).
pub(super) fn register_text_builtins(
    conn: &Connection,
    engine: EngineFamily,
) -> ::rusqlite::Result<()> {
    let dialect = engine.dialect();
    for builtin in TEXT_BUILTINS {
        let name = builtin.name;
        let documented_by = builtin.family;
        let compute = builtin.compute;
        conn.create_scalar_function(
            name,
            builtin.arguments,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            move |context| {
                if documented_by.is_some_and(|family| family != dialect) {
                    return Err(::rusqlite::Error::UserFunctionError(
                        format!("{UNDEFINED_FUNCTION_PREFIX}{name}").into(),
                    ));
                }
                compute(context, dialect)
            },
        )?;
    }
    Ok(())
}

/// The TEXT one argument carries, and `None` for a NULL — which makes the value of every
/// function here NULL, as it does for every function of the database's own library.
fn text_of(value: ValueRef<'_>) -> Option<String> {
    match value {
        ValueRef::Null => None,
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => {
            Some(String::from_utf8_lossy(bytes).into_owned())
        }
        ValueRef::Integer(number) => Some(number.to_string()),
        ValueRef::Real(number) => Some(number.to_string()),
    }
}

/// The whole number one argument carries, as the engine's own cast reads it: zero for a value
/// that names no number.
fn number_of(value: ValueRef<'_>) -> i64 {
    match value {
        ValueRef::Integer(number) => number,
        ValueRef::Real(number) => number as i64,
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => String::from_utf8_lossy(bytes)
            .trim()
            .parse()
            .unwrap_or_default(),
        ValueRef::Null => 0,
    }
}

/// Refuse a value longer than the engine holds, BEFORE it is built: the refusal carries the
/// engine's own sentence for an over-long value ([`ENGINE_VALUE_TOO_BIG`]) rather than a
/// sentence about the function that would have built it.
fn within_the_value_limit(bytes: usize) -> ::rusqlite::Result<()> {
    if bytes > MAX_VALUE_BYTES as usize {
        return Err(::rusqlite::Error::UserFunctionError(
            ENGINE_VALUE_TOO_BIG.into(),
        ));
    }
    Ok(())
}

/// `left(string, n)`: the first `n` characters of the string.
///
/// A NEGATIVE count differs between the families, so each gets its own: PostgreSQL "returns
/// all but last |n| characters", while MySQL's `LEFT` has no such reading and answers the
/// empty string for a length below zero.
fn left(context: &Context<'_>, family: SqlEngineFamily) -> ::rusqlite::Result<Value> {
    let Some(text) = text_of(context.get_raw(0)) else {
        return Ok(Value::Null);
    };
    let count = number_of(context.get_raw(1));
    let characters = text.chars().count() as i64;
    let taken = kept_count(count, characters, family);
    Ok(Value::Text(
        text.chars().take(taken).collect::<String>(),
    ))
}

/// `right(string, n)`: the last `n` characters of the string, with the same reading of a
/// negative count as [`left`] — PostgreSQL's "all but first |n| characters".
fn right(context: &Context<'_>, family: SqlEngineFamily) -> ::rusqlite::Result<Value> {
    let Some(text) = text_of(context.get_raw(0)) else {
        return Ok(Value::Null);
    };
    let count = number_of(context.get_raw(1));
    let characters = text.chars().count() as i64;
    let taken = kept_count(count, characters, family);
    Ok(Value::Text(
        text.chars()
            .skip(characters as usize - taken)
            .collect::<String>(),
    ))
}

/// How many characters of a string of `characters` characters a count of `count` keeps, for
/// the two readings of a negative count.
fn kept_count(count: i64, characters: i64, family: SqlEngineFamily) -> usize {
    let kept = match (count < 0, family) {
        (false, _) => count.min(characters),
        (true, SqlEngineFamily::PostgreSql) => (characters + count).max(0),
        (true, SqlEngineFamily::MySql) => 0,
    };
    usize::try_from(kept).unwrap_or_default()
}

/// `md5(string)`: the MD5 digest of the value's own bytes, written in hexadecimal — the
/// 32-digit string both families document.
fn md5_hex(context: &Context<'_>, _family: SqlEngineFamily) -> ::rusqlite::Result<Value> {
    use ::md5::Digest as _;
    let digested = match context.get_raw(0) {
        ValueRef::Null => return Ok(Value::Null),
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => bytes.to_vec(),
        ValueRef::Integer(number) => number.to_string().into_bytes(),
        ValueRef::Real(number) => number.to_string().into_bytes(),
    };
    Ok(Value::Text(::hex::encode(::md5::Md5::digest(digested))))
}

/// `reverse(string)`: the string with its characters in the opposite order.
fn reverse(context: &Context<'_>, _family: SqlEngineFamily) -> ::rusqlite::Result<Value> {
    let Some(text) = text_of(context.get_raw(0)) else {
        return Ok(Value::Null);
    };
    Ok(Value::Text(text.chars().rev().collect()))
}

/// `ascii(string)`: the code of the string's first character, and zero for an empty string.
fn ascii(context: &Context<'_>, _family: SqlEngineFamily) -> ::rusqlite::Result<Value> {
    let Some(text) = text_of(context.get_raw(0)) else {
        return Ok(Value::Null);
    };
    Ok(Value::Integer(
        text.chars().next().map_or(0, |first| i64::from(first as u32)),
    ))
}

/// `lpad(string, length [, fill])`: the string extended to `length` characters by prepending
/// `fill` (a space where the call names none), or truncated on the right where it is already
/// longer.
fn lpad(context: &Context<'_>, _family: SqlEngineFamily) -> ::rusqlite::Result<Value> {
    padded(context, Side::Left)
}

/// `rpad(string, length [, fill])`: the same, appending the fill instead.
fn rpad(context: &Context<'_>, _family: SqlEngineFamily) -> ::rusqlite::Result<Value> {
    padded(context, Side::Right)
}

/// Which end of a string a pad is added at.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Left,
    Right,
}

/// The padded value both pads compute, bounded BEFORE it is built: a length naming a value
/// the engine could not hold is refused rather than allocated.
fn padded(context: &Context<'_>, side: Side) -> ::rusqlite::Result<Value> {
    let Some(text) = text_of(context.get_raw(0)) else {
        return Ok(Value::Null);
    };
    let length = number_of(context.get_raw(1)).max(0);
    let fill = match context.len() > 2 {
        true => match text_of(context.get_raw(2)) {
            Some(fill) => fill,
            None => return Ok(Value::Null),
        },
        false => " ".to_string(),
    };
    let length = usize::try_from(length).unwrap_or_default();
    within_the_value_limit(length)?;
    let characters: Vec<char> = text.chars().collect();
    if characters.len() >= length {
        // "If the string is already longer than length then it is truncated (on the right)."
        return Ok(Value::Text(characters[..length].iter().collect()));
    }
    // A fill with no characters at all cannot extend anything, so the string is answered as
    // it is rather than padded without end.
    let fill: Vec<char> = fill.chars().collect();
    if fill.is_empty() {
        return Ok(Value::Text(text));
    }
    // The BYTES the padded value would occupy, measured before it is built: the characters
    // the pad adds, each at most as wide as the widest character of the fill.
    let widest = fill
        .iter()
        .map(|character| character.len_utf8())
        .max()
        .unwrap_or(1);
    within_the_value_limit(
        text.len()
            .saturating_add((length - characters.len()).saturating_mul(widest)),
    )?;
    let pad: String = fill
        .iter()
        .cycle()
        .take(length - characters.len())
        .collect();
    Ok(Value::Text(match side {
        Side::Left => format!("{pad}{text}"),
        Side::Right => format!("{text}{pad}"),
    }))
}

/// `btrim(string [, characters])`: the string with every leading and trailing character that
/// is one of `characters` (whitespace where the call names none) removed.
fn btrim(context: &Context<'_>, _family: SqlEngineFamily) -> ::rusqlite::Result<Value> {
    let Some(text) = text_of(context.get_raw(0)) else {
        return Ok(Value::Null);
    };
    if context.len() < 2 {
        return Ok(Value::Text(text.trim().to_string()));
    }
    let Some(characters) = text_of(context.get_raw(1)) else {
        return Ok(Value::Null);
    };
    let trimmed: &str = text.trim_matches(|character| characters.contains(character));
    Ok(Value::Text(trimmed.to_string()))
}

/// `split_part(string, delimiter, n)`: the `n`th field of the string, counting from one at
/// the start and from minus one at the end, and the empty string where it has no such field.
fn split_part(context: &Context<'_>, _family: SqlEngineFamily) -> ::rusqlite::Result<Value> {
    let (Some(text), Some(delimiter)) = (
        text_of(context.get_raw(0)),
        text_of(context.get_raw(1)),
    ) else {
        return Ok(Value::Null);
    };
    let field = number_of(context.get_raw(2));
    if delimiter.is_empty() {
        // A delimiter of no characters splits nothing: the whole string is its first field.
        return Ok(Value::Text(match field.abs() {
            1 => text,
            _ => String::new(),
        }));
    }
    let fields: Vec<&str> = text.split(delimiter.as_str()).collect();
    let index = match field {
        0 => return Ok(Value::Text(String::new())),
        positive if positive > 0 => positive - 1,
        negative => i64::try_from(fields.len()).unwrap_or(i64::MAX) + negative,
    };
    let selected = usize::try_from(index)
        .ok()
        .and_then(|index| fields.get(index))
        .copied()
        .unwrap_or_default();
    Ok(Value::Text(selected.to_string()))
}

/// `strpos(string, substring)`: the 1-based character position the substring starts at, and
/// zero where the string does not hold it.
fn strpos(context: &Context<'_>, _family: SqlEngineFamily) -> ::rusqlite::Result<Value> {
    let (Some(text), Some(wanted)) = (
        text_of(context.get_raw(0)),
        text_of(context.get_raw(1)),
    ) else {
        return Ok(Value::Null);
    };
    Ok(Value::Integer(character_position(&text, &wanted, 1)))
}

/// `locate(substring, string [, position])`: the same answer as [`strpos`] with its arguments
/// the other way round, searching from `position` where the call names one — the MySQL
/// family's spelling of that question.
fn locate(context: &Context<'_>, _family: SqlEngineFamily) -> ::rusqlite::Result<Value> {
    let (Some(wanted), Some(text)) = (
        text_of(context.get_raw(0)),
        text_of(context.get_raw(1)),
    ) else {
        return Ok(Value::Null);
    };
    let from = match context.len() > 2 {
        true => number_of(context.get_raw(2)),
        false => 1,
    };
    if from < 1 {
        // "Returns 0 if substr is not in str" — and a position before the string's first
        // character selects no part of it to search.
        return Ok(Value::Integer(0));
    }
    Ok(Value::Integer(character_position(&text, &wanted, from)))
}

/// The 1-based character position `wanted` starts at in `text`, searching from the 1-based
/// character `from`, and zero where it is not there.
fn character_position(text: &str, wanted: &str, from: i64) -> i64 {
    let skipped = usize::try_from(from - 1).unwrap_or_default();
    let searched: String = text.chars().skip(skipped).collect();
    let Some(byte_offset) = searched.find(wanted) else {
        return 0;
    };
    let characters_before = searched[..byte_offset].chars().count();
    i64::try_from(skipped + characters_before + 1).unwrap_or(i64::MAX)
}

/// `initcap(string)`: every word's first letter in upper case and the rest in lower, where a
/// word is a run of alphanumeric characters.
fn initcap(context: &Context<'_>, _family: SqlEngineFamily) -> ::rusqlite::Result<Value> {
    let Some(text) = text_of(context.get_raw(0)) else {
        return Ok(Value::Null);
    };
    let mut capitalised = String::with_capacity(text.len());
    let mut opening = true;
    for character in text.chars() {
        if character.is_alphanumeric() {
            match opening {
                true => capitalised.extend(character.to_uppercase()),
                false => capitalised.extend(character.to_lowercase()),
            }
            opening = false;
        } else {
            capitalised.push(character);
            opening = true;
        }
    }
    Ok(Value::Text(capitalised))
}

/// `chr(n)`: the character the code point `n` names, and NULL for a number that names none.
fn chr(context: &Context<'_>, _family: SqlEngineFamily) -> ::rusqlite::Result<Value> {
    if matches!(context.get_raw(0), ValueRef::Null) {
        return Ok(Value::Null);
    }
    let code = number_of(context.get_raw(0));
    let named = u32::try_from(code).ok().and_then(char::from_u32);
    Ok(match named {
        Some(character) => Value::Text(character.to_string()),
        None => Value::Null,
    })
}

/// `to_hex(n)`: the number written in hexadecimal, as PostgreSQL writes it — lower case, and
/// a negative number as the two's-complement digits of its own width.
fn to_hex(context: &Context<'_>, _family: SqlEngineFamily) -> ::rusqlite::Result<Value> {
    if matches!(context.get_raw(0), ValueRef::Null) {
        return Ok(Value::Null);
    }
    let number = number_of(context.get_raw(0));
    Ok(Value::Text(match i32::try_from(number) {
        Ok(narrow) => format!("{:x}", narrow as u32),
        Err(_) => format!("{:x}", number as u64),
    }))
}

/// `space(n)`: a string of `n` spaces, bounded before it is built like every other value this
/// module computes.
fn space(context: &Context<'_>, _family: SqlEngineFamily) -> ::rusqlite::Result<Value> {
    if matches!(context.get_raw(0), ValueRef::Null) {
        return Ok(Value::Null);
    }
    let count = usize::try_from(number_of(context.get_raw(0)).max(0)).unwrap_or_default();
    within_the_value_limit(count)?;
    Ok(Value::Text(" ".repeat(count)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One row of the table below: the case, the engine the cluster runs, the call, and the
    /// value it must answer — `None` for a call that must be refused as a function the engine
    /// does not have.
    type Row = (
        &'static str,
        EngineFamily,
        &'static str,
        Option<&'static str>,
    );

    /// RULE: a statement may call the string and digest built-ins of the engine the cluster
    /// RUNS, which compute their values from the arguments the statement passed, and a call of
    /// the OTHER family's built-in is refused as the engine refuses a function it does not
    /// have.
    ///
    /// The rows span both families, both kinds of built-in (the ones both families document
    /// and the ones only one of them does), the arities each engine's reference gives them,
    /// and the readings the two families differ on.
    #[test]
    fn a_statement_calls_the_text_builtins_of_the_engine_the_cluster_runs() {
        let rows: &[Row] = &[
            (
                "the first characters of a value",
                EngineFamily::PostgreSql,
                "SELECT left('abcdef', 3)",
                Some("abc"),
            ),
            (
                "a count past the value's own length",
                EngineFamily::PostgreSql,
                "SELECT left('abc', 9)",
                Some("abc"),
            ),
            (
                "PostgreSQL's reading of a negative count",
                EngineFamily::PostgreSql,
                "SELECT left('abcdef', -2)",
                Some("abcd"),
            ),
            (
                "the MySQL family's reading of a negative count",
                EngineFamily::MySql,
                "SELECT left('abcdef', -2)",
                Some(""),
            ),
            (
                "the last characters of a value",
                EngineFamily::PostgreSql,
                "SELECT right('abcdef', 2)",
                Some("ef"),
            ),
            (
                "PostgreSQL's reading of a negative count from the right",
                EngineFamily::PostgreSql,
                "SELECT right('abcdef', -2)",
                Some("cdef"),
            ),
            (
                "the digest of a value, in hexadecimal",
                EngineFamily::PostgreSql,
                "SELECT md5('abc')",
                Some("900150983cd24fb0d6963f7d28e17f72"),
            ),
            (
                "the digest of the empty value",
                EngineFamily::MySql,
                "SELECT md5('')",
                Some("d41d8cd98f00b204e9800998ecf8427e"),
            ),
            (
                "a value reversed",
                EngineFamily::MySql,
                "SELECT reverse('abc')",
                Some("cba"),
            ),
            (
                "the code of a value's first character",
                EngineFamily::PostgreSql,
                "SELECT CAST(ascii('Abc') AS TEXT)",
                Some("65"),
            ),
            (
                "a value padded on the left to a width",
                EngineFamily::PostgreSql,
                "SELECT lpad('7', 3, '0')",
                Some("007"),
            ),
            (
                "a value padded on the left with the default fill",
                EngineFamily::PostgreSql,
                "SELECT lpad('7', 3)",
                Some("  7"),
            ),
            (
                "a value longer than the width it is padded to",
                EngineFamily::PostgreSql,
                "SELECT lpad('abcdef', 3, '0')",
                Some("abc"),
            ),
            (
                "a value padded on the right",
                EngineFamily::MySql,
                "SELECT rpad('7', 4, 'xy')",
                Some("7xyx"),
            ),
            (
                "the two-argument pad on a MySQL cluster",
                EngineFamily::MySql,
                "SELECT lpad('7', 3)",
                None,
            ),
            (
                "a value trimmed at both ends",
                EngineFamily::PostgreSql,
                "SELECT btrim('xxhixx', 'x')",
                Some("hi"),
            ),
            (
                "a value trimmed of whitespace",
                EngineFamily::PostgreSql,
                "SELECT btrim('  hi  ')",
                Some("hi"),
            ),
            (
                "a field of a delimited value",
                EngineFamily::PostgreSql,
                "SELECT split_part('a,b,c', ',', 2)",
                Some("b"),
            ),
            (
                "a field counted from the end",
                EngineFamily::PostgreSql,
                "SELECT split_part('a,b,c', ',', -1)",
                Some("c"),
            ),
            (
                "a field the value does not have",
                EngineFamily::PostgreSql,
                "SELECT split_part('a,b,c', ',', 9)",
                Some(""),
            ),
            (
                "where a substring starts",
                EngineFamily::PostgreSql,
                "SELECT CAST(strpos('high', 'ig') AS TEXT)",
                Some("2"),
            ),
            (
                "a substring the value does not hold",
                EngineFamily::PostgreSql,
                "SELECT CAST(strpos('high', 'zz') AS TEXT)",
                Some("0"),
            ),
            (
                "the MySQL family's spelling of that question",
                EngineFamily::MySql,
                "SELECT CAST(locate('ig', 'high') AS TEXT)",
                Some("2"),
            ),
            (
                "the same, searching from a later character",
                EngineFamily::MySql,
                "SELECT CAST(locate('a', 'banana', 4) AS TEXT)",
                Some("4"),
            ),
            (
                "PostgreSQL's spelling on a MySQL cluster",
                EngineFamily::MySql,
                "SELECT strpos('high', 'ig')",
                None,
            ),
            (
                "the MySQL family's spelling on a PostgreSQL cluster",
                EngineFamily::PostgreSql,
                "SELECT locate('ig', 'high')",
                None,
            ),
            (
                "a value's words capitalised",
                EngineFamily::PostgreSql,
                "SELECT initcap('hi THERE world')",
                Some("Hi There World"),
            ),
            (
                "the character a code point names",
                EngineFamily::PostgreSql,
                "SELECT chr(65)",
                Some("A"),
            ),
            (
                "a number in hexadecimal",
                EngineFamily::PostgreSql,
                "SELECT to_hex(255)",
                Some("ff"),
            ),
            (
                "a run of spaces",
                EngineFamily::MySql,
                "SELECT CAST(length(space(5)) AS TEXT)",
                Some("5"),
            ),
            (
                "the MySQL family's run of spaces on a PostgreSQL cluster",
                EngineFamily::PostgreSql,
                "SELECT space(5)",
                None,
            ),
            (
                "a NULL argument makes the value NULL",
                EngineFamily::PostgreSql,
                "SELECT coalesce(left(NULL, 2), 'null')",
                Some("null"),
            ),
            (
                "a multibyte value is counted in characters",
                EngineFamily::PostgreSql,
                "SELECT left('äöüß', 2)",
                Some("äö"),
            ),
        ];
        for (case, engine, sql, expected) in rows {
            let conn = Connection::open_in_memory().expect("the engine opens");
            register_text_builtins(&conn, *engine).expect("the built-ins define");
            let answered: ::rusqlite::Result<Option<String>> =
                conn.query_row(sql, [], |row| row.get(0));
            match expected {
                Some(value) => assert_eq!(
                    answered.as_ref().ok().cloned().flatten().as_deref(),
                    Some(*value),
                    "case {case:?}: expected {value:?} from {sql:?}, got {answered:?}"
                ),
                None => {
                    let error = answered
                        .as_ref()
                        .err()
                        .map(ToString::to_string)
                        .unwrap_or_default();
                    assert!(
                        error.contains(UNDEFINED_FUNCTION_PREFIX),
                        "case {case:?}: expected the engine's undefined-function sentence from \
                         {sql:?}, got {answered:?}"
                    );
                }
            }
        }
    }

    /// RULE: a built-in that BUILDS a value is bounded by the engine's own value limit,
    /// measured before the value is built, so a length naming a value no column could hold is
    /// refused rather than allocated.
    ///
    /// The rows are the two built-ins whose result's size is the call's to choose.
    #[test]
    fn a_built_value_is_bounded_by_the_engines_value_limit() {
        let rows = [
            (
                "a pad as wide as the value limit allows",
                EngineFamily::PostgreSql,
                format!("SELECT lpad('a', {}, 'x')", MAX_VALUE_BYTES as i64 + 1),
            ),
            (
                "a run of spaces past the value limit",
                EngineFamily::MySql,
                format!("SELECT space({})", MAX_VALUE_BYTES as i64 + 1),
            ),
        ];
        for (case, engine, sql) in rows {
            let conn = Connection::open_in_memory().expect("the engine opens");
            register_text_builtins(&conn, engine).expect("the built-ins define");
            let answered: ::rusqlite::Result<Option<String>> =
                conn.query_row(&sql, [], |row| row.get(0));
            let error = answered
                .as_ref()
                .err()
                .map(ToString::to_string)
                .unwrap_or_default();
            assert!(
                error.contains(ENGINE_VALUE_TOO_BIG),
                "case {case:?}: expected the engine's over-long-value sentence from {sql:?}, \
                 got {answered:?}"
            );
        }
    }
}
