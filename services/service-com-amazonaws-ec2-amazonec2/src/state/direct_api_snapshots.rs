// SPDX-License-Identifier: CC0-1.0

//! The one snapshot resource the EBS DIRECT APIs and this service share, from this side.
//!
//! `ebs:StartSnapshot` "creates a new Amazon EBS snapshot" and `ec2:CreateSnapshot` /
//! `ec2:CopySnapshot` create one too, so a snapshot id names ONE snapshot of the account
//! whichever API minted it. WHICH plane keeps WHICH half of it follows from which plane
//! answers for that half:
//!
//! * the snapshot's own RECORD — its state, its progress, its completion time, the volume it
//!   was taken of — belongs to whichever plane created it, because `ec2:DescribeSnapshots` is
//!   the only read that reports those and the direct APIs model no read of a snapshot's state
//!   at all. A snapshot a direct-API create minted has its record in the EBS store; a snapshot
//!   an EC2 create minted has its record in THIS store, beside every other snapshot of the
//!   account.
//! * the snapshot's BLOCKS belong to the EBS store, because the direct APIs are the only plane
//!   that serves a block.
//!
//! So this module is the seam, and it carries exactly two directions of traffic.
//!
//! READING, for the snapshots whose record the EBS store holds: it reads that store through
//! the owning crate's own
//! [`state accessor`](::service_com_amazonaws_ebs_ebs::state::service_state) and projects each
//! such snapshot onto [`SnapshotView`], the shape every EC2 snapshot report answers with.
//! Nothing is copied into this service's store for them: a snapshot a direct-API create minted
//! has exactly one record, held by the service whose calls create, fill and seal it, so the two
//! sides cannot disagree about its state, its size or its encryption. A snapshot THIS service
//! created is skipped by the projection
//! ([`::service_com_amazonaws_ebs_ebs::state::Snapshot::is_control_plane`]), because its record
//! is already here — which is what keeps one snapshot reported once.
//!
//! The projection is a READ: the `pending` -> `error` move an unsealed snapshot's `Timeout`
//! owes is DERIVED here from the expiry instant the EBS store already holds
//! (`StartSnapshotRequest$Timeout`, "the snapshot is automatically cancelled" if it is not
//! completed in time), exactly as the EBS store's own materialisation compares it, so this
//! read observes that move without writing to another service's state.
//!
//! WRITING, for the snapshots this service creates — two writes, both at the life boundaries of
//! a record this service owns, and neither of them a second copy of anything this store already
//! answers for:
//!
//! * the CREATE ([`register_control_plane_snapshot`]) registers the snapshot's CONTENT with the
//!   EBS store: the blocks of the source its create named, plus the facts that store needs to
//!   serve them, each read off the record this store just wrote so the two planes cannot
//!   disagree about them. Without it the direct APIs would hold no block for a snapshot EC2
//!   reports as completed, and would answer every read of it as a snapshot that does not exist.
//! * the DELETE ([`delete_direct_api_snapshot`]) removes a record from it: `ec2:DeleteSnapshot`
//!   "deletes the specified snapshot" of the account, the EBS direct APIs model no delete of
//!   their own, and one resource has one removal — so the delete removes the record through the
//!   owning crate's own removal rather than hiding the snapshot behind a tombstone of this
//!   service's, and takes the registered content of a snapshot of THIS store with it.
//!
//! LOCK ORDER: an EC2 operation takes its OWN store first and the EBS store second (every
//! function here is called with the EC2 store already locked, or with none locked at all),
//! and no EBS handler reads this service's store — so the two orders cannot invert.
//!
//! BOUNDS: a projection costs one `Snapshot` per snapshot that store holds, which is bounded
//! by the EBS service's own ceiling on stored snapshots
//! (`service_com_amazonaws_ebs_ebs::state::MAX_STORED_SNAPSHOTS`) — no request can grow it —
//! and the block BYTES are never copied: a snapshot's size is counted off its block map.
//! What a reader then spends comparing these snapshots against a request's filters is charged
//! to that reader's own match budget, the same one its own store's snapshots are charged to.

use std::collections::BTreeMap;
use std::time::SystemTime;

use ::service_com_amazonaws_ebs_ebs::state::{
    self as ebs_store, ControlPlaneSnapshot, Snapshot as DirectApiSnapshot,
    SnapshotStatus as DirectApiSnapshotStatus,
};

use super::*;

/// Every snapshot the EBS direct APIs hold for this account as of `now`, keyed by
/// `SnapshotId`, as the `Snapshot` shape an EC2 report answers with.
///
/// Empty when this service is mounted on an engine the EBS service is not mounted on, which
/// is the same answer as an account that has started no direct-API snapshot: an EC2 read
/// reports the snapshots there are, and is never refused for want of the other service.
///
/// Keyed by id in a [`BTreeMap`], so a report built from it is in the same `SnapshotId` order
/// as one built from this service's own store and a page token can name a position in the
/// merged sequence.
pub fn direct_api_snapshots<Eng: Send + Sync + 'static>(
    engine: &Eng,
    now: SystemTime,
) -> BTreeMap<String, SnapshotView> {
    let Some(state) = ebs_store::service_state(engine) else {
        return BTreeMap::new();
    };
    let store = state.lock();
    store
        .snapshots
        .iter()
        // A snapshot THIS service created has its own record here, which is the one every EC2
        // read answers from; the direct-API store keeps only the blocks the direct APIs serve
        // for it ([`register_control_plane_snapshot`]), so projecting it would report one
        // snapshot twice.
        .filter(|(_, snapshot)| !snapshot.is_control_plane())
        .map(|(snapshot_id, snapshot)| (snapshot_id.clone(), snapshot_view(snapshot, now)))
        .collect()
}

/// The one snapshot the EBS direct APIs hold under `snapshot_id` as of `now`, or `None` when
/// they hold none.
///
/// The single-id half of [`direct_api_snapshots`], for the operations that resolve a
/// `SnapshotId` the request named rather than reporting the whole set — so neither side
/// projects a snapshot the other would project differently.
pub fn direct_api_snapshot<Eng: Send + Sync + 'static>(
    engine: &Eng,
    snapshot_id: &str,
    now: SystemTime,
) -> Option<SnapshotView> {
    let state = ebs_store::service_state(engine)?;
    let store = state.lock();
    let snapshot = store
        .snapshots
        .get(snapshot_id)
        .filter(|snapshot| !snapshot.is_control_plane())?;
    Some(snapshot_view(snapshot, now))
}

/// Whether the EBS direct APIs hold a snapshot under `snapshot_id`.
///
/// For a validator that only has to RESOLVE the id — a snapshot the account holds is one its
/// id names on either side, so a reader asks this beside its own store rather than refusing
/// an id the other service minted.
pub fn direct_api_snapshot_exists<Eng: Send + Sync + 'static>(
    engine: &Eng,
    snapshot_id: &str,
) -> bool {
    ebs_store::service_state(engine).is_some_and(|state| {
        state
            .lock()
            .snapshots
            .get(snapshot_id)
            .is_some_and(|snapshot| !snapshot.is_control_plane())
    })
}

/// Which source a snapshot this service CREATES holds the content of.
///
/// A snapshot holds what its source held: a copy duplicates another snapshot, and a snapshot
/// of a volume holds that volume's data — which, for every volume of this emulator, is the
/// data of the snapshot it was restored from (`CreateVolumeRequest$SnapshotId`, "the snapshot
/// from which to create the volume"), a volume restored from none holding none.
#[derive(Debug, Clone, Copy)]
pub enum SnapshotContent<'a> {
    /// What the volume this id names holds.
    OfVolume(&'a str),
    /// What the snapshot this id names holds.
    OfSnapshot(&'a str),
}

impl SnapshotContent<'_> {
    /// The snapshot whose blocks the content is, resolved against `store`: the source
    /// snapshot itself, or the snapshot the source volume restores from.
    fn source_snapshot_id(self, store: &ComAmazonawsEc2Amazonec2State) -> Option<String> {
        match self {
            Self::OfSnapshot(snapshot_id) => Some(snapshot_id.to_string()),
            Self::OfVolume(volume_id) => store
                .volumes
                .get(volume_id)
                .and_then(|record| record.view.snapshot_id.clone()),
        }
    }
}

/// Register the snapshot `snapshot_id` this service just created with the EBS direct-API
/// block store, holding the blocks `content` names.
///
/// The two APIs describe ONE snapshot resource, and the direct APIs are the only plane that
/// serves a BLOCK — so a snapshot an EC2 create made is one whose blocks a client lists,
/// reads, diffs and starts a direct-API snapshot from, exactly as it can for a snapshot
/// `ebs:StartSnapshot` minted. What this hands over is read off the record this store just
/// wrote ([`SnapshotRecord`]), so neither plane can report a different size, encryption or
/// instant for it; the direct-API record is marked as this plane's, so an EC2 read still
/// answers from the record here and reports the snapshot once.
///
/// Called with THIS store's guard held and none of the EBS store's, which is the one lock
/// order this crate keeps. A snapshot the direct-API store has no room for is simply not
/// registered (`false`): the control plane's own record stands either way, and such a snapshot
/// is one the direct APIs hold no content for — so a caller that needs the registration to
/// have happened reads the answer rather than assuming it.
#[must_use = "a snapshot the direct-API store had no room for holds no block there"]
pub fn register_control_plane_snapshot<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &ComAmazonawsEc2Amazonec2State,
    snapshot_id: &str,
    content: SnapshotContent<'_>,
) -> bool {
    let Some(record) = store.snapshots.get(snapshot_id) else {
        return false;
    };
    let registration = ControlPlaneSnapshot {
        snapshot_id: snapshot_id.to_string(),
        owner_id: record
            .view
            .owner_id
            .clone()
            .unwrap_or_else(|| ::engine::emulator_account_id().to_string()),
        // Every writer of a snapshot of this store fills these off the source it took the
        // snapshot of, so the fallbacks stand for a record that carries neither rather than
        // for a case a create reaches: the account that owns every snapshot here, a size of
        // nothing, and this instant.
        volume_size: record.view.volume_size.map_or(0, i64::from),
        start_time: record
            .view
            .start_time
            .map(date_time_to_system_time)
            .unwrap_or_else(SystemTime::now),
        completes_at: record.completion_time,
        description: record.view.description.clone(),
        tags: record
            .view
            .tags
            .iter()
            .flatten()
            .map(|tag| ebs_store::StoredTag {
                key: tag.key.clone(),
                value: tag.value.clone(),
            })
            .collect(),
        source_snapshot_id: content.source_snapshot_id(store),
        encryption: control_plane_encryption(&record.view),
    };
    let Some(state) = ebs_store::service_state(engine) else {
        return false;
    };
    let mut direct_api = state.lock();
    direct_api.register_control_plane_snapshot(registration)
}

/// The server-side encryption `view` records, as the direct-API store holds one.
///
/// The three facts travel as one value on that side ([`ebs_store::SnapshotEncryption`]): a
/// snapshot encrypted under a key a caller named reports that key, one encrypted without a
/// named key is encrypted under the Amazon EBS managed key, and an unencrypted snapshot has
/// neither a type nor a key.
fn control_plane_encryption(view: &SnapshotView) -> ebs_store::SnapshotEncryption {
    match (view.encrypted, view.kms_key_id.clone()) {
        (Some(true), Some(kms_key_arn)) => ebs_store::SnapshotEncryption::kms(kms_key_arn),
        (Some(true), None) => ebs_store::SnapshotEncryption::ebs_managed(),
        _ => ebs_store::SnapshotEncryption::unencrypted(),
    }
}

/// Delete the snapshot the EBS direct APIs hold under `snapshot_id`, answering whether one
/// was there to delete.
///
/// The ONE write this module makes, and the only one it can make: the EBS direct APIs model
/// no delete of their own, while `ec2:DeleteSnapshot` "deletes the specified snapshot" of the
/// account — and a snapshot minted through the direct APIs is a snapshot of that account. The
/// record it removes is the one that service keeps, through that crate's own removal
/// ([`ebs_store::ComAmazonawsEbsEbsState::remove_snapshot`]), so the delete takes the
/// snapshot's blocks and the `ClientToken` rows that named it too and leaves no copy of it
/// anywhere.
///
/// `false` for a snapshot those APIs do not hold, including on an engine the EBS service is
/// not mounted on — the caller has already resolved the id and answers the not-found refusal
/// for it.
pub fn delete_direct_api_snapshot<Eng: Send + Sync + 'static>(
    engine: &Eng,
    snapshot_id: &str,
) -> bool {
    ebs_store::service_state(engine).is_some_and(|state| {
        let mut store = state.lock();
        store.remove_snapshot(snapshot_id).is_some()
    })
}

/// One snapshot of the EBS direct-API store as the `Snapshot` shape, as of `now`.
///
/// Every member is read off that record or derived from it; a member a snapshot of this kind
/// carries nothing for is reported as carrying nothing, the way this crate's own snapshot
/// writers report theirs.
fn snapshot_view(snapshot: &DirectApiSnapshot, now: SystemTime) -> SnapshotView {
    let state = direct_api_snapshot_state(snapshot, now);
    let completed = state == SNAPSHOT_STATE_COMPLETED;
    SnapshotView {
        snapshot_id: Some(snapshot.snapshot_id.clone()),
        owner_id: Some(snapshot.owner_id.clone()),
        description: snapshot.description.clone(),
        // "The size of the volume, in GiB" (`Snapshot$VolumeSize`) is the size the direct
        // API's caller declared the snapshot's volume to be
        // (`StartSnapshotRequest$VolumeSize`, "the size of the volume, in GiB"). A value
        // outside the modelled width of the EC2 member is reported as none rather than
        // wrapped, which the EBS handler's own bound makes unreachable.
        volume_size: i32::try_from(snapshot.volume_size).ok(),
        // "The ID of the volume that was used to create the snapshot" (`Snapshot$VolumeId`):
        // a direct-API snapshot is written block by block by its caller rather than taken
        // from a volume, so there is no volume of the account to name — the same answer an
        // imported snapshot gives, whose source is a disk image outside this emulator.
        volume_id: None,
        state: Some(state.to_string()),
        progress: Some(direct_api_snapshot_progress(state).to_string()),
        // "The time stamp when the snapshot was initiated" (`Snapshot$StartTime`): when
        // `StartSnapshot` created it.
        start_time: Some(system_time_to_date_time(snapshot.start_time)),
        // "The time stamp when the snapshot was completed" (`Snapshot$CompletionTime`): when
        // `CompleteSnapshot` sealed it, which only a sealed snapshot has.
        completion_time: completed
            .then(|| snapshot.completed_at.map(system_time_to_date_time))
            .flatten(),
        encrypted: Some(snapshot.encrypted),
        // "The Amazon Resource Name (ARN) of the KMS key that was used to protect the volume
        // encryption key" (`Snapshot$KmsKeyId`): the key the direct-API caller named, which
        // that API takes as an ARN too (`StartSnapshotRequest$KmsKeyArn`).
        kms_key_id: snapshot.kms_key_arn.clone(),
        // Both models spell the same server-side encryption types (`SSEType`: `sse-ebs`,
        // `sse-kms`, `none`), so the type the snapshot was created with is carried through as
        // it stands; a snapshot with no server-side encryption carries none.
        sse_type: snapshot
            .sse_type
            .map(|sse_type| sse_type.as_wire().to_string()),
        tags: Some(
            snapshot
                .tags
                .iter()
                .map(|tag| Tag {
                    key: tag.key.clone(),
                    value: tag.value.clone(),
                })
                .collect(),
        ),
        // "`standard` indicates that the snapshot is stored in the standard snapshot storage
        // tier and that it is ready for use" (`Snapshot$StorageTier`): the tier every
        // snapshot is created in, `archive` being where `ModifySnapshotTier` moves one.
        storage_tier: Some(SNAPSHOT_STORAGE_TIER_STANDARD.to_string()),
        // "The full snapshot size […] represents the size of all the blocks that were
        // written" (`Snapshot$FullSnapshotSizeInBytes`): for a snapshot written through the
        // direct APIs those blocks are exactly the ones its store holds, each of the
        // snapshot's own block size. Only a SEALED snapshot has a full size — one still
        // taking writes has no final set of blocks to measure.
        full_snapshot_size_in_bytes: completed.then(|| full_snapshot_size_in_bytes(snapshot)),
        // "Only for snapshot copies […] `standard` - The snapshot copy was created with a
        // standard snapshot copy operation" (`Snapshot$TransferType`): EC2 reports a transfer
        // type for every snapshot it reports, and `time-based` belongs to the one kind of
        // write that asks for a completion duration — which the direct APIs' own write does
        // not take, so a snapshot written through them is a standard one.
        transfer_type: Some(SNAPSHOT_TRANSFER_TYPE_STANDARD.to_string()),
        // The members a direct-API snapshot carries nothing for, for the reasons this crate's
        // own snapshot writers record against the same shape: the owner alias names an
        // Amazon-published snapshot, the Outpost ARN one stored on an Outpost, the
        // Availability Zone one in a Local Zone, the restore expiry a temporarily restored
        // archived snapshot, the completion duration a time-based copy, the
        // state message a failed asynchronous copy, and the data encryption key id a member
        // "only returned by DescribeSnapshots" for a snapshot of an encrypted volume this
        // emulator holds no key material for.
        owner_alias: None,
        outpost_arn: None,
        availability_zone: None,
        restore_expiry_time: None,
        completion_duration_minutes: None,
        state_message: None,
        data_encryption_key_id: None,
        // "The additional KMS keys that are associated with the snapshot"
        // (`Snapshot$AssociatedKmsKeys`): additional keys are attached by
        // `AssociateKmsKeyId`, which no snapshot of this store has been given.
        associated_kms_keys: None,
    }
}

/// The `SnapshotState` the EBS direct-API `Status` of `snapshot` is, as of `now`.
///
/// `pending` and `completed` are the same word on both sides. `error` is the third: the EBS
/// store moves a snapshot there when its `Timeout` elapses unsealed and when the completion it
/// accepted declared a count other than the blocks written into it, and the first of those is
/// owed by the CLOCK at an instant that store already holds — so it is derived here from the
/// same comparison rather than read as `pending` until some EBS call next materialises it.
fn direct_api_snapshot_state(snapshot: &DirectApiSnapshot, now: SystemTime) -> &'static str {
    match snapshot.status {
        DirectApiSnapshotStatus::Completed => SNAPSHOT_STATE_COMPLETED,
        DirectApiSnapshotStatus::Error => SNAPSHOT_STATE_ERROR,
        DirectApiSnapshotStatus::Pending if now >= snapshot.expiry_time => SNAPSHOT_STATE_ERROR,
        DirectApiSnapshotStatus::Pending => SNAPSHOT_STATE_PENDING,
    }
}

/// "The progress of the snapshot, as a percentage" (`Snapshot$Progress`) for a snapshot in
/// `state`: the same fact as the state, as it is for every snapshot this crate reports — all
/// of the data has been written for a `completed` snapshot, and none of it is accounted for
/// in one that is still being written or was cancelled before it was sealed.
fn direct_api_snapshot_progress(state: &str) -> &'static str {
    if state == SNAPSHOT_STATE_COMPLETED {
        SNAPSHOT_PROGRESS_COMPLETED
    } else {
        SNAPSHOT_PROGRESS_PENDING
    }
}

/// The bytes the blocks of `snapshot` hold: one block's size per block its store holds.
fn full_snapshot_size_in_bytes(snapshot: &DirectApiSnapshot) -> i64 {
    i64::try_from(snapshot.blocks.len())
        .unwrap_or(i64::MAX)
        .saturating_mul(i64::from(snapshot.block_size))
}
