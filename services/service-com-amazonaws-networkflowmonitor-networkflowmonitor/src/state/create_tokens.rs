// SPDX-License-Identifier: CC0-1.0

//! The `clientToken` record every CREATE of this service recognises a replay
//! through.
//!
//! Each `@idempotent` create of this service carries an `@idempotencyToken`
//! (`clientToken`) and mints a record, so one rule serves all three of them: the
//! token is remembered next to the FINGERPRINT of the request that minted the
//! record ([`MintedCreate`]), and a later create carrying that token is a replay
//! when it asks for the same thing the remembered request asked for, answered with
//! the record as it stands, or the modelled conflict when it asks for something
//! else ("Don't reuse the same client token for other API requests").
//!
//! The comparison is against the REMEMBERED REQUEST rather than the record as it
//! stands now, which is what every member a create carries being mutable by a
//! later, legal call demands: tagging rewrites a record's `tags` and an update
//! rewrites its resource lists, so a comparison against the live record would turn
//! a verbatim retry — the exact case an `@idempotencyToken` exists for — into a
//! refusal claiming the parameters differ. It is the rule
//! [`super::update_tokens`] already follows for every update of this service,
//! stated once here for the creates.

use std::collections::HashMap;

use super::*;
use crate::ops::types::{CreateMonitorInput, CreatePerformanceMonitorInput, CreateScopeInput};

/// What a create's `clientToken` is remembered as having minted: the record's key
/// in its own store, and the fingerprint of the request that minted it.
///
/// The fingerprint is a digest rather than the request itself, for the reason
/// [`update_fingerprint`] is one: it is a fixed number of characters whatever the
/// request carried, so what one remembered token costs the store does not depend on
/// the size of the create that minted it.
#[derive(Debug, Clone)]
pub struct MintedCreate {
    /// The key of the record this token minted — a `scopeId` or a `monitorName`,
    /// whichever its store is keyed by.
    pub resource: String,
    /// The fingerprint of the create request that minted it, as the request's own
    /// `*_create_fingerprint` renders it.
    pub fingerprint: String,
}

/// What a `clientToken` on a create request means, given the request's own
/// fingerprint: which record the token already minted, and whether THIS request is
/// the one that minted it.
#[derive(Debug)]
pub enum CreateReplay<'a, R> {
    /// The token already minted this record for THIS request: the request is a
    /// replay, answered with the record as it stands without minting anything.
    Replay(&'a R),
    /// The token already minted this record for a DIFFERENT request, so the
    /// request is refused with the modelled conflict rather than answered with a
    /// resource it did not ask for ([`idempotency_conflict`]).
    Mismatch(&'a R),
}

/// What the `clientToken` `token` of a create made in `region` means for the store
/// `records`, given the `fingerprint` of the request carrying it — the check an
/// `@idempotent` create makes before anything is minted.
///
/// `None` when this Region has no record of that token, which is what a create made
/// in another Region carries ([`IdempotencyKey`]) and what a token whose record has
/// since been deleted leaves behind: such a request is not a replay and goes on to
/// mint what it asked for.
pub fn create_replay<'a, R>(
    minted: &HashMap<IdempotencyKey, MintedCreate>,
    records: &'a BTreeMap<String, R>,
    region: &str,
    token: &str,
    fingerprint: &str,
) -> Option<CreateReplay<'a, R>> {
    let remembered = minted.get(&idempotency_key(region, token))?;
    let record = records.get(&remembered.resource)?;
    Some(if remembered.fingerprint == fingerprint {
        CreateReplay::Replay(record)
    } else {
        CreateReplay::Mismatch(record)
    })
}

/// Remember `token`, in the Region the create was made in, as having minted
/// `resource` for the request `fingerprint` describes.
pub fn remember_create(
    minted: &mut HashMap<IdempotencyKey, MintedCreate>,
    region: &str,
    token: &str,
    resource: String,
    fingerprint: String,
) {
    minted.insert(
        idempotency_key(region, token),
        MintedCreate {
            resource,
            fingerprint,
        },
    );
}

/// Forget every token remembered as having minted `resource`, in every Region —
/// what a delete does with the record, so a create replaying that token mints a new
/// record rather than naming a dead one, and the store stays bounded by the records
/// that are still live.
pub fn forget_created(minted: &mut HashMap<IdempotencyKey, MintedCreate>, resource: &str) {
    minted.retain(|_, remembered| remembered.resource != resource);
}

/// What a `CreateScope` request asks for, as ONE fixed-size value a later replay is
/// compared against: the SHA-256 digest, hex encoded, of the record the request
/// would mint — its `targets` in the form a create STORES them ([`deduped_entries`],
/// so a request naming one pair twice fingerprints like the scope it minted) and
/// its tags.
///
/// The Region is not part of it because it is part of the LOOKUP
/// ([`IdempotencyKey`]): only a record this very Region's token minted is ever
/// compared against.
pub fn scope_create_fingerprint(input: &CreateScopeInput) -> String {
    use ::sha2::Digest;

    let mut hasher = ::sha2::Sha256::new();
    hash_targets(&mut hasher, &deduped_entries(&input.targets));
    hash_tags(&mut hasher, &tags_of(input.tags.as_ref()));
    ::hex::encode(hasher.finalize())
}

/// The monitor counterpart of [`scope_create_fingerprint`], over the record a
/// `CreateMonitor` would mint: its name, the scope it is created under (a token
/// reused under a different scope asks for a different monitor), both resource
/// lists in the form a create stores them, and its tags.
pub fn monitor_create_fingerprint(input: &CreateMonitorInput) -> String {
    use ::sha2::Digest;

    let mut hasher = ::sha2::Sha256::new();
    hash_field(&mut hasher, &input.monitor_name);
    hash_field(&mut hasher, &input.scope_arn);
    hash_resources(&mut hasher, &deduped_entries(&input.local_resources));
    hash_resources(
        &mut hasher,
        &deduped_entries(input.remote_resources.as_deref().unwrap_or_default()),
    );
    hash_tags(&mut hasher, &tags_of(input.tags.as_ref()));
    ::hex::encode(hasher.finalize())
}

/// The performance-monitor counterpart, over the record a
/// `CreatePerformanceMonitor` would mint. Its `scopeArn` is OPTIONAL, so the digest
/// distinguishes a request that named no scope from one that named an empty string.
pub fn performance_monitor_create_fingerprint(input: &CreatePerformanceMonitorInput) -> String {
    use ::sha2::Digest;

    let mut hasher = ::sha2::Sha256::new();
    hash_field(&mut hasher, &input.monitor_name);
    hash_optional_field(&mut hasher, input.scope_arn.as_deref());
    hash_resources(&mut hasher, &deduped_entries(&input.targets));
    hash_tags(&mut hasher, &tags_of(input.tags.as_ref()));
    ::hex::encode(hasher.finalize())
}

/// Feed an OPTIONAL string into `hasher`: a presence marker and then the value, so
/// an absent member and a present empty one are two different fingerprints. The
/// value itself is framed by [`hash_field`], the one framing every digest of this
/// store is built from.
fn hash_optional_field(hasher: &mut ::sha2::Sha256, value: Option<&str>) {
    use ::sha2::Digest;

    match value {
        Some(value) => {
            hasher.update([1u8]);
            hash_field(hasher, value);
        }
        None => hasher.update([0u8]),
    }
}

/// Feed a resource list into `hasher` in the form a create stores it: its length
/// and then each entry's identity, in the stored order — the same comparison the
/// record's own list is read back under.
fn hash_resources<T: MonitorResource>(hasher: &mut ::sha2::Sha256, list: &[T]) {
    use ::sha2::Digest;

    hasher.update(list.len().to_le_bytes());
    for entry in list {
        hash_field(hasher, entry.resource_type());
        hash_field(hasher, entry.identifier());
    }
}

/// The same for a scope's `targets`, whose identity is the three members that say
/// WHICH Region-account pair a target is ([`SetEntry`]).
fn hash_targets(hasher: &mut ::sha2::Sha256, targets: &[TargetResource]) {
    use ::sha2::Digest;

    hasher.update(targets.len().to_le_bytes());
    for target in targets {
        let (region, target_type, account) = target.set_key();
        hash_field(hasher, &region);
        hash_field(hasher, &target_type);
        hash_field(hasher, &account);
    }
}

/// Feed a tag set into `hasher`: its size and then each key and value, in the one
/// order the store holds them in, so two requests carrying the same tags in
/// different order fingerprint alike — as the records they would mint are alike.
fn hash_tags(hasher: &mut ::sha2::Sha256, tags: &BTreeMap<String, String>) {
    use ::sha2::Digest;

    hasher.update(tags.len().to_le_bytes());
    for (key, value) in tags {
        hash_field(hasher, key);
        hash_field(hasher, value);
    }
}
