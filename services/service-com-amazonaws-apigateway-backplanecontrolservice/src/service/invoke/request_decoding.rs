// SPDX-License-Identifier: CC0-1.0

//! The CONTENT CODING a request's payload declares, and the refusal a payload that does not
//! decode under it earns.
//!
//! `RestApi$minimumCompressionSize` enables "compression (with non-negative between 0 and
//! 10485760 (10M) bytes, inclusive)… on an API" and API Gateway "does not apply compression
//! or DECOMPRESSION on the payload if the payload size is smaller than the configured
//! threshold" — so the endpoint decodes a payload as well as encodes an answer, under the
//! same content codings it serves an answer under: `gzip`, `deflate` and `identity`
//! ([`super::compression`] states that set and the codings' framings).
//!
//! A payload that declares one of those codings and is NOT encoded under it cannot be
//! decoded at all, and the endpoint refuses it: HTTP 415 with an EMPTY body. So is a request
//! that declares a coding this endpoint does not decode at all — the endpoint serves the
//! codings above and no others, so a payload under any other coding is one it cannot process.
//! The refusal is
//! taken at the EDGE — before the api is resolved, before its stage, its route, its
//! authorization and its integration are read — which is why nothing of an api shapes it: no
//! developer customization of a gateway response is read for it and no sentence is written
//! in it. Whether the payload decodes is decided by DECODING it: the endpoint runs the
//! decoder the declared coding names over the bytes it received, so the refusal is that
//! decoder's own outcome rather than an inspection of the payload's first bytes.
//!
//! A payload that DOES decode is served DECODED: what the method's validator, its mapping
//! templates and its integration are given is the payload the coding stands for, under no
//! `Content-Encoding` at all, because that header describes bytes this endpoint has already
//! undone. The request AS RECEIVED is kept beside it for the one decision that is about the
//! bytes a client put on the wire — the SigV4 signature, which covers the payload as sent
//! ([`super::sigv4_authentication`]) — so decoding a signed request does not make its
//! signature one over another payload.
//!
//! Two requests have nothing to decode and are served as they arrived: one that declares
//! `identity`, which names the bytes as they already are, and one that carries NO PAYLOAD at
//! all under a coding this endpoint decodes — "compression or decompression is not applied on
//! the payload if the payload size is smaller than the configured threshold", and no payload
//! is under every threshold.

use super::*;

/// The header a request declares the coding of its payload in.
const CONTENT_ENCODING_HEADER: &str = "content-encoding";

/// The header that states how many bytes the payload is, which a decoded payload changes.
const CONTENT_LENGTH_HEADER: &str = "content-length";

/// The status API Gateway refuses a payload it cannot decode with.
const UNSUPPORTED_MEDIA_TYPE_STATUS: u16 = 415;

/// The largest payload one decoding produces: the payload limit of a request to this
/// endpoint ([`MAX_REQUEST_PAYLOAD_BYTES`]), so a small payload that would inflate without
/// bound cannot ask this process for unbounded work. A coding whose output runs past it is
/// one this endpoint did not decode.
const MAX_DECODED_BYTES: u64 = MAX_REQUEST_PAYLOAD_BYTES as u64;

/// Emulator resource guard, NOT an AWS limit: how many codings of one `Content-Encoding`
/// this endpoint undoes.
///
/// Each coding of a list is undone over the OUTPUT of the one after it, so the work a request
/// asks for is the number of codings times [`MAX_DECODED_BYTES`] — and a header may name as
/// many codings as fit in the request's header lines. The count is therefore bounded as well
/// as each output: a payload under more layers than this is one this endpoint does not
/// decode. Generous enough that no coding list a client sends in earnest reaches it (real
/// payloads carry one), and nothing within it is lost.
const MAX_DECODED_CODINGS: usize = 4;

/// What the declared coding of a request's payload makes of the request.
pub(super) enum Decoding {
    /// Nothing to undo: a request declaring no coding or `identity` alone, and one carrying
    /// no payload at all. The request is served as it arrived.
    AsReceived,
    /// The endpoint cannot process the payload under the coding the request declares — a
    /// coding it does not decode, and a payload that does not decode under one it does: the
    /// endpoint's own refusal, ready to send ([`unsupported_media_type`]).
    Refused(Box<RtResponse>),
    /// The payload DECODED: the same request under no `Content-Encoding`, carrying the bytes
    /// the coding stood for.
    Decoded(Box<RtRequest>),
}

/// What the coding `req`'s payload declares makes of the request ([`Decoding`]).
///
/// Read at the funnel every invoke enters ([`super::serve`]), beside the endpoint's own size
/// limits, because it is the ENDPOINT's reading of the request: what it refuses here cannot
/// depend on what an api or a method declares, and the size limits are applied to the bytes
/// as RECEIVED rather than to what they inflate to.
pub(super) fn decoding(req: &RtRequest) -> Decoding {
    let Some(declared) = req.headers().get(CONTENT_ENCODING_HEADER) else {
        return Decoding::AsReceived;
    };
    let codings = match declared_codings(declared) {
        // A coding this endpoint does not decode: it serves `gzip`, `deflate` and `identity`
        // and no others, so there is no payload under it the endpoint could process.
        Declared::Unsupported => return Decoding::Refused(Box::new(unsupported_media_type())),
        Declared::Nothing => return Decoding::AsReceived,
        Declared::Decodable(codings) => codings,
    };
    let Some(payload) = req.body().bytes().filter(|bytes| !bytes.is_empty()) else {
        return Decoding::AsReceived;
    };
    let Some(decoded) = decoded(payload, &codings) else {
        return Decoding::Refused(Box::new(unsupported_media_type()));
    };
    match decoded_request(req, decoded) {
        Some(request) => Decoding::Decoded(Box::new(request)),
        // A request this endpoint cannot re-present carries no payload anything could be
        // served from, so it is served as it arrived rather than refused.
        None => Decoding::AsReceived,
    }
}

/// `req` carrying `payload` under no `Content-Encoding`: the request the method's own
/// records are served from once the coding has been undone.
///
/// The header is DROPPED rather than kept, because it describes bytes that are no longer
/// the payload; `Content-Length` is restated as the decoded length for the same reason.
/// Every other part of the request travels unchanged. `None` when the request cannot be
/// re-presented at all.
fn decoded_request(req: &RtRequest, payload: Vec<u8>) -> Option<RtRequest> {
    let length = payload.len();
    let mut rebuilt = RtRequest::new(SdkBody::from(payload));
    rebuilt.set_uri(req.uri()).ok()?;
    rebuilt.set_method(req.method()).ok()?;
    for (name, value) in req.headers().iter() {
        if name.eq_ignore_ascii_case(CONTENT_ENCODING_HEADER)
            || name.eq_ignore_ascii_case(CONTENT_LENGTH_HEADER)
        {
            continue;
        }
        if let Err(refused) = rebuilt
            .headers_mut()
            .try_append(name.to_string(), value.to_string())
        {
            tracing::warn!(
                header = %name,
                error = %refused,
                "the caller's header cannot be carried onto the decoded request, and is left \
                 off it"
            );
        }
    }
    let _ = rebuilt
        .headers_mut()
        .try_insert(CONTENT_LENGTH_HEADER, length.to_string());
    Some(rebuilt)
}

/// The refusal itself: the status alone, with no body and no media type — there is no body
/// for a type to describe, because the api whose gateway responses would word one has not
/// been read.
fn unsupported_media_type() -> RtResponse {
    let mut response = RtResponse::new(
        StatusCode::try_from(UNSUPPORTED_MEDIA_TYPE_STATUS).unwrap_or(
            StatusCode::try_from(UNPLACEABLE_REFUSAL_STATUS).expect("500 is a valid status"),
        ),
        SdkBody::empty(),
    );
    let _ = response.headers_mut().try_insert(CONTENT_LENGTH_HEADER, "0");
    response
}

/// One content coding this endpoint decodes a payload under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decodable {
    /// `gzip`, the gzip framing of the DEFLATE stream (RFC 1952).
    Gzip,
    /// `deflate`, which on the wire is the zlib framing of that stream (RFC 1950), as HTTP's
    /// own content-coding registry defines the token — and which clients also send in the
    /// bare framing ([`Decodable::decode`] reads either).
    Deflate,
}

impl Decodable {
    /// The coding `token` names, or `None` for a token naming no coding this endpoint
    /// decodes. `identity` names the bytes as they are, so it decodes nothing and is not one
    /// of these.
    fn of(token: &str) -> Option<Self> {
        // The `x-` spellings are the same two codings under the names HTTP's registry lists
        // as their aliases, which clients still send.
        match token {
            "gzip" | "x-gzip" => Some(Self::Gzip),
            "deflate" | "x-deflate" => Some(Self::Deflate),
            _ => None,
        }
    }

    /// `bytes` as this coding decodes them, bounded by [`MAX_DECODED_BYTES`], or `None` when
    /// they are not a stream of this coding at all.
    fn decode(self, bytes: &[u8]) -> Option<Vec<u8>> {
        match self {
            Self::Gzip => read_to_end(::flate2::read::GzDecoder::new(bytes)),
            // A `deflate` payload is the zlib framing by the registry's definition, and the
            // bare DEFLATE stream as several clients send it; both are this coding, so both
            // decode.
            Self::Deflate => read_to_end(::flate2::read::ZlibDecoder::new(bytes))
                .or_else(|| read_to_end(::flate2::read::DeflateDecoder::new(bytes))),
        }
    }
}

/// Everything `decoder` produces, or `None` when it did not produce a whole stream or
/// produced more than [`MAX_DECODED_BYTES`].
fn read_to_end<R: ::std::io::Read>(decoder: R) -> Option<Vec<u8>> {
    let mut decoded = Vec::new();
    // One byte past the cap, so a stream that is exactly at it is still read whole and the
    // read of a larger one stops there rather than running to the end.
    let mut bounded = decoder.take(MAX_DECODED_BYTES + 1);
    ::std::io::Read::read_to_end(&mut bounded, &mut decoded).ok()?;
    (decoded.len() as u64 <= MAX_DECODED_BYTES).then_some(decoded)
}

/// What a `Content-Encoding` value names, as this endpoint reads it.
#[derive(Debug, PartialEq, Eq)]
enum Declared {
    /// Nothing this endpoint has to undo: an empty value, and one naming nothing but
    /// `identity`, which names the bytes as they already are.
    Nothing,
    /// Codings this endpoint decodes, in the order the header writes them.
    Decodable(Vec<Decodable>),
    /// At least one coding this endpoint does not decode: the endpoint serves `gzip`,
    /// `deflate` and `identity`, so a payload under any other coding is one it cannot
    /// process.
    Unsupported,
}

/// What `declared` names ([`Declared`]).
///
/// A `Content-Encoding` lists the codings applied to the payload in the order they were
/// applied, so decoding undoes them in the opposite order ([`decoded`]). A value naming even
/// one coding this endpoint does not decode is [`Declared::Unsupported`] whole: the endpoint
/// cannot undo that layer, so it cannot reach the payload under it either.
fn declared_codings(declared: &str) -> Declared {
    let mut codings: Vec<Decodable> = Vec::new();
    for token in declared.split(',') {
        let token = token.trim().to_ascii_lowercase();
        if token.is_empty() || token == IDENTITY_CODING {
            continue;
        }
        match Decodable::of(&token) {
            Some(coding) => codings.push(coding),
            None => return Declared::Unsupported,
        }
    }
    match codings.len() {
        0 => Declared::Nothing,
        // More layers than this endpoint undoes: the payload under them is one it cannot
        // reach ([`MAX_DECODED_CODINGS`]).
        count if count > MAX_DECODED_CODINGS => Declared::Unsupported,
        _within => Declared::Decodable(codings),
    }
}

/// The coding that names the bytes as they are, which decodes nothing.
const IDENTITY_CODING: &str = "identity";

/// `payload` with every coding of `codings` undone, or `None` when it is not encoded under
/// them.
///
/// The codings are undone LAST FIRST, which is the order a `Content-Encoding` list has to be
/// read in: the header "lists the encodings in the order in which they were applied".
fn decoded(payload: &[u8], codings: &[Decodable]) -> Option<Vec<u8>> {
    let mut bytes = payload.to_vec();
    for coding in codings.iter().rev() {
        bytes = coding.decode(&bytes)?;
    }
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    /// `bytes` as gzip frames them.
    fn gzipped(bytes: &[u8]) -> Vec<u8> {
        let mut encoder =
            ::flate2::write::GzEncoder::new(Vec::new(), ::flate2::Compression::default());
        encoder.write_all(bytes).expect("the encoder takes bytes");
        encoder.finish().expect("the encoder finishes")
    }

    /// `bytes` as the zlib framing of `deflate` writes them.
    fn deflated(bytes: &[u8]) -> Vec<u8> {
        let mut encoder =
            ::flate2::write::ZlibEncoder::new(Vec::new(), ::flate2::Compression::default());
        encoder.write_all(bytes).expect("the encoder takes bytes");
        encoder.finish().expect("the encoder finishes")
    }

    /// RULE: a payload declaring a coding this endpoint decodes has to BE that coding; one
    /// that is not refuses, and one that is decodes to its own bytes.
    #[test]
    fn a_declared_coding_decodes_only_the_payload_it_was_applied_to() {
        let text = br#"{"payload":"simparity"}"#.to_vec();
        // Rows differ along the declared coding and along the payload: encoded under the
        // coding, encoded under the OTHER coding, and not encoded at all.
        let cases: [(&str, &str, Vec<u8>, bool); 8] = [
            ("gzip over gzip bytes", "gzip", gzipped(&text), true),
            ("deflate over zlib bytes", "deflate", deflated(&text), true),
            (
                "gzip under its alias",
                "x-gzip",
                gzipped(&text),
                true,
            ),
            ("gzip over plain text", "gzip", text.clone(), false),
            ("deflate over plain text", "deflate", text.clone(), false),
            ("gzip over deflate bytes", "gzip", deflated(&text), false),
            (
                "a list the endpoint decodes whole",
                "gzip, gzip",
                gzipped(&gzipped(&text)),
                true,
            ),
            (
                "a list applied in the other order",
                "gzip, gzip",
                gzipped(&text),
                false,
            ),
        ];
        for (case, declared, payload, decodes) in cases {
            let Declared::Decodable(codings) = declared_codings(declared) else {
                panic!("case {case:?}: {declared:?} names a decodable coding")
            };
            let decoded = decoded(&payload, &codings);
            assert_eq!(
                decoded.is_some(),
                decodes,
                "case {case:?}: expected the payload to decode = {decodes}, got {:?}",
                decoded.as_ref().map(Vec::len)
            );
        }
    }

    /// RULE: a header value names either codings this endpoint decodes, nothing to decode at
    /// all, or a coding it does not serve — which is a payload it cannot process.
    #[test]
    fn what_a_content_encoding_value_names() {
        // Rows differ along the header value: each served coding and its alias, the
        // identity coding, a coding this endpoint does not serve, one the transport frames a
        // body with, a list mixing a served coding with an unserved one, an empty value, and
        // the count of layers the endpoint undoes with one past it.
        let cases: [(&str, Declared); 12] = [
            ("gzip", Declared::Decodable(vec![Decodable::Gzip])),
            ("GZIP", Declared::Decodable(vec![Decodable::Gzip])),
            ("deflate", Declared::Decodable(vec![Decodable::Deflate])),
            ("x-deflate", Declared::Decodable(vec![Decodable::Deflate])),
            ("identity", Declared::Nothing),
            ("", Declared::Nothing),
            ("br", Declared::Unsupported),
            ("compress", Declared::Unsupported),
            ("aws-chunked", Declared::Unsupported),
            ("gzip, br", Declared::Unsupported),
            // The count of layers this endpoint undoes, and one past it
            // ([`MAX_DECODED_CODINGS`]).
            (
                "gzip, gzip, gzip, gzip",
                Declared::Decodable(vec![
                    Decodable::Gzip,
                    Decodable::Gzip,
                    Decodable::Gzip,
                    Decodable::Gzip,
                ]),
            ),
            ("gzip, gzip, gzip, gzip, gzip", Declared::Unsupported),
        ];
        for (declared, expected) in cases {
            let actual = declared_codings(declared);
            assert_eq!(
                actual, expected,
                "case {declared:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a request the endpoint has nothing to decode for is served as it arrived — one
    /// declaring no coding or `identity`, and one with no payload; one whose payload decodes
    /// is served DECODED under no `Content-Encoding`; and one the endpoint cannot process — a
    /// payload that does not decode, and a coding it does not serve — is refused.
    #[test]
    fn what_the_declared_coding_makes_of_the_request() {
        /// What a row expects of the reading.
        #[derive(Debug, PartialEq, Eq)]
        enum Outcome {
            AsReceived,
            Decoded(String),
            Refused,
        }
        let plain = b"plain";
        // Rows differ along what the request carries: the header and the payload.
        let cases: [(&str, Option<&str>, Vec<u8>, Outcome); 7] = [
            ("no content encoding at all", None, plain.to_vec(), Outcome::AsReceived),
            (
                "identity over plain bytes",
                Some("identity"),
                plain.to_vec(),
                Outcome::AsReceived,
            ),
            (
                "a coding this endpoint does not decode",
                Some("br"),
                plain.to_vec(),
                Outcome::Refused,
            ),
            ("gzip over no payload at all", Some("gzip"), Vec::new(), Outcome::AsReceived),
            (
                "gzip over gzip bytes",
                Some("gzip"),
                gzipped(plain),
                Outcome::Decoded("plain".to_string()),
            ),
            (
                "deflate over zlib bytes",
                Some("deflate"),
                deflated(plain),
                Outcome::Decoded("plain".to_string()),
            ),
            ("gzip over plain bytes", Some("gzip"), plain.to_vec(), Outcome::Refused),
        ];
        for (case, declared, payload, expected) in cases {
            let mut req = RtRequest::new(SdkBody::from(payload));
            req.set_method("POST").expect("the verb is a verb");
            req.set_uri("https://example.test/test/report")
                .expect("the uri is a uri");
            if let Some(declared) = declared {
                let _ = req
                    .headers_mut()
                    .try_insert(CONTENT_ENCODING_HEADER, declared);
            }
            let actual = match decoding(&req) {
                Decoding::AsReceived => Outcome::AsReceived,
                Decoding::Refused(response) => {
                    assert_eq!(
                        response.status().as_u16(),
                        UNSUPPORTED_MEDIA_TYPE_STATUS,
                        "case {case:?}: expected {UNSUPPORTED_MEDIA_TYPE_STATUS}, got {}",
                        response.status().as_u16()
                    );
                    assert!(
                        response.body().bytes().unwrap_or_default().is_empty(),
                        "case {case:?}: expected an empty body, got {:?}",
                        response.body().bytes()
                    );
                    Outcome::Refused
                }
                Decoding::Decoded(decoded) => {
                    // The decoded request carries the bytes the coding stood for, under no
                    // `Content-Encoding` at all, and states their length.
                    let body = decoded.body().bytes().unwrap_or_default().to_vec();
                    assert_eq!(
                        decoded.headers().get(CONTENT_ENCODING_HEADER),
                        None,
                        "case {case:?}: expected the decoded request to declare no coding, got \
                         {:?}",
                        decoded.headers().get(CONTENT_ENCODING_HEADER)
                    );
                    assert_eq!(
                        decoded.headers().get(CONTENT_LENGTH_HEADER),
                        Some(body.len().to_string().as_str()),
                        "case {case:?}: expected the decoded length to be stated, got {:?}",
                        decoded.headers().get(CONTENT_LENGTH_HEADER)
                    );
                    match String::from_utf8(body) {
                        Ok(text) => Outcome::Decoded(text),
                        Err(error) => panic!("case {case:?}: the decoded body is not text: {error}"),
                    }
                }
            };
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
