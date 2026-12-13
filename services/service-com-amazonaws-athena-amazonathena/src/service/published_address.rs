// SPDX-License-Identifier: CC0-1.0

//! What every route that serves an ADDRESS this service published has in common: what makes a
//! request one of those opens, how it reads that address's path and query, and how it answers
//! one fetch of it.
//!
//! Two addresses are served this way — the notebook a session opens
//! ([`super::notebook_editor`]) and the connection endpoint of a session
//! ([`super::session_connection`]) — and both are reached the same way: a client opens a URL
//! this service published, so the request names no modelled operation and presents the grant it
//! was handed through the query. WHICH resource it may open is decided against that grant where
//! the store that minted it is, never by the shape of the address: a query field named like a
//! signature's is not an authorization, and the request's own authentication is the framework's,
//! performed before any route here runs. What such a request is answered with is therefore not
//! an API error envelope but a status with the document the address serves, or a line of text.
//!
//! ONE copy of those readings, so a change to any of them (how a segment is decoded, how a query
//! field is read) reaches every address this service publishes rather than one of them.

use aws_smithy_runtime_api::http::{Response as RtResponse, StatusCode};
use aws_smithy_types::body::SdkBody;
use smithy_server_runtime::http;

/// The method such an address is opened on.
pub const FETCH_METHOD: &str = "GET";

/// The media type an answer that is not the document the address serves carries: the address
/// is opened by a plain HTTP client rather than by an AWS SDK, so a refusal is a line of text
/// and no API error envelope.
pub const PLAIN_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

/// One answer of such a route: the bytes, their media type and their length.
pub fn answer(status: u16, media_type: &str, body: Vec<u8>) -> RtResponse {
    let length = body.len();
    let mut response = RtResponse::new(answered_status(status), SdkBody::from(body));
    response
        .headers_mut()
        .insert("content-type", media_type.to_string());
    response
        .headers_mut()
        .insert("content-length", length.to_string());
    response
}

/// A status one of these routes answers with. Every call site passes a constant, so the
/// conversion cannot fail.
fn answered_status(code: u16) -> StatusCode {
    StatusCode::try_from(code).expect("a published address answers constant statuses")
}

/// The path segments of `uri`, percent-decoded — the same view of a path the signer built the
/// URL from, so an identifier or a file name that had to be encoded names the same thing here
/// as it does in the record. Empty segments are KEPT, so a path's own trailing separator is
/// part of what a route matches on.
pub fn decoded_segments(uri: &str) -> Vec<String> {
    uri.parse::<http::Uri>()
        .map(|parsed| {
            parsed
                .path()
                .strip_prefix('/')
                .unwrap_or_default()
                .split('/')
                .map(smithy_server_runtime::percent_decode)
                .collect()
        })
        .unwrap_or_default()
}

/// The value of one query field of `uri`, percent-decoded, or `None` when the request carries
/// no such field.
pub fn query_field(uri: &str, field: &str) -> Option<String> {
    let query = uri.split_once('?').map(|(_, query)| query)?;
    query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name == field).then(|| smithy_server_runtime::percent_decode(value))
    })
}
