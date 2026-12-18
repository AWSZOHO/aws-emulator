// SPDX-License-Identifier: CC0-1.0

//! What tells a `nextToken` this service ISSUED from one a caller assembled.
//!
//! Both paginated reads of this service hand back an opaque token that carries the position
//! it resumes at INSIDE it: a read may not change what a later caller sees, so there is no
//! page kept on the side to look up. A read that only checked a token's SHAPE would
//! therefore honour any string of that shape — and every part of the shape is public
//! knowledge: the version tag is a constant of this crate, the registry a list token names
//! and the parameters a search token is fingerprinted over come from the request, and the
//! record ids are in every response. A caller could then name a resume position the service
//! never offered, and what these APIs document for such a value is a refusal, not a page.
//!
//! So a token carries an AUTHENTICATOR over its own payload, computed under a secret this
//! service's store draws from the system's randomness and never reveals ([`PageTokenKey`],
//! the workspace's one implementation of this distinction, held on
//! [`super::ComAmazonawsAgentregistryAgentregistryState`]): the payload stays readable by
//! the reads that minted it, and no caller can produce a payload the key authenticates. A
//! token minted by another store — another emulator process, a restarted one — is refused
//! for the same reason.
//!
//! How the authenticated bytes are SPELLED on the wire stays this service's own, and both
//! its reads spell an opaque token hexadecimal, so [`mint`] and [`payload`] are that one
//! rendering of them.
//!
//! The same distinction decides which modelled refusal a `nextToken` that names no page
//! draws, so both reads answer one class of mistake in one shape ([`not_issued`],
//! [`not_resumable`]): a string this service never issued is no position at all and cannot be
//! parsed as one, while a token it DID issue is a well-formed value of the member it arrived
//! in that the request may not resume with — a validation failure of that field, naming the
//! member and the rule the request broke.

use super::owner::{RegistryResolution, STORE_UNAVAILABLE_MESSAGE};
use crate::ops::types::{InternalServerException, ValidationException};

pub use ::service_common::page_tokens::PageTokenKey;

/// The input member every paginated read of this service carries a resumption token in,
/// named by the field-validation refusal below.
pub const NEXT_TOKEN_MEMBER: &str = "nextToken";

/// The whole sentence a paginated read refuses a string it never issued with: such a value
/// is no position of this service at all, whichever read it was sent to, so both reads word
/// that one class one way.
pub const NOT_ISSUED_MESSAGE: &str = "nextToken is not a pagination token this service issued.";

/// The modelled `ValidationException` for a string that is no resumption token this store
/// issued — one in no shape this service mints, or one carrying no authenticator this
/// store's key accepts ([`payload`]).
///
/// Such a value names no position at all, so it cannot be PARSED as one: that is the modelled
/// `CannotParse` reason, and it names no input field that failed validation because the value
/// is not a field's value gone wrong — it is not a token.
pub fn not_issued() -> ValidationException {
    super::cannot_parse(NOT_ISSUED_MESSAGE)
}

/// The modelled `ValidationException` for a resumption token this store DID issue that the
/// request sending it may not resume with: it names the position of another request, or of
/// one whose tokens no longer name a page.
///
/// Such a token is a well-formed value of its member that broke a rule on it, which is the
/// modelled `FieldValidationFailed` reason, so the refusal names the member it arrived in and
/// states `rule` — the rule the request broke — against it. Both paginated reads answer this
/// class alike, each stating its own rule, so a caller telling "not a token at all" from "not
/// a token for this request" reads the same members from either.
pub fn not_resumable(rule: &str) -> ValidationException {
    super::field_validation(NEXT_TOKEN_MEMBER, rule)
}

/// The `nextToken` a paginated read hands back for `payload`: the authenticator this store
/// computes over it and the payload itself, hexadecimal.
pub fn mint(key: &PageTokenKey, payload: &str) -> String {
    ::hex::encode(key.mint(payload))
}

/// The payload `token` carries, or `None` for any value this store did not mint: one that
/// is not hexadecimal, one too short to carry an authenticator, one whose authenticator
/// does not match the payload it travels with, and one minted under another store's key.
///
/// The caller refuses such a token rather than resuming at some position of its own.
pub fn payload(key: &PageTokenKey, token: &str) -> Option<String> {
    key.cursor_of(&::hex::decode(token).ok()?)
}

/// The key this store mints and reads its pagination tokens under, or the calling read's
/// own modelled `InternalServerException` when this engine carries no store for this
/// service at all.
///
/// That failure is the same server fault [`super::owner::resolve`] answers for an engine
/// carrying no Agent Registry store, so it is carried in the same channel and worded in the
/// same sentence ([`STORE_UNAVAILABLE_MESSAGE`]); each read supplies only the variant it
/// carries that exception in.
pub fn token_key<Eng: Send + Sync + 'static, Refusal: RegistryResolution>(
    engine: &Eng,
) -> Result<PageTokenKey, Refusal> {
    match super::service_state(engine) {
        Some(state) => Ok(state.lock().page_token_key()),
        None => Err(Refusal::store_unavailable(InternalServerException {
            message: Some(STORE_UNAVAILABLE_MESSAGE.to_string()),
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A payload round-trips under the key that minted it, and under no other key — whatever
    /// a caller assembles in the shape this module renders.
    #[test]
    fn a_payload_is_read_back_only_under_the_key_that_minted_it() {
        let key = PageTokenKey::new();
        let another_store = PageTokenKey::new();
        // The payload forms this service's two reads carry: a list position (a registry and
        // a record id), a search position (an expiry, a count and a fingerprint), and the
        // edge forms of either — empty, and one field only.
        for case in [
            "",
            "v1:",
            "v1:abc123def456:rec000000001",
            "v1:1800000000:5:0123456789abcdef",
        ] {
            let token = mint(&key, case);
            assert_eq!(
                payload(&key, &token).as_deref(),
                Some(case),
                "case {case:?}: expected the payload back, got {:?}",
                payload(&key, &token)
            );
            assert_eq!(
                payload(&another_store, &token),
                None,
                "case {case:?}: another store's key must read no payload, got {:?}",
                payload(&another_store, &token)
            );
            // The same payload as a caller can render it: hexadecimal, with no
            // authenticator at all and behind one it made up.
            for (forged_case, forged) in [
                ("no authenticator", ::hex::encode(case)),
                (
                    "an all-zero authenticator",
                    ::hex::encode(
                        [
                            vec![0_u8; ::service_common::page_tokens::AUTHENTICATOR_BYTES]
                                .as_slice(),
                            case.as_bytes(),
                        ]
                        .concat(),
                    ),
                ),
            ] {
                assert_eq!(
                    payload(&key, &forged),
                    None,
                    "case {case:?}: a token with {forged_case} must read no payload, got {:?}",
                    payload(&key, &forged)
                );
            }
        }
    }

    /// Anything that is not hexadecimal names no payload, so a token in another encoding is
    /// refused rather than misread.
    #[test]
    fn a_token_that_is_not_this_services_rendering_names_no_payload() {
        let key = PageTokenKey::new();
        for case in ["not-a-token", "rec000000001", "ffff", "", "0"] {
            assert_eq!(
                payload(&key, case),
                None,
                "case {case:?}: expected no payload, got {:?}",
                payload(&key, case)
            );
        }
    }
}
