// SPDX-License-Identifier: CC0-1.0

//! Where this service's numeric id counters begin.
//!
//! Every resource of this service is named by a server-generated id: the create answers
//! with it and the caller can only learn it from that answer. A caller therefore cannot
//! name a resource it has not created — an id it makes up resolves to nothing, whatever
//! the modelled `^[0-9]+$` pattern would admit of its spelling.
//!
//! The counters that mint those ids are monotonic, which is what makes a store's key order
//! its creation order and lets a page token name the record the next page resumes at. What
//! they are NOT is predictable: each family's counter starts at an origin drawn once per
//! emulator ([`MintOrigin`]), so the first id a family mints is not a value a caller could
//! have written down before the resource existed. A fixed origin would make it exactly
//! that — every run of the emulator would hand out the same first id for each family, and
//! a request naming that id would reach a real record although nothing ever created it.

use super::*;

/// How wide the band is that a seven-digit family's origin is drawn from.
///
/// The modelled `WorkflowId` / `RunId` / `RunGroupId` / `RunCacheId` / `BatchId` are
/// `^[0-9]+$` with length 1..18, and this crate mints them seven digits wide (see
/// [`FIRST_RESOURCE_ID`]). The band leaves [`RUN_CACHE_ID_OFFSET`] — the furthest family
/// offset above that floor — and every counter under it inside those seven digits.
pub const RESOURCE_ID_ORIGIN_SPAN: u64 = 8_000_000;

/// How wide the band is that a ten-digit family's origin is drawn from.
///
/// The modelled `SequenceStoreId` / `ReferenceStoreId` / `UploadId` / `ReadSetId` /
/// `ReferenceId` and the job ids beside them are `^[0-9]+$` with length 10..36, and this
/// crate mints them exactly ten digits wide (see [`FIRST_SEQUENCE_STORE_ID`]). The band
/// leaves [`READ_SET_EXPORT_JOB_ID_OFFSET`] — the furthest family offset above that floor
/// — and every counter under it inside those ten digits.
pub const STORAGE_ID_ORIGIN_SPAN: u64 = 900_000_000;

/// Where one emulator's id counters start: the offset added to a family's floor before its
/// own counter, drawn once for the life of this service's state and never moved again.
///
/// One origin per id WIDTH, not per family: the families keep the fixed offsets that hold
/// them apart from one another (so a cross-type mix-up still resolves to nothing), and the
/// origin moves the whole block of them together.
#[derive(Debug, Clone, Copy)]
pub struct MintOrigin {
    /// Added to [`FIRST_RESOURCE_ID`]; below [`RESOURCE_ID_ORIGIN_SPAN`].
    resource: u64,
    /// Added to [`FIRST_SEQUENCE_STORE_ID`]; below [`STORAGE_ID_ORIGIN_SPAN`].
    storage: u64,
}

impl Default for MintOrigin {
    /// Draw both origins, from the same unrepeatable seed every other generated name of
    /// this service is derived from ([`fresh_entropy`]). The state is constructed through
    /// `Default`, so this runs exactly once per emulator.
    fn default() -> Self {
        let seed = fresh_entropy();
        let half = |bytes: &[u8]| {
            let mut eight = [0u8; 8];
            eight.copy_from_slice(bytes);
            u64::from_be_bytes(eight)
        };
        Self {
            resource: half(&seed[0..8]) % RESOURCE_ID_ORIGIN_SPAN,
            storage: half(&seed[8..16]) % STORAGE_ID_ORIGIN_SPAN,
        }
    }
}

impl MintOrigin {
    /// The floor a seven-digit family's counter is added to.
    pub fn resource_base(&self) -> u64 {
        FIRST_RESOURCE_ID + self.resource
    }

    /// The floor a ten-digit family's counter is added to.
    pub fn storage_base(&self) -> u64 {
        FIRST_SEQUENCE_STORE_ID + self.storage
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every id a minted family can reach stays the width the model admits, wherever the
    /// origin lands: the floor itself, the top of the band, and the furthest family offset
    /// above either.
    #[test]
    fn a_drawn_origin_keeps_every_family_inside_its_modelled_width() {
        for resource in [0, RESOURCE_ID_ORIGIN_SPAN - 1] {
            let base = FIRST_RESOURCE_ID + resource;
            let widest = base + RUN_CACHE_ID_OFFSET + MAX_RUN_CACHES as u64;
            assert!(
                (1_000_000..10_000_000).contains(&widest),
                "case {resource}: a seven-digit id must stay seven digits, got {widest}"
            );
        }
        for storage in [0, STORAGE_ID_ORIGIN_SPAN - 1] {
            let base = FIRST_SEQUENCE_STORE_ID + storage;
            let widest = base + READ_SET_EXPORT_JOB_ID_OFFSET + MAX_READ_SET_EXPORT_JOBS as u64;
            assert!(
                (1_000_000_000..10_000_000_000).contains(&widest),
                "case {storage}: a ten-digit id must stay ten digits, got {widest}"
            );
        }
    }

    /// Two emulators do not start their counters at the same place, so no id of one is an
    /// id a caller of the other could have named without creating the resource.
    #[test]
    fn two_emulators_draw_different_origins() {
        let drawn: std::collections::BTreeSet<(u64, u64)> = (0..16)
            .map(|_| {
                let origin = MintOrigin::default();
                (origin.resource_base(), origin.storage_base())
            })
            .collect();
        assert!(
            drawn.len() > 1,
            "expected drawn origins to differ across emulators, got {drawn:?}"
        );
    }
}
