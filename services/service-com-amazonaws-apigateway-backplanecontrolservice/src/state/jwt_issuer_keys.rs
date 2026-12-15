// SPDX-License-Identifier: CC0-1.0

//! The signing keys the ISSUERS a `JWT` authorizer trusts publish, and the cross-check of
//! the algorithms that authorizer declares against them.
//!
//! `defaultAlgorithms` is "the signing algorithms that the authorizer accepts, applied to
//! every issuer" (`JwtConfigurationInput$defaultAlgorithms`), and `jwksUri` is "the JSON Web
//! Key Set (JWKS) URI that API Gateway resolved from the issuer's OpenID Connect discovery
//! document" (`JwtIssuer$jwksUri`) — so a declaration is checked against the issuer's key
//! set at WRITE time: the authorizer verifies a presented token by finding, in the set the
//! issuer publishes, the key the token's `kid` names and checking the signature under the
//! token's `alg` (`::service_common::jwt::verify`). An issuer whose key set holds no signing
//! key with a key id for any algorithm the authorizer declares could therefore verify no
//! token of that issuer at all, so the write is refused rather than stored as an authorizer
//! nothing could ever authorize through ([`invalid_issuer`]).
//!
//! WHICH issuers are checked are the ones whose key set is resolvable: a key set is resolved
//! by DEREFERENCING the issuer, and the issuers this process can dereference are the ones it
//! SERVES itself — a user pool of the emulated user-pool service publishes its key set under
//! its own issuer ([`published_key_set`]). Nothing is fetched off the host, so an issuer this
//! emulator does not serve resolves no key set and the clause is not applied to it: the
//! authorizer is stored with the declaration as written, exactly as before this check
//! existed.
//!
//! Both writers of the member apply it — the create judges the record it would store and
//! `UpdateAuthorizer` the record its patches produced — for the reason
//! [`crate::ops::create_authorizer::require_members_of_type`] records: the rule holds of the
//! record however it came to look that way.
//!
//! Nothing here is written: the issuer's pool is READ for the public key set it publishes.

use std::collections::BTreeSet;

use super::jwt_authorizer::JwtConfigurationEntry;

/// The JWK member a published key carries its key id in (RFC 7517 §4.5): the name a verifier
/// finds the key a token's header points at by (`::service_common::jwt::verify`).
const JWK_KEY_ID: &str = "kid";

/// The member a published key names the algorithm it is used with in (RFC 7517 §4.4), which
/// is the `alg` a token signed under that key carries.
const JWK_ALGORITHM: &str = "alg";

/// The member a published key names the public-key use it is published for in
/// (RFC 7517 §4.2).
const JWK_USE: &str = "use";

/// The `use` of a key published to VERIFY signatures (RFC 7517 §4.2) — the only kind a
/// token's signature is checked under. An entry naming no use at all is restricted to
/// neither, so it counts as a signing key too.
const SIGNATURE_KEY_USE: &str = "sig";

/// The signing algorithms `key_set` offers a key for: the `alg` of every entry of the
/// published document that IS a signing key and carries a key id.
///
/// An entry without a key id is no key an authorizer can name a token's `kid` against, one
/// published for another use verifies no signature, and one naming no algorithm says nothing
/// about which algorithm it may be used with — so none of the three offers an algorithm.
#[must_use]
pub fn offered_signing_algorithms(key_set: &::serde_json::Value) -> BTreeSet<String> {
    let keys = key_set
        .get("keys")
        .and_then(::serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    keys.iter()
        .filter(|jwk| {
            jwk.get(JWK_KEY_ID)
                .and_then(::serde_json::Value::as_str)
                .is_some_and(|key_id| !key_id.is_empty())
        })
        .filter(|jwk| {
            jwk.get(JWK_USE)
                .and_then(::serde_json::Value::as_str)
                .is_none_or(|key_use| key_use == SIGNATURE_KEY_USE)
        })
        .filter_map(|jwk| jwk.get(JWK_ALGORITHM).and_then(::serde_json::Value::as_str))
        .map(str::to_string)
        .collect()
}

/// The key set the issuer `issuer` publishes, as this process resolves it, and `None` for an
/// issuer this emulator does not serve.
///
/// The issuers it serves are the user pools of the emulated user-pool service, each of which
/// publishes its key set under its own issuer; that service answers which keys one of its
/// pools publishes
/// ([`::service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state::published_pool_key_set`]),
/// so the pool a declared issuer names is read the same way the data plane reads the pool a
/// presented token names ([`crate::service::invoke::cognito_user_pools`]).
///
/// LOCK ORDER: this takes the user-pool service's state lock and nothing else — the order
/// this service's handlers already take, since nothing in that service reads this one's
/// state.
pub fn published_key_set<Eng: Send + Sync + 'static>(
    engine: &Eng,
    issuer: &str,
) -> Option<::serde_json::Value> {
    ::service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state::
        published_pool_key_set(engine, issuer)
}

/// WHERE the issuer `issuer` publishes that key set, as this process resolves it, and `None`
/// for an issuer this emulator does not serve.
///
/// This is the `jwksUri` a read of the authorizer reports: "the JSON Web Key Set (JWKS) URI
/// that API Gateway resolved from the issuer's OpenID Connect discovery document"
/// (`JwtIssuer$jwksUri`) — so where the document is RESOLVED, the locator is the one that
/// document announces, which for an issuer this emulator serves is an address this emulator
/// answers on. A client handed it can fetch the keys the authorizer was judged against.
///
/// LOCK ORDER: as [`published_key_set`].
pub fn published_jwks_uri<Eng: Send + Sync + 'static>(engine: &Eng, issuer: &str) -> Option<String> {
    ::service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::state::
        published_pool_jwks_uri(engine, issuer)
}

/// Refuse a declaration naming an issuer whose published key set offers no signing key for
/// any algorithm it declares, or answer `Ok` for one every resolvable issuer of which offers
/// one — and for one whose issuers this emulator does not serve.
///
/// The issuers are judged in the order they were declared, so the refusal names the FIRST
/// issuer at fault: "the signing algorithms ... applied to every issuer" holds of each of
/// them, and the caller's remedy is stated about the one that broke it.
pub fn require_issuers_offer_declared_algorithms<Eng: Send + Sync + 'static>(
    engine: &Eng,
    configuration: Option<&JwtConfigurationEntry>,
) -> Result<(), String> {
    let Some(configuration) = configuration else {
        return Ok(());
    };
    for issuer in &configuration.issuers {
        let Some(key_set) = published_key_set(engine, &issuer.issuer) else {
            continue;
        };
        let offered = offered_signing_algorithms(&key_set);
        if !configuration
            .default_algorithms
            .iter()
            .any(|algorithm| offered.contains(algorithm.as_str()))
        {
            return Err(invalid_issuer(
                &issuer.issuer,
                &configuration.default_algorithms,
            ));
        }
    }
    Ok(())
}

/// The refusal for an issuer whose key set offers no signing key for any declared algorithm.
///
/// The FIXED TEXT is the whole sentence but two values: the issuer URL, as the request
/// declared it, and the algorithms it declared, in the order it declared them, separated by
/// commas. API Gateway states what the issuer's document would have to publish for the
/// declaration to be servable, so the caller can tell which half to change.
#[must_use]
pub fn invalid_issuer(issuer: &str, declared: &[String]) -> String {
    format!(
        "Invalid issuer: {issuer}. Issuer's JSON Web Key Set should have a signing key with \
         a key ID for at least one of these algorithms: {}.",
        declared.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    use ::serde_json::{json, Value};

    use crate::state::jwt_authorizer::JwtIssuerEntry;

    /// One published key, as a key set carries it: the members a reader of the document
    /// looks at, each `None` for an entry that omits it.
    fn jwk(key_id: Option<&str>, algorithm: Option<&str>, key_use: Option<&str>) -> Value {
        let mut entry = json!({ "kty": "RSA", "n": "0vx7…", "e": "AQAB" });
        for (member, value) in [
            (JWK_KEY_ID, key_id),
            (JWK_ALGORITHM, algorithm),
            (JWK_USE, key_use),
        ] {
            if let Some(value) = value {
                entry[member] = json!(value);
            }
        }
        entry
    }

    /// RULE: a key set offers an algorithm when it holds a signing key, named by a key id,
    /// published for that algorithm.
    #[test]
    fn only_a_signing_key_with_a_key_id_offers_its_algorithm() {
        // Rows differ along what the rule generalises over: how many keys the set holds,
        // which of the three members each carries, which `use` it is published for, and a
        // document carrying no key at all.
        let rows: &[(&str, Value, &[&str])] = &[
            (
                "one signing key",
                json!({ "keys": [jwk(Some("key-1"), Some("RS256"), Some("sig"))] }),
                &["RS256"],
            ),
            (
                "two keys under two algorithms",
                json!({ "keys": [
                    jwk(Some("key-1"), Some("RS256"), Some("sig")),
                    jwk(Some("key-2"), Some("ES512"), Some("sig")),
                ] }),
                &["ES512", "RS256"],
            ),
            (
                "two keys under one algorithm",
                json!({ "keys": [
                    jwk(Some("key-1"), Some("RS256"), Some("sig")),
                    jwk(Some("key-2"), Some("RS256"), Some("sig")),
                ] }),
                &["RS256"],
            ),
            (
                "a key naming no use, which is restricted to neither",
                json!({ "keys": [jwk(Some("key-1"), Some("RS384"), None)] }),
                &["RS384"],
            ),
            (
                "a key published to encrypt, which verifies no signature",
                json!({ "keys": [jwk(Some("key-1"), Some("RS256"), Some("enc"))] }),
                &[],
            ),
            (
                "a key carrying no key id",
                json!({ "keys": [jwk(None, Some("RS256"), Some("sig"))] }),
                &[],
            ),
            (
                "a key whose key id is empty",
                json!({ "keys": [jwk(Some(""), Some("RS256"), Some("sig"))] }),
                &[],
            ),
            (
                "a key naming no algorithm",
                json!({ "keys": [jwk(Some("key-1"), None, Some("sig"))] }),
                &[],
            ),
            (
                "a signing key beside one published to encrypt",
                json!({ "keys": [
                    jwk(Some("key-1"), Some("ES256"), Some("enc")),
                    jwk(Some("key-2"), Some("ES384"), Some("sig")),
                ] }),
                &["ES384"],
            ),
            ("a set holding no key", json!({ "keys": [] }), &[]),
            ("a document with no key member at all", json!({}), &[]),
        ];
        for (case, key_set, offered) in rows {
            let expected: BTreeSet<String> = offered
                .iter()
                .map(|algorithm| (*algorithm).to_string())
                .collect();
            let actual = offered_signing_algorithms(key_set);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?} offered, got {actual:?}"
            );
        }
    }

    /// A declaration over `issuers`, accepting `algorithms`, as a handler assembles one
    /// before judging it.
    fn configuration(issuers: &[&str], algorithms: &[&str]) -> JwtConfigurationEntry {
        JwtConfigurationEntry {
            issuers: issuers
                .iter()
                .map(|issuer| JwtIssuerEntry {
                    issuer: (*issuer).to_string(),
                    audiences: vec!["api".to_string()],
                    additional_claims: Vec::new(),
                })
                .collect(),
            default_algorithms: algorithms
                .iter()
                .map(|algorithm| (*algorithm).to_string())
                .collect(),
        }
    }

    /// RULE: a declaration whose issuers this emulator does not serve resolves no key set,
    /// so no clause of it is applied — whatever it declares.
    #[test]
    fn an_issuer_this_emulator_does_not_serve_is_left_as_declared() {
        let engine = ::engine::InMemoryEngine::new();
        // Rows differ along how many issuers the declaration carries, how many algorithms it
        // accepts, and which of the published algorithms they are.
        let rows: &[(&str, &[&str], &[&str])] = &[
            ("one issuer, one algorithm", &["https://issuer.example.com"], &["RS256"]),
            (
                "one issuer, an algorithm no emulated issuer signs under",
                &["https://issuer.example.com"],
                &["ES256"],
            ),
            (
                "two issuers, two algorithms",
                &["https://one.example.com", "https://two.example.com/tenant"],
                &["ES512", "RS512"],
            ),
            ("no issuer at all", &[], &["RS256"]),
        ];
        for (case, issuers, algorithms) in rows {
            let judged = require_issuers_offer_declared_algorithms(
                &engine,
                Some(&configuration(issuers, algorithms)),
            );
            assert!(
                judged.is_ok(),
                "case {case:?}: an unresolvable issuer leaves the declaration as written, \
                 got {judged:?}"
            );
        }
        // And a record carrying no declaration at all is nothing to judge.
        let judged = require_issuers_offer_declared_algorithms(&engine, None);
        assert!(
            judged.is_ok(),
            "case \"no declaration\": there is nothing to judge, got {judged:?}"
        );
    }

    /// RULE: the refusal names the issuer at fault and the algorithms the request declared,
    /// in the order it declared them, separated by commas.
    #[test]
    fn the_refusal_names_the_issuer_and_the_declared_algorithms() {
        // Rows differ along how many algorithms were declared and which issuer URL is at
        // fault.
        let rows: &[(&str, &str, &[&str], &str)] = &[
            (
                "one algorithm",
                "https://issuer.example.com/tenant",
                &["ES256"],
                "Invalid issuer: https://issuer.example.com/tenant. Issuer's JSON Web Key \
                 Set should have a signing key with a key ID for at least one of these \
                 algorithms: ES256.",
            ),
            (
                "three algorithms, in the order declared",
                "https://other.example.com",
                &["ES512", "ES384", "RS384"],
                "Invalid issuer: https://other.example.com. Issuer's JSON Web Key Set \
                 should have a signing key with a key ID for at least one of these \
                 algorithms: ES512, ES384, RS384.",
            ),
        ];
        for (case, issuer, declared, expected) in rows {
            let declared: Vec<String> = declared
                .iter()
                .map(|algorithm| (*algorithm).to_string())
                .collect();
            let actual = invalid_issuer(issuer, &declared);
            assert_eq!(
                &actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
