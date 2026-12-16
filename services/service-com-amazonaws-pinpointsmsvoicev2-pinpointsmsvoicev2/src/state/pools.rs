// SPDX-License-Identifier: CC0-1.0

//! Pools: the origination-identity container, and what an origination identity's keyword
//! configurations therefore belong to.
//!
//! A pool "can include one or more phone numbers and SenderIds" (`CreatePool`), and the new
//! pool "inherits its configuration from the specified origination identity. This includes
//! keywords, message type, opt-out list, two-way configuration, and self-managed opt-out
//! configuration." So a pool is a second kind of origination identity: it holds the same
//! configuration a phone number holds, keyword set included, and a `PhoneOrPoolIdOrArn`
//! names either kind — which is what [`ComAmazonawsPinpointsmsvoicev2Pinpointsmsvoicev2State::find_origination_identity`]
//! resolves, so a keyword call reaches the record that really owns the configuration it
//! addresses.

use std::collections::BTreeMap;
use std::time::SystemTime;

use super::{
    ComAmazonawsPinpointsmsvoicev2Pinpointsmsvoicev2State, KeywordRecord, POOL_ID_PREFIX,
};
use crate::ops::types::Tag;

/// The most pools one account may hold. Reaching it is answered with
/// `ServiceQuotaExceededException` / `reason = POOLS_PER_ACCOUNT`, the quota the model names
/// for this resource. The number itself is this emulator's choice, as for every other
/// per-account bound in [`super`]: AWS publishes an adjustable quota here, not a fixed one.
pub const MAX_POOLS_PER_ACCOUNT: usize = 1_000;

/// The `PoolStatus` a freshly created pool is in — "the pool is currently being created and
/// isn't yet available for use" — and the one it reaches, "active and available for use".
pub const POOL_CREATING: &str = "CREATING";
/// See [`POOL_CREATING`].
pub const POOL_ACTIVE: &str = "ACTIVE";
/// The terminal `PoolStatus` — "the pool is being deleted" — which is the status a delete
/// reports the pool it removed in, exactly as a release reports a phone number in
/// [`super::NUMBER_DELETED`].
pub const POOL_DELETING: &str = "DELETING";

/// When a pool created around one origination identity falls due [`POOL_ACTIVE`].
///
/// A pool is a CONTAINER of origination identities, created around one that already exists,
/// so the pool has nothing of its own to provision: it is as ready as the identity it was
/// created around. The instant it falls due is therefore that identity's own
/// ([`super::PhoneNumberRecord::active_at`]), never before the create itself, which is why a
/// pool around an identity that is still coming up comes up with it and a pool around one
/// that needs no provisioning is reported active by the read following the create.
///
/// `CreatePool` still answers the pool in [`POOL_CREATING`], the status it is minted in; the
/// transition is the clock's and a read materialises it
/// ([`ComAmazonawsPinpointsmsvoicev2Pinpointsmsvoicev2State::settle_pool_creations`]).
/// Nothing sleeps for it.
pub fn pool_active_at(created: SystemTime, identity_active_at: SystemTime) -> SystemTime {
    identity_active_at.max(created)
}

/// The `ServiceQuotaExceededExceptionReason` a keyword past the quota of a POOL carries, as
/// against [`super::KEYWORDS_PER_PHONE_NUMBER_REASON`] for one of a phone number: the model
/// names a quota per holder kind.
pub const KEYWORDS_PER_POOL_REASON: &str = "KEYWORDS_PER_POOL";

/// The `ConflictExceptionReason` a request that cannot hold a phone number's keyword
/// configuration — or cannot take the number into a second pool — carries: the number already
/// belongs to a pool, and it is the POOL that owns its configuration from then on.
pub const POOLED_NUMBER_REASON: &str = "PHONE_NUMBER_ASSOCIATED_TO_POOL";

/// The `ConflictExceptionReason` a create that would give a pool a different message type
/// from the origination identity it inherits from carries: "the new pool inherits its
/// configuration from the specified origination identity. This includes … message type"
/// (`CreatePool`), so the two cannot disagree.
pub const MESSAGE_TYPE_MISMATCH_REASON: &str = "MESSAGE_TYPE_MISMATCH";

/// A stored pool.
///
/// The record carries no name of its own: `CreatePool` answers the `PoolId` this service
/// minted and the ARN built around it, which is what every later call addresses one by.
#[derive(Debug, Clone)]
pub struct PoolRecord {
    pub id: String,
    pub arn: String,
    /// A `PoolStatus`: [`POOL_CREATING`] until [`Self::active_at`], [`POOL_ACTIVE`] after.
    pub status: String,
    /// When this pool falls due [`POOL_ACTIVE`] ([`pool_active_at`]), so a read can
    /// materialise the transition the clock already owes.
    pub active_at: SystemTime,
    /// A `MessageType`, inherited from the origination identity the pool was created around:
    /// "after the pool is created the MessageType can't be changed" (`CreatePool`).
    pub message_type: String,
    pub two_way_enabled: bool,
    pub two_way_channel_arn: Option<String>,
    pub two_way_channel_role: Option<String>,
    pub self_managed_opt_outs_enabled: bool,
    pub opt_out_list_name: String,
    pub shared_routes_enabled: bool,
    /// NOT inherited: "deletion protection isn't inherited from the origination identity and
    /// defaults to false" (`CreatePool`), so this is the create's own member.
    pub deletion_protection_enabled: bool,
    pub tags: Vec<Tag>,
    /// The keyword configurations this pool holds, keyed and ordered exactly as a phone
    /// number's are ([`super::PhoneNumberRecord::keywords`]).
    ///
    /// A fresh pool holds the WHOLE keyword set of the origination identity it was created
    /// around: "the new pool inherits its configuration from the specified origination
    /// identity. This includes keywords …" (`CreatePool`), so a keyword configured on the
    /// identity before the pool existed is held by the pool afterwards — the reserved ones
    /// among them ([`super::reserved_keywords`]) — and `PutKeyword` addressed at the pool is
    /// what grows the set from there. Bounded by
    /// [`super::MAX_KEYWORDS_PER_ORIGINATION_IDENTITY`], enforced by `PutKeyword`.
    pub keywords: BTreeMap<String, KeywordRecord>,
    pub created_timestamp: SystemTime,
}

impl PoolRecord {
    /// The record's value for one `PoolFilterName`, or `None` when the record carries no
    /// value for that attribute (so no filter value can match it).
    ///
    /// The names are exactly the model's `PoolFilterName` enum, re-exported as
    /// [`crate::ops::types::POOL_FILTER_NAME_VALUES`].
    pub fn filterable(&self, name: &str) -> Option<Vec<String>> {
        let single = |value: String| Some(vec![value]);
        match name {
            "status" => single(self.status.clone()),
            "message-type" => single(self.message_type.clone()),
            "two-way-enabled" => single(self.two_way_enabled.to_string()),
            "self-managed-opt-outs-enabled" => {
                single(self.self_managed_opt_outs_enabled.to_string())
            }
            "opt-out-list-name" => single(self.opt_out_list_name.clone()),
            "shared-routes-enabled" => single(self.shared_routes_enabled.to_string()),
            "deletion-protection-enabled" => single(self.deletion_protection_enabled.to_string()),
            "two-way-channel-arn" => self.two_way_channel_arn.clone().map(|arn| vec![arn]),
            _ => None,
        }
    }
}

/// Which resource a `PhoneOrPoolIdOrArn` origination identity names, and where the keyword
/// configurations addressed through it therefore live.
///
/// Resolved once, by [`ComAmazonawsPinpointsmsvoicev2Pinpointsmsvoicev2State::find_origination_identity`],
/// so every operation that addresses an identity agrees on which record it reached and on
/// how a refusal names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginationIdentity {
    /// One of the model's `ResourceType` values: `pool` or `phone-number`.
    pub resource_type: String,
    /// The resource's own minted id — a `PoolId` or a `PhoneNumberId` — whichever form the
    /// request named it in.
    pub id: String,
    /// That resource's ARN.
    pub arn: String,
    /// The `PoolId` of the pool that owns this identity's keyword configuration, when the
    /// identity is a phone number that belongs to one; `None` for a pool and for a
    /// standalone number.
    pub owning_pool: Option<String>,
}

impl OriginationIdentity {
    /// Whether this identity is a pool.
    pub fn is_pool(&self) -> bool {
        self.resource_type == POOL_ID_PREFIX
    }

    /// The `ServiceQuotaExceededExceptionReason` a keyword past this identity's keyword quota
    /// carries: the model names one quota per holder kind.
    pub fn keywords_quota_reason(&self) -> &'static str {
        if self.is_pool() {
            KEYWORDS_PER_POOL_REASON
        } else {
            super::KEYWORDS_PER_PHONE_NUMBER_REASON
        }
    }
}

impl ComAmazonawsPinpointsmsvoicev2Pinpointsmsvoicev2State {
    /// Look a stored pool up by either of the forms that name it: its `PoolId` or its
    /// `PoolArn`.
    pub fn find_pool(&self, identity: &str) -> Option<&PoolRecord> {
        if let Some(record) = self.pools.get(identity) {
            return Some(record);
        }
        self.pools.values().find(|record| record.arn == identity)
    }

    /// The write side of [`Self::find_pool`], resolving the pool by either of the forms that
    /// name it, so a pool read and a pool write always reach the same record.
    pub fn find_pool_mut(&mut self, identity: &str) -> Option<&mut PoolRecord> {
        let id = self.find_pool(identity)?.id.clone();
        self.pools.get_mut(&id)
    }

    /// The resource a `PhoneOrPoolIdOrArn` names AND this account holds, or `None` when it
    /// holds none.
    ///
    /// Both kinds of origination identity are looked up, pool first: a minted identifier
    /// carries its kind in the segment before its first `-` ([`super::minted_id`]), so the two
    /// id spaces cannot collide and an ARN says outright which kind it addresses.
    pub fn find_origination_identity(&self, identity: &str) -> Option<OriginationIdentity> {
        if let Some(pool) = self.find_pool(identity) {
            return Some(OriginationIdentity {
                resource_type: POOL_ID_PREFIX.to_string(),
                id: pool.id.clone(),
                arn: pool.arn.clone(),
                owning_pool: None,
            });
        }
        let number = self.find_phone_number(identity)?;
        Some(OriginationIdentity {
            resource_type: "phone-number".to_string(),
            id: number.id.clone(),
            arn: number.arn.clone(),
            owning_pool: number.pool_id.clone(),
        })
    }

    /// The keyword configurations one resolved origination identity holds, or `None` when the
    /// store no longer holds that identity.
    pub fn keywords_of(
        &self,
        identity: &OriginationIdentity,
    ) -> Option<&BTreeMap<String, KeywordRecord>> {
        if identity.is_pool() {
            return self.pools.get(&identity.id).map(|pool| &pool.keywords);
        }
        self.phone_numbers
            .get(&identity.id)
            .map(|number| &number.keywords)
    }

    /// The write side of [`Self::keywords_of`], resolving the identity the same way, so a
    /// keyword write and a keyword read always reach the same record.
    pub fn keywords_of_mut(
        &mut self,
        identity: &OriginationIdentity,
    ) -> Option<&mut BTreeMap<String, KeywordRecord>> {
        if identity.is_pool() {
            return self.pools.get_mut(&identity.id).map(|pool| &mut pool.keywords);
        }
        self.phone_numbers
            .get_mut(&identity.id)
            .map(|number| &mut number.keywords)
    }

    /// Open a pool around the phone number `phone_number_id` names, answering its `PoolId`.
    ///
    /// The ONE place a pool is minted. The pool INHERITS the number's messaging
    /// configuration — "this includes keywords, message type, opt-out list, two-way
    /// configuration, and self-managed opt-out configuration" (`CreatePool`), the keyword set
    /// included ([`PoolRecord::keywords`]) — while deletion protection comes from the create,
    /// which that same sentence excludes from the inheritance.
    ///
    /// The number becomes an origination identity OF the pool, which is what makes the pool
    /// the holder of the keyword configuration addressed through that identity from then on.
    ///
    /// `None` when the store holds no number under that id, so nothing is written.
    pub fn open_pool(
        &mut self,
        region: &str,
        phone_number_id: &str,
        deletion_protection_enabled: bool,
        tags: Vec<Tag>,
        now: SystemTime,
    ) -> Option<String> {
        let source = self.phone_numbers.get(phone_number_id)?.clone();
        let id = super::unused_minted_id(POOL_ID_PREFIX, |candidate| {
            self.pools.contains_key(candidate)
        });
        let record = PoolRecord {
            arn: ::emulator_server::emulator_arn(
                super::SIGNING_NAME,
                region,
                &format!("{POOL_ID_PREFIX}/{id}"),
            ),
            id: id.clone(),
            // The create is answered with the pool still coming up; the transition to
            // `ACTIVE` is the clock's, due once the origination identity the pool was
            // created around is itself provisioned.
            status: POOL_CREATING.to_string(),
            active_at: pool_active_at(now, source.active_at()),
            message_type: source.message_type.clone(),
            two_way_enabled: source.two_way_enabled,
            two_way_channel_arn: source.two_way_channel_arn.clone(),
            two_way_channel_role: source.two_way_channel_role.clone(),
            self_managed_opt_outs_enabled: source.self_managed_opt_outs_enabled,
            opt_out_list_name: source.opt_out_list_name.clone(),
            // Shared routes are off on a fresh pool: "by default, this is set to False"
            // (`PoolInformation$SharedRoutesEnabled`), and only `UpdatePool` turns them on.
            shared_routes_enabled: false,
            deletion_protection_enabled,
            tags,
            // "The new pool inherits its configuration from the specified origination
            // identity. This includes keywords": the identity's whole keyword set is the
            // pool's from the moment the pool exists, so a keyword put on the number before
            // the create is one a read addressed at the pool resolves.
            keywords: source.keywords.clone(),
            created_timestamp: now,
        };
        self.pools.insert(id.clone(), record);
        // The number is now an origination identity of the pool, so every read of the number
        // reports the pool it belongs to and every keyword write addressed at the number is
        // refused in favour of the pool.
        if let Some(number) = self.phone_numbers.get_mut(phone_number_id) {
            number.pool_id = Some(id.clone());
        }
        Some(id)
    }

    /// Move every pool whose creation is already DUE to [`POOL_ACTIVE`], and answer nothing:
    /// the transition is the clock's, owed from [`pool_active_at`] on whether or not anybody
    /// asks, so a read materialises what is already owed rather than deciding anything.
    pub fn settle_pool_creations(&mut self, now: SystemTime) {
        for pool in self.pools.values_mut() {
            if pool.status == POOL_CREATING && now >= pool.active_at {
                pool.status = POOL_ACTIVE.to_string();
            }
        }
    }

    /// Close the pool `id` names, answering the record it removed in the terminal
    /// [`POOL_DELETING`] status.
    ///
    /// "Deleting a pool disassociates all origination identities from that pool"
    /// (`DeletePool`), so every number that was an origination identity of it becomes a
    /// standalone one again — it keeps its own keyword configurations, which are its own
    /// again — and the idempotency entry that opened the pool is forgotten with it, so a
    /// replayed create opens a new pool rather than pointing at one that is gone.
    ///
    /// `None` when the store holds no pool under that id, so nothing is written.
    pub fn close_pool(&mut self, id: &str) -> Option<PoolRecord> {
        let mut closed = self.pools.remove(id)?;
        closed.status = POOL_DELETING.to_string();
        for number in self.phone_numbers.values_mut() {
            if number.pool_id.as_deref() == Some(id) {
                number.pool_id = None;
            }
        }
        self.forget_client_tokens_for(super::CREATE_POOL, id);
        Some(closed)
    }
}

#[cfg(test)]
mod tests {
    //! When a pool created around one origination identity falls due its terminal status: a
    //! pool has nothing of its own to provision, so it is as ready as the identity it was
    //! created around, whatever kind of number that is.

    use std::time::Duration;

    use super::*;
    use crate::state::{RequestedNumber, NUMBER_PROVISIONING_SPAN, SELF_SERVED_NUMBER_TYPES};

    /// An instant the identities under test are requested at, so the test drives the clock
    /// instead of waiting for it.
    const REQUESTED_AT: SystemTime = SystemTime::UNIX_EPOCH;

    /// A pool is minted in [`POOL_CREATING`] — the status the create itself is answered with —
    /// and a read reports it [`POOL_ACTIVE`] once the identity it was created around is
    /// itself provisioned: at once around a number this service serves itself, and only after
    /// that number's own span around one a carrier provisions.
    #[test]
    fn a_pool_is_active_once_the_identity_it_was_created_around_is() {
        // Rows differing along the kind of origination identity the pool is created around,
        // which is what the rule generalises over.
        let cases: &[(&str, &str, Duration)] = &[
            ("a pool around a simulator number", "SIMULATOR", Duration::ZERO),
            ("a pool around a long code", "LONG_CODE", NUMBER_PROVISIONING_SPAN),
            (
                "a pool around a toll-free number",
                "TOLL_FREE",
                NUMBER_PROVISIONING_SPAN,
            ),
        ];
        for (case, number_type, wait) in cases {
            let mut state = ComAmazonawsPinpointsmsvoicev2Pinpointsmsvoicev2State::default();
            let number = state.lease_phone_number(
                "us-east-1",
                RequestedNumber {
                    iso_country_code: "US".to_string(),
                    message_type: "TRANSACTIONAL".to_string(),
                    number_capabilities: vec!["SMS".to_string()],
                    number_type: (*number_type).to_string(),
                    selected: None,
                },
                REQUESTED_AT,
            );
            // The pool is created in the same breath as the lease, which is the shape of
            // "request a number, build a pool on it, use it".
            let id = state
                .open_pool("us-east-1", &number, false, Vec::new(), REQUESTED_AT)
                .unwrap_or_else(|| panic!("case {case:?}: the pool is opened around {number}"));
            let minted = status_of(&state, &id);
            assert_eq!(
                minted, POOL_CREATING,
                "case {case:?}: the create is answered with the pool still coming up, got \
                 {minted:?}"
            );
            let due = state.pools[&id].active_at;
            assert_eq!(
                due,
                REQUESTED_AT + *wait,
                "case {case:?}: expected the transition due at {:?}, got {due:?}",
                REQUESTED_AT + *wait
            );

            // The read that follows the create: a pool around an identity that needs no
            // provisioning is already active, one around an identity still coming up is not.
            state.settle_pool_creations(REQUESTED_AT);
            let first_read = status_of(&state, &id);
            let expected = if wait.is_zero() {
                POOL_ACTIVE
            } else {
                POOL_CREATING
            };
            assert_eq!(
                first_read, expected,
                "case {case:?}: expected the first read after the create to report \
                 {expected:?}, got {first_read:?}"
            );
            state.settle_pool_creations(due);
            let settled = status_of(&state, &id);
            assert_eq!(
                settled, POOL_ACTIVE,
                "case {case:?}: expected {POOL_ACTIVE:?} once the identity is provisioned, got \
                 {settled:?}"
            );
        }
    }

    /// A pool never falls due before its own create, however long ago the identity it was
    /// created around became usable.
    #[test]
    fn a_pool_never_falls_due_before_its_own_create() {
        let identity_active_at = REQUESTED_AT;
        for later in [Duration::ZERO, Duration::from_secs(1), Duration::from_secs(86_400)] {
            let created = REQUESTED_AT + later;
            let due = pool_active_at(created, identity_active_at);
            assert!(
                due >= created,
                "case {later:?} after the identity became usable: expected the pool due no \
                 earlier than its create {created:?}, got {due:?}"
            );
        }
        // And it is the identity's instant that governs when that is the later of the two.
        let created = REQUESTED_AT;
        let identity_active_at = REQUESTED_AT + NUMBER_PROVISIONING_SPAN;
        let due = pool_active_at(created, identity_active_at);
        assert_eq!(
            due, identity_active_at,
            "case \"an identity still coming up\": expected the pool due with the identity at \
             {identity_active_at:?}, got {due:?}"
        );
        // The one kind of identity that needs no provisioning is what makes the first read
        // after the create report the pool active.
        assert!(
            SELF_SERVED_NUMBER_TYPES.contains(&"SIMULATOR"),
            "case \"a simulator number\": expected it among the self-served number types, got \
             {SELF_SERVED_NUMBER_TYPES:?}"
        );
    }

    /// The `PoolStatus` the store holds for one pool.
    fn status_of(
        state: &ComAmazonawsPinpointsmsvoicev2Pinpointsmsvoicev2State,
        id: &str,
    ) -> String {
        state
            .pools
            .get(id)
            .unwrap_or_else(|| panic!("the store holds the pool {id} it just opened"))
            .status
            .clone()
    }
}
