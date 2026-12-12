// SPDX-License-Identifier: CC0-1.0

//! The BYTES a request's body carries once the content codings it TRAVELLED under are
//! undone — the bytes the protocol's own reader sees — for a layer that reads the same
//! body a second time outside that reader.
//!
//! Several services put a request layer in front of their application code that reads the
//! body AGAIN: to name the member a failed read choked on, to see which members a request
//! stated, to decide whether a value is of the class its member is read from. The protocol's
//! reader undoes the content coding a client applied before it hands the body to the codec,
//! because `content-encoding` says how the body travelled rather than what it says — so a
//! second reader that takes the raw bytes reads a compressed body as if the compressed bytes
//! were the document, and reports whatever reading THOSE yields. What such a layer states
//! then follows from how the body travelled instead of from what the request says, which is
//! the one thing a transport coding may not change.
//!
//! One reading of that header for every such layer of this tree, so no two of them disagree
//! about what a request's body is, and none of them reads as the document a body the reader
//! before it inflated.
//!
//! The reading a RE-READER needs is the wider of the two a header value can be read by
//! ([`states_gzip`]): a body the request's own reader inflated must be inflated here too,
//! whichever of the readings recognised the coding, because the one answer this layer may not
//! give is a statement about the compressed octets. That wide reading is deliberately a
//! SUPERSET of the framework reader's own, which this tree does not own and cannot narrow, and
//! widening it costs nothing: a body that does not inflate under the coding it states is read
//! as it ARRIVED ([`decoded`]), so a body the reader before this one did not inflate still
//! reads as the document the client sent. The strict reading of the list is [`names_gzip`], for
//! the front door that UNDOES a coding a client declared rather than following one.

use ::std::borrow::Cow;

use ::aws_smithy_runtime_api::http::Request as RtRequest;

/// The header a client names the codings its body travelled under in.
const CONTENT_ENCODING_HEADER: &str = "content-encoding";

/// The coding undone here: the one content coding an AWS SDK applies to a request body, and
/// the one the protocol readers of this framework undo.
const GZIP: &str = "gzip";

/// The most bytes a compressed body is inflated to here.
///
/// A small body can name a very large one, so the inflation is bounded before it is run: a
/// body that names more than this is left unread rather than expanded into memory. It is a
/// ceiling on this layer's own work — a request whose body inflates past what the transport
/// accepts is refused by the transport, which reads the body before any layer here does.
pub const MAX_INFLATED_BYTES: usize = 16 * 1024 * 1024;

/// Whether `req` states that its body travelled gzipped — asked as the reader that has already
/// read this body asks it ([`states_gzip`]).
///
/// Every value of the header is read, not only the first: `Content-Encoding` may arrive as
/// repeated fields as well as one list, and the codings applied to the body are all of them
/// together.
#[must_use]
pub fn declares_gzip(req: &RtRequest) -> bool {
    req.headers()
        .get_all(CONTENT_ENCODING_HEADER)
        .any(states_gzip)
}

/// Whether a `Content-Encoding` header VALUE states gzip at all — the WIDE reading, which a
/// layer re-reading a body asks because it must not read as the document a body the reader
/// before it inflated.
///
/// It is the union of the two ways such a value is read: the coding as a TOKEN of the list
/// ([`names_gzip`]), and the coding's name found anywhere in the value, which is how a reader
/// scanning the header for it reads one. Matched without regard to case, because a content
/// coding is named case-insensitively on the wire. The union costs nothing where it is wrong:
/// a body that does not inflate is read as it ARRIVED ([`decoded`]), so widening the reading
/// can only add a reading of a body, never take one away.
#[must_use]
pub fn states_gzip(declared: &str) -> bool {
    // Scanned over the bytes rather than over a lowercased copy: this is asked of every
    // content-coding value of every re-read, and the answer needs no allocation.
    names_gzip(declared)
        || declared
            .as_bytes()
            .windows(GZIP.len())
            .any(|window| window.eq_ignore_ascii_case(GZIP.as_bytes()))
}

/// Whether a `Content-Encoding` header VALUE names gzip among its codings: the coding as a
/// TOKEN of the comma-separated list, without regard to case.
///
/// The STRICT reading, for a layer that undoes a coding a client declared — there a value
/// naming some other coding whose name happens to carry this one must not be taken for it.
#[must_use]
pub fn names_gzip(declared: &str) -> bool {
    declared
        .split(',')
        .any(|coding| coding.trim().eq_ignore_ascii_case(GZIP))
}

/// The body of `req` with its content coding undone: the bytes as they arrived for a body
/// that travelled uncompressed, and the INFLATED bytes for one that travelled gzipped.
///
/// A body that STATES a coding and does not inflate under it — bytes that are not a stream, or
/// a stream naming more than [`MAX_INFLATED_BYTES`] — is read as it ARRIVED. That is what makes
/// reading the header widely ([`states_gzip`]) harmless in both directions: a body the reader
/// before this one inflated is inflated here too, and a body it did NOT inflate, under a
/// coding spelling only this reading recognises, still reads as the document the client sent
/// instead of as nothing at all.
///
/// `None` is the answer only for a body that cannot be read as bytes at all, which is a body
/// this layer has no reading of to state anything about.
#[must_use]
pub fn decoded(req: &RtRequest) -> Option<Cow<'_, [u8]>> {
    let body = req.body().bytes()?;
    if !declares_gzip(req) {
        return Some(Cow::Borrowed(body));
    }
    Some(inflated(body).map_or(Cow::Borrowed(body), Cow::Owned))
}

/// The bytes a gzip stream carries, or `None` for bytes that are not one, or that name more
/// than [`MAX_INFLATED_BYTES`].
#[must_use]
pub fn inflated(compressed: &[u8]) -> Option<Vec<u8>> {
    inflated_within(compressed, MAX_INFLATED_BYTES)
}

/// The same, bounded by a ceiling of the caller's own: what a layer whose own request bound is
/// smaller than [`MAX_INFLATED_BYTES`] inflates a body within, so the bound a service accepts
/// uncompressed is the bound it inflates to.
#[must_use]
pub fn inflated_within(compressed: &[u8], ceiling: usize) -> Option<Vec<u8>> {
    use ::std::io::Read as _;

    // One byte past the ceiling is read, so a body AT the ceiling is read whole and a larger
    // one is told apart from it rather than silently truncated.
    let read_to = u64::try_from(ceiling).unwrap_or(u64::MAX).saturating_add(1);
    let mut carried: Vec<u8> = Vec::new();
    ::flate2::read::GzDecoder::new(compressed)
        .take(read_to)
        .read_to_end(&mut carried)
        .ok()?;
    (carried.len() <= ceiling).then_some(carried)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `payload` as a gzip stream — what a client that compresses its request body sends.
    fn gzipped(payload: &[u8]) -> Vec<u8> {
        use ::std::io::Write as _;

        let mut writer =
            ::flate2::write::GzEncoder::new(Vec::new(), ::flate2::Compression::default());
        writer.write_all(payload).expect("the stream is written");
        writer.finish().expect("the stream is finished")
    }

    /// One request carrying `body`, stating each of `encodings` as a content-coding header of
    /// its own — so a row can state the codings as one list or as repeated fields, which is
    /// how they arrive on the wire.
    fn request(encodings: &[&str], body: Vec<u8>) -> RtRequest {
        let mut req = RtRequest::new(::aws_smithy_types::body::SdkBody::from(body));
        for encoding in encodings {
            req.headers_mut()
                .append(CONTENT_ENCODING_HEADER, (*encoding).to_string());
        }
        req
    }

    /// One row of the reading below: a body as it TRAVELS under the codings it states, and the
    /// bytes a second reader of it sees.
    struct Row {
        case: &'static str,
        /// The content-coding headers the request carries, one value each.
        encodings: &'static [&'static str],
        /// The body as it arrives on the wire.
        travels: Vec<u8>,
        /// The bytes a reader sees, or `None` for a body it has no reading of.
        read: Option<Vec<u8>>,
    }

    /// RULE: a body states the same bytes to a second reader whichever content coding it
    /// travelled under — the bytes themselves where none was applied or none could be undone,
    /// and the bytes the stream carries where gzip was.
    ///
    /// The rows differ along what the rule generalises over: whether a coding is stated, how it
    /// is spelled (the token alone, among a list, across repeated headers, in another case, as
    /// part of another coding's name), whether the body really travelled under it, and what the
    /// body carries (a document, an empty document, bytes that are not a stream).
    #[test]
    fn a_body_reads_the_same_whichever_coding_it_travelled_under() {
        let document = br#"{"maxResults":"ten"}"#.to_vec();
        let rows: Vec<Row> = vec![
            Row {
                case: "no coding stated",
                encodings: &[],
                travels: document.clone(),
                read: Some(document.clone()),
            },
            Row {
                case: "gzip stated",
                encodings: &["gzip"],
                travels: gzipped(&document),
                read: Some(document.clone()),
            },
            Row {
                case: "gzip stated in another case",
                encodings: &["GZIP"],
                travels: gzipped(&document),
                read: Some(document.clone()),
            },
            Row {
                case: "gzip stated among a list of codings",
                encodings: &["identity, gzip"],
                travels: gzipped(&document),
                read: Some(document.clone()),
            },
            Row {
                case: "the codings stated as repeated headers",
                encodings: &["identity", "gzip"],
                travels: gzipped(&document),
                read: Some(document.clone()),
            },
            Row {
                // The reader that read this body before scans the value for the coding's
                // name, so a value CARRYING it inflates there and must inflate here too.
                case: "the coding's name inside another token",
                encodings: &["x-gzip-ish"],
                travels: gzipped(&document),
                read: Some(document.clone()),
            },
            // ... and the other direction: a body that travelled UNCOMPRESSED under a coding
            // spelling only this reading recognises is read as it arrived, so widening the
            // reading never costs a body its reading.
            Row {
                case: "a plain body under the coding in another case",
                encodings: &["GZIP"],
                travels: document.clone(),
                read: Some(document.clone()),
            },
            Row {
                case: "a plain body under the coding's name inside another token",
                encodings: &["x-gzip-ish"],
                travels: document.clone(),
                read: Some(document.clone()),
            },
            Row {
                case: "a coding that is not gzip",
                encodings: &["identity"],
                travels: document.clone(),
                read: Some(document.clone()),
            },
            Row {
                case: "an empty body under no coding",
                encodings: &[],
                travels: Vec::new(),
                read: Some(Vec::new()),
            },
            Row {
                case: "an empty document gzipped",
                encodings: &["gzip"],
                travels: gzipped(b"{}"),
                read: Some(b"{}".to_vec()),
            },
            Row {
                case: "gzip stated over bytes that are not a stream",
                encodings: &["gzip"],
                travels: document.clone(),
                read: Some(document.clone()),
            },
        ];
        for Row {
            case,
            encodings,
            travels,
            read: expected,
        } in rows
        {
            let req = request(encodings, travels);
            let read = decoded(&req).map(|bytes| bytes.to_vec());
            assert_eq!(
                read,
                expected,
                "case {case:?}: expected {:?}, got {:?}",
                expected.as_deref().map(String::from_utf8_lossy),
                read.as_deref().map(String::from_utf8_lossy)
            );
        }
    }

    /// RULE: whatever a body carries, gzipping it and stating the coding leaves a second
    /// reader with exactly the bytes it carried — a round trip over bodies spanning the
    /// sizes and shapes a request body takes.
    #[test]
    fn inflating_a_gzipped_body_round_trips_whatever_it_carries() {
        // The sizes span one byte, a document, and a body larger than a gzip window, so a
        // multi-block stream is inflated whole rather than to its first block.
        let bodies: Vec<Vec<u8>> = vec![
            b"{}".to_vec(),
            br#"{"filter":{"actions":[{"key":"SEVERITY","matchOption":"EQUALS","values":["WARNING"]}]}}"#
                .to_vec(),
            vec![b'a'; 1],
            vec![b'b'; 100_000],
            (0..=255u8).cycle().take(70_000).collect(),
        ];
        for body in bodies {
            let req = request(&["gzip"], gzipped(&body));
            let read = decoded(&req).map(|bytes| bytes.to_vec());
            assert_eq!(
                read.as_deref(),
                Some(body.as_slice()),
                "case {} bytes: expected the body back, got {:?} bytes",
                body.len(),
                read.as_deref().map(<[u8]>::len)
            );
        }
    }

    /// RULE: a body that inflates past the ceiling it is read within is not inflated at all,
    /// while one that reaches that ceiling is inflated whole.
    ///
    /// Read at a caller's own small ceiling, each side of it, so the boundary is asserted
    /// without inflating this module's own 16 MiB one; the last pair pins that the ceiling
    /// [`inflated`] applies IS this module's, by reading a body each side of a ceiling the
    /// module states rather than a number restated here.
    #[test]
    fn a_body_past_the_ceiling_is_left_unread() {
        // (case, the ceiling, the body's size, whether it is read)
        let rows = [
            ("well inside a small ceiling", 1_024, 10, true),
            ("at a small ceiling", 1_024, 1_024, true),
            ("one byte past a small ceiling", 1_024, 1_025, false),
            ("well past a small ceiling", 1_024, 100_000, false),
            ("a ceiling of nothing at all", 0, 1, false),
        ];
        for (case, ceiling, size, read) in rows {
            let inflated = inflated_within(&gzipped(&vec![b' '; size]), ceiling);
            assert_eq!(
                inflated.as_ref().map(Vec::len),
                read.then_some(size),
                "case {case:?}: expected {:?}, got {:?}",
                read.then_some(size),
                inflated.as_ref().map(Vec::len)
            );
        }
        // The module's own ceiling is what `inflated` applies: a body inside it is read, and
        // one past it is not.
        let inside = inflated(&gzipped(b"{}")).map(|read| read.len());
        assert_eq!(
            inside,
            Some(2),
            "case a document inside the module's ceiling: expected it read whole, got {inside:?}"
        );
        let past_it = inflated(&gzipped(&vec![b' '; MAX_INFLATED_BYTES + 1])).map(|read| read.len());
        assert_eq!(
            past_it, None,
            "case a body one byte past the module's ceiling: expected it left unread, got \
             {past_it:?}"
        );
    }

    /// RULE: the STRICT reading names gzip only where the token is one of the value's codings,
    /// whatever case it is spelled in and whatever else the list carries; the WIDE reading
    /// states it wherever the coding's name appears at all.
    #[test]
    fn the_two_readings_of_the_header_differ_only_inside_another_token() {
        // (the header value, whether the token reading names it, whether the wide one does)
        let rows = [
            ("gzip", true, true),
            ("GZIP", true, true),
            ("GzIp", true, true),
            (" gzip ", true, true),
            ("identity, gzip", true, true),
            ("gzip, identity", true, true),
            ("identity", false, false),
            ("deflate", false, false),
            ("", false, false),
            // A token gzip is only PART of is a different coding to the strict reading, and
            // is the coding to a reader that scans the value for its name.
            ("x-gzip-ish", false, true),
            ("X-GZIP-ISH", false, true),
        ];
        for (declared, names, states) in rows {
            assert_eq!(
                names_gzip(declared),
                names,
                "case {declared:?}: expected names_gzip = {names}, got {}",
                names_gzip(declared)
            );
            assert_eq!(
                states_gzip(declared),
                states,
                "case {declared:?}: expected states_gzip = {states}, got {}",
                states_gzip(declared)
            );
        }
    }
}
