// SPDX-License-Identifier: CC0-1.0

//! The Client ID Metadata Document (CIMD) policies of a user pool: the record a
//! create stores, the views every read of one renders, and the id a stored
//! policy is minted under.
//!
//! A policy belongs to one app client of the pool it was created in — "the ID of
//! the app client that you want to associate with the CIMD policy"
//! (`CreateCIMDPolicy.ClientId`) — and holds the URL patterns a client ID
//! metadata document URL is accepted against.

use super::*;

/// The most CIMD policies one user pool holds. This emulator keeps a pool's
/// policies in memory, so the store a caller can grow is bounded; the ceiling is
/// far above anything a fixture builds, and a create past it is refused rather
/// than silently dropped.
pub const MAX_CIMD_POLICIES_PER_POOL: usize = 1_000;

/// How many characters a minted `CIMDPolicyId` carries: `CIMDPolicyIdType` is
/// modelled with length 1..64 and the expression `^[a-z0-9]+$`
/// (`smithy_query(query="shape",shape="CIMDPolicyIdType")`), so the id is a
/// fixed-width run of lowercase hexadecimal — the whole hex of one v4 UUID —
/// which satisfies both.
const CIMD_POLICY_ID_LENGTH: usize = 32;

/// A fresh `CIMDPolicyId`, drawn from the same randomness every other minted
/// value of this service draws on ([`random_token`]), so nothing here is a
/// hand-rolled generator.
pub fn new_cimd_policy_id() -> String {
    random_token(CIMD_POLICY_ID_LENGTH)
}

/// The sentence every CIMD policy lookup that resolves nothing answers.
///
/// A CIMD policy is addressed by the PAIR `UserPoolId` + `CIMDPolicyId`, so the
/// refusal names both, exactly as the lookups of the other resources addressed by
/// a pair word theirs ([`app_client_not_found_in_pool_message`],
/// [`identity_provider_not_found_message`]): the fixed text is `CIMD policy `,
/// ` does not exist in user pool ` and the trailing `.`, and the two variable
/// parts are the `CIMDPolicyId` and the `UserPoolId` the REQUEST carried, never a
/// value read out of the store. One sentence therefore covers an id nothing was
/// ever minted under, one already deleted and one stored in another pool.
pub fn cimd_policy_not_found_message(cimd_policy_id: &str, user_pool_id: &str) -> String {
    format!("CIMD policy {cimd_policy_id} does not exist in user pool {user_pool_id}.")
}

/// The cache duration a CIMD policy holds when the write that stored it carried
/// none: "The value must be between 86,400 seconds (one day) and 31,556,952
/// seconds (one year)" (`CreateCIMDPolicy.CacheDuration`), and a policy created
/// without one caches for the shortest lifetime that member admits — one day,
/// the lower bound of `CacheDurationType`
/// (`smithy_query(query="shape",shape="CacheDurationType")`).
pub const DEFAULT_CIMD_CACHE_DURATION_SECONDS: i32 = 86_400;

/// The sentence a URL pattern that wildcards both the host and the path is
/// refused with.
///
/// The fixed text is `'`, `' is not a valid CIMD policy URL pattern`; the one
/// variable part is the offending pattern, quoted as the REQUEST spelled it.
pub fn invalid_cimd_url_pattern_message(url_pattern: &str) -> String {
    format!("'{url_pattern}' is not a valid CIMD policy URL pattern")
}

/// The first entry of `url_patterns` this service cannot accept as a CIMD policy
/// URL pattern, or `None` when every entry leaves a host a client ID metadata
/// document could be retrieved from.
///
/// Checked by every write that stores URL patterns, before anything is persisted.
pub fn first_invalid_cimd_url_pattern(url_patterns: &[String]) -> Option<&String> {
    url_patterns
        .iter()
        .find(|pattern| !is_valid_cimd_url_pattern(pattern))
}

/// Whether one URL pattern wildcards a part of the URL this service can resolve a
/// client ID metadata document against.
///
/// `URLPatternType` admits the `*` character anywhere in the pattern
/// (`^https://[!$-;=@-\[\]_a-z~]+$`) and "patterns can contain the `*` wildcard
/// character" (`CreateCIMDPolicy.URLPatterns`), so a pattern may wildcard the host
/// it fetches the document FROM, or the path it fetches ON that host — but not
/// both at once: a pattern that leaves both open names no host to retrieve a
/// document from, and is invalid however its wildcards are placed within each
/// part.
fn is_valid_cimd_url_pattern(url_pattern: &str) -> bool {
    // The scheme is fixed by the modelled expression; a pattern that does not
    // carry it never reaches this check.
    let authority_and_path = match url_pattern.strip_prefix("https://") {
        Some(rest) => rest,
        None => return false,
    };
    let (host, path) = match authority_and_path.find('/') {
        Some(slash) => authority_and_path.split_at(slash),
        None => (authority_and_path, ""),
    };

    !(host.contains('*') && path.contains('*'))
}

/// One stored CIMD policy of a user pool: what `CreateCIMDPolicy` persisted and
/// every later read of that policy renders.
#[derive(Debug, Clone)]
pub struct CimdPolicy {
    pub cimd_policy_id: String,
    pub user_pool_id: String,
    /// The app client the policy is associated with. The id is kept even once
    /// that app client is gone, because the policy is still stored and still
    /// reported — only its `ClientId` is then omitted
    /// ([`CimdPolicy::to_cimd_policy_type`]).
    pub client_id: String,
    pub policy_name: String,
    /// The length of time, in seconds, a client metadata document retrieved
    /// through this policy is cached for. Every stored policy has one: a write
    /// that carries no `CacheDuration` leaves the policy caching for
    /// [`DEFAULT_CIMD_CACHE_DURATION_SECONDS`], so every read reports the
    /// effective duration rather than nothing.
    pub cache_duration: i32,
    /// The HTTPS URL patterns a client ID metadata document URL is accepted
    /// against, in the order the write supplied them. `URLPatternListType`
    /// admits 1..5 entries, so a stored policy always holds at least one.
    pub url_patterns: Vec<String>,
    pub creation_date: SystemTime,
    pub last_modified_date: SystemTime,
}

impl CimdPolicy {
    /// The modelled view of this policy, rendered from what is stored.
    ///
    /// `client_holds` says whether the pool still holds the app client this
    /// policy names: "Amazon Cognito omits this value when the app client no
    /// longer exists" (`CIMDPolicyType.ClientId`), so the association is
    /// reported exactly while the app client it names is there.
    pub fn to_cimd_policy_type(&self, client_holds: bool) -> crate::ops::types::CIMDPolicyType {
        crate::ops::types::CIMDPolicyType {
            user_pool_id: self.user_pool_id.clone(),
            cimd_policy_id: self.cimd_policy_id.clone(),
            client_id: client_holds.then(|| self.client_id.clone()),
            policy_name: self.policy_name.clone(),
            cache_duration: Some(self.cache_duration),
            url_patterns: Some(self.url_patterns.clone()),
            creation_date: Some(to_date_time(self.creation_date)),
            last_modified_date: Some(to_date_time(self.last_modified_date)),
        }
    }

    /// The summary view a listing renders of this policy: the subset of the
    /// stored record `CIMDPolicySummaryType` declares, so a list and a describe
    /// of one policy agree member for member on every member both carry.
    pub fn to_cimd_policy_summary_type(
        &self,
        client_holds: bool,
    ) -> crate::ops::types::CIMDPolicySummaryType {
        crate::ops::types::CIMDPolicySummaryType {
            cimd_policy_id: self.cimd_policy_id.clone(),
            client_id: client_holds.then(|| self.client_id.clone()),
            policy_name: self.policy_name.clone(),
            cache_duration: Some(self.cache_duration),
            creation_date: Some(to_date_time(self.creation_date)),
            last_modified_date: Some(to_date_time(self.last_modified_date)),
        }
    }
}

impl UserPool {
    /// The modelled view of this pool's CIMD policy `cimd_policy_id`, or `None`
    /// when the pool holds no policy under that id.
    ///
    /// Rendering goes through the pool because whether the policy still reports
    /// its app client is a question about the pool's app clients
    /// ([`CimdPolicy::to_cimd_policy_type`]), so every read of a policy answers
    /// the same way.
    pub fn cimd_policy_view(
        &self,
        cimd_policy_id: &str,
    ) -> Option<crate::ops::types::CIMDPolicyType> {
        let policy = self.cimd_policies.get(cimd_policy_id)?;
        Some(policy.to_cimd_policy_type(self.clients.contains_key(&policy.client_id)))
    }

    /// Whether this pool accepts a client ID metadata document URL as an app
    /// client id at all: a pool that holds at least one CIMD policy does, since
    /// a URL is accepted only when it "matches one of the URL patterns in the
    /// policy" (`CreateCIMDPolicy`), and a pool holding no policy has no pattern
    /// any URL could match.
    pub fn accepts_client_id_metadata_documents(&self) -> bool {
        !self.cimd_policies.is_empty()
    }
}
