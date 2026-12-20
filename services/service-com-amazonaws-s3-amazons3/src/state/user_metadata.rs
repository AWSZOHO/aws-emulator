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
//! than ISO-8859-1 only when encoded" (RFC 2616, *Message Headers*) — so a client states text
//! outside US-ASCII as an RFC 2047 ENCODED WORD (`=?<charset>?<encoding>?<text>?=`, in the `B`
//! or the `Q` encoding), and one text has as many encoded words as there are encodings and
//! charsets to spell it in.
//!
//! RULE: a read reports ONE canonical form per text. A stored value that IS an encoded word is
//! read as the text it states and reported as the CANONICAL word of that text — the `B` encoding
//! over its UTF-8 bytes ([`reported_metadata_value`]) — so the `B` word of a text comes back byte
//! for byte and every other spelling of the SAME text comes back as that very value, which is
//! what makes the value usable as the identity of the text it carries. A stored text a response
//! field value cannot hold as itself (a byte outside US-ASCII, a control character), which only a
//! write sending raw bytes can store, is reported as that same canonical word, so the two ways of
//! stating one text agree on one value. Every OTHER value — text a field value can carry that is
//! no encoded word at all: plain ASCII, a base64 blob, a digest or a signature over the metadata,
//! or simply a string the client compares with what it wrote — is reported exactly as it arrived.
//!
//! What a write STORES is the value as it arrived, whichever spelling that is: the reading above
//! is of the stored text, and nothing re-writes what the object holds. A pair carrying a byte
//! outside the visible US-ASCII a text copy of a header value admits (`http::HeaderValue::to_str`)
//! reaches no deserialized `Metadata` map at all, and is stored as the text its bytes spell rather
//! than being dropped ([`stored_user_metadata`]).

use ::std::collections::{BTreeMap, HashMap};

use ::base64::Engine as _;

/// The marks around an RFC 2047 encoded word: `=?` opens it and `?=` closes it.
const ENCODED_WORD_OPEN: &str = "=?";
/// See [`ENCODED_WORD_OPEN`].
const ENCODED_WORD_CLOSE: &str = "?=";
/// What separates an encoded word's fields inside those marks (RFC 2047, *Syntax of
/// encoded-words*), and the character its encoded text may therefore never carry.
const ENCODED_WORD_SEPARATOR: char = '?';
/// How many fields stand between the marks: the charset, the encoding, and the encoded text.
const ENCODED_WORD_FIELDS: usize = 3;

/// The charset the CANONICAL word names: UTF-8, the encoding of the text the object holds, which
/// is Rust text and so is already UTF-8.
const CANONICAL_CHARSET: &str = "UTF-8";

/// The ENCODING the canonical word names — `B`, base64 over the text's bytes (RFC 2047, *The "B"
/// encoding*). One text has exactly one `B` word over one charset, where the `Q` encoding admits
/// a choice per byte (`_` or `=20` for a space, a hex escape for any byte at all), so the `B`
/// word is the spelling two clients encoding the same text agree on.
const CANONICAL_ENCODING: &str = "B";

/// The prefix the pairs of a write travel under, which the model binds the `Metadata` map of
/// every write with (`smithy_query(query="operation",operation="PutObject")` reports
/// `Metadata: {httpPrefixHeaders: "x-amz-meta-"}`) and whose own binding strips it off the name
/// each pair is stored under.
const METADATA_HEADER_PREFIX: &str = "x-amz-meta-";

/// The field an encoded word is READ as the value of: the decode below is performed by the
/// reader of a whole header field, so the word is handed to it as the value of one. Which field
/// is immaterial — a field NAME carries no encoded word — so it is a pair's own prefix with a
/// name no pair's value can change.
const READ_AS_FIELD: &str = "x-amz-meta-value";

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

/// `value`'s bytes as the text its characters spell, by the reading above: each byte states the
/// ISO-8859-1 character with its code point.
fn field_text(value: &[u8]) -> String {
    value.iter().copied().map(char::from).collect()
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
/// value in the one form a read states it in ([`reported_metadata_value`]).
///
/// The map every reader's `Metadata` member is filled from, so a read and a head of one object
/// report one metadata, and so do two objects whose writes stated one text in two spellings.
pub fn reported_user_metadata(metadata: &BTreeMap<String, String>) -> HashMap<String, String> {
    metadata
        .iter()
        .map(|(name, value)| (name.clone(), reported_metadata_value(value)))
        .collect()
}

/// One stored metadata value as a read states it: the ONE canonical form of the text it states.
///
/// * A value that is an RFC 2047 encoded word states text a field value cannot carry as itself.
///   It is read ([`encoded_word_text`]) and reported as the canonical word of that text
///   ([`canonical_encoded_word`]), so the `B` word of a text is reported unchanged and every
///   other spelling of the same text is reported as that very value.
/// * A value carrying a byte a RESPONSE field value cannot hold at all — a byte outside US-ASCII,
///   which only a write sending its value as raw bytes can store, or a control character — states
///   the same kind of text, and is reported as the canonical word of the text it holds rather
///   than dropped.
/// * Every other value is text a field value carries as itself and no encoded word, so it is
///   reported exactly as the object holds it.
///
/// The word is ONE, however long the text: the word-length bound of RFC 2047 is there so a MAIL
/// header can be folded across lines at the whitespace between words, and an HTTP field value may
/// not be folded at all (RFC 9110 deprecates obs-fold, and HTTP/2 cannot express it), so a value
/// split into several words could not be carried. What bounds the text is the metadata ceiling
/// the write is already judged against ([`super::Object::metadata_bytes`]).
pub fn reported_metadata_value(value: &str) -> String {
    match encoded_word_text(value) {
        Some(text) => canonical_encoded_word(&text),
        None if value.bytes().all(carried_as_itself) => value.to_string(),
        None => canonical_encoded_word(value),
    }
}

/// The text `value` states when the WHOLE of it is one RFC 2047 encoded word, and `None` when it
/// is not one or states text this reading cannot recover.
///
/// The word's frame is its syntax: the two marks around exactly [`ENCODED_WORD_FIELDS`] fields,
/// with no whitespace inside, since "encoded-text" may carry neither a space nor the separator
/// (RFC 2047, *Syntax of encoded-words*). What the fields MEAN — the charset the text is in and
/// the `B` or `Q` encoding its bytes are written in — is read by `mailparse`, this workspace's
/// one reading of RFC 2047, which answers the word's own text for a charset it cannot decode;
/// such a word states text this emulator cannot re-spell, so it is reported as it arrived.
fn encoded_word_text(value: &str) -> Option<String> {
    let fields = value
        .strip_prefix(ENCODED_WORD_OPEN)?
        .strip_suffix(ENCODED_WORD_CLOSE)?;
    if fields.split(ENCODED_WORD_SEPARATOR).count() != ENCODED_WORD_FIELDS
        || fields.contains(char::is_whitespace)
    {
        return None;
    }
    let field = format!("{READ_AS_FIELD}: {value}");
    let (header, _body_at) = ::mailparse::parse_header(field.as_bytes()).ok()?;
    let text = ::mailparse::MailHeader::get_value(&header);
    (text != value).then_some(text)
}

/// `text` as the one canonical RFC 2047 encoded word of it: the `B` encoding, over UTF-8.
///
/// `pub(super)`: the SYSTEM-metadata half of this store states a text a response field value
/// cannot carry the same way ([`super::system_metadata`]), so the two report one text as one
/// value.
pub(super) fn canonical_encoded_word(text: &str) -> String {
    let encoded = ::base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
    format!(
        "{ENCODED_WORD_OPEN}{CANONICAL_CHARSET}{ENCODED_WORD_SEPARATOR}{CANONICAL_ENCODING}\
         {ENCODED_WORD_SEPARATOR}{encoded}{ENCODED_WORD_CLOSE}"
    )
}

/// Whether a response header field value can carry `byte` as itself: the visible US-ASCII
/// characters, the space and the horizontal tab.
///
/// `pub(super)`: see [`canonical_encoded_word`].
pub(super) fn carried_as_itself(byte: u8) -> bool {
    matches!(byte, 0x20..=0x7e | b'\t')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a metadata value is stored as the write sent it, whichever spelling that is — the
    /// reading that canonicalizes a value happens on the way OUT, over what the object holds.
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

    /// RULE, over the SPELLINGS of one text: every stored value that states a text a field value
    /// cannot carry as itself — an encoded word in either encoding, over either charset, and the
    /// raw text itself — is reported as the ONE canonical word of that text, the `B` word over
    /// its UTF-8 bytes. The canonical word of a text therefore comes back unchanged, and the
    /// reported value is the identity of the text rather than of the spelling.
    ///
    /// The rows differ along the TEXT: one script, two scripts, text carrying a space, text
    /// carrying the characters a `Q` word reserves, text that is US-ASCII, and the empty text —
    /// and each row is written in four spellings built from the text itself rather than pasted.
    #[test]
    fn every_spelling_of_one_text_is_reported_as_its_canonical_word() {
        let texts = [
            ("one script", "café"),
            ("two scripts", "café crème 日本語"),
            ("text carrying a space", "café au lait"),
            ("text carrying the characters a Q word reserves", "a=b?c_d é"),
            ("text that is US-ASCII", "plain note"),
            ("the empty text", ""),
        ];
        for (case, text) in texts {
            let canonical = canonical_encoded_word(text);
            for (spelling, sent) in [
                ("the canonical B word", canonical.clone()),
                ("a B word over a lower-cased charset", b_word("utf-8", text)),
                ("a Q word", q_word(CANONICAL_CHARSET, text)),
                ("a Q word over a lower-cased charset", q_word("utf-8", text)),
            ] {
                let reported = reported_metadata_value(&sent);
                assert_eq!(
                    reported, canonical,
                    "case {case:?} ({spelling} {sent:?}): expected the canonical \
                     {canonical:?}, got {reported:?}"
                );
                // And reporting a reported value changes nothing: the canonical word is the
                // fixed point of the reading, so a client that writes back what it read keeps
                // one value.
                let again = reported_metadata_value(&reported);
                assert_eq!(
                    again, canonical,
                    "case {case:?} ({spelling}): reporting the canonical word again must leave \
                     it alone, got {again:?}"
                );
                // What the canonical word states is the row's own text, read back through the
                // same RFC 2047 reading a client decodes it with.
                let decoded = encoded_word_text(&reported);
                assert_eq!(
                    decoded.as_deref(),
                    Some(text),
                    "case {case:?} ({spelling}): the reported word must state {text:?}, got \
                     {decoded:?}"
                );
            }
        }
    }

    /// RULE over the values that are NO encoded word: text a response field value carries as
    /// itself is reported exactly as the object holds it, and text it cannot carry is reported as
    /// the canonical word of that text.
    ///
    /// The rows differ along which bytes the stored text carries and how close it comes to a
    /// word's syntax: US-ASCII, US-ASCII with a tab, a base64 blob, text ending in a word's
    /// closing mark, a word with a space inside it, a word with a field too many, a word in a
    /// charset no reading recovers, text outside US-ASCII (which only raw bytes store), and a
    /// control character no field value may hold.
    #[test]
    fn a_value_that_is_no_encoded_word_is_reported_as_the_field_can_carry_it() {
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
                // A charset outside what the reading recovers: the word states text this
                // emulator cannot re-spell, so it is reported as it arrived.
                "a word in a charset no reading recovers",
                "=?x-private?B?Y2Fm?=",
                "=?x-private?B?Y2Fm?=",
            ),
            ("text outside US-ASCII", "café", "=?UTF-8?B?Y2Fmw6k=?="),
            (
                "a control character no field value can carry",
                "left\nright",
                "=?UTF-8?B?bGVmdApyaWdodA==?=",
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

    /// RULE over the OTHER charset a client states one text in: an encoded word whose charset is
    /// not UTF-8 states the same text, so it is reported as the same canonical word.
    ///
    /// The rows differ along the charset and the encoding the client chose, with the word's bytes
    /// taken from the text's own ISO-8859-1 spelling.
    #[test]
    fn a_word_in_another_charset_is_reported_as_the_same_canonical_word() {
        let text = "café";
        let latin1: Vec<u8> = text.chars().map(|held| held as u32 as u8).collect();
        let canonical = canonical_encoded_word(text);
        for (case, sent) in [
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
            let reported = reported_metadata_value(&sent);
            assert_eq!(
                reported, canonical,
                "case {case:?} ({sent:?}): expected the canonical {canonical:?}, got {reported:?}"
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
