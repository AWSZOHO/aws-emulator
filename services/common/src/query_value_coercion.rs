// SPDX-License-Identifier: CC0-1.0

//! Whether a value bound to the QUERY STRING can become the modelled type of the member it
//! is bound to, and the sentence a service states when it cannot.
//!
//! The refusal this answers is NOT a constraint refusal: a value that cannot be CONVERTED —
//! `MaxResults=ten` where the member targets an integer, `includeValues=maybe` where it
//! targets a boolean — never becomes a value at all, so no rule the model declares was ever
//! judged. It fails in the protocol/deserialization layer, ahead of the operation, and the
//! services recorded answering it word it as a request-SERIALIZATION fault carrying
//! [`unconvertible_message`]'s sentence, where the framework renders every
//! `ProtocolError::Serde` in its own `ValidationException` envelope with a lowercase
//! `message` (`vendor/smithy-server-runtime/src/pre_dispatch.rs`).
//!
//! What a service still chooses, because its recordings decide it: the error CODE, the body
//! member the sentence is carried in, and the framing of the response. What is NOT a
//! service's to choose, and therefore lives here:
//!
//! * WHICH values convert ([`converts`]), which has to agree with the framework's own
//!   query-value reader (`vendor/smithy-schema-server/src/http_binding.rs`'s
//!   `StringValueDeserializer`: `"true"` / `"false"` for a boolean, `str::parse` at the
//!   modelled width for a number) — a service that refuses a value that reader accepts
//!   refuses a request AWS serves;
//! * WHICH members such a refusal can be about ([`coercible_query_members`]), read off the
//!   operation's own input schema rather than listed per service, so the MODEL decides;
//! * the SENTENCE ([`unconvertible_message`]) and the type NAMES in it
//!   ([`converted_type_name`]).
//!
//! [`unconvertible_query_value`] is the whole reading for one request: the first query value
//! the framework's reader would have failed to convert, stated as that sentence.
//!
//! THE HOME for this reading, under the same rule as [`crate::validation::unanchored`]:
//! `services/service-com-amazonaws-apigateway-backplanecontrolservice/src/service/query_coercion.rs`
//! carries its own inlined copy, written before this module existed, and
//! `services/service-com-amazonaws-lambda-awsgirapiservice/src/service/uri_value_coercion.rs`
//! a partial one for values bound to the URI PATH; both are to be MIGRATED onto this entry
//! point rather than copied again. Each migration is that service's own change, because each
//! has to be re-checked against its own recordings: they do not agree on the error code or on
//! the body member the sentence is carried in.

use ::aws_smithy_runtime_api::http::Request as RtRequest;
use ::aws_smithy_schema::{Schema, ShapeType};

/// The sentence a failed conversion states, for the first query value of `req` that cannot
/// become the modelled type of its member — or `None` when every value the request carries
/// converts (the overwhelmingly common case) and when it carries no query string at all.
///
/// `input_schema` is the operation's own input shape, which is why no caller needs a list of
/// its service's operations: a wrapper generic over the operation it serves already holds
/// `Op::INPUT_SCHEMA`.
///
/// The query string is parsed ONCE, with the framework's own reader
/// (`aws_smithy_schema_server::parse_form_urlencoded`, the same decoding as the HTTP-binding
/// reader's), and the members are then walked in the input schema's own order — the order
/// that reader walks them in — so the member reported is the one it would have failed on
/// first, and only the FIRST value bound to a name is read, as it reads it.
#[must_use]
pub fn unconvertible_query_value(input_schema: &'static Schema, req: &RtRequest) -> Option<String> {
    let (_, query) = req.uri().split_once('?')?;
    let bound = ::aws_smithy_schema_server::parse_form_urlencoded(query.as_bytes());
    for (name, target) in coercible_query_members(input_schema) {
        let Some(value) = first_value(&bound, name) else {
            continue;
        };
        if !converts(value, target) {
            return Some(unconvertible_message(value, target));
        }
    }
    None
}

/// The `@httpQuery` name and modelled target type of each member of `schema` whose query
/// value is CONVERTED into a scalar — the members a coercion refusal can be about. Read off
/// the schema, so the model decides which they are.
pub fn coercible_query_members(
    schema: &'static Schema,
) -> impl Iterator<Item = (&'static str, ShapeType)> {
    schema
        .members()
        .iter()
        .filter(|member| converted_type_name(member.shape_type()).is_some())
        .filter_map(|member| {
            member
                .http_query()
                .map(|query| (query.value(), member.shape_type()))
        })
}

/// The FIRST value bound to `name` among a request's decoded query pairs; `None` when the
/// request binds `name` no value at all, which leaves the member ABSENT rather than
/// unconvertible — a different refusal, the model's own `@required` one.
///
/// First, not last: the framework's reader keeps the first value bound to a name for a
/// non-list member, so a later duplicate is never converted and must not be refused.
fn first_value<'a>(bound: &'a [(String, String)], name: &str) -> Option<&'a str> {
    bound
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// Whether `value` converts to `target`, by the same rule the framework's query-value reader
/// applies: exactly `true` or `false` for a boolean, and `str::parse` at the modelled width
/// for a number. A type no sentence here names converts vacuously — it is not this reading's
/// refusal to make.
#[must_use]
pub fn converts(value: &str, target: ShapeType) -> bool {
    match target {
        ShapeType::Boolean => matches!(value, "true" | "false"),
        ShapeType::Byte => value.parse::<i8>().is_ok(),
        ShapeType::Short => value.parse::<i16>().is_ok(),
        ShapeType::Integer => value.parse::<i32>().is_ok(),
        ShapeType::Long => value.parse::<i64>().is_ok(),
        ShapeType::Float => value.parse::<f32>().is_ok(),
        ShapeType::Double => value.parse::<f64>().is_ok(),
        _ => true,
    }
}

/// The name a conversion failure calls `target` by, and so also WHICH targets such a refusal
/// is stated for: the scalar types a query value is converted into. `None` for every other
/// modelled type — a timestamp, a blob, an enum, a list — whose refusal is left to the
/// framework rather than given a sentence it never states.
#[must_use]
pub fn converted_type_name(target: ShapeType) -> Option<&'static str> {
    match target {
        ShapeType::Boolean => Some("Boolean"),
        ShapeType::Byte => Some("Byte"),
        ShapeType::Short => Some("Short"),
        ShapeType::Integer => Some("Integer"),
        ShapeType::Long => Some("Long"),
        ShapeType::Float => Some("Float"),
        ShapeType::Double => Some("Double"),
        _ => None,
    }
}

/// The sentence a failed conversion states: the value the request sent and the modelled type
/// it could not become — the two facts a caller has to reconcile. Both halves come from the
/// REQUEST and the MODEL, so a recorded example (`'ten' can not be converted to Integer`) is
/// one instance of it rather than the sentence itself.
///
/// The value is quoted under the ceiling one clause of this tree may carry
/// ([`crate::validation::quoted_echo`]), the same ceiling a constraint clause quotes a value
/// under, so no message is sized by the request.
#[must_use]
pub fn unconvertible_message(value: &str, target: ShapeType) -> String {
    let named = converted_type_name(target).unwrap_or("its modelled type");
    let quoted = crate::validation::quoted_echo(value);
    format!("'{quoted}' can not be converted to {named}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The conversion rule, over the vocabulary of a query value: the boolean words, each
    /// numeric width and one value past each width's bound.
    #[test]
    fn a_query_value_converts_exactly_where_its_modelled_type_accepts_it() {
        // (case, value, target, converts)
        let rows: &[(&str, &str, ShapeType, bool)] = &[
            ("the boolean true", "true", ShapeType::Boolean, true),
            ("the boolean false", "false", ShapeType::Boolean, true),
            ("a capitalised boolean", "True", ShapeType::Boolean, false),
            ("an upper-case boolean", "TRUE", ShapeType::Boolean, false),
            ("a numeric boolean", "1", ShapeType::Boolean, false),
            ("an empty boolean", "", ShapeType::Boolean, false),
            ("an integer", "25", ShapeType::Integer, true),
            ("a negative integer", "-1", ShapeType::Integer, true),
            ("the largest i32", "2147483647", ShapeType::Integer, true),
            ("one past the largest i32", "2147483648", ShapeType::Integer, false),
            ("the smallest i32", "-2147483648", ShapeType::Integer, true),
            ("one below the smallest i32", "-2147483649", ShapeType::Integer, false),
            ("a fractional integer", "2.5", ShapeType::Integer, false),
            ("a word as an integer", "ten", ShapeType::Integer, false),
            ("an empty integer", "", ShapeType::Integer, false),
            ("the largest i8", "127", ShapeType::Byte, true),
            ("one past the largest i8", "128", ShapeType::Byte, false),
            ("the largest i16", "32767", ShapeType::Short, true),
            ("one past the largest i16", "32768", ShapeType::Short, false),
            ("a long", "9223372036854775807", ShapeType::Long, true),
            ("one past the largest i64", "9223372036854775808", ShapeType::Long, false),
            ("a float", "2.5", ShapeType::Float, true),
            ("a double", "2.5", ShapeType::Double, true),
            ("a word as a double", "lots", ShapeType::Double, false),
            // A type no sentence here names is never refused by this reading.
            ("a string", "anything", ShapeType::String, true),
            ("a timestamp", "half past four", ShapeType::Timestamp, true),
            ("a list", "a,b", ShapeType::List, true),
        ];

        for (case, value, target, expected) in rows.iter().copied() {
            let actual = converts(value, target);
            assert_eq!(
                actual, expected,
                "case {case:?} ({value:?} as {target:?}): expected converts == {expected}, \
                 got {actual}"
            );
        }
    }

    /// The sentence, over the types it names and the values a caller sends: the quoted value
    /// is the request's, the type name is the member's modelled one, and the text between
    /// them is fixed.
    #[test]
    fn the_sentence_states_the_submitted_value_and_the_modelled_type() {
        // (case, value, target, sentence)
        let rows: &[(&str, &str, ShapeType, &str)] = &[
            (
                "a word where an integer is bound",
                "ten",
                ShapeType::Integer,
                "'ten' can not be converted to Integer",
            ),
            (
                "an empty value",
                "",
                ShapeType::Integer,
                "'' can not be converted to Integer",
            ),
            (
                "a value carrying a quote",
                "it's",
                ShapeType::Integer,
                "'it's' can not be converted to Integer",
            ),
            (
                "a word where a boolean is bound",
                "maybe",
                ShapeType::Boolean,
                "'maybe' can not be converted to Boolean",
            ),
            (
                "a word where a long is bound",
                "lots",
                ShapeType::Long,
                "'lots' can not be converted to Long",
            ),
            (
                "a word where a byte is bound",
                "lots",
                ShapeType::Byte,
                "'lots' can not be converted to Byte",
            ),
            (
                "a word where a double is bound",
                "lots",
                ShapeType::Double,
                "'lots' can not be converted to Double",
            ),
        ];

        for (case, value, target, expected) in rows.iter().copied() {
            let actual = unconvertible_message(value, target);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// The value a sentence quotes is bounded by the ceiling one clause of this tree may
    /// carry, so no message is sized by the request: a value past it is quoted as a prefix
    /// plus the marker naming its byte count, exactly as a constraint clause quotes one.
    #[test]
    fn a_sentence_quotes_a_value_under_the_shared_clause_ceiling() {
        let oversized = "9".repeat(crate::validation::MAX_RESTORED_ECHO * 2);
        let stated = unconvertible_message(&oversized, ShapeType::Integer);

        assert!(
            stated.len() < oversized.len(),
            "an oversized value is not interpolated whole, got {} characters",
            stated.len()
        );
        assert!(
            stated.ends_with("bytes]' can not be converted to Integer"),
            "expected the shared elision marker inside the sentence, got {stated:?}"
        );
    }
}
