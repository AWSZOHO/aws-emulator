// SPDX-License-Identifier: CC0-1.0

//! How this service's record stores are kept within [`MAX_RETAINED_OPERATIONS`]: the ONE
//! eviction policy every one of them is bounded by.
//!
//! A Region retains records of two kinds — the `Operation`s a control call files
//! ([`RegionState::operations`]) and the `ConfigurationCheckOperation`s a check run files
//! ([`RegionState::configuration_check_operations`]) — and both are bounded the same way,
//! because both are polled the same way: a caller handed an id reads that record back
//! until the work it tracks has finished. So the record a full store gives up is the
//! oldest one whose work is ALREADY OVER, and a record still running is given up only
//! when no finished one is left. That order is stated here, once, as
//! [`RetainedRecord::eviction_rank`]: a store is bounded by passing it to
//! [`evict_oldest`], which reads the rank off the record itself, so no caller can bound
//! one by a rule of its own.
//!
//! Both kinds of record are also POLLED the same way, so when the clock owes one its
//! terminal status is the same question for both: it is stated here once as
//! [`RetainedRecord::terminal_due`], and each kind's own `settle` asks that rather than
//! deciding it again — so the two cannot come to materialise finished work at different
//! instants.

use super::*;

/// A record a Region RETAINS and bounds: one that tracks a unit of work a caller polls by
/// the id the call that started it handed out.
///
/// The readings a store's bound and the due test are decided from, and nothing else: the
/// record's `OperationStatus`, the instant its work started and the instant its terminal
/// status falls due.
pub(super) trait RetainedRecord {
    /// This record's `OperationStatus` — see the `OPERATION_STATUS_*` constants.
    fn status(&self) -> &str;

    /// When the work this record tracks started.
    fn start_time(&self) -> SystemTime;

    /// When the terminal status of the work this record tracks falls due. See
    /// [`TRANSITION_SPAN`].
    fn terminal_due_at(&self) -> SystemTime;

    /// Whether the terminal status of this record's work has fallen due by `now` and has
    /// not been materialised yet — which is when that record's `settle` has something to
    /// do.
    ///
    /// A record is filed `INPROGRESS` and is owed its outcome at
    /// [`Self::terminal_due_at`] whether or not anybody asks, so the work the clock has
    /// already finished is exactly the work of a record still reported as running whose
    /// due instant `now` has reached. Stated here for every kind of retained record, so
    /// one kind cannot report finished work finished at an instant another would not.
    fn terminal_due(&self, now: SystemTime) -> bool {
        self.status() == OPERATION_STATUS_INPROGRESS && now >= self.terminal_due_at()
    }

    /// How this record ranks for eviction when the store it is in is full: the record
    /// with the SMALLEST rank is the one [`evict_oldest`] drops.
    ///
    /// A record whose work has already reached a terminal status outranks every record
    /// still running, and among equals the oldest goes first — so a caller polling a
    /// fresh record can still resolve it, whatever else the Region holds.
    fn eviction_rank(&self) -> (bool, SystemTime) {
        (self.status() == OPERATION_STATUS_INPROGRESS, self.start_time())
    }
}

impl RetainedRecord for StoredOperation {
    fn status(&self) -> &str {
        &self.status
    }

    fn start_time(&self) -> SystemTime {
        self.start_time
    }

    fn terminal_due_at(&self) -> SystemTime {
        self.terminal_due_at
    }
}

impl RetainedRecord for StoredConfigurationCheckOperation {
    fn status(&self) -> &str {
        &self.status
    }

    fn start_time(&self) -> SystemTime {
        self.start_time
    }

    fn terminal_due_at(&self) -> SystemTime {
        self.terminal_due_at
    }
}

/// Keep `records` within [`MAX_RETAINED_OPERATIONS`], dropping the oldest record that has
/// already reached a terminal status first so a caller polling a fresh record can still
/// resolve it.
///
/// The order is the records' own ([`RetainedRecord::eviction_rank`]): the record with the
/// smallest rank goes first.
pub(super) fn evict_oldest<T: RetainedRecord>(records: &mut BTreeMap<String, T>) {
    while records.len() > MAX_RETAINED_OPERATIONS {
        let victim = records
            .iter()
            .min_by_key(|(_, record)| record.eviction_rank())
            .map(|(id, _)| id.clone());
        match victim {
            Some(id) => {
                records.remove(&id);
            }
            None => break,
        }
    }
}
