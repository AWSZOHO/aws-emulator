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

/// The sentence every CIMD policy lookup that resolves nothing answers: like
/// [`TERMS_NOT_FOUND_MESSAGE`] and [`BRANDING_NOT_FOUND_MESSAGE`] — the other
/// per-pool resources this service addresses by a minted id — it is fixed text
/// in full and names nothing the request asked for, so one sentence covers an id
/// nothing was ever minted under, one already deleted and one stored in another
/// pool.
pub const CIMD_POLICY_NOT_FOUND_MESSAGE: &str = "CIMDPolicy does not exist.";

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
    /// The cache duration the policy was configured with, or `None` for one that
    /// configures none: `CacheDuration` is an optional member of both writes and
    /// of the policy itself, so a policy that was given no value reports none
    /// rather than an invented one.
    pub cache_duration: Option<i32>,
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
            cache_duration: self.cache_duration,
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
            cache_duration: self.cache_duration,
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
