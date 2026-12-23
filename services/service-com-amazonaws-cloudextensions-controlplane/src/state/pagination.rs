// SPDX-License-Identifier: CC0-1.0

//! The `nextToken` this service's listings hand out, and the reading of one handed back.
//!
//! A continuation token is opaque: the caller reads no position out of it and hands it
//! back verbatim. The position travels INSIDE it, under the authenticator the workspace's
//! one page-token key puts over it ([`::service_common::page_tokens::PageTokenKey`], held
//! on this store and drawn from the system's randomness), so a value a caller assembled
//! names no position at all and is refused rather than served from — a page this service
//! never offered is not a page.
//!
//! A cursor names a position in ONE sequence, so it carries the identity of the sequence
//! it was issued over — the collection, the region, and the filter in force — as a
//! fixed-width digest ([`::service_common::page_tokens::scope_digest`]). A token issued
//! for one listing therefore names no position in another's.
//!
//! The authenticated bytes are rendered in lowercase hexadecimal, because that is the
//! alphabet the modelled `NextToken` admits (`^[A-Za-z0-9_-]+$`): base64, the other
//! rendering the workspace has, carries three characters that pattern refuses, so a token
//! written in it could not be handed back at all.

use ::service_common::page_tokens::{scope_digest, PageTokenKey};

/// The separator between a cursor's two parts: the digest of the sequence the token was
/// issued over, and the position in it. A unit separator, which neither a digest nor any
/// id this service mints can contain.
const CURSOR_SEPARATOR: char = '\u{1f}';

/// The sequence a `ListExtensions` page walks. The catalog is one published set for the
/// whole partition, so the scope carries nothing of the request.
pub fn extensions_scope() -> String {
    "extensions".to_string()
}

/// The sequence a `ListExtensionVersions` page walks: the releases of ONE extension, under
/// the version selector the request carried (none of it for a request that carried no
/// selector).
///
/// The extension's id as the CATALOG spells it, so a token issued for one extension's
/// releases names no position in another's, and the selector as the request wrote it, so a
/// token issued over a filtered listing names no position in an unfiltered one.
pub fn extension_versions_scope(extension_id: &str, selector: Option<&str>) -> String {
    format!(
        "extension-versions{CURSOR_SEPARATOR}{extension_id}{CURSOR_SEPARATOR}{}",
        selector.unwrap_or_default()
    )
}

/// The sequence a `ListProfiles` page walks: the profiles of ONE region, under the `name`
/// filter the request carried (none of it for a request that carried no filter).
pub fn profiles_scope(region: &str, name_filter: Option<&str>) -> String {
    format!(
        "profiles{CURSOR_SEPARATOR}{region}{CURSOR_SEPARATOR}{}",
        name_filter.unwrap_or_default()
    )
}

/// The sequence a `ListProfileEntries` page walks: the entries of ONE profile, named by
/// the region that profile lives in and by the profile's own id.
///
/// The ID rather than the identifier the request carried, because a profile is ONE
/// collection however it is addressed: a token issued for a listing that named the profile
/// by name resumes the same walk when the next page names it by id.
pub fn profile_entries_scope(region: &str, profile_id: &str) -> String {
    format!("profile-entries{CURSOR_SEPARATOR}{region}{CURSOR_SEPARATOR}{profile_id}")
}

/// How many items a listing puts in one page, for a request that asked for
/// `max_results` of them.
///
/// The server's own decision: a request that asks for nothing is served
/// [`super::MAX_PAGE_SIZE`], and anything it does ask for is clamped into
/// `1..=MAX_PAGE_SIZE`, so no allocation a listing makes is sized by the request. The
/// modelled `@range(1..100)` already refuses a value outside that, but no listing here
/// depends on it.
pub fn page_size(max_results: Option<i32>) -> usize {
    max_results
        .and_then(|asked| usize::try_from(asked).ok())
        .map_or(super::MAX_PAGE_SIZE, |asked| {
            asked.clamp(1, super::MAX_PAGE_SIZE)
        })
}

/// The `nextToken` that resumes the listing of `scope` at `position` (inclusive).
pub fn next_token(key: &PageTokenKey, scope: &str, position: &str) -> String {
    ::hex::encode(key.mint(&format!(
        "{}{CURSOR_SEPARATOR}{position}",
        scope_digest(scope)
    )))
}

/// The position `token` resumes the listing of `scope` at, or `None` for any value this
/// store did not issue for that same listing: text that is not lowercase hexadecimal, bytes
/// whose authenticator does not match the cursor they travel with, a token minted by
/// another store, and a token issued over another sequence.
///
/// The caller refuses such a token rather than restarting its listing at some other
/// position.
pub fn token_position(key: &PageTokenKey, scope: &str, token: &str) -> Option<String> {
    if !token
        .chars()
        .all(|character| matches!(character, '0'..='9' | 'a'..='f'))
    {
        return None;
    }
    let cursor = key.cursor_of(&::hex::decode(token).ok()?)?;
    let (digest, position) = cursor.split_once(CURSOR_SEPARATOR)?;
    match digest == scope_digest(scope) {
        true => Some(position.to_string()),
        false => None,
    }
}
