// SPDX-License-Identifier: CC0-1.0

//! What the two DOWNLOAD planes of this service share: the answer a fetch of an announced
//! address gets, and the question of whether a request is a pre-signed fetch at all.
//!
//! Two reads of this API hand out addresses a caller follows later — `DescribeExport`'s
//! `downloadUrl` ([`super::export_archive`]) and `DescribeBotRecommendation`'s two result URLs
//! ([`super::bot_recommendation_artifacts`]) — and each is served by a route claimed outside
//! the generated routing table. What differs between them is WHICH stored record an address
//! reaches; everything below is the same for both, so it is written once here rather than
//! copied into each route, where the two copies could drift.

use aws_smithy_runtime_api::http::{Response as RtResponse, StatusCode};
use aws_smithy_types::body::SdkBody;

/// The method an artifact is fetched on, which is the method its address was signed for.
pub(crate) const DOWNLOAD_METHOD: &str = "GET";

/// The media type the one answer of such a route that is not the artifact is served as.
pub(crate) const PLAIN_MEDIA_TYPE: &str = "text/plain; charset=utf-8";

/// The signing name every address these planes hand out is signed for, which is the one this
/// service signs as (see [`crate::service`]: the whole Lex family shares it) and the one
/// `ctx.identity().signing_name()` hands the read that signs such an address.
const SIGNING_NAME: &str = "lex";

/// One download response: the bytes, their media type and their length.
pub(crate) fn download_response(status: u16, media_type: &str, body: ::bytes::Bytes) -> RtResponse {
    let length = body.len();
    let mut response = RtResponse::new(download_status(status), SdkBody::from(body));
    response
        .headers_mut()
        .insert("content-type", media_type.to_string());
    response
        .headers_mut()
        .insert("content-length", length.to_string());
    response
}

/// A status such a route answers with. Every call site passes a constant, so the conversion
/// cannot fail.
fn download_status(code: u16) -> StatusCode {
    StatusCode::try_from(code).expect("a download plane answers constant statuses")
}

/// Whether `uri` STATES the SigV4 query presentation of a pre-signed request for this
/// service: the shared reading of that presentation
/// ([`service_common::sigv4_presentation::presigned_presentation_is_complete`]) — the
/// algorithm, a credential scope naming this service, a signature field, and a window that
/// still holds.
///
/// It is NOT the admission decision and nothing is served on it alone: the framework's own
/// request authentication VERIFIES such a request — the signature over the method, the path
/// and the query, against the emulator's own keys — before any route runs. What this adds is
/// that a request which is not a pre-signed request for THIS service at all is not served
/// from these paths, so an artifact's only address is a URL this service signed for it.
pub(crate) fn is_presigned(uri: &str) -> bool {
    let Ok(parsed) = uri.parse::<::http::Uri>() else {
        return false;
    };
    ::service_common::sigv4_presentation::presigned_presentation_is_complete(
        &parsed,
        SIGNING_NAME,
        ::std::time::SystemTime::now(),
    )
}
