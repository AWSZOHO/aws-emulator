// SPDX-License-Identifier: CC0-1.0

//! The reading this plane makes of a USER's bearer token — the OAuth 2.0 token a caller
//! presents when it asks for a workload access token on behalf of a user.
//!
//! `GetWorkloadAccessTokenForJWT` is handed `userToken`, "the OAuth 2.0 token issued by the
//! user's identity provider", and its modelled `UnauthorizedException` (HTTP 401) is the one
//! thrown "when the JWT bearer token is invalid or not found for OAuth bearer token based
//! access". So the token is a value to be VALIDATED before anything is minted from it, never
//! a value to be trusted: a presented token the plane cannot accept earns that refusal, and
//! no workload access token is minted and no issuance recorded.
//!
//! What can be decided here, and what cannot:
//!
//! * the FORM is decided by the tree's one reading of a compact JWS
//!   ([`::service_common::jwt::read`]): three base64url segments, a JOSE header naming a
//!   signing algorithm, a JSON claim set — and not the UNSECURED form of RFC 7515 §6, which
//!   is a token no issuer signed. A value inside the modelled `@pattern` (three
//!   `.`-separated runs of base64url characters) can still be none of that, which is why the
//!   refusal class is this one rather than `ValidationException`;
//! * the WINDOW is decided from the token's own claims ([`::service_common::jwt::CompactJws::outside_window`],
//!   RFC 7519 §4.1.4/§4.1.5): a token whose `exp` has passed, whose `nbf` has not yet
//!   arrived, or that names no expiry at all is not one this plane accepts;
//! * the SUBJECT the token speaks for is its `sub` claim (RFC 7519 §4.1.2), which is the
//!   user a token minted from it acts on behalf of. A token naming no subject identifies no
//!   user, so it is not a token this call can act on;
//! * the SIGNATURE is decided whenever the issuer that minted the token is one this
//!   emulator SERVES, because the key set that issuer publishes is then held in this same
//!   process ([`issuer_key_set`]): the check is the one RFC 7515 §5.2 defines
//!   ([`::service_common::jwt::verify`]), so a token whose signature is not the one its
//!   issuer produced over the header and claims it presents is refused as its own class.
//!   For an issuer OUTSIDE the emulator there is no key here to check any signature
//!   against — that key is published at that issuer's own key-set endpoint and this emulator
//!   makes no outbound connection to fetch one — so such a token is judged by every rule its
//!   own value decides and nothing here reports its signature as verified. A claim read out
//!   of a presented token is evidence for REFUSING it, never for granting anything beyond
//!   the user it names.

use std::time::SystemTime;

use ::service_common::jwt;

/// The Amazon Cognito user-pool service, which is the OIDC issuer this emulator SERVES: a
/// pool holds the key set its tokens are verified against in its own store in this same
/// engine ([`issuer_key_set`]).
use ::service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as user_pools;

/// Why a presented user token is not one this plane accepts, with the sentence AWS refuses
/// each class with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserTokenRefusal {
    /// The token's own validity window has run out: `now` is at or after its `exp`.
    Expired,
    /// The issuer the token names is one this emulator serves, and the signature the token
    /// presents is not one that issuer produced over the header and claims it carries.
    InvalidSignature,
    /// The token is not one this plane can read and act on: not a compact JWS carrying a
    /// JSON claim set, one nothing signed, one outside its window for any other reason, or
    /// one naming no subject.
    Invalid,
}

/// The fixed text AWS refuses an EXPIRED bearer token with. It carries no request- or
/// state-derived part: the token's own instants are not quoted back, and neither is the
/// token.
pub const EXPIRED_USER_TOKEN_MESSAGE: &str = "Token has expired";

/// The fixed text AWS refuses a bearer token it cannot accept for any other reason with —
/// the class its own documentation words as the JWT bearer token being invalid. The
/// presented value is NOT quoted back: it is a bearer credential of the user, so a refusal
/// never echoes it.
pub const INVALID_USER_TOKEN_MESSAGE: &str = "Invalid JWT token";

/// The fixed text AWS refuses a bearer token whose SIGNATURE is not its issuer's with. Like
/// the two above it carries no request- or state-derived part, and it never echoes the
/// presented token.
pub const INVALID_USER_TOKEN_SIGNATURE_MESSAGE: &str = "Invalid Signature for bearerToken";

impl UserTokenRefusal {
    /// The sentence this refusal is worded with.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::Expired => EXPIRED_USER_TOKEN_MESSAGE,
            Self::InvalidSignature => INVALID_USER_TOKEN_SIGNATURE_MESSAGE,
            Self::Invalid => INVALID_USER_TOKEN_MESSAGE,
        }
    }
}

/// The user a presented token speaks for, when the token is one this plane accepts at `now`.
///
/// `Ok(subject)` is the token's `sub` claim — the user a workload access token minted from
/// this call acts on behalf of. `Err` is the class the call is refused as, which the handler
/// answers in its modelled `UnauthorizedException`; see the module docs for what is decided
/// and what is not. `engine` is the shared engine the key set of an issuer this emulator
/// serves is read from.
pub fn user_of_presented_token<Eng: Send + Sync + 'static>(
    engine: &Eng,
    presented: &str,
    now: SystemTime,
) -> Result<String, UserTokenRefusal> {
    // A presentation prefix is not part of the token, so it is stripped before the token is
    // read — the one reading of that prefix in the tree.
    let presented = jwt::without_bearer_scheme(presented);
    let token = jwt::read(presented).map_err(|_defect| UserTokenRefusal::Invalid)?;
    // WHO signed it is decided before what it claims is acted on, wherever that is decidable
    // at all: the signature is over the header and claims the token presents, so a token
    // carrying any other signature is not the one its issuer minted.
    if !signature_is_its_issuers(engine, &token, presented) {
        return Err(UserTokenRefusal::InvalidSignature);
    }
    if let Some(defect) = token.outside_window(now) {
        return Err(match defect {
            // The one class AWS words with its own sentence; every other way a window can
            // fail is the invalid-token class.
            jwt::WindowDefect::Expired => UserTokenRefusal::Expired,
            jwt::WindowDefect::NotYetValid | jwt::WindowDefect::NoExpiry => {
                UserTokenRefusal::Invalid
            }
        });
    }
    token
        .claim_str(SUBJECT_CLAIM)
        .map(str::trim)
        .filter(|subject| !subject.is_empty())
        .map(str::to_string)
        .ok_or(UserTokenRefusal::Invalid)
}

/// Whether the signature `presented` carries is the one the issuer `token` names produced
/// over it.
///
/// `true` for a token whose issuer publishes no key set in this process — nothing about such
/// a token's signature is decided here, so nothing is refused for it — and for one the
/// check could not be MADE for, under an algorithm or a published key no verifier here
/// reads: a check that was not made says nothing about the token either. `false` only when
/// the issuer's own published set says no key of it signed this value.
fn signature_is_its_issuers<Eng: Send + Sync + 'static>(
    engine: &Eng,
    token: &jwt::CompactJws,
    presented: &str,
) -> bool {
    let Some(issuer) = token.claim_str(jwt::ISSUER_CLAIM) else {
        return true;
    };
    let Some(key_set) = issuer_key_set(engine, issuer) else {
        return true;
    };
    !matches!(
        jwt::verify(presented, &key_set),
        Err(jwt::SignatureDefect::Invalid | jwt::SignatureDefect::UnknownKey)
    )
}

/// The key set `issuer` publishes, read from the service that OWNS that issuer in this same
/// shared engine, or `None` when nothing in this process publishes one for it.
///
/// A verifier checks a token against the key its header names in the key set the token's
/// ISSUER publishes. The issuers this emulator serves are its own Amazon Cognito user pools:
/// each publishes its key set at `<iss>/.well-known/jwks.json` and holds it in the
/// user-pool service's state in this engine — the one store that endpoint serves it from —
/// so the set is read from there rather than fetched over a network this emulator never
/// leaves. Only PUBLIC key parameters are read: no private key material crosses this seam.
///
/// The same reading STS, Verified Permissions and the OIDC token service make of a presented
/// token (`state::web_identity::published_key_set`, `state::token::published_key_set`,
/// `state::trusted_identity::emulated_issuer`): a shared crate cannot hold it, because the
/// user-pool crate that answers it already depends on `service-common`, so each verifying
/// service reaches the owning store itself.
///
/// LOCK ORDER: this takes the user-pool service's state lock and nothing else, and holds no
/// other lock while it does.
fn issuer_key_set<Eng: Send + Sync + 'static>(
    engine: &Eng,
    issuer: &str,
) -> Option<::serde_json::Value> {
    let pools = user_pools::state::service_state(engine)?;
    // A user pool's issuer URL ends in the pool's own id, which is how the pool that
    // publishes a key set is found; the whole URL still has to agree, because a pool answers
    // only for an issuer it publishes — one naming an endpoint this emulator serves that
    // pool at, which is the pool's own reading.
    let issuer = issuer.trim().trim_end_matches('/');
    let pool_id = issuer.rsplit('/').next()?.to_string();
    let pools = pools.lock();
    let pool = pools.pool(&pool_id)?;
    pool.publishes_issuer(issuer).then(|| pool.jwks())
}

/// The claim naming "the principal that is the subject of the JWT" (RFC 7519 §4.1.2) — the
/// user an on-behalf-of token speaks for.
const SUBJECT_CLAIM: &str = "sub";

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// An unsecured compact JWS carrying `claims`, which is the form a test can build
    /// without a signing key.
    fn unsecured(claims: &::serde_json::Value) -> String {
        format!(
            "{}.{}.",
            jwt::encode_base64url(br#"{"alg":"none","typ":"JWT"}"#),
            jwt::encode_base64url(claims.to_string().as_bytes())
        )
    }

    /// A compact JWS whose header names a signing algorithm and whose signature segment
    /// carries bytes — the form a caller presents as its identity provider's token. Nothing
    /// signed it, and nothing here claims otherwise.
    fn presented(claims: &::serde_json::Value) -> String {
        format!(
            "{}.{}.{}",
            jwt::encode_base64url(br#"{"alg":"RS256","typ":"JWT","kid":"k1"}"#),
            jwt::encode_base64url(claims.to_string().as_bytes()),
            jwt::encode_base64url(b"not-a-signature")
        )
    }

    /// RULE: a token inside its own window naming a subject is accepted and answers that
    /// subject; every other presented value is refused, and only an expired one is refused
    /// as the expiry class.
    ///
    /// Every row here names an issuer this emulator serves no key set for — or none at all —
    /// so what each row is judged by is its FORM, its WINDOW and its SUBJECT. The signature
    /// class is driven against a pool that really minted the token in
    /// `tests/all/presented_token_signature.rs`.
    #[test]
    fn only_a_readable_token_inside_its_window_names_a_user() {
        let engine = ::engine::InMemoryEngine::new();
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let seconds = 1_800_000_000_i64;
        let cases: Vec<(&str, String, Result<String, UserTokenRefusal>)> = vec![
            (
                "inside its window",
                presented(&::serde_json::json!({
                    "sub": "user-1",
                    "iat": seconds - 60,
                    "exp": seconds + 60,
                })),
                Ok("user-1".to_string()),
            ),
            (
                "an opaque subject",
                presented(&::serde_json::json!({
                    "sub": "a3f1c0de-0000-4a1b-9c2d-5e6f70819203",
                    "exp": seconds + 1,
                })),
                Ok("a3f1c0de-0000-4a1b-9c2d-5e6f70819203".to_string()),
            ),
            (
                "presented under the bearer scheme",
                format!(
                    "Bearer {}",
                    presented(&::serde_json::json!({"sub": "user-2", "exp": seconds + 60}))
                ),
                Ok("user-2".to_string()),
            ),
            (
                "expired a moment ago",
                presented(&::serde_json::json!({"sub": "user-1", "exp": seconds - 1})),
                Err(UserTokenRefusal::Expired),
            ),
            (
                "expiring at this very instant",
                presented(&::serde_json::json!({"sub": "user-1", "exp": seconds})),
                Err(UserTokenRefusal::Expired),
            ),
            (
                "not yet valid",
                presented(&::serde_json::json!({
                    "sub": "user-1",
                    "nbf": seconds + 60,
                    "exp": seconds + 120,
                })),
                Err(UserTokenRefusal::Invalid),
            ),
            (
                "naming no expiry",
                presented(&::serde_json::json!({"sub": "user-1"})),
                Err(UserTokenRefusal::Invalid),
            ),
            (
                "naming no subject",
                presented(&::serde_json::json!({"exp": seconds + 60})),
                Err(UserTokenRefusal::Invalid),
            ),
            (
                "unsecured, so nothing signed it",
                unsecured(&::serde_json::json!({"sub": "user-1", "exp": seconds + 60})),
                Err(UserTokenRefusal::Invalid),
            ),
            (
                "three segments that are not base64url JSON",
                "abc.def.ghi".to_string(),
                Err(UserTokenRefusal::Invalid),
            ),
            (
                "naming an issuer this emulator serves no key set for",
                presented(&::serde_json::json!({
                    "sub": "user-1",
                    "iss": "https://idp.example.com/",
                    "exp": seconds + 60,
                })),
                Ok("user-1".to_string()),
            ),
        ];

        for (case, token, expected) in cases {
            let read = user_of_presented_token(&engine, &token, now);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// RULE: each refusal class carries AWS's own fixed sentence for it, no two classes are
    /// worded alike, and no sentence quotes the presented token back.
    #[test]
    fn each_refusal_class_carries_its_own_fixed_sentence() {
        // (the class, the fixed text AWS refuses it with)
        let classes = [
            (UserTokenRefusal::Expired, "Token has expired"),
            (
                UserTokenRefusal::InvalidSignature,
                "Invalid Signature for bearerToken",
            ),
        ];
        for (class, expected) in classes {
            assert_eq!(
                class.message(),
                expected,
                "case {class:?}: expected the fixed text of its class, got {:?}",
                class.message()
            );
        }
        let every = [
            UserTokenRefusal::Expired,
            UserTokenRefusal::InvalidSignature,
            UserTokenRefusal::Invalid,
        ];
        for class in every {
            let same = every
                .iter()
                .filter(|other| other.message() == class.message())
                .count();
            assert_eq!(
                same, 1,
                "case {class:?}: expected a sentence of its own, got {same} classes wording \
                 {:?}",
                class.message()
            );
        }
    }
}
