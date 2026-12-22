// SPDX-License-Identifier: CC0-1.0

//! What a read answered NOT MODIFIED reports ABOUT the object, beside the validators of the
//! representation the caller already holds.
//!
//! A read whose `If-None-Match` or `If-Modified-Since` shows the caller's copy is the current one
//! is answered 304 with no content at all — "the server generating a 304 response MUST NOT
//! generate content" (RFC 9110 §15.4.5) — but a 304 is not an empty answer: it is how a cache
//! REFRESHES what it holds, so the same section requires the server to "generate any of the
//! following header fields that would have been sent in a 200 (OK) response to the same request:
//! Content-Location, Date, ETag, and Vary; Cache-Control and Expires", and "the stored response
//! is updated with the new field values" (RFC 9111 §4.3.4).
//!
//! RULE: a 304 reports the same METADATA about the version it resolved as the 200 would, minus
//! the fields that describe the content it does not send. The caching directives the object was
//! stored with (`Cache-Control`, `Expires`), the user-defined metadata it holds (the
//! `x-amz-meta-` pairs) and the count of its tags are properties of the version rather than of
//! the body, so a caller revalidating a cached copy refreshes them; `Content-Type`,
//! `Content-Length`, `Content-Range` and the other `Content-*` fields describe the
//! representation this answer carries none of, so they are not reported.
//!
//! The values are the ones the matching read reports ([`super::reported_metadata_value`] and
//! [`super::reported_header_value`]), so the 200 and the 304 about one version cannot state its
//! metadata two ways.

use super::Object;

/// The header the tag count travels on, which `GetObjectOutput$TagCount` binds
/// (`smithy_query(query="operation",operation="GetObject")` reports
/// `TagCount: {httpHeader: "x-amz-tagging-count"}`).
pub const TAG_COUNT_HEADER: &str = "x-amz-tagging-count";

/// The header the stored `Expires` travels on, which `GetObjectOutput$Expires` binds (same
/// query: `Expires: {httpHeader: "Expires"}`).
pub const EXPIRES_HEADER: &str = "expires";

/// The headers a [`crate::service::wire::NOT_MODIFIED_STATUS`] answer carries ABOUT `object`, as
/// `(name, value)` pairs — see the rule above.
///
/// Each pair is reported only for an object that HAS the thing it states: an object stored with
/// no caching directive carries no `Cache-Control`, one with no pairs carries no `x-amz-meta-`
/// header, and "the number of tags, if any, on the object" (`GetObjectOutput$TagCount`) is no
/// count at all for an object with no tag set — exactly as on the served read.
#[must_use]
pub fn not_modified_object_headers(object: &Object) -> Vec<(String, String)> {
    let mut headers: Vec<(String, String)> = Vec::new();
    for (header, stored) in [
        (super::CACHE_CONTROL_HEADER, object.cache_control.as_deref()),
        (EXPIRES_HEADER, object.expires.as_deref()),
    ] {
        if let Some(value) = stored {
            headers.push((header.to_string(), super::reported_header_value(value)));
        }
    }
    if let Some(count) = object.tag_count() {
        headers.push((TAG_COUNT_HEADER.to_string(), count.to_string()));
    }
    headers.extend(object.metadata.iter().map(|(name, value)| {
        (
            format!("{}{name}", super::METADATA_HEADER_PREFIX),
            super::reported_metadata_value(value),
        )
    }));
    headers
}
