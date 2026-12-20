// SPDX-License-Identifier: CC0-1.0

//! The two SIZES S3 publishes about what an object is NAMED and what it CARRIES beside its
//! bytes: the key's byte ceiling and the user metadata's.
//!
//! * "The name for a key is a sequence of Unicode characters whose UTF-8 encoding is at most
//!   1,024 bytes long" (Amazon S3 User Guide, *Creating object key names*). A longer name names
//!   no object S3 could ever hold, so every request that addresses the OBJECT ITSELF — a read
//!   of it, a read of its attributes, a write of it, a delete of it — is refused for the NAME:
//!   400 `KeyTooLongError` with the fixed sentence `Your key is too long`, carrying the
//!   `<Size>` / `<MaxSizeAllowed>` pair, the submitted key's own byte count and the ceiling it
//!   was judged against. A client told "no such key" about a name no key can ever have retries
//!   the write forever.
//! * "Within the PUT request header, the user-defined metadata is limited to 2 KB in size"
//!   (same guide, *Working with object metadata*), measured as "the sum of the number of bytes
//!   in the UTF-8 encoding of each key and value". Past it a write is refused 400
//!   `MetadataTooLarge` with `Your metadata headers exceed the maximum allowed metadata size`
//!   and the same `<Size>` / `<MaxSizeAllowed>` pair, and nothing is stored. The total is the
//!   metadata HEADERS the request carried — the refusal is worded about them — so a name the
//!   request repeats counts once per field it sent, where the pairs the object would hold keep
//!   one value per name.
//!
//! What the rows below generalise over: the SIZE of the name (at the ceiling, one byte past it,
//! far past it), the ENCODING it is spelled in (a key whose characters are multi-byte, so the
//! ceiling is a count of bytes rather than of characters), the OPERATION that addresses the
//! object, and — for the metadata — the number of PAIRS the total is spread over and whether
//! the request repeats a name.
//!
//! Every assertion drives a real HTTP request through the router, so what is pinned is the wire
//! behaviour.

use super::bucket_lifecycle::{router, send_bytes, Answer};
use super::object_and_tagging_roundtrip::{bucket, get_object, put_object, text};
use super::object_attributes::get_object_attributes;

/// The published ceiling on an object key, in UTF-8 bytes (Amazon S3 User Guide, *Creating
/// object key names*).
const MAX_OBJECT_KEY_BYTES: usize = 1024;

/// The published ceiling on one object's user-defined metadata, in UTF-8 bytes summed over
/// every pair's key and value (same guide, *Working with object metadata*).
const MAX_OBJECT_METADATA_BYTES: usize = 2048;

/// The code and the fixed sentence S3 answers a key past the ceiling with (Amazon S3 API
/// Reference, *Error responses*).
const KEY_TOO_LONG_CODE: &str = "KeyTooLongError";
/// See [`KEY_TOO_LONG_CODE`].
const KEY_TOO_LONG_MESSAGE: &str = "Your key is too long";

/// The code and the fixed sentence S3 answers metadata past the ceiling with (same list).
const METADATA_TOO_LARGE_CODE: &str = "MetadataTooLarge";
/// See [`METADATA_TOO_LARGE_CODE`].
const METADATA_TOO_LARGE_MESSAGE: &str = "Your metadata headers exceed the maximum allowed \
                                          metadata size";

/// A key of exactly `bytes` UTF-8 bytes spelled in ASCII, one character per byte.
fn ascii_key(bytes: usize) -> String {
    "k".repeat(bytes)
}

/// A key of exactly `bytes` UTF-8 bytes whose characters are MULTI-BYTE: `é` is two bytes in
/// UTF-8, so such a key carries half as many characters as it does bytes. What it pins is that
/// the ceiling counts BYTES — the unit the published rule states — rather than characters.
fn multibyte_key(bytes: usize) -> String {
    assert!(bytes % 2 == 1, "the row must spell an odd byte count");
    let mut key: String = "é".repeat(bytes / 2);
    key.push('k');
    assert_eq!(key.len(), bytes, "the key must measure {bytes} bytes");
    key
}

/// `key` percent-encoded for the request URI, which is the only form a key outside US-ASCII can
/// be addressed in: the emulator decodes the `{Key+}` label once, so what it judges is the key
/// the row spelled.
fn addressed(key: &str) -> String {
    key.bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' | b'/' => {
                char::from(byte).to_string()
            }
            other => format!("%{other:02X}"),
        })
        .collect()
}

/// Every refusal of a key past the ceiling carries the same envelope, whichever operation
/// addressed the object: the code, the status, the fixed sentence and the two numbers.
fn assert_key_too_long(answer: &Answer, case: &str, bytes: usize) {
    assert_eq!(
        answer.status, 400,
        "case {case:?}: expected HTTP 400 for a key of {bytes} bytes, got {} with body {:?}",
        answer.status,
        text(answer)
    );
    assert_eq!(
        answer.error_code(),
        KEY_TOO_LONG_CODE,
        "case {case:?}: expected the code {KEY_TOO_LONG_CODE}, got {:?} in body {:?}",
        answer.error_code(),
        text(answer)
    );
    assert_eq!(
        answer.error_message(),
        KEY_TOO_LONG_MESSAGE,
        "case {case:?}: expected the sentence {KEY_TOO_LONG_MESSAGE:?}, got {:?}",
        answer.error_message()
    );
    assert_eq!(
        answer.element("Size").as_deref(),
        Some(bytes.to_string().as_str()),
        "case {case:?}: expected the submitted key's own byte count {bytes} in <Size>, got {:?} \
         in body {:?}",
        answer.element("Size"),
        text(answer)
    );
    assert_eq!(
        answer.element("MaxSizeAllowed").as_deref(),
        Some(MAX_OBJECT_KEY_BYTES.to_string().as_str()),
        "case {case:?}: expected the ceiling {MAX_OBJECT_KEY_BYTES} in <MaxSizeAllowed>, got \
         {:?} in body {:?}",
        answer.element("MaxSizeAllowed"),
        text(answer)
    );
}

#[tokio::test]
async fn a_request_addressing_an_object_by_an_over_long_key_is_refused_for_the_name() {
    let router = router();
    let name = "object-key-byte-ceiling";
    bucket(&router, name).await;

    // (case, the key the request addresses, its byte count) — the sizes the rule generalises
    // over, each spelled in ASCII and, for the one-byte-past row, in multi-byte characters too.
    let rows: Vec<(&str, String, usize)> = vec![
        (
            "one byte past the ceiling",
            ascii_key(MAX_OBJECT_KEY_BYTES + 1),
            MAX_OBJECT_KEY_BYTES + 1,
        ),
        (
            "a multi-byte key one byte past the ceiling",
            multibyte_key(MAX_OBJECT_KEY_BYTES + 1),
            MAX_OBJECT_KEY_BYTES + 1,
        ),
        (
            "far past the ceiling",
            ascii_key(MAX_OBJECT_KEY_BYTES * 4),
            MAX_OBJECT_KEY_BYTES * 4,
        ),
    ];

    for (case, key, bytes) in &rows {
        let path = addressed(key);
        // Every operation that addresses the OBJECT ITSELF answers the same refusal.
        for (operation, answer) in [
            (
                "GetObject",
                get_object(&router, name, &path, "", &[]).await,
            ),
            (
                "HeadObject",
                send_bytes(&router, "HEAD", &format!("/{name}/{path}"), &[], b"").await,
            ),
            (
                "GetObjectAttributes",
                get_object_attributes(&router, name, &path, "", &["ETag"]).await,
            ),
            (
                "DeleteObject",
                send_bytes(&router, "DELETE", &format!("/{name}/{path}"), &[], b"").await,
            ),
            (
                "PutObject",
                put_object(&router, name, &path, b"payload", &[]).await,
            ),
        ] {
            // A HEAD carries no body at all, so only its status and headers can be read; the
            // status is the half of the envelope that reaches such a client.
            if operation == "HeadObject" {
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}/{operation}: expected HTTP 400 for a key of {bytes} bytes, \
                     got {}",
                    answer.status
                );
                continue;
            }
            assert_key_too_long(&answer, &format!("{case}/{operation}"), *bytes);
        }
    }

    // And a key AT the ceiling is a name S3 stores: the write is served and the object reads
    // back, so every row above was refused for the bytes it carried rather than for being long.
    let longest = ascii_key(MAX_OBJECT_KEY_BYTES);
    let written = put_object(&router, name, &longest, b"payload", &[]).await;
    assert_eq!(
        written.status, 200,
        "case \"a key at the ceiling\": the write must be served, got {} with body {:?}",
        written.status,
        text(&written)
    );
    let read = get_object(&router, name, &longest, "", &[]).await;
    assert_eq!(
        read.status, 200,
        "case \"a key at the ceiling\": the object must read back, got {} with body {:?}",
        read.status,
        text(&read)
    );
    let multibyte = multibyte_key(MAX_OBJECT_KEY_BYTES - 1);
    let written = put_object(&router, name, &addressed(&multibyte), b"payload", &[]).await;
    assert_eq!(
        written.status, 200,
        "case \"a multi-byte key inside the ceiling\": the write must be served, got {} with \
         body {:?}",
        written.status,
        text(&written)
    );
}

/// One row of the metadata table: the case, the `x-amz-meta-` fields the write carries, and the
/// total those fields measure.
type MetadataRow<'a> = (&'a str, &'a Vec<(String, String)>, usize);

#[tokio::test]
async fn a_write_whose_metadata_headers_exceed_the_published_ceiling_stores_nothing() {
    let router = router();
    let name = "object-metadata-byte-ceiling";
    bucket(&router, name).await;

    // (case, the `x-amz-meta-` fields the write carries, the total those fields measure) — the
    // rows differ along how many PAIRS the total is spread over and whether the request repeats
    // one name, which is what the total being the HEADERS' rather than the stored pairs' is
    // about.
    let one_past: Vec<(String, String)> = vec![(
        "x-amz-meta-note".to_string(),
        "m".repeat(MAX_OBJECT_METADATA_BYTES + 1 - "note".len()),
    )];
    let spread: Vec<(String, String)> = vec![
        ("x-amz-meta-note".to_string(), "m".repeat(1_000)),
        ("x-amz-meta-owner".to_string(), "o".repeat(1_100)),
    ];
    let repeated: Vec<(String, String)> = vec![
        ("x-amz-meta-note".to_string(), "a".repeat(1_000)),
        ("x-amz-meta-note".to_string(), "b".repeat(1_000)),
        ("x-amz-meta-note".to_string(), "c".repeat(1_000)),
    ];
    let rows: Vec<MetadataRow<'_>> = vec![
        (
            "one pair a byte past the ceiling",
            &one_past,
            MAX_OBJECT_METADATA_BYTES + 1,
        ),
        (
            "the total spread over two pairs",
            &spread,
            "note".len() + 1_000 + "owner".len() + 1_100,
        ),
        (
            "one name the request repeats three times",
            &repeated,
            3 * ("note".len() + 1_000),
        ),
    ];

    for (index, (case, fields, total)) in rows.iter().enumerate() {
        let headers: Vec<(&str, &str)> = fields
            .iter()
            .map(|(header, value)| (header.as_str(), value.as_str()))
            .collect();
        let key = format!("refused/{index}.txt");
        let answer = put_object(&router, name, &key, b"payload", &headers).await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: expected HTTP 400, got {} with body {:?}",
            answer.status,
            text(&answer)
        );
        assert_eq!(
            answer.error_code(),
            METADATA_TOO_LARGE_CODE,
            "case {case:?}: expected the code {METADATA_TOO_LARGE_CODE}, got {:?} in body {:?}",
            answer.error_code(),
            text(&answer)
        );
        assert_eq!(
            answer.error_message(),
            METADATA_TOO_LARGE_MESSAGE,
            "case {case:?}: expected the sentence {METADATA_TOO_LARGE_MESSAGE:?}, got {:?}",
            answer.error_message()
        );
        assert_eq!(
            answer.element("Size").as_deref(),
            Some(total.to_string().as_str()),
            "case {case:?}: expected the request's own total {total} in <Size>, got {:?} in \
             body {:?}",
            answer.element("Size"),
            text(&answer)
        );
        assert_eq!(
            answer.element("MaxSizeAllowed").as_deref(),
            Some(MAX_OBJECT_METADATA_BYTES.to_string().as_str()),
            "case {case:?}: expected the ceiling {MAX_OBJECT_METADATA_BYTES} in \
             <MaxSizeAllowed>, got {:?} in body {:?}",
            answer.element("MaxSizeAllowed"),
            text(&answer)
        );
        // Nothing was stored: the key the refused write named holds no object at all.
        let read = get_object(&router, name, &key, "", &[]).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: the refused write must store nothing, got {} with body {:?}",
            read.status,
            text(&read)
        );
    }

    // And metadata AT the ceiling is served and reads back, so every row above was refused for
    // the bytes its headers carried.
    let value = "m".repeat(MAX_OBJECT_METADATA_BYTES - "note".len());
    let served = put_object(
        &router,
        name,
        "served/at-the-ceiling.txt",
        b"payload",
        &[("x-amz-meta-note", value.as_str())],
    )
    .await;
    assert_eq!(
        served.status, 200,
        "case \"metadata at the ceiling\": the write must be served, got {} with body {:?}",
        served.status,
        text(&served)
    );
    let read = get_object(&router, name, "served/at-the-ceiling.txt", "", &[]).await;
    assert_eq!(
        read.header("x-amz-meta-note").as_deref(),
        Some(value.as_str()),
        "case \"metadata at the ceiling\": the stored pair must read back, got {:?}",
        read.header("x-amz-meta-note")
    );
}
