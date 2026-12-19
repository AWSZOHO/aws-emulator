// SPDX-License-Identifier: CC0-1.0

//! The page token this API hands a caller back, and the ceiling it applies to one a
//! caller sends in.
//!
//! RULE: Amazon EKS bounds the `nextToken` a request may carry at
//! [`MAX_NEXT_TOKEN_LEN`] characters and refuses a longer one as a malformed parameter
//! in its own sentence ([`next_token_too_long_message`]), before it asks whether the
//! token is one it issued. The ceiling is a property of the PARAMETER, so it holds
//! wherever a request carries one — which is where this service applies it: once
//! before dispatch for every `nextToken` bound to the query string
//! ([`crate::service::page_token_ceiling`]), and in the one listing that takes the
//! member in its body.
//!
//! The add-on listing's own token is WIDER than that ceiling
//! ([`ADDON_PAGE_TOKEN_LEN`]), so a caller that asks that listing for a bounded page
//! and sends the token back is refused by the ceiling: the add-on listing is walked
//! unpaged, and this is the recorded behaviour of that listing rather than a failure to
//! page. The position a token carries, and the check that only the listing that minted
//! a token honours it, are the same for every listing of this service
//! ([`super::encode_scoped_page_token`]).
//!
//! WHICH SENTENCE a listing states the refusal of a token it did not issue in belongs to
//! the API PLANE serving it, not to the service: the pod identity plane's is
//! [`POD_IDENTITY_INVALID_NEXT_TOKEN_MESSAGE`], the cluster-management plane's
//! [`super::INVALID_NEXT_TOKEN_MESSAGE`], the Kubernetes access-entry plane's
//! [`super::ACCESS_ENTRY_INVALID_NEXT_TOKEN_MESSAGE`] and the capability API's
//! [`super::CAPABILITY_INVALID_NEXT_TOKEN_MESSAGE`].

use sha2::{Digest, Sha256};

use super::{encode_scoped_page_token, ADDONS_LISTING};

/// The longest `nextToken` a request of this API may carry.
///
/// The number is the one this API states in its own refusal of a longer one, which is
/// the only place the limit is published.
pub const MAX_NEXT_TOKEN_LEN: usize = 512;

/// The sentence a `nextToken` longer than [`MAX_NEXT_TOKEN_LEN`] is refused with: fixed
/// text whose one variable part is the LIMIT, interpolated from the constant rather than
/// written into the sentence, and no echo of the token the request carried.
#[must_use]
pub fn next_token_too_long_message() -> String {
    format!("The nextToken parameter should not be greater than {MAX_NEXT_TOKEN_LEN} characters.")
}

/// Whether `token` is longer than the ceiling this API applies to the member.
///
/// Measured in CHARACTERS, which is what the sentence states; a token is an opaque
/// identifier a caller echoes back, so it is judged as the text it arrived as.
#[must_use]
pub fn next_token_too_long(token: &str) -> bool {
    token.chars().count() > MAX_NEXT_TOKEN_LEN
}

/// The sentence a listing of the POD IDENTITY plane refuses a `nextToken` it did not
/// issue with.
///
/// That plane states the member with its definite article and no terminal stop, which is
/// neither the cluster-management plane's sentence
/// ([`super::INVALID_NEXT_TOKEN_MESSAGE`]) nor either of the other two planes'. Entirely
/// fixed text: the offending token is not echoed.
pub const POD_IDENTITY_INVALID_NEXT_TOKEN_MESSAGE: &str = "The nextToken is not valid or expired";

/// How wide the page token the ADD-ON listing mints is.
///
/// What is known of that width is a RELATION, not a measurement: the token the add-on
/// listing hands out does not fit back through the ceiling this API applies to an
/// inbound `nextToken` ([`MAX_NEXT_TOKEN_LEN`]), so a caller that sends it back is
/// refused for its length and reads the installed add-ons of a cluster in one unpaged
/// listing instead. It is therefore expressed as the ceiling plus a margin rather than
/// as a number of its own, so the two can never fall out of step and no recorded token's
/// length is written here.
pub const ADDON_PAGE_TOKEN_LEN: usize = MAX_NEXT_TOKEN_LEN + 84;

/// The page token the add-on listing mints after reporting `last_returned`.
///
/// It carries the position the same way every listing of this service does
/// ([`super::encode_scoped_page_token`] in the [`ADDONS_LISTING`] scope) and is filled
/// out to [`ADDON_PAGE_TOKEN_LEN`] characters, the width this listing's tokens have. The
/// filler is derived from the position itself, so one call's token is another call's
/// token for the same position and nothing about it is random.
#[must_use]
pub fn encode_addon_page_token(last_returned: &str) -> String {
    let mut token = encode_scoped_page_token(ADDONS_LISTING, last_returned);
    while token.len() < ADDON_PAGE_TOKEN_LEN {
        let filler = hex::encode(Sha256::digest(token.as_bytes()));
        token.push_str(&filler);
    }
    token.truncate(ADDON_PAGE_TOKEN_LEN);
    token
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the ceiling is a bound on the token's length alone, and the sentence states
    /// the limit and nothing of the request.
    #[test]
    fn only_a_token_past_the_ceiling_is_too_long() {
        // (case, the token as sent, whether the ceiling refuses it)
        let rows: [(&str, String, bool); 6] = [
            ("no token at all", String::new(), false),
            ("a short token", "deadbeefdeadbeef".to_string(), false),
            (
                "a token at the ceiling",
                "9".repeat(MAX_NEXT_TOKEN_LEN),
                false,
            ),
            (
                "one character past the ceiling",
                "9".repeat(MAX_NEXT_TOKEN_LEN + 1),
                true,
            ),
            (
                "a token the add-on listing minted",
                encode_addon_page_token("coredns"),
                true,
            ),
            (
                "a token of multi-byte characters past the ceiling",
                "é".repeat(MAX_NEXT_TOKEN_LEN + 1),
                true,
            ),
        ];

        for (case, token, refused) in rows {
            assert_eq!(
                next_token_too_long(&token),
                refused,
                "case {case:?}: expected next_token_too_long == {refused} for a token of {} \
                 characters",
                token.chars().count()
            );
        }

        let sentence = next_token_too_long_message();
        assert_eq!(
            sentence, "The nextToken parameter should not be greater than 512 characters.",
            "the sentence states the published limit, got {sentence:?}"
        );
    }

    /// RULE: the add-on listing's token carries the position it resumes after and is as
    /// wide as that listing's tokens are — wider than the ceiling, and the same token for
    /// the same position.
    #[test]
    fn the_addon_listing_mints_a_token_of_its_own_width() {
        for position in ["coredns", "kube-proxy", "a", &"n".repeat(63)] {
            let token = encode_addon_page_token(position);
            assert_eq!(
                token.len(),
                ADDON_PAGE_TOKEN_LEN,
                "case {position:?}: expected a token of {ADDON_PAGE_TOKEN_LEN} characters, got \
                 {}",
                token.len()
            );
            assert!(
                next_token_too_long(&token),
                "case {position:?}: the listing's own token is past the ceiling the API \
                 applies to one sent back"
            );
            assert!(
                token.starts_with(&encode_scoped_page_token(ADDONS_LISTING, position)),
                "case {position:?}: the token carries this listing's own position, got {token:?}"
            );
            assert_eq!(
                token,
                encode_addon_page_token(position),
                "case {position:?}: the same position mints the same token"
            );
        }
    }
}
