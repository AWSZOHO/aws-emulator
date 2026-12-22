// SPDX-License-Identifier: CC0-1.0

//! The USER-DEFINED metadata a write carries, as the object stores it and as a read states it.
//!
//! "When uploading an object, you can also assign metadata to the object. You provide this
//! optional information as a name-value pair when you send a PUT or POST Object request"
//! (`PutObjectRequest$Metadata`), and the pairs travel as the `x-amz-meta-`-prefixed HEADERS
//! of that request and of every answer that reports them (`Metadata` is bound
//! `httpPrefixHeaders "x-amz-meta-"` on the writes and on `GetObjectOutput` /
//! `HeadObjectOutput` alike —
//! `smithy_query(query="operation",operation="PutObject,GetObject,HeadObject")`).
//!
//! The model declares no charset, no encoding and no canonical form on `Metadata`, on its value
//! shape `MetadataValue` or on any member that carries it, so WHICH text a pair states is the
//! caller's own. What a header field can CARRY is another matter: a field value is a byte string
//! that declares no charset — "words of \*TEXT MAY contain characters from character sets other
//! than ISO-8859-1 only when encoded" (RFC 2616, *Message Headers*) — so a client that wants text
//! outside US-ASCII carried as plain ASCII states it as an RFC 2047 ENCODED WORD
//! (`=?<charset>?<encoding>?<text>?=`, in the `B` or the `Q` encoding). WHICH of those spellings a
//! pair carries is the client's own choice, and S3 is opaque to it.
//!
//! RULE: an object's metadata is OPAQUE to the service — a read replays the value the object
//! holds, byte for byte, and nothing on the way out re-spells it
//! ([`reported_metadata_value`]). A client that stated its text as an encoded word reads that very
//! word back, in the encoding and under the charset IT chose, and a client that sent plain text
//! reads that text back; neither is translated into the other, because the value is the caller's
//! and only the caller knows what it means. The ONE thing a read cannot replay is a value a
//! RESPONSE header field cannot carry — a byte outside the visible US-ASCII such a field value
//! admits, which only a write sending raw bytes can store ([`carried_as_itself`] says why such a
//! byte cannot leave this process) — and such a value is stated as the RFC 2047 encoded word of
//! the same text ([`canonical_encoded_word`]) rather than being dropped.
//!
//! What a write STORES is the value as it arrived, whichever spelling that is, so the two halves
//! agree: nothing re-writes what the object holds and nothing re-spells what it reports. A pair
//! carrying a byte outside the visible US-ASCII a text copy of a header value admits
//! (`http::HeaderValue::to_str`) reaches no deserialized `Metadata` map at all, and is stored as
//! the text its bytes spell rather than being dropped ([`stored_user_metadata`]).

use ::std::collections::{BTreeMap, HashMap};

/// The marks around an RFC 2047 encoded word: `=?` opens it and `?=` closes it.
const ENCODED_WORD_OPEN: &str = "=?";
/// See [`ENCODED_WORD_OPEN`].
const ENCODED_WORD_CLOSE: &str = "?=";
/// What separates an encoded word's fields inside those marks (RFC 2047, *Syntax of
/// encoded-words*).
const ENCODED_WORD_SEPARATOR: char = '?';

/// The charset the word a read states such text in names: UTF-8, the encoding of the text the
/// object holds, which is Rust text and so is already UTF-8.
const CANONICAL_CHARSET: &str = "UTF-8";

/// The ENCODING that word names — `Q`, the quoted-printable-like spelling in which "any 8-bit
/// value may be represented by `=` followed by two hexadecimal digits" and "characters other than
/// `=`, `?` and `_` … may be represented as themselves" (RFC 2047, *The "Q" encoding*), which is
/// the form S3 states such a value in (recorded behaviour). It keeps the ASCII of the text
/// readable where the `B` encoding would base64 the whole of it.
const CANONICAL_ENCODING: &str = "Q";

/// The ASCII space, which a `Q` word may spell as `_` (RFC 2047, *The "Q" encoding*) — and which
/// is therefore one of the characters that cannot stand for itself inside one.
const Q_SPACE: &str = "_";

/// The prefix the pairs of a write travel under, which the model binds the `Metadata` map of
/// every write with (`smithy_query(query="operation",operation="PutObject")` reports
/// `Metadata: {httpPrefixHeaders: "x-amz-meta-"}`) and whose own binding strips it off the name
/// each pair is stored under.
pub const METADATA_HEADER_PREFIX: &str = "x-amz-meta-";

/// The user-defined metadata a write STORES, given the pairs its `x-amz-meta-` headers
/// carried: every value exactly as it arrived.
///
/// The names are kept exactly as the request sent them, and the order is the map's own, which
/// is what makes two writes of the same pairs store the same metadata.
///
/// `metadata` is the map the write's own binding deserialized and `parts` is the request AS IT
/// ARRIVED, which is what fills in the pairs that map could not carry: a pair carrying a byte
/// outside the visible US-ASCII a text copy of a header value admits reaches no `Metadata` map
/// at all, and a write reading its pairs from that map alone would store nothing for it, so
/// such a pair is stored as the text its bytes spell ([`field_text`]). A pair the map DOES
/// carry is the one kept: that is the value this write's own deserialization settled on, which
/// is the header's own text.
pub fn stored_user_metadata(
    metadata: Option<&HashMap<String, String>>,
    parts: &::http::request::Parts,
) -> BTreeMap<String, String> {
    let mut stored: BTreeMap<String, String> = metadata
        .into_iter()
        .flatten()
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    for (name, value) in parts.headers.iter() {
        let Some(pair) = name.as_str().strip_prefix(METADATA_HEADER_PREFIX) else {
            continue;
        };
        stored
            .entry(pair.to_string())
            .or_insert_with(|| field_text(value.as_bytes()));
    }
    stored
}

/// `value`'s bytes as the text they spell: the text itself when the bytes are UTF-8 — which is
/// what a client stating text outside ASCII in that encoding sends, and the one reading that
/// re-spells to the same bytes — and otherwise the ISO-8859-1 characters each byte names, the
/// charset a field value's bytes are read in when they are read as text at all.
///
/// The SAME reading the system-metadata half of this store gives a header's bytes
/// ([`super::system_metadata`] shares this function), so one request's `Content-Disposition` and
/// its `x-amz-meta-` pair cannot be read as two different texts.
pub(super) fn field_text(value: &[u8]) -> String {
    match ::std::str::from_utf8(value) {
        Ok(text) => text.to_string(),
        Err(_) => value.iter().copied().map(char::from).collect(),
    }
}

/// How large the user-defined metadata a write SUBMITTED is: the bytes of every `x-amz-meta-`
/// header FIELD the request carried, summed over the pair's name (the part below the prefix,
/// which is the name the pair is stored under) and its value — "the sum of the number of bytes in
/// the UTF-8 encoding of each key and value" (Amazon S3 User Guide, *Working with object
/// metadata*).
///
/// What [`super::MAX_OBJECT_METADATA_BYTES`] bounds. The refusal S3 answers a write past it with
/// is about the metadata HEADERS the request carried ("Your metadata headers exceed the maximum
/// allowed metadata size"), and that is what the total is summed over: every field AS SUBMITTED,
/// so a request that sends one name several times carried each of those fields, where the pairs
/// the object would hold keep one value per name ([`stored_user_metadata`] collapses them).
/// Measured off the request rather than off the object, so the total a refusal reports is the
/// request's own — which is what a caller trims its headers by.
///
/// A field whose value no text copy can hold is measured by the text its bytes spell
/// ([`field_text`]), the same text the object would store for it.
pub fn submitted_metadata_bytes(parts: &::http::request::Parts) -> usize {
    parts
        .headers
        .iter()
        .filter_map(|(name, value)| {
            name.as_str()
                .strip_prefix(METADATA_HEADER_PREFIX)
                .map(|pair| pair.len() + field_text(value.as_bytes()).len())
        })
        .sum()
}

/// The user-defined metadata a READ of the object REPORTS, given the pairs it stores: every
/// value as the object holds it ([`reported_metadata_value`]).
///
/// The map every reader's `Metadata` member is filled from, so a read and a head of one object
/// report one metadata.
pub fn reported_user_metadata(metadata: &BTreeMap<String, String>) -> HashMap<String, String> {
    metadata
        .iter()
        .map(|(name, value)| (name.clone(), reported_metadata_value(value)))
        .collect()
}

/// One stored metadata value as a read states it: the value itself, since the metadata of an
/// object is opaque to S3 and a read replays what the write stored.
///
/// * A value a response header field can carry — which is every value a request header field
///   carried as TEXT, in whichever spelling the client chose: plain text, an RFC 2047 encoded word
///   in either encoding, a base64 blob, a digest over the metadata — is reported exactly as the
///   object holds it. Nothing here decodes a word or re-spells one: two spellings of one text are
///   two values, and WHICH of them the object holds is the client's own decision.
/// * A value carrying a byte a RESPONSE field value cannot hold — a byte outside the visible
///   US-ASCII, which only a write sending its value as raw bytes can store, or a control
///   character — is reported as the RFC 2047 encoded word of the text it holds
///   ([`canonical_encoded_word`]), the one ASCII form a field value can state such text in, rather
///   than being dropped.
///
/// That word is ONE, however long the text: the word-length bound of RFC 2047 is there so a MAIL
/// header can be folded across lines at the whitespace between words, and an HTTP field value may
/// not be folded at all (RFC 9110 deprecates obs-fold, and HTTP/2 cannot express it), so a value
/// split into several words could not be carried. What bounds the text is the metadata ceiling
/// the write is already judged against ([`super::Object::metadata_bytes`]).
pub fn reported_metadata_value(value: &str) -> String {
    match value.bytes().all(carried_as_itself) {
        true => value.to_string(),
        false => canonical_encoded_word(value),
    }
}

/// `text` as the RFC 2047 encoded word of it: the `Q` encoding, over UTF-8.
///
/// Every byte of the text's UTF-8 spelling that a `Q` word may state as itself does — "characters
/// other than `=`, `?` and `_` … may be represented as themselves" — the space is written as `_`
/// ([`Q_SPACE`]) and every other byte as "`=` followed by two hexadecimal digits" (RFC 2047, *The
/// "Q" encoding*), which is how the bytes outside US-ASCII the word exists for are carried. The
/// hexadecimal is upper-case, the case that section's own grammar writes it in.
///
/// `pub(super)`: the SYSTEM-metadata half of this store states a text a response field value
/// cannot carry the same way ([`super::system_metadata`]), so the two report one text as one
/// value.
pub(super) fn canonical_encoded_word(text: &str) -> String {
    let mut encoded = String::new();
    for byte in text.bytes() {
        match byte {
            b' ' => encoded.push_str(Q_SPACE),
            b'=' | b'?' | b'_' => encoded.push_str(&hex_escape(byte)),
            byte if carried_as_itself(byte) && byte != b'\t' => encoded.push(char::from(byte)),
            byte => encoded.push_str(&hex_escape(byte)),
        }
    }
    format!(
        "{ENCODED_WORD_OPEN}{CANONICAL_CHARSET}{ENCODED_WORD_SEPARATOR}{CANONICAL_ENCODING}\
         {ENCODED_WORD_SEPARATOR}{encoded}{ENCODED_WORD_CLOSE}"
    )
}

/// One byte as the escape a `Q` word states it with: `=` and its two upper-case hexadecimal
/// digits.
fn hex_escape(byte: u8) -> String {
    format!("={byte:02X}")
}

/// Whether a response header field value can carry `byte` as itself: the visible US-ASCII
/// characters, the space and the horizontal tab.
///
/// The bytes outside that set are `obs-text` as far as HTTP is concerned (RFC 9110 §5.5), but
/// they cannot leave this process: a response reaches the wire as an `http::Response` whose
/// header values are built from TEXT (`vendor/smithy-server-runtime`'s
/// `http_response_from_runtime_api`, which hands each value to the builder as `&str` and refuses
/// a byte outside the visible US-ASCII such a value admits), so a read that reported such a byte
/// as itself could send no response at all.
///
/// `pub(super)`: see [`canonical_encoded_word`].
pub(super) fn carried_as_itself(byte: u8) -> bool {
    matches!(byte, b'\t' | 0x20..=0x7e)
}

#[cfg(test)]
mod tests {
    use ::base64::Engine as _;

    use super::*;

    /// RULE: a metadata value is stored as the write sent it, whichever spelling that is — and
    /// a read replays that very value, so the two halves agree on one spelling.
    ///
    /// The rows differ along what the rule generalises over: the spelling of a value whose text
    /// is outside US-ASCII (both RFC 2047 encodings of one text, a lower-cased charset and
    /// encoding), a word's own marks in ordinary text, a base64 blob, text carrying a space or
    /// a tab, and the empty value.
    #[test]
    fn a_metadata_value_is_stored_as_it_arrived() {
        let rows = [
            ("the Q encoding of text outside US-ASCII", "=?UTF-8?Q?caf=C3=A9?="),
            ("the B encoding of that same text", "=?UTF-8?B?Y2Fmw6k=?="),
            ("a lower-cased charset and encoding", "=?utf-8?q?caf=C3=A9?="),
            ("a word whose text carries a space", "=?UTF-8?Q?caf=C3=A9_au_lait?="),
            ("a B word of text in two scripts", "=?UTF-8?B?Y2Fmw6kg5pel5pys6Kqe?="),
            ("ordinary text", "a plain value"),
            ("ordinary text carrying one of a word's marks", "why?="),
            ("a base64 blob a client compares with what it wrote", "Y2Fmw6k="),
            ("text carrying the characters a Q word reserves", "a=b?c_d e"),
            ("text carrying a tab", "left\tright"),
            ("the empty value", ""),
        ];
        for (case, sent) in rows {
            let stored = stored_user_metadata(
                Some(&HashMap::from([("note".to_string(), sent.to_string())])),
                &write_parts(&[]),
            );
            let held = stored.get("note").map(String::as_str);
            assert_eq!(
                held,
                Some(sent),
                "case {case:?}: expected the object to hold {sent:?}, got {held:?}"
            );
        }
    }

    /// Every pair of a write is stored under the name it arrived with, with its value as sent —
    /// including the pair whose value no text copy of the request could carry, which the
    /// request's own headers are what state.
    #[test]
    fn every_pair_of_a_write_is_stored() {
        let q_word = "=?UTF-8?Q?caf=C3=A9?=";
        let b_word = "=?UTF-8?B?Y2Fmw6k=?=";
        let carried = HashMap::from([
            ("q-spelling".to_string(), q_word.to_string()),
            ("b-spelling".to_string(), b_word.to_string()),
            ("plain".to_string(), "value".to_string()),
        ]);
        // The write as it ARRIVED: the three pairs above beside one whose value carries a byte
        // outside US-ASCII, which no text copy of a header value holds and so is in no map.
        let sent = write_parts(&[
            ("x-amz-meta-q-spelling", q_word.as_bytes()),
            ("x-amz-meta-b-spelling", b_word.as_bytes()),
            ("x-amz-meta-plain", b"value"),
            ("x-amz-meta-bytes", b"caf\xe9"),
        ]);
        let stored = stored_user_metadata(Some(&carried), &sent);
        for (case, name, expected) in [
            ("the Q spelling is kept", "q-spelling", q_word),
            ("the B spelling is kept", "b-spelling", b_word),
            ("ordinary text is stored as sent", "plain", "value"),
            ("bytes outside US-ASCII state the text they spell", "bytes", "café"),
        ] {
            let held = stored.get(name).map(String::as_str);
            assert_eq!(
                held,
                Some(expected),
                "case {case:?}: expected {expected:?} under {name:?}, got {stored:?}"
            );
        }
        let nothing = write_parts(&[]);
        assert!(
            stored_user_metadata(None, &nothing).is_empty(),
            "a write carrying no metadata stores none, got {:?}",
            stored_user_metadata(None, &nothing)
        );
    }

    /// A write whose headers carried `headers`, as it arrived.
    fn write_parts(headers: &[(&str, &[u8])]) -> ::http::request::Parts {
        let mut builder = ::http::Request::builder().method("PUT").uri("/bucket/key");
        for (name, value) in headers {
            builder = builder.header(
                *name,
                ::http::HeaderValue::from_bytes(value).expect("the row must state a header"),
            );
        }
        builder
            .body(())
            .expect("the row must state a request")
            .into_parts()
            .0
    }

    /// RULE, over the SPELLINGS a client may choose for one text: a read reports the value the
    /// object holds, byte for byte, whichever spelling that is. An encoded word comes back as
    /// that word — in the encoding and under the charset the client wrote it in — rather than
    /// being decoded and re-spelled, because the metadata of an object is opaque to the service.
    ///
    /// The rows differ along the TEXT: one script, two scripts, text carrying a space, text
    /// carrying the characters a `Q` word reserves, text that is US-ASCII, and the empty text —
    /// and each row is written in four spellings built from the text itself rather than pasted.
    #[test]
    fn every_spelling_of_one_text_is_reported_as_the_object_holds_it() {
        let texts = [
            ("one script", "café"),
            ("two scripts", "café crème 日本語"),
            ("text carrying a space", "café au lait"),
            ("text carrying the characters a Q word reserves", "a=b?c_d é"),
            ("text that is US-ASCII", "plain note"),
            ("the empty text", ""),
        ];
        for (case, text) in texts {
            for (spelling, stored) in [
                ("a B word over UTF-8", b_word(CANONICAL_CHARSET, text)),
                ("a B word over a lower-cased charset", b_word("utf-8", text)),
                ("a Q word", q_word(CANONICAL_CHARSET, text)),
                ("a Q word over a lower-cased charset", q_word("utf-8", text)),
            ] {
                let reported = reported_metadata_value(&stored);
                assert_eq!(
                    reported, stored,
                    "case {case:?} ({spelling}): expected the stored {stored:?}, got {reported:?}"
                );
                // And reporting a reported value changes nothing: a client that writes back what
                // it read keeps one value.
                let again = reported_metadata_value(&reported);
                assert_eq!(
                    again, stored,
                    "case {case:?} ({spelling}): reporting it again must leave it alone, got \
                     {again:?}"
                );
            }
        }
    }

    /// RULE over what the stored value CARRIES: every value a response field value can carry is
    /// reported as it stands, and a value it cannot — a byte outside the visible US-ASCII, or a
    /// control character — is reported as the RFC 2047 encoded word of that text.
    ///
    /// The rows differ along which bytes the stored text carries and how close it comes to a
    /// word's syntax: US-ASCII, US-ASCII with a tab, a base64 blob, text ending in a word's
    /// closing mark, a word with a space inside it, a word with a field too many, a word in a
    /// charset no reading recovers, text outside US-ASCII (which only raw bytes store), a
    /// control character no field value may hold, and text outside US-ASCII carrying the three
    /// characters a `Q` word cannot state as themselves.
    #[test]
    fn a_value_is_reported_as_the_field_can_carry_it() {
        let rows = [
            ("US-ASCII text", "plain value", "plain value"),
            ("US-ASCII text carrying a tab", "left\tright", "left\tright"),
            ("a base64 blob that is no word", "Y2Fmw6k=", "Y2Fmw6k="),
            ("text ending in a word's closing mark", "why?=", "why?="),
            (
                "a word with a space inside it, which no word may carry",
                "=?UTF-8?Q?caf =C3=A9?=",
                "=?UTF-8?Q?caf =C3=A9?=",
            ),
            (
                "a word with a field too many",
                "=?UTF-8?Q?a?b?=",
                "=?UTF-8?Q?a?b?=",
            ),
            (
                "a word in a charset no reading recovers",
                "=?x-private?B?Y2Fm?=",
                "=?x-private?B?Y2Fm?=",
            ),
            ("text outside US-ASCII", "café", "=?UTF-8?Q?caf=C3=A9?="),
            (
                "a control character no field value can carry",
                "left\nright",
                "=?UTF-8?Q?left=0Aright?=",
            ),
            (
                "text outside US-ASCII carrying the characters a Q word reserves",
                "a=b?c_d é",
                "=?UTF-8?Q?a=3Db=3Fc=5Fd_=C3=A9?=",
            ),
            ("the empty value", "", ""),
        ];
        for (case, stored, expected) in rows {
            let reported = reported_metadata_value(stored);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
            // And what a read reports is always a value a response header field can carry,
            // whatever the object holds.
            assert!(
                reported.bytes().all(carried_as_itself),
                "case {case:?}: {reported:?} carries a byte no field value can hold"
            );
        }
    }

    /// RULE over the OTHER charset a client states one text in: such a word is the value the
    /// object holds, so it comes back as that word rather than as a word over any other charset.
    ///
    /// The rows differ along the charset and the encoding the client chose, with the word's bytes
    /// taken from the text's own ISO-8859-1 spelling.
    #[test]
    fn a_word_in_another_charset_is_reported_as_that_word() {
        let text = "café";
        let latin1: Vec<u8> = text.chars().map(|held| held as u32 as u8).collect();
        for (case, stored) in [
            (
                "the B word of its ISO-8859-1 bytes",
                format!(
                    "=?ISO-8859-1?B?{}?=",
                    ::base64::engine::general_purpose::STANDARD.encode(&latin1)
                ),
            ),
            (
                "the Q word of its ISO-8859-1 bytes",
                format!("=?iso-8859-1?Q?{}?=", hex_escaped(&latin1)),
            ),
        ] {
            let reported = reported_metadata_value(&stored);
            assert_eq!(
                reported, stored,
                "case {case:?}: expected the stored {stored:?}, got {reported:?}"
            );
        }
    }

    /// `text` spelled as an RFC 2047 `B` word under `charset`, over its UTF-8 bytes.
    fn b_word(charset: &str, text: &str) -> String {
        format!(
            "=?{charset}?B?{}?=",
            ::base64::engine::general_purpose::STANDARD.encode(text.as_bytes())
        )
    }

    /// `text` spelled as an RFC 2047 `Q` word under `charset`, over its UTF-8 bytes: the most
    /// conservative spelling a client may choose, every byte written as its hex escape
    /// ([`hex_escaped`]), so a row differs from the canonical word in every byte it can.
    fn q_word(charset: &str, text: &str) -> String {
        format!("=?{charset}?Q?{}?=", hex_escaped(text.as_bytes()))
    }

    /// `bytes` as the encoded text of a `Q` word, each byte written as `=` and its two upper-case
    /// hex digits — which the `Q` encoding admits for any byte at all (RFC 2047, *The "Q"
    /// encoding*).
    fn hex_escaped(bytes: &[u8]) -> String {
        bytes
            .iter()
            .map(|byte| format!("={byte:02X}"))
            .collect::<String>()
    }
}
