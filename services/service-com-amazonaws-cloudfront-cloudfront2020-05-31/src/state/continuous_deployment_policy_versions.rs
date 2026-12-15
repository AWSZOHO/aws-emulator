// SPDX-License-Identifier: CC0-1.0

//! The version tokens a continuous deployment policy has STOOD AT, and what an `If-Match`
//! header carrying one of them says about the policy.
//!
//! `InvalidIfMatchVersion` states the condition OF THE RESOURCE — the `If-Match` version is
//! missing or not valid FOR THE RESOURCE — so a header carrying no version token at all and
//! one carrying a well-formed token this policy has never stood at both name nothing a
//! precondition could be evaluated against. A token the policy HAS stood at and moved past is
//! a precondition the request really stated, which the policy no longer meets: the failed
//! precondition a caller recovers from by re-reading the current token and retrying. The
//! record therefore keeps the tokens it has held, the same way a CloudFront function's record
//! keeps its own ([`super::StoredFunction::has_held_version`]).

use super::{if_match_version, IfMatch, StoredContinuousDeploymentPolicy};

/// How many of a policy's own version tokens one record retains
/// ([`StoredContinuousDeploymentPolicy::versions`]).
///
/// Every update of a policy mints a token, and a caller may update one as often as it likes, so
/// the record keeps a WINDOW of the most recent ones rather than all of them: the store's growth
/// is then bounded by the number of policies times this window, whatever a caller does. It is
/// this emulator's own ceiling rather than a published quota, and it is wide enough that the
/// version a caller read before the mutation it is retrying against is always inside it — a
/// token that has fallen out of the window reads as a version this policy never stood at, which
/// is the same answer a token it really never held gets.
pub const MAX_HELD_CONTINUOUS_DEPLOYMENT_POLICY_VERSIONS: usize = 64;

impl StoredContinuousDeploymentPolicy {
    /// Whether `version` is a version token this policy has stood at — the one it stands at
    /// now, or one a later mutation superseded ([`Self::versions`]).
    pub fn has_held_version(&self, version: &str) -> bool {
        self.etag == version || self.versions.iter().any(|held| held == version)
    }

    /// Record `version` as the token this policy now stands at, dropping the oldest held token
    /// once the window is full.
    pub fn record_version(&mut self, version: String) {
        if self.versions.len() >= MAX_HELD_CONTINUOUS_DEPLOYMENT_POLICY_VERSIONS {
            self.versions.pop_front();
        }
        self.versions.push_back(version);
    }

    /// What an `If-Match` header says about THIS policy's versions.
    ///
    /// The two halves of "missing or not valid" are told apart by what the submitted token
    /// RESOLVES to: a header carrying no version token at all, and one carrying a token this
    /// policy has never stood at, are both [`IfMatch::Invalid`], while a token it HAS stood at
    /// and moved past is [`IfMatch::Stale`] — the precondition the request stated and the
    /// policy has moved beyond.
    pub fn check_if_match(&self, if_match: Option<&str>) -> IfMatch {
        match if_match_version(if_match) {
            Some(submitted) if submitted == self.etag => IfMatch::Current,
            Some(submitted) if self.has_held_version(submitted) => IfMatch::Stale,
            _ => IfMatch::Invalid,
        }
    }
}
