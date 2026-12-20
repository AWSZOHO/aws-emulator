// SPDX-License-Identifier: CC0-1.0

//! Which CLASS of token a `Logins` entry of this service presents — an identity token, or
//! another token of the same sign-in — and the one class a federation admits.
//!
//! An entry keyed by a provider whose logins are OpenID Connect identity tokens
//! ([`IdentityPool::presents_identity_token`]) carries that provider's IDENTITY TOKEN:
//! "Amazon Cognito user pool: `cognito-idp.<region>.amazonaws.com/<YOUR_USER_POOL_ID>`"
//! (`smithy_query(query="doc",shape="GetIdInput",member="Logins")`) names the issuer, and
//! what federates one of its users is the token stating who that user IS. One sign-in of
//! such a provider hands back more than one token — "your user's ID token" beside "your
//! user's access token" and the refresh token
//! (`smithy_query(query="shape",shape="AuthenticationResultType")`, the Amazon Cognito user
//! pools model) — and they are not interchangeable: the access token of a session is what
//! its holder calls an API with and names no federated user, so it is no identity token and
//! authorizes nothing here, however live the session behind it is.
//!
//! The token itself says which class it is. A token of this family states its class in the
//! `token_use` claim ([`TOKEN_CLASS_CLAIM`]) — the claim a user pool's minting writes
//! `access` into an access token and `id` into an identity token — so a value stating any
//! class other than the identity one ([`IDENTITY_TOKEN_CLASS`]) is refused for what it is,
//! with the sentence a value that is no OpenID Connect identity token carries
//! ([`super::INVALID_OPEN_ID_CONNECT_TOKEN_MESSAGE`]), and no identity is resolved, linked
//! or minted from it. A value stating NO class is left to the readings that judge its form,
//! its issuer, its signature and the pool's trust: which classes a provider's tokens come
//! in, and what it calls them, is that provider's own.
//!
//! Read from the presented value through [`::service_common::jwt::read_unsecured`], the
//! claim-set reading that leaves the signature judgement out, as every other reading of a
//! presented token's claims here is — and only ever to REFUSE, so nothing is granted on an
//! unverified signature.

use std::collections::HashMap;

use super::{IdentityPool, LoginProviderRefusal};

/// The claim a token of the Amazon Cognito family states its CLASS in: the `token_use` the
/// user pools service's minting writes `access` into an access token and `id` into an
/// identity token.
const TOKEN_CLASS_CLAIM: &str = "token_use";

/// The one class that IS an identity token: the value `token_use` carries in the identity
/// token of a sign-in, the token a federation of that user is made with.
const IDENTITY_TOKEN_CLASS: &str = "id";

impl IdentityPool {
    /// Why one `Logins` entry presents a token of the WRONG CLASS, if so: the entry is keyed
    /// by a provider whose logins are identity tokens, and the value states itself to be a
    /// token of another class — an access or a refresh token of the same sign-in.
    pub(super) fn refuse_wrong_token_class(
        &self,
        provider_name: &str,
        token: &str,
    ) -> Option<LoginProviderRefusal> {
        if !self.presents_identity_token(provider_name) {
            return None;
        }
        presented_token_class(token)
            .is_some_and(|class| class != IDENTITY_TOKEN_CLASS)
            .then_some(LoginProviderRefusal::NotAnIdentityToken)
    }

    /// Why the `Logins` map presents a token of the wrong class, if any entry of it does —
    /// the entries decided in provider-name order, the stable order every reading of a
    /// presented map here is made in, so a map that breaks the rule in two places is refused
    /// the same way every time.
    pub(super) fn refuse_wrong_token_classes(
        &self,
        logins: &HashMap<String, String>,
    ) -> Option<LoginProviderRefusal> {
        let mut presented: Vec<(&String, &String)> = logins.iter().collect();
        presented.sort();
        presented
            .into_iter()
            .find_map(|(provider_name, token)| self.refuse_wrong_token_class(provider_name, token))
    }
}

/// The class `token` states, when it is a readable token stating one at all.
fn presented_token_class(token: &str) -> Option<String> {
    ::service_common::jwt::read_unsecured(token)
        .ok()
        .and_then(|read| read.claim_str(TOKEN_CLASS_CLAIM).map(ToString::to_string))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A compact JWS of `claims`, unsigned-looking but of the compact form the reading takes:
    /// three dot-separated base64url segments, which is what a presented login is.
    fn token(claims: &::serde_json::Value) -> String {
        let segment = |value: &::serde_json::Value| {
            ::service_common::jwt::encode_base64url(
                &::serde_json::to_vec(value).expect("the segment serializes"),
            )
        };
        format!(
            "{}.{}.{}",
            segment(&::serde_json::json!({"alg": "RS256", "kid": "k1"})),
            segment(claims),
            "c2lnbmF0dXJl"
        )
    }

    /// WHICH class a presented value states, over the classes a token of this family carries
    /// and the values that state none.
    #[test]
    fn a_presented_token_states_its_class_in_its_claim_set() {
        // (case, the value presented, the class it states)
        let rows: &[(&str, String, Option<&str>)] = &[
            (
                "an identity token",
                token(&::serde_json::json!({"token_use": "id", "sub": "s"})),
                Some("id"),
            ),
            (
                "an access token",
                token(&::serde_json::json!({"token_use": "access", "sub": "s"})),
                Some("access"),
            ),
            (
                "a refresh token",
                token(&::serde_json::json!({"token_use": "refresh"})),
                Some("refresh"),
            ),
            (
                "a token stating no class",
                token(&::serde_json::json!({"sub": "s"})),
                None,
            ),
            (
                "a class that is not text",
                token(&::serde_json::json!({"token_use": 7})),
                None,
            ),
            ("a value that is no token at all", "opaque".to_string(), None),
        ];

        for (case, presented, expected) in rows {
            let actual = presented_token_class(presented);
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
