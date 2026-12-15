// SPDX-License-Identifier: CC0-1.0

//! The FRAMING a published device-capability document is served in.
//!
//! A device-capability document is not a document this service composes for one caller: it
//! is the document the catalog PUBLISHES for a device, and a client reads it as text —
//! caching it, fingerprinting it, or diffing the document it just read against the one it
//! holds. So the bytes between the document's tokens are part of what is published, and a
//! published document is framed with a space after every member-name colon and after every
//! separating comma, and with nothing else between its tokens: no indentation, no line
//! break, and no space inside a bracket or brace.
//!
//! A general-purpose writer frames a document the way IT frames documents — `serde_json`'s
//! own rendering ([`::serde_json::Value::to_string`]) puts no space anywhere — so a document
//! written through it is a re-rendering of the published one rather than the published one,
//! even where every value in it is right.
//!
//! [`framed`] is the published framing, applied through the one seam that fixes a JSON
//! layout ([`::serde_json::ser::Formatter`]): the escaping of a string, the spelling of a
//! number and the UTF-8 handling all stay with `serde_json`, and only the bytes BETWEEN the
//! tokens are stated here.

/// `document`, written as the published document frames it.
pub(super) fn framed(document: &::serde_json::Value) -> String {
    let mut buffer: Vec<u8> = Vec::new();
    let mut writer = ::serde_json::Serializer::with_formatter(&mut buffer, PublishedFraming);
    // Infallible: the write goes into an in-memory buffer, and the two values `serde_json`
    // refuses — a map key that is not a string, a number that is not finite — are not
    // values a capability document holds (every number in one comes from a catalog row).
    ::serde::Serialize::serialize(document, &mut writer)
        .expect("a capability document writes into an in-memory buffer");
    String::from_utf8(buffer).expect("serde_json writes UTF-8")
}

/// The published framing: a space after each member-name colon and each separating comma,
/// and nothing else between the tokens.
///
/// Only the three hooks that write BETWEEN tokens are stated; every other hook keeps
/// `serde_json`'s own behaviour, so a bracket, a brace, a string and a number are written
/// exactly as that crate writes them.
struct PublishedFraming;

impl ::serde_json::ser::Formatter for PublishedFraming {
    fn begin_object_key<W>(&mut self, writer: &mut W, first: bool) -> ::std::io::Result<()>
    where
        W: ?Sized + ::std::io::Write,
    {
        if first {
            Ok(())
        } else {
            writer.write_all(b", ")
        }
    }

    fn begin_object_value<W>(&mut self, writer: &mut W) -> ::std::io::Result<()>
    where
        W: ?Sized + ::std::io::Write,
    {
        writer.write_all(b": ")
    }

    fn begin_array_value<W>(&mut self, writer: &mut W, first: bool) -> ::std::io::Result<()>
    where
        W: ?Sized + ::std::io::Write,
    {
        if first {
            Ok(())
        } else {
            writer.write_all(b", ")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a published document is framed with ONE space after every member-name colon
    /// and after every separating comma, and with nothing else between its tokens.
    ///
    /// The rows span what the rule generalises over: the kind of value framed (object,
    /// array, string, number, boolean, null), how many members or elements it holds (none,
    /// one — which needs no separator — and several), how deep it is nested, and the
    /// characters a string carries that LOOK like framing (a colon, a comma, a space, a
    /// line break), which the framing never touches because they are the value's own.
    #[test]
    fn a_published_document_is_framed_with_one_space_after_each_separator() {
        let rows: &[(&str, ::serde_json::Value, &str)] = &[
            ("an empty object", ::serde_json::json!({}), "{}"),
            ("an empty array", ::serde_json::json!([]), "[]"),
            (
                "one member, which separates nothing",
                ::serde_json::json!({ "name": "SV1" }),
                r#"{"name": "SV1"}"#,
            ),
            (
                "several members",
                ::serde_json::json!({ "price": 0.075, "unit": "minute" }),
                r#"{"price": 0.075, "unit": "minute"}"#,
            ),
            ("one element", ::serde_json::json!([0]), "[0]"),
            (
                "several elements",
                ::serde_json::json!([0, 100_000]),
                "[0, 100000]",
            ),
            (
                "a nested document",
                ::serde_json::json!({
                    "service": { "shotsRange": [0, 100], "windows": [{ "day": "Everyday" }] },
                    "flags": [true, false, null],
                }),
                r#"{"service": {"shotsRange": [0, 100], "windows": [{"day": "Everyday"}]}, "flags": [true, false, null]}"#,
            ),
            (
                "a string carrying what looks like framing",
                ::serde_json::json!({ "summary": "a: b, c \n d" }),
                "{\"summary\": \"a: b, c \\n d\"}",
            ),
        ];
        for (case, document, expected) in rows {
            let written = framed(document);
            assert_eq!(
                written, *expected,
                "case {case:?}: expected {expected:?}, got {written:?}"
            );
            // The framing changes the bytes BETWEEN the tokens and nothing else: the
            // document reads back as the document it was written from.
            let read: ::serde_json::Value = ::serde_json::from_str(&written)
                .unwrap_or_else(|error| panic!("case {case:?}: expected JSON, got {error}"));
            assert_eq!(
                read, *document,
                "case {case:?}: expected the same document back, got {read}"
            );
        }
    }
}
