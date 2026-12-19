// SPDX-License-Identifier: CC0-1.0

//! The refresh-token slice of this service's state: the long-lived token
//! `CreateToken` mints, `ListTokens` reports and `DeleteToken` retires.
//!
//! A **token** is stored exactly once, keyed by the id this service mints for it,
//! beside the `ClientToken` the request that minted it carried, so a repeat of that
//! request reports the same token instead of minting a second one — the same shape
//! the license, the grant and the license configuration are held in.
//!
//! A token is RETIRED, never dropped: the read shape reports a `Status` of
//! `AVAILABLE` or `DELETED` (`smithy_query(query="shape",shape="TokenData")`), so the
//! record a delete retires stays in the store under its id, expiring at the instant it
//! was retired. That is what makes a second delete of one id answer exactly what the
//! first did, and leaves an id this service never issued the only one a delete has
//! nothing to answer for.
//!
//! The token TEXT a create answers with is derived from the stored record and from
//! nothing else ([`StoredToken::jwt`]), so the repeat of a create answers the token
//! its first call answered and two reads of an unchanged store agree.

use std::time::SystemTime;

use ::base64::Engine as _;
use ::sha2::{Digest, Sha256};

use crate::ops::types::TokenData;

use super::{
    base64url, jws, list_rejection, negative_value_message, text_rejection,
    ComAmazonawsLicensemanagerAwslicensemanagerState, EPOCH_INSTANT, MAX_COLLECTION_ENTRIES,
};

/// End-to-end coverage for the token lifecycle this module holds — see the module's
/// own header. It lives beside the record it is about rather than in the crate's
/// integration target, because the three operations share this one record.
#[cfg(test)]
mod lifecycle_tests;

/// The only token type the model declares: `TokenType` carries the single value
/// `REFRESH_TOKEN` (`smithy_query(query="shape",shape="TokenType")`), which
/// `TokenData.TokenType` also documents as "the supported value".
pub const TOKEN_TYPE_REFRESH: &str = "REFRESH_TOKEN";

/// The status a token carries from the moment `CreateToken` mints it. A minted token
/// is usable at once, so it is created in this status and owes the clock no
/// transition; it is one of the two values `TokenData.Status` documents ("The possible
/// values are `AVAILABLE` and `DELETED`").
pub const TOKEN_STATUS_AVAILABLE: &str = "AVAILABLE";

/// The status `DeleteToken` moves a token to: the other value `TokenData.Status`
/// documents.
pub const TOKEN_STATUS_DELETED: &str = "DELETED";

/// How many days after its creation a token expires when the request names no
/// `ExpirationInDays`: "Token expiration, in days, counted from token creation. The
/// default is 365 days"
/// (`smithy_query(query="doc",shape="CreateTokenRequest",member="ExpirationInDays")`).
pub const DEFAULT_TOKEN_EXPIRATION_IN_DAYS: i64 = 365;

/// Seconds in a day: the unit `ExpirationInDays` counts the expiration in.
const SECONDS_PER_DAY: i64 = 86_400;

/// How many tokens this emulator holds at once, matching the bound on the other
/// resources this store keeps: every map in it is finite, so no sequence of accepted
/// requests can grow one without end.
pub const MAX_TOKENS: usize = 500;

/// The domain tag mixed into the key a refresh token is MAC'd under, so that digest
/// cannot be confused with any other this service derives.
const REFRESH_TOKEN_DOMAIN: &str = "license-manager:refresh-token:v1";

/// The domain tag mixed into the key an access token is MAC'd under. It differs from
/// [`REFRESH_TOKEN_DOMAIN`], so the token a refresh is exchanged for is never the
/// refresh token itself however close their claims are.
const ACCESS_TOKEN_DOMAIN: &str = "license-manager:access-token:v1";

/// How long the access token a refresh token is exchanged for is valid: "Access
/// tokens are valid for one hour"
/// (`smithy_query(query="doc",shape="GetAccessToken")`), counted from the exchange.
pub const ACCESS_TOKEN_VALID_SECONDS: i64 = 3_600;

/// How this service refuses a `LicenseArn` a token mint resolves to no license of
/// its own: fixed text around the ARN the request supplied.
///
/// Like [`invalid_token_id_message`], and unlike the refusals this service states
/// as fixed text naming the member alone ([`super::INVALID_CONSUMPTION_TOKEN`]),
/// this class carries the VALUE back: the
/// ARN is the caller's own text, and naming it is what tells a caller which
/// license the token could not be minted for. The sentence is the token path's
/// own — every operation of this service words its license-ARN refusal the way
/// the recorded service words that operation's
/// ([`super::invalid_license_arn_message`] is the sentence the others state, and
/// [`super::invalid_arn_message`] the family both belong to).
pub fn invalid_token_license_arn_message(license_arn: &str) -> String {
    format!("Invalid license arn: {license_arn}.")
}

/// How License Manager states that a token id resolves to no token of its own: fixed
/// text around the id the request named.
///
/// Unlike the refusals this service states as fixed text naming the member alone
/// ([`super::INVALID_CONSUMPTION_TOKEN`]), this class
/// carries the VALUE back: the id is the caller's own text, bounded by nothing it can
/// spend, and naming it is what tells a caller which of its ids resolved nothing.
pub fn invalid_token_id_message(token_id: &str) -> String {
    format!("Invalid Token ID {token_id}.")
}

/// How this service refuses an exchange of text that is not a refresh token it minted.
///
/// Fully fixed text: the refusal names the member and the rule, and echoes no part of
/// the token presented.
pub const UNKNOWN_REFRESH_TOKEN_MESSAGE: &str =
    "Token is not a refresh token issued by License Manager.";

/// How this service refuses an exchange of a refresh token it minted but can no longer
/// exchange: one a delete has retired, or one the clock has carried past its
/// expiration.
pub const UNEXCHANGEABLE_REFRESH_TOKEN_MESSAGE: &str =
    "Token is no longer valid: it has been deleted or has expired.";

/// How this service refuses an exchange whose `TokenProperties` are not the ones the
/// presented token carries.
pub const TOKEN_PROPERTIES_MISMATCH_MESSAGE: &str =
    "TokenProperties do not match the properties present in the token.";

/// The wire name of the member a token's expiration arrives at.
pub const EXPIRATION_IN_DAYS_MEMBER: &str = "expirationInDays";

/// One stored token: every member `ListTokens` reports, plus the instant it was minted
/// at and the `ClientToken` of the request that minted it.
#[derive(Debug, Clone, Default)]
pub struct StoredToken {
    /// The minted token id: this record's store key.
    pub id: String,
    /// One of the modelled `TokenType` values.
    pub token_type: String,
    /// The ARN of the license this is a token for.
    pub license_arn: String,
    /// The IAM roles the create asked to embed in the token, EMPTY when it named
    /// none. "License Manager does not check whether the roles are in use", so they
    /// are stored as given.
    ///
    /// A set rather than an optional one: a token includes the roles it includes,
    /// and a token that includes none includes an empty set — which is what the
    /// read shape reports for it, since `TokenData.RoleArns` is the "Amazon
    /// Resource Names (ARN) of the roles included in the token" of every token.
    pub role_arns: Vec<String>,
    /// The caller's own data, absent when the create carried none.
    pub token_properties: Option<Vec<String>>,
    /// The instant this token was minted at, in whole seconds since the Unix epoch:
    /// what its expiration is counted from, and the `iat` claim of its JWT.
    pub created_at_secs: i64,
    /// The instant this token expires at, in whole seconds since the Unix epoch:
    /// [`Self::created_at_secs`] moved on by the days the create asked for.
    pub expiration_secs: i64,
    /// [`TOKEN_STATUS_AVAILABLE`] until a delete retires it,
    /// [`TOKEN_STATUS_DELETED`] from then on.
    pub status: String,
    /// The `ClientToken` of the request that minted this token, so a repeat of that
    /// request is answered from this record instead of minting another.
    pub client_token: String,
}

impl StoredToken {
    /// This record as the `TokenData` structure `ListTokens` reports.
    ///
    /// Every member of the read shape is reported for every token: the roles a
    /// token includes as a list — empty for a token that includes none, rather
    /// than skipped — and both of its calendar instants, the one it was created
    /// at beside the one it expires at.
    pub fn wire(&self) -> TokenData {
        TokenData {
            token_id: Some(self.id.clone()),
            token_type: Some(self.token_type.clone()),
            license_arn: Some(self.license_arn.clone()),
            creation_time: Some(self.creation_time()),
            expiration_time: Some(self.expiration_time()),
            token_properties: self.token_properties.clone(),
            role_arns: Some(self.role_arns.clone()),
            status: Some(self.status.clone()),
        }
    }

    /// The instant this token was created at, in the same ISO8601-UTC form this
    /// service reports every calendar instant of a token in.
    pub fn creation_time(&self) -> String {
        iso8601_from_secs(self.created_at_secs)
    }

    /// The instant this token expires at, in the form `TokenData.ExpirationTime`
    /// carries: "Token expiration time, in ISO8601-UTC format".
    pub fn expiration_time(&self) -> String {
        iso8601_from_secs(self.expiration_secs)
    }

    /// The refresh token a create answers with, "encoded as a JWT token": a compact
    /// JWS, `<header>.<claims>.<mac>` with each segment base64url, whose claims are
    /// THIS record and nothing else — so the repeat of a create answers the token its
    /// first call answered.
    ///
    /// The model documents which claim carries which member: the license ARN "is
    /// mapped to the `aud` claim of the JWT token" and the caller's `TokenProperties`
    /// are "mapped to the `amr` claim"
    /// (`smithy_query(query="doc",shape="CreateTokenRequest",member="LicenseArn")`),
    /// and the expiration the create asked for is the `exp` a JWT expires on.
    ///
    /// This emulator holds no signing key — nothing in this service verifies a token
    /// or grants anything on one — so the third segment is an HMAC-SHA256 over the
    /// first two under a key derived from the license the token is for: it makes the
    /// token self-consistent against this store, and certifies nothing.
    pub fn jwt(&self) -> String {
        let header = base64url(
            ::serde_json::json!({"alg": "HS256", "typ": "JWT"})
                .to_string()
                .as_bytes(),
        );
        jws(&header, &self.claims().to_string(), &self.jwt_key())
    }

    /// The claims this token carries: one per member the record holds. A member the
    /// record does not hold carries NO claim, so the token states what the create
    /// asked for and nothing beyond it.
    fn claims(&self) -> ::serde_json::Value {
        let mut claims = ::serde_json::Map::new();
        claims.insert("jti".to_string(), self.id.clone().into());
        claims.insert("sub".to_string(), self.id.clone().into());
        claims.insert("aud".to_string(), self.license_arn.clone().into());
        claims.insert("iat".to_string(), self.created_at_secs.into());
        claims.insert("exp".to_string(), self.expiration_secs.into());
        if let Some(properties) = &self.token_properties {
            claims.insert("amr".to_string(), properties.clone().into());
        }
        if !self.role_arns.is_empty() {
            claims.insert("RoleArns".to_string(), self.role_arns.clone().into());
        }
        ::serde_json::Value::Object(claims)
    }

    /// The key this token is MAC'd under: the digest of this service's refresh-token
    /// domain and the ARN of the license the token is for. That ARN is a public
    /// identifier the create supplied, so no key material is held or protected here.
    fn jwt_key(&self) -> [u8; 32] {
        token_key(REFRESH_TOKEN_DOMAIN, &self.license_arn)
    }

    /// Whether this token can still be exchanged for an access token at `at`: a token
    /// a delete has retired cannot be, and neither can one the clock has carried past
    /// its own expiration.
    pub fn is_exchangeable_at(&self, at: i64) -> bool {
        self.status == TOKEN_STATUS_AVAILABLE && at < self.expiration_secs
    }

    /// Whether every property `requested` names is one this token carries.
    ///
    /// An exchange's `TokenProperties` are "token properties to validate against those
    /// present in the JWT token"
    /// (`smithy_query(query="doc",shape="GetAccessTokenRequest",member="TokenProperties"`)),
    /// so a property the token does not carry is one the exchange cannot validate.
    pub fn carries_properties(&self, requested: &[String]) -> bool {
        let carried = self.token_properties.as_deref().unwrap_or_default();
        requested.iter().all(|property| carried.contains(property))
    }

    /// The temporary access token this refresh token is exchanged for at `issued_at`:
    /// the same claims over the same record, bounded by [`ACCESS_TOKEN_VALID_SECONDS`]
    /// from the instant of the exchange rather than by the refresh token's own
    /// expiration, and MAC'd under this service's access-token domain.
    ///
    /// Nothing is persisted for it: the token is computed from the stored record and
    /// the clock, so an exchange leaves the store exactly as it found it.
    pub fn access_token(&self, issued_at: i64) -> String {
        let header = base64url(
            ::serde_json::json!({"alg": "HS256", "typ": "JWT"})
                .to_string()
                .as_bytes(),
        );
        let mut claims = self.claims();
        if let Some(object) = claims.as_object_mut() {
            object.insert("iat".to_string(), issued_at.into());
            object.insert(
                "exp".to_string(),
                issued_at.saturating_add(ACCESS_TOKEN_VALID_SECONDS).into(),
            );
        }
        jws(
            &header,
            &claims.to_string(),
            &token_key(ACCESS_TOKEN_DOMAIN, &self.license_arn),
        )
    }
}

/// The key a token of the kind `domain` on the license `license_arn` is MAC'd under.
///
/// This emulator holds no signing key and the ARN is a public identifier a caller
/// supplied, so no key material is held or protected here: the MAC makes a token
/// self-consistent against this store, and certifies nothing.
fn token_key(domain: &str, license_arn: &str) -> [u8; 32] {
    let mut digest = Sha256::new();
    digest.update(domain.as_bytes());
    digest.update(license_arn.as_bytes());
    digest.finalize().into()
}

/// The token id the claims of the compact JWS `presented` name, or `None` when it is
/// not one carrying an id at all.
fn presented_token_id(presented: &str) -> Option<String> {
    let claims = presented.split('.').nth(1)?;
    let decoded = ::base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(claims)
        .ok()?;
    let claims: ::serde_json::Value = ::serde_json::from_slice(&decoded).ok()?;
    claims
        .get("jti")
        .and_then(::serde_json::Value::as_str)
        .map(str::to_string)
}

/// Now, in whole seconds since the Unix epoch: the instant a token is minted at, and
/// the one its expiration is counted from.
///
/// The sub-second part is DROPPED, not rounded, so the instant stored is at or before
/// the clock reading and never names a moment that has not happened yet.
pub fn now_epoch_secs() -> i64 {
    ::aws_smithy_types::DateTime::from(SystemTime::now()).secs()
}

/// The instant a token minted at `created_at_secs` expires at: the creation instant
/// moved on by the days the create asked for — the member counts them "from token
/// creation" — and by [`DEFAULT_TOKEN_EXPIRATION_IN_DAYS`] when it asked for none.
pub fn token_expiration_secs(created_at_secs: i64, expiration_in_days: Option<i32>) -> i64 {
    let days = expiration_in_days.map_or(DEFAULT_TOKEN_EXPIRATION_IN_DAYS, i64::from);
    created_at_secs.saturating_add(days.saturating_mul(SECONDS_PER_DAY))
}

/// `secs` as the ISO8601-UTC calendar instant this service reports a token expiration
/// in: `YYYY-MM-DDThh:mm:ssZ`, whole seconds, like every other calendar instant it
/// mints.
fn iso8601_from_secs(secs: i64) -> String {
    ::aws_smithy_types::DateTime::from_secs(secs)
        .fmt(::aws_smithy_types::date_time::Format::DateTime)
        .unwrap_or_else(|_| EPOCH_INSTANT.to_string())
}

/// Whether `id` is spelled like a token id this service mints: a canonical UUID, the
/// form a License Manager token id is reported in.
///
/// It says nothing about whether the store HOLDS one — that is
/// [`ComAmazonawsLicensemanagerAwslicensemanagerState::token`]'s answer. What it is
/// for: text this service hands a caller and reads back, where only a whole id can
/// have come from here. The canonical rendering is what the comparison pins, so a
/// braced or upper-case spelling of the same UUID is not an id this service handed
/// out.
pub fn is_token_id(id: &str) -> bool {
    ::uuid::Uuid::parse_str(id).is_ok_and(|parsed| parsed.to_string() == id)
}

/// The members a token-minting request persists, borrowed for validation.
#[derive(Debug)]
pub struct TokenInput<'a> {
    pub role_arns: Option<&'a [String]>,
    pub token_properties: Option<&'a [String]>,
    pub expiration_in_days: Option<i32>,
}

/// Why the token body `input` carries is unacceptable, or `None` when every member of
/// it fits the store.
///
/// The modelled constraints — the ARN pattern each role carries, and the three entries
/// `TokenProperties` is capped at — are refused before any handler runs. What is left
/// is this service's own: how many roles one token may embed, the length of the
/// strings it stores, and the expiration, which counts days from the creation and so
/// has no meaning below zero.
pub fn token_input_rejection(input: &TokenInput<'_>) -> Option<String> {
    list_rejection(
        "RoleArns",
        input.role_arns.map_or(0, <[String]>::len),
        MAX_COLLECTION_ENTRIES,
    )
    .or_else(|| {
        input
            .role_arns
            .unwrap_or_default()
            .iter()
            .find_map(|role_arn| text_rejection("a RoleArns entry", Some(role_arn)))
    })
    .or_else(|| {
        input
            .token_properties
            .unwrap_or_default()
            .iter()
            .find_map(|property| text_rejection("a TokenProperties entry", Some(property)))
    })
    .or_else(|| {
        input
            .expiration_in_days
            .filter(|days| *days < 0)
            .map(|_| negative_value_message(EXPIRATION_IN_DAYS_MEMBER))
    })
}

impl ComAmazonawsLicensemanagerAwslicensemanagerState {
    /// The token `id` names — still available or already retired — for a reporting
    /// operation.
    pub fn token(&self, id: &str) -> Option<&StoredToken> {
        self.tokens.get(id)
    }

    /// The token the request carrying `client_token` minted, or `None` when no
    /// accepted `CreateToken` has carried it. This is what makes the repeat of a
    /// create idempotent: the second call reports this record and mints nothing.
    pub fn token_for_client_token(&self, client_token: &str) -> Option<&StoredToken> {
        let id = self.token_client_tokens.get(client_token)?;
        self.tokens.get(id)
    }

    /// The stored token the refresh token `presented` IS, or `None` when this service
    /// never minted that text.
    ///
    /// The record is the one the presented claims name, and it answers only when the
    /// whole token this service would mint for that record is the text presented — so
    /// a token carrying an altered claim, or a MAC that does not cover its claims,
    /// names nothing, and a token is resolved against STORED state rather than read
    /// out of the text a caller handed in.
    pub fn token_for_refresh_token(&self, presented: &str) -> Option<&StoredToken> {
        let token = self.tokens.get(&presented_token_id(presented)?)?;
        (token.jwt() == presented).then_some(token)
    }

    /// Store a newly minted token, with the `ClientToken` it was minted under,
    /// refusing it — and changing nothing — when the store already holds
    /// [`MAX_TOKENS`] or already holds a token under this id.
    ///
    /// The bound is enforced HERE, at the growth site, like every other store bound in
    /// this module, so no handler can grow the store past it by forgetting a
    /// pre-check, and an id collision can never silently replace a stored token.
    /// `false` means nothing was stored.
    #[must_use]
    pub fn insert_token(&mut self, token: StoredToken) -> bool {
        if self.tokens.len() >= MAX_TOKENS || self.tokens.contains_key(&token.id) {
            return false;
        }
        // The token map is written only here, so it can never name an id the store
        // does not hold. `ClientToken` is `^\S+$`, so the empty string is not one.
        if !token.client_token.is_empty() {
            self.token_client_tokens
                .insert(token.client_token.clone(), token.id.clone());
        }
        self.tokens.insert(token.id.clone(), token);
        true
    }

    /// Retire the token `id` names, at the instant `at`, and say whether the store
    /// holds one.
    ///
    /// The record is KEPT under its id, carrying [`TOKEN_STATUS_DELETED`] from now on
    /// and expiring at the instant it was retired: a retired token can never be
    /// exchanged again, so its reported expiration is CUT back to the delete rather
    /// than left naming a moment it would have been valid until. An expiration already
    /// in the past is left where it is, so a cut can only ever move it earlier — which
    /// is also what makes a second delete of one id answer exactly what the first did,
    /// and leaves an id this service never issued the only one with nothing to answer
    /// for.
    pub fn delete_token(&mut self, id: &str, at: i64) -> bool {
        match self.tokens.get_mut(id) {
            Some(token) => {
                token.status = TOKEN_STATUS_DELETED.to_string();
                token.expiration_secs = token.expiration_secs.min(at);
                true
            }
            None => false,
        }
    }

    /// A token id no stored token is keyed by.
    ///
    /// A License Manager token id is a UUID, not one of this service's prefixed
    /// resource ids: the model types `TokenId` as a plain String and publishes no
    /// format for it (`smithy_query(query="shape",shape="TokenData")`), and the id the
    /// recorded service hands back for a minted token is a canonical UUID, so one is
    /// minted here. A v4 UUID is random, so a collision with a stored id is vanishingly
    /// unlikely — but the STORE is what decides, over a walk bounded by the tokens it
    /// can hold, so this can never answer an id already in use.
    pub fn fresh_token_id(&self) -> String {
        (0..=self.tokens.len())
            .map(|_| ::uuid::Uuid::new_v4().to_string())
            .find(|candidate| !self.tokens.contains_key(candidate))
            .unwrap_or_else(|| ::uuid::Uuid::new_v4().to_string())
    }
}
