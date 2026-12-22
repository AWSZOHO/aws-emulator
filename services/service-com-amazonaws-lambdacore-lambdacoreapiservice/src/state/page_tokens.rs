// SPDX-License-Identifier: CC0-1.0

//! The continuation tokens this service's paginated listings hand out, and how one is told
//! from a value a caller assembled.
//!
//! A `@paginated` listing answers with an opaque `NextToken` and is handed one back on the
//! next call. The position it names travels INSIDE the token — nothing is kept on the side
//! to look up — so a listing that reads the token as a plain cursor honours ANY value of
//! that shape: a token from a listing of another collection, one from another parent, a
//! corrupted one, one a client built by hand. Each of those names a position the service
//! never offered, and what these operations model for an unusable parameter is a refusal
//! (`InvalidParameterValueException`, `@httpError 400`) rather than a page from somewhere
//! else.
//!
//! So a token carries an authenticator over its cursor, under a secret the store draws from
//! the system's randomness and never reveals: the workspace's one page-token mechanism
//! ([`PageTokenKey`]), not a scheme written here. The cursor names the SEQUENCE it belongs
//! to as well as the position in it, carried as a fixed-width digest of that sequence's
//! identity, so a token one listing minted is refused by a listing of another collection or
//! of another parent — the position would mean something else there.
//!
//! Every `NextToken` of this model travels on a QUERY PARAMETER (`@httpQuery("nextToken")`
//! on all three listings), so the authenticated bytes are rendered in lowercase hexadecimal:
//! every character of that rendering is its own in a URI's query, which a client can hand
//! back verbatim.

pub use ::service_common::page_tokens::PageTokenKey;

use ::service_common::page_tokens::scope_digest;

use crate::ops::types::InvalidParameterValueException;

/// What separates the sequence a cursor belongs to from the position in it.
///
/// The sequence travels as [`scope_digest`]'s hexadecimal rendering, which holds no colon,
/// so the first one splits the cursor whatever the position carries.
const CURSOR_SEPARATOR: char = ':';

/// The `NextToken` a listing of `scope` hands back to resume at `position`.
///
/// `scope` is the identity of the sequence being walked — the collection, and the parent it
/// was taken under — and `position` is the key the next page starts at.
pub fn issued_token(key: &PageTokenKey, scope: &str, position: &str) -> String {
    ::hex::encode(key.mint(&cursor(scope, position)))
}

/// The position a listing of `scope` resumes at for `token`, or `None` for any value this
/// store did not mint for that same sequence.
///
/// The authenticator is checked first, so a value no key of this store signed never reaches
/// the comparison; a token this store DID mint for another sequence is refused next, on the
/// digest it carries.
pub fn resumed_at(key: &PageTokenKey, scope: &str, token: &str) -> Option<String> {
    let authenticated = ::hex::decode(token).ok()?;
    let cursor = key.cursor_of(&authenticated)?;
    let (issued_for, position) = cursor.split_once(CURSOR_SEPARATOR)?;
    (issued_for == scope_digest(scope)).then(|| position.to_string())
}

/// What a token carries under its authenticator: which sequence it was issued for, and where
/// in that sequence the next page starts.
fn cursor(scope: &str, position: &str) -> String {
    format!("{}{CURSOR_SEPARATOR}{position}", scope_digest(scope))
}

/// What a `NextToken` this store did not issue for this listing is refused with.
///
/// The whole sentence is fixed text: a token is opaque, so there is nothing in it to state
/// back to the caller, and echoing the value would report a position the service never
/// offered as if it had.
pub fn invalid_page_token() -> InvalidParameterValueException {
    super::invalid_parameter(INVALID_PAGE_TOKEN.to_string())
}

/// That sentence.
pub const INVALID_PAGE_TOKEN: &str = "Invalid pagination token";

/// The sequence `ListRuntimes` walks: every runtime of this account and Region.
pub const RUNTIME_LISTING: &str = "runtimes";

/// The sequence `ListRuntimeVersions` walks under the runtime named `runtime`.
pub fn version_listing(runtime: &str) -> String {
    format!("runtimes/{runtime}/versions")
}

/// The sequence `ListRuntimeAliases` walks under the runtime named `runtime`.
pub fn alias_listing(runtime: &str) -> String {
    format!("runtimes/{runtime}/aliases")
}

#[cfg(test)]
mod tests {
    //! The rule this module settles: a cursor comes back only out of a token THIS store
    //! minted for THIS sequence.

    use super::*;

    /// RULE: a position round-trips through a token of its own listing, and nothing else
    /// does — not a token of another sequence, not one minted under another store's key.
    ///
    /// The rows span the sequences this service pages (the runtime listing and a child
    /// listing of each of two different parents) and the positions a key of this tree can
    /// hold (the shortest `RuntimeName`, one carrying the punctuation the name pattern
    /// admits, and the 128 characters `RuntimeName`'s `@length` admits at most).
    #[test]
    fn a_position_comes_back_only_out_of_a_token_this_store_minted_for_this_listing() {
        let key = PageTokenKey::new();
        let other_store = PageTokenKey::new();
        let scopes = [
            ("the runtime listing", RUNTIME_LISTING.to_string()),
            ("one runtime's versions", version_listing("held")),
            ("another runtime's versions", version_listing("other")),
            ("one runtime's aliases", alias_listing("held")),
        ];
        let positions = [
            ("the shortest name", "ab".to_string()),
            ("a name with punctuation", "a_b.c-d9".to_string()),
            ("the longest name", "n".repeat(128)),
        ];

        for (scope_case, scope) in &scopes {
            for (position_case, position) in &positions {
                let case = format!("{scope_case}, {position_case}");
                let issued = issued_token(&key, scope, position);
                assert!(
                    issued.bytes().all(|glyph| glyph.is_ascii_alphanumeric()),
                    "case {case:?}: a token travels on a query parameter, so every \
                     character of it is its own there, got {issued:?}"
                );
                assert_eq!(
                    resumed_at(&key, scope, &issued).as_deref(),
                    Some(position.as_str()),
                    "case {case:?}: a token this listing minted resumes at the position it \
                     was minted for, got {:?}",
                    resumed_at(&key, scope, &issued)
                );
                assert!(
                    resumed_at(&other_store, scope, &issued).is_none(),
                    "case {case:?}: a token minted under another store's key names no \
                     position"
                );
                for (foreign_case, foreign) in &scopes {
                    if foreign == scope {
                        continue;
                    }
                    assert!(
                        resumed_at(&key, foreign, &issued).is_none(),
                        "case {case:?}: a token of this listing names no position in \
                         {foreign_case:?}"
                    );
                }
            }
        }
    }

    /// RULE: a value a caller assembled names no position, however exactly it has a minted
    /// token's shape.
    #[test]
    fn a_value_the_store_did_not_mint_names_no_position() {
        let key = PageTokenKey::new();
        let shaped = ::hex::encode(
            [
                &[0_u8; ::service_common::page_tokens::AUTHENTICATOR_BYTES][..],
                cursor(RUNTIME_LISTING, "held").as_bytes(),
            ]
            .concat(),
        );
        let rows = [
            ("an empty value", String::new()),
            ("a plain runtime name", "held".to_string()),
            ("text outside the token alphabet", "not a token!!".to_string()),
            ("a rendering of too few bytes", ::hex::encode([1_u8, 2, 3])),
            (
                "a minted token's shape with a zero authenticator",
                shaped.clone(),
            ),
            (
                "a minted token's shape with its last character changed",
                format!("{}0", &shaped[..shaped.len() - 1]),
            ),
        ];
        for (case, token) in &rows {
            assert!(
                resumed_at(&key, RUNTIME_LISTING, token).is_none(),
                "case {case:?}: expected no position, got {:?}",
                resumed_at(&key, RUNTIME_LISTING, token)
            );
        }
    }
}
