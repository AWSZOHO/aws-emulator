// SPDX-License-Identifier: CC0-1.0

//! WHETHER the bytes a viewer put on the connection are an HTTP request MESSAGE at all, and
//! what the edge answers bytes that are not — the reading an address of this plane takes
//! BEFORE any request exists to serve.
//!
//! Every other decision of this plane is made about a request: which distribution it addressed,
//! which behaviour matched it, whether the viewer is admitted. This one is made about the
//! MESSAGE, and it is made first, because a viewer that wrote an invalid request line, a field
//! line nothing can read as one, or a `Content-Length` that states no length has sent nothing
//! a request can be read out of. CloudFront answers such a viewer itself, at the edge, with the
//! status for a request the server cannot process "due to something that is perceived to be a
//! client error" (RFC 9110 §15.5.1) — and that answer NAMES the edge in its `Server`, which is
//! what tells a client the refusal was the edge's own and not the origin's.
//!
//! The head is read by `httparse`, the HTTP/1.x head parser the server behind this address is
//! itself built on, rather than by anything written here; what is written here is which of its
//! outcomes mean the message cannot be read at all:
//!
//! * a request line or a field line the parser refuses — the invalid framing itself;
//! * a method, a request target, a field name or a field value the HTTP types of this process
//!   cannot hold, which is the same conversion the server makes of a head the parser accepted;
//! * a `Content-Length` that is no length, or two of them stating different lengths — "if a
//!   message is received without `Transfer-Encoding` and with an invalid `Content-Length`
//!   header field, then the message framing is invalid" (RFC 9112 §6.3);
//! * a `Content-Length` beside a `Transfer-Encoding`, where the two state the end of the body
//!   differently: "a server MUST respond with a 400 (Bad Request) status code and then close
//!   the connection" (RFC 9112 §6.1).
//!
//! Everything else is left to the server: a head this reading holds no room for ([`Head::Served`]
//! covers it) is one the server bounds and answers under its own rules, so no answer is invented
//! for a message this reading is simply too small to judge.

/// What the bytes read off a connection so far are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Head {
    /// Not a whole request head yet: more bytes may still complete one.
    Partial,
    /// A head the HTTP server behind this address speaks about — one this reading read as a
    /// request message, or one past what it judges at all.
    Served,
    /// Bytes that are no readable HTTP request message, which the edge answers itself.
    Unreadable,
}

/// The status CloudFront answers a viewer message it could not read as a request: the client
/// error status for a request "the server cannot or will not process ... due to something that
/// is perceived to be a client error (e.g., malformed request syntax ... or deceptive request
/// routing)" (RFC 9110 §15.5.1), which is also what RFC 9112 §6.1 names for a framing two
/// fields state differently.
pub const UNREADABLE_STATUS: u16 = 400;

/// What that answer says, in the plain text every answer an address of this plane generates
/// before the data plane carries ([`crate::state::edge_endpoint`]).
pub const UNREADABLE_MESSAGE: &str = "This request is not a readable HTTP request.\n";

/// The most bytes of one request head this reading accumulates. A head longer than this is one
/// the HTTP server behind this address bounds and answers itself, so the bound is what stops a
/// viewer's head growing what is held for it here — far above the head any client sends.
pub const MAX_HEAD_BYTES: usize = 64 * 1024;

/// The most field lines of one head this reading reads, above the hundred the HTTP server
/// behind it holds: a head carrying more is past what this judges ([`Head::Served`]), and the
/// server answers it under its own bound.
const MAX_HEAD_FIELDS: usize = 128;

/// The field whose value says where a length-framed body ends.
const CONTENT_LENGTH: &str = "content-length";

/// The field whose codings say where a transfer-coded body ends.
const TRANSFER_ENCODING: &str = "transfer-encoding";

/// The request target of the asterisk form, which names the server itself rather than a
/// resource (RFC 9112 §3.2.4) and is therefore no URI.
const ASTERISK_FORM: &str = "*";

/// What `bytes`, as much of a request head as has arrived, are.
#[must_use]
pub fn read(bytes: &[u8]) -> Head {
    let mut fields = [::httparse::EMPTY_HEADER; MAX_HEAD_FIELDS];
    let mut request = ::httparse::Request::new(&mut fields);
    match request.parse(bytes) {
        Ok(::httparse::Status::Partial) => Head::Partial,
        // A head carrying more field lines than this reading holds is past what it judges: the
        // server behind this address has its own bound on them and its own answer for one.
        Err(::httparse::Error::TooManyHeaders) => Head::Served,
        Err(_) => Head::Unreadable,
        Ok(::httparse::Status::Complete(_)) => {
            let unreadable_method = request
                .method
                .is_none_or(|method| ::http::Method::from_bytes(method.as_bytes()).is_err());
            let unreadable_target = request
                .path
                .is_none_or(|target| target != ASTERISK_FORM && target.parse::<::http::Uri>().is_err());
            if unreadable_method || unreadable_target || !fields_are_readable(request.headers) {
                return Head::Unreadable;
            }
            Head::Served
        }
    }
}

/// Whether every field line of a parsed head is one the HTTP types of this process hold, and
/// whether the fields that frame the body state one ending rather than none or two.
fn fields_are_readable(fields: &[::httparse::Header<'_>]) -> bool {
    for field in fields {
        if ::http::HeaderName::from_bytes(field.name.as_bytes()).is_err()
            || ::http::HeaderValue::from_bytes(field.value).is_err()
        {
            return false;
        }
    }
    let transfer_coded = fields
        .iter()
        .any(|field| field.name.eq_ignore_ascii_case(TRANSFER_ENCODING));
    let lengths: Vec<&::httparse::Header<'_>> = fields
        .iter()
        .filter(|field| field.name.eq_ignore_ascii_case(CONTENT_LENGTH))
        .collect();
    // The two ways of saying where a body ends, stated together: the message frames its body
    // twice and a reader cannot tell which ending was meant.
    if transfer_coded && !lengths.is_empty() {
        return false;
    }
    let mut stated: Option<u64> = None;
    for field in lengths {
        let Ok(value) = ::std::str::from_utf8(field.value) else {
            return false;
        };
        // One field may carry the same length as a list, which states one ending; a list whose
        // members disagree states none.
        for part in value.split(',') {
            let Ok(length) = part.trim().parse::<u64>() else {
                return false;
            };
            if stated.is_some_and(|already| already != length) {
                return false;
            }
            stated = Some(length);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    //! The reading over bytes alone. What a VIEWER is answered is pinned end to end, over a
    //! socket to the address a distribution publishes, in
    //! `tests/all/edge_unreadable_viewer_message.rs`.

    use super::*;

    /// One row: the case, the bytes a viewer wrote, and what they are.
    type Row<'a> = (&'a str, &'a str, Head);

    /// RULE: bytes that are no readable HTTP request message are the edge's own to answer;
    /// everything the server behind the address speaks about is handed to it.
    #[test]
    fn a_viewer_message_is_read_as_what_it_is() {
        // The rows differ along WHAT about the message is unreadable — the request line, the
        // field lines, the method, the target, the framing fields — and along the messages
        // that must still reach the server: the ordinary requests, the asterisk form, and a
        // head that has not arrived whole yet.
        let cases: &[Row<'_>] = &[
            ("a request with no body", "GET / HTTP/1.1\r\nHost: d1.cloudfront.net\r\n\r\n", Head::Served),
            (
                "a length-framed request",
                "POST /p?x=1 HTTP/1.1\r\nHost: d1\r\nContent-Length: 3\r\n\r\nabc",
                Head::Served,
            ),
            (
                "the same length stated twice",
                "POST /p HTTP/1.1\r\nHost: d1\r\nContent-Length: 3\r\nContent-Length: 3\r\n\r\nabc",
                Head::Served,
            ),
            (
                "a transfer-coded request",
                "POST /p HTTP/1.1\r\nHost: d1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
                Head::Served,
            ),
            ("the asterisk form", "OPTIONS * HTTP/1.1\r\nHost: d1\r\n\r\n", Head::Served),
            ("an HTTP/1.0 request", "GET / HTTP/1.0\r\n\r\n", Head::Served),
            ("nothing yet", "", Head::Partial),
            ("a request line and no blank line", "GET / HTTP/1.1\r\nHost: d1\r\n", Head::Partial),
            ("bytes that are no request line", "not a request line\r\n\r\n", Head::Unreadable),
            ("a request line with no target", "GET\r\n\r\n", Head::Unreadable),
            ("a request line with no version", "GET /\r\n\r\n", Head::Unreadable),
            (
                "a target carrying a space",
                "GET /a b HTTP/1.1\r\nHost: d1\r\n\r\n",
                Head::Unreadable,
            ),
            (
                "a protocol that is no HTTP version",
                "GET / SPDY/3.1\r\nHost: d1\r\n\r\n",
                Head::Unreadable,
            ),
            (
                "a field name carrying a space",
                "GET / HTTP/1.1\r\nBad Field: value\r\n\r\n",
                Head::Unreadable,
            ),
            (
                "a field line with no colon",
                "GET / HTTP/1.1\r\nHost d1\r\n\r\n",
                Head::Unreadable,
            ),
            (
                "a length that is no number",
                "POST /p HTTP/1.1\r\nHost: d1\r\nContent-Length: three\r\n\r\nabc",
                Head::Unreadable,
            ),
            (
                "a negative length",
                "POST /p HTTP/1.1\r\nHost: d1\r\nContent-Length: -1\r\n\r\n",
                Head::Unreadable,
            ),
            (
                "two lengths stating different endings",
                "POST /p HTTP/1.1\r\nHost: d1\r\nContent-Length: 3\r\nContent-Length: 4\r\n\r\nabc",
                Head::Unreadable,
            ),
            (
                "a length beside a transfer coding",
                "POST /p HTTP/1.1\r\nHost: d1\r\nContent-Length: 6\r\n\
                 Transfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
                Head::Unreadable,
            ),
        ];
        for (case, message, expected) in cases {
            let actual = read(message.as_bytes());
            assert_eq!(
                actual, *expected,
                "case {case:?} ({message:?}): expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// A head carrying more field lines than this reading holds is the server's to bound, not
    /// this reading's to refuse: the bound is this reading's own ([`MAX_HEAD_FIELDS`]).
    #[test]
    fn a_head_past_the_fields_this_reading_reads_is_left_to_the_server() {
        let mut message = String::from("GET / HTTP/1.1\r\nHost: d1.cloudfront.net\r\n");
        for field in 0..=MAX_HEAD_FIELDS {
            message.push_str(&format!("X-Field-{field}: value\r\n"));
        }
        message.push_str("\r\n");
        let actual = read(message.as_bytes());
        assert_eq!(
            actual,
            Head::Served,
            "case a head past the field bound: expected it to be left to the server, got \
             {actual:?}"
        );
    }

    /// The reading cannot depend on HOW the bytes arrived: one message fed a byte at a time is
    /// partial until the blank line that ends its head, and then what it is.
    #[test]
    fn a_message_read_in_pieces_is_read_as_the_whole_message() {
        for (case, message, expected) in [
            (
                "a readable request",
                "GET /object HTTP/1.1\r\nHost: d1.cloudfront.net\r\n\r\n",
                Head::Served,
            ),
            (
                "an unreadable field line",
                "GET /object HTTP/1.1\r\nBad Field: value\r\n\r\n",
                Head::Unreadable,
            ),
        ] {
            let bytes = message.as_bytes();
            for upto in 0..bytes.len() {
                let actual = read(&bytes[..upto]);
                assert!(
                    actual == Head::Partial || actual == expected,
                    "case {case:?} at {upto} of {} bytes: expected {:?} or a partial head, got \
                     {actual:?}",
                    bytes.len(),
                    expected
                );
            }
            let actual = read(bytes);
            assert_eq!(
                actual, expected,
                "case {case:?} read whole: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
