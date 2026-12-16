// SPDX-License-Identifier: CC0-1.0

//! Engine state for the com-amazonaws-coda-coda-20261007 service.
//!
//! The service-provider surface this emulator serves is four resource families —
//! capabilities, packages, access groups and delegations — and every handler computes
//! its response from the records kept here. The families each own a file under
//! `state/`: the record, the conversion into the modelled detail shape, and the rules
//! that only that family's documentation states. This root keeps what all four share —
//! the store itself, the clock, the tag form, the minted-id sequence and the
//! idempotency-token ledger.

mod access_groups;
mod arns;
mod capabilities;
mod delegations;
mod packages;

pub use access_groups::*;
pub use arns::*;
pub use capabilities::*;
pub use delegations::*;
pub use packages::*;

use std::collections::{BTreeMap, HashMap, VecDeque};

/// The most capabilities, packages, access groups or delegations this emulator holds for
/// its one account.
///
/// Each create is a store that grows from caller input, so each family needs a ceiling on
/// its TOTAL; past it the `ServiceQuotaExceededException` every create models is answered.
/// Delegations are bounded twice: on this total, and on the pending subset the quota
/// `CreateDelegation` documents applies to — see
/// [`ComAmazonawsCodaCoda20261007State::delegation_quota_exceeded`]. AWS publishes its own
/// quotas for these resources; this number is the emulator's own, chosen to be far above
/// anything a developer script creates and far below what would exhaust the host.
pub const MAX_RESOURCES_PER_FAMILY: usize = 500;

/// The most idempotency tokens the store remembers, oldest evicted first.
///
/// The ledger grows one entry per create that carries a `ClientToken`, so it is bounded
/// independently of the resource ceilings above. A token evicted after this many later
/// creates no longer replays its first result; a retry arrives far sooner than that.
pub const MAX_CLIENT_TOKENS: usize = 4_096;

/// Per-service state for com-amazonaws-coda-coda-20261007. A handler reaches it through [`service_state`].
#[derive(Debug, Default)]
pub struct ComAmazonawsCodaCoda20261007State {
    /// Capabilities by `CapabilityArn`.
    pub capabilities: HashMap<String, Capability>,
    /// Packages by `PackageArn`.
    pub packages: HashMap<String, Package>,
    /// Access groups by `AccessGroupArn`.
    pub access_groups: HashMap<String, AccessGroup>,
    /// Delegations by `DelegationArn`.
    pub delegations: HashMap<String, Delegation>,
    /// `<operation>#<ClientToken>` -> what the first call with that token produced, so a
    /// retried create answers the first result instead of minting a second resource.
    client_tokens: HashMap<String, IdempotentCall>,
    /// The ledger's keys in insertion order, so the oldest is the one evicted once it
    /// reaches [`MAX_CLIENT_TOKENS`].
    client_token_order: VecDeque<String>,
    /// The next minted-id sequence number; see [`resource_id`].
    next_sequence: u64,
}

/// What one remembered `ClientToken` produced.
#[derive(Debug, Clone)]
struct IdempotentCall {
    /// The ARN of the resource the first call with this token created.
    arn: String,
    /// A digest of that call's parameters, so a retry can be told from a different
    /// request that reuses the token.
    fingerprint: [u8; 32],
}

/// What a request's `ClientToken` says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenReplay {
    /// The request carries no token, or one this store does not remember: a new request.
    New,
    /// A retry of the call that created this ARN, with the same parameters.
    Replay(String),
    /// The token was used for an earlier request with different parameters.
    Mismatch,
}

impl ComAmazonawsCodaCoda20261007State {
    /// The next sequence number for a minted ARN, unique within this store.
    pub fn next_sequence(&mut self) -> u64 {
        self.next_sequence = self.next_sequence.wrapping_add(1);
        self.next_sequence
    }

    /// What `operation`'s `token` says about a request whose parameters digest to
    /// `fingerprint`.
    ///
    /// `ClientToken`: "If you retry a request with the same client token and parameters,
    /// IAM CODA returns the original result. If you retry it with different parameters,
    /// the request fails with `ValidationException`." A request carrying no token is
    /// always new — the `@idempotencyToken` member is the retry key.
    pub fn replay(
        &self,
        operation: &str,
        token: Option<&str>,
        fingerprint: &[u8; 32],
    ) -> TokenReplay {
        let Some(token) = token else {
            return TokenReplay::New;
        };
        match self.client_tokens.get(&token_key(operation, token)) {
            None => TokenReplay::New,
            Some(call) if &call.fingerprint == fingerprint => TokenReplay::Replay(call.arn.clone()),
            Some(_) => TokenReplay::Mismatch,
        }
    }

    /// Remember that `operation` with `token` and `fingerprint` produced `arn`, evicting
    /// the oldest entry once the ledger is full.
    pub fn record_idempotency(
        &mut self,
        operation: &str,
        token: Option<&str>,
        fingerprint: [u8; 32],
        arn: &str,
    ) {
        let Some(token) = token else { return };
        let key = token_key(operation, token);
        let call = IdempotentCall {
            arn: arn.to_string(),
            fingerprint,
        };
        if self.client_tokens.insert(key.clone(), call).is_none() {
            self.client_token_order.push_back(key);
        }
        while self.client_token_order.len() > MAX_CLIENT_TOKENS {
            if let Some(oldest) = self.client_token_order.pop_front() {
                self.client_tokens.remove(&oldest);
            }
        }
    }
}

/// A digest of the parameters one request carried, as the idempotency ledger compares
/// them.
///
/// `members` is the request's idempotency-relevant members in a fixed order; only the
/// digest is kept, so remembering a token costs 32 bytes however large the request was.
pub fn request_fingerprint(members: &::serde_json::Value) -> [u8; 32] {
    <::sha2::Sha256 as ::sha2::Digest>::digest(members.to_string().as_bytes()).into()
}

/// The wording every create answers with when its `ClientToken` was already used for a
/// different request (`ClientToken`: "If you retry it with different parameters, the
/// request fails with `ValidationException`.").
pub const CLIENT_TOKEN_MISMATCH: &str =
    "ClientToken was already used for a request with different parameters.";

/// The ledger key for one operation's token. The operation is part of the key because a
/// token is only ever a retry key for the call that carried it: the same string on
/// `CreatePackage` and on `CreateDelegation` names two different requests.
fn token_key(operation: &str, token: &str) -> String {
    format!("{operation}#{token}")
}

/// Wall-clock now, as milliseconds since the Unix epoch.
pub fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_millis() as i64)
}

/// A stored instant in the form a modelled `Timestamp` member carries.
pub fn to_date_time(millis: i64) -> ::aws_smithy_types::DateTime {
    ::aws_smithy_types::DateTime::from_millis(millis)
}

/// A request's `TagMap` as stored: ordered, so every read reports the tags in one order.
pub fn tags_from_input(tags: Option<HashMap<String, String>>) -> BTreeMap<String, String> {
    tags.unwrap_or_default().into_iter().collect()
}

/// Stored tags in the form a modelled `TagMap` member carries, or `None` when the
/// resource carries no tags — an untagged resource reports no `Tags` member rather than
/// an empty map.
pub fn tag_map(tags: &BTreeMap<String, String>) -> Option<HashMap<String, String>> {
    if tags.is_empty() {
        return None;
    }
    Some(
        tags.iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
    )
}

/// A stored list in the form an optional modelled list member carries: `None` when the
/// list is empty, so a response omits the member rather than carrying `[]`.
pub fn optional_list<T: Clone>(items: &[T]) -> Option<Vec<T>> {
    if items.is_empty() {
        return None;
    }
    Some(items.to_vec())
}

/// This service's store in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answer `None` with a modelled server error, never with a fresh engine.
pub fn service_state<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<::engine::ServiceState<ComAmazonawsCodaCoda20261007State>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<ComAmazonawsCodaCoda20261007State>)
}

/// The wording every handler answers with when the engine behind it is not the shared
/// in-memory one, so the store cannot be reached at all.
pub const STORE_UNAVAILABLE: &str = "The IAM CODA store is unavailable.";

#[cfg(test)]
mod tests {
    use super::*;

    /// The ledger replays a token only for the operation that carried it, only for the
    /// same parameters, and only while it is still remembered.
    #[test]
    fn idempotency_ledger_is_keyed_by_operation_parameters_and_is_bounded() {
        let first = request_fingerprint(&::serde_json::json!(["starter", ["cap-1"]]));
        let other = request_fingerprint(&::serde_json::json!(["starter", ["cap-2"]]));
        let mut store = ComAmazonawsCodaCoda20261007State::default();
        store.record_idempotency("CreatePackage", Some("t-1"), first, "arn-package");

        assert_eq!(
            store.replay("CreatePackage", Some("t-1"), &first),
            TokenReplay::Replay("arn-package".to_string()),
            "case replay: the first result must come back for the same operation, token \
             and parameters"
        );
        assert_eq!(
            store.replay("CreatePackage", Some("t-1"), &other),
            TokenReplay::Mismatch,
            "case different parameters: the same token with other parameters is refused"
        );
        assert_eq!(
            store.replay("CreateDelegation", Some("t-1"), &first),
            TokenReplay::New,
            "case other operation: a token names a retry only of the call that carried it"
        );
        assert_eq!(
            store.replay("CreatePackage", None, &first),
            TokenReplay::New,
            "case no token: a request without a ClientToken is a new request"
        );

        for index in 0..MAX_CLIENT_TOKENS {
            store.record_idempotency(
                "CreatePackage",
                Some(&format!("f-{index}")),
                other,
                "arn-later",
            );
        }
        assert_eq!(
            store.replay("CreatePackage", Some("t-1"), &first),
            TokenReplay::New,
            "case eviction: the oldest entry must be dropped once the ledger is full"
        );
        assert!(
            store.client_tokens.len() <= MAX_CLIENT_TOKENS,
            "case bound: the ledger holds at most {MAX_CLIENT_TOKENS} entries, got {}",
            store.client_tokens.len()
        );
    }

    /// An empty tag map and an empty list are absent members, not empty ones.
    #[test]
    fn empty_collections_are_reported_as_absent_members() {
        assert_eq!(
            tag_map(&BTreeMap::new()),
            None,
            "case no tags: an untagged resource carries no Tags member"
        );
        let tags = tags_from_input(Some(HashMap::from([("Team".to_string(), "sp".to_string())])));
        assert_eq!(
            tag_map(&tags).map(|map| map.len()),
            Some(1),
            "case one tag: the stored tag must be reported"
        );
        assert_eq!(
            optional_list::<String>(&[]),
            None,
            "case empty list: an empty list is an absent member"
        );
    }
}
