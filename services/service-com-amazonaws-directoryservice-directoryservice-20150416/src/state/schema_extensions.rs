// SPDX-License-Identifier: CC0-1.0

//! THE SCHEMA EXTENSIONS ONE DIRECTORY HOLDS: what `StartSchemaExtension` persisted, the
//! phases the clock walks it through and what `ListSchemaExtensions` reports about it.

use super::*;

/// One stored schema extension: what `StartSchemaExtension` persisted and
/// `ListSchemaExtensions` reports.
///
/// The `LdifContent` the start was called with is deliberately NOT a field: it is the
/// schema change itself, which this emulator holds no representation of, no operation
/// reports it back, and state this emulator does not need is state it must not hold.
#[derive(Debug, Clone)]
pub struct SchemaExtensionRecord {
    pub schema_extension_id: String,
    /// The `Description` the start was called with, reported back unchanged.
    pub description: String,
    /// One of the modelled `SchemaExtensionStatus` values.
    pub status: String,
    /// "The reason for the `SchemaExtensionStatus`", when there is one to report.
    pub status_reason: Option<String>,
    /// "The date and time that the schema extension started being applied to the
    /// directory", the `StartDateTime` member reports.
    pub start_date_time: SystemTime,
    /// "The date and time that the schema extension was completed": `None` until the
    /// extension reaches a status that has an end.
    pub end_date_time: Option<SystemTime>,
    /// Whether the start asked for a snapshot of the directory before the extension was
    /// applied (`CreateSnapshotBeforeSchemaExtension`), which is what decides whether the
    /// walk reports the [`SCHEMA_EXTENSION_STATUS_CREATING_SNAPSHOT`] phase at all.
    pub snapshot_first: bool,
    /// When the next status of the walk this record is on falls due; `None` once there is
    /// no status left to reach. See [`SCHEMA_EXTENSION_PHASE_SPAN`].
    pub status_due_at: Option<SystemTime>,
    /// Creation rank, from
    /// [`ComAmazonawsDirectoryserviceDirectoryservice20150416State::next_seq`], shared
    /// with the directories so every listing of this service pages over one ordering.
    pub seq: u64,
}

impl SchemaExtensionRecord {
    /// Whether this extension is still early enough in its application to be cancelled:
    /// its status is one of [`CANCELLABLE_SCHEMA_EXTENSION_STATUSES`].
    pub fn is_cancellable(&self) -> bool {
        CANCELLABLE_SCHEMA_EXTENSION_STATUSES.contains(&self.status.as_str())
    }

    /// Cancel this extension as of `now`: it enters the transient
    /// [`SCHEMA_EXTENSION_STATUS_CANCEL_IN_PROGRESS`] and owes the clock the rollback walk
    /// that settles on [`SCHEMA_EXTENSION_STATUS_CANCELLED`], which is what
    /// [`Self::advance_clock`] materialises — so a caller listing straight after the
    /// cancel still sees the winding back under way, and the phases the start owed are no
    /// longer owed.
    pub fn cancel(&mut self, now: SystemTime) {
        self.status = SCHEMA_EXTENSION_STATUS_CANCEL_IN_PROGRESS.to_string();
        self.status_due_at = Some(now + SCHEMA_EXTENSION_PHASE_SPAN);
    }

    /// The status this extension reaches when the phase it is in falls due, or `None`
    /// once it is in one it never leaves on its own.
    ///
    /// THE walk of the modelled `SchemaExtensionStatus` enum this service reports, in one
    /// place: applying an extension goes `Initializing`, the snapshot phase when the start
    /// asked for one, `UpdatingSchema`, `Replicating` and then `Completed`; cancelling one
    /// goes `CancelInProgress`, `RollbackInProgress` and then `Cancelled`. A terminal
    /// status (and `Failed`, which nothing here records) has no next one.
    #[must_use]
    pub fn next_status(&self) -> Option<&'static str> {
        match self.status.as_str() {
            SCHEMA_EXTENSION_STATUS_INITIALIZING => Some(if self.snapshot_first {
                SCHEMA_EXTENSION_STATUS_CREATING_SNAPSHOT
            } else {
                SCHEMA_EXTENSION_STATUS_UPDATING_SCHEMA
            }),
            SCHEMA_EXTENSION_STATUS_CREATING_SNAPSHOT => {
                Some(SCHEMA_EXTENSION_STATUS_UPDATING_SCHEMA)
            }
            SCHEMA_EXTENSION_STATUS_UPDATING_SCHEMA => Some(SCHEMA_EXTENSION_STATUS_REPLICATING),
            SCHEMA_EXTENSION_STATUS_REPLICATING => Some(SCHEMA_EXTENSION_STATUS_COMPLETED),
            SCHEMA_EXTENSION_STATUS_CANCEL_IN_PROGRESS => {
                Some(SCHEMA_EXTENSION_STATUS_ROLLBACK_IN_PROGRESS)
            }
            SCHEMA_EXTENSION_STATUS_ROLLBACK_IN_PROGRESS => Some(SCHEMA_EXTENSION_STATUS_CANCELLED),
            _ => None,
        }
    }

    /// Materialise every phase of this extension's walk the clock has already made due,
    /// as of `now`.
    ///
    /// Each phase stores the NEXT phase's due instant, so the walk is driven by the
    /// instant the phase fell due rather than by the call that happens to observe it: an
    /// extension nobody read for the whole of its application is reported in exactly the
    /// status it would have been had every phase been polled. A terminal status is where
    /// the walk stops, and it is the first status that has an end instant to report —
    /// "the date and time that the schema extension was completed".
    pub fn advance_clock(&mut self, now: SystemTime) {
        while let Some(due) = self.status_due_at {
            if now < due {
                break;
            }
            let Some(next) = self.next_status() else {
                self.status_due_at = None;
                break;
            };
            self.status = next.to_string();
            if matches!(
                next,
                SCHEMA_EXTENSION_STATUS_COMPLETED | SCHEMA_EXTENSION_STATUS_CANCELLED
            ) {
                self.end_date_time = Some(due);
                self.status_due_at = None;
            } else {
                self.status_due_at = Some(due + SCHEMA_EXTENSION_PHASE_SPAN);
            }
        }
    }

    /// This schema extension as the modelled `SchemaExtensionInfo` structure.
    pub fn to_info(&self, directory_id: &str) -> SchemaExtensionInfo {
        SchemaExtensionInfo {
            directory_id: Some(directory_id.to_string()),
            schema_extension_id: Some(self.schema_extension_id.clone()),
            description: Some(self.description.clone()),
            schema_extension_status: Some(self.status.clone()),
            schema_extension_status_reason: self.status_reason.clone(),
            start_date_time: Some(as_timestamp(self.start_date_time)),
            end_date_time: self.end_date_time.map(as_timestamp),
        }
    }
}
