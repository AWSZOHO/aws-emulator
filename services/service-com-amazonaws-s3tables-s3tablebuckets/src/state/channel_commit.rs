// SPDX-License-Identifier: CC0-1.0

//! The rows a CHANNEL commits into its table: how the table comes to hold them.
//!
//! `PutRows` writes rows to a table's channel, where they are buffered until the
//! channel commits them "to the table" ([`super::channels`]). What that commit
//! leaves behind is this module's concern: the rows reach the TABLE's data, so
//! from that instant the table's Iceberg metadata document describes it as
//! holding them — a further snapshot of the table, exactly as the data a
//! migration commits into it is ([`super::migration_commit`]) and as a commit
//! through the catalog is. Without it a write would report rows accepted that
//! nothing in the table ever holds.
//!
//! Two facts about such a commit are this module's own:
//!
//! * WHEN it happens is what the CLOCK owes. The buffer is due in the table at
//!   the instant the channel's record names ([`Channel::commits_at`]), whether or
//!   not anybody asked, so the operations that report or change the table's data
//!   materialise it ([`settle_due_channel_commit`]) at THAT instant rather than
//!   at the instant they were called — two reads of a table nobody wrote to
//!   answer the same document. A channel that cannot commit at all keeps
//!   buffering, which is what its own record then reports.
//! * WHAT it commits is what the writes ACCEPTED: the rows the channel buffered,
//!   counted once into the table's record count, written as the one data file the
//!   batch becomes. A table carrying no metadata document has nothing describing
//!   its data for a snapshot to join, so the rows reach the channel's committed
//!   count and the document is left absent rather than written from a schema
//!   nothing declared.

use std::time::SystemTime;

use super::*;

impl ComAmazonawsS3tablesS3tablebucketsState {
    /// Carry out the commit the CLOCK has already made due on the channel of the
    /// table `table_arn`, as of `at`: the rows the channel buffered reach the
    /// table, and the table's data is described as holding them.
    ///
    /// `blocked` is whether the channel can commit at all
    /// ([`channel_failure`]) — while it cannot, nothing falls due and the rows
    /// stay buffered.
    ///
    /// IDEMPOTENT: the commit is made at the instant it was owed and the buffer
    /// it moved is then empty, so asking twice leaves one snapshot.
    pub fn commit_due_channel_rows(&mut self, table_arn: &str, at: SystemTime, blocked: bool) {
        if blocked {
            return;
        }
        // What the clock owes this channel: the instant its buffer was due in the
        // table, and the rows that buffer holds.
        let owed = self
            .table_by_arn(table_arn)
            .and_then(|table| table.channel.as_ref())
            .and_then(|channel| {
                let due = channel.commits_at?;
                (at >= due).then_some((due, channel.buffered_rows))
            });
        let Some((due, rows)) = owed.filter(|(_, rows)| *rows > 0) else {
            return;
        };
        // A table nothing has described yet carries no document for the commit's
        // snapshot to join: the rows are committed into the channel's own record
        // and no metadata file is written for them.
        if self
            .table_by_arn(table_arn)
            .is_none_or(|table| table.iceberg.is_none())
        {
            if let Some(channel) = self
                .table_by_arn_mut(table_arn)
                .and_then(|table| table.channel.as_mut())
            {
                channel.settled(due, false);
            }
            return;
        }

        // Everything the commit MINTS is minted before the table is taken, since
        // minting reads the store: the file the new description is written to,
        // the snapshot the rows are committed as, the manifest list naming its
        // data file, and the token that names the table's new state.
        let metadata_id = self.mint_metadata_id();
        let snapshot_id = self.mint_snapshot_id();
        let manifest_id = self.mint_metadata_id();
        let version_token = self.mint_version_token();
        let account = ::engine::emulator_account_id().to_string();
        let Some(table) = self.table_by_arn_mut(table_arn) else {
            // Unreachable: the table was resident a few lines above and this call
            // holds the store.
            return;
        };
        // The rows reach the table at the instant the commit was owed, which is
        // also the instant the snapshot below is made at.
        if let Some(channel) = table.channel.as_mut() {
            channel.settled(due, false);
        }
        let Some(held) = table.iceberg.clone() else {
            return;
        };
        let warehouse_location = table.warehouse_location.clone();
        let mut metadata = held.clone();
        // The commit writes the NEXT metadata file for the table and logs the one
        // it replaces, exactly as a commit through the catalog does.
        metadata.metadata_version = held.metadata_version.saturating_add(1);
        if let Some(previous) = table.metadata_location.clone() {
            metadata.record_previous_metadata_file(previous, held.last_updated_ms);
        }
        metadata.commit_data_snapshot(
            snapshot_id,
            manifest_list_location(&warehouse_location, snapshot_id, &manifest_id),
            held.total_records().saturating_add(rows),
            // The batch the channel committed is one data file of the table,
            // beside the files it already held.
            held.total_data_files().saturating_add(1),
            due,
        );
        table.metadata_location = Some(metadata_location(
            &warehouse_location,
            metadata.metadata_version,
            &metadata_id,
        ));
        table.iceberg = Some(metadata);
        // The commit CHANGES the table — it is at a new metadata file holding
        // rows it did not hold before — so the table's version token names that
        // new state and the record carries who changed it and when.
        table.version_token = version_token;
        table.record_modification(account, due);
    }
}

/// Materialise the channel commit the clock owes the table `table_arn`, for an
/// operation of `region` that is about to report or change that table's data,
/// and answer what blocks that channel from committing at all.
///
/// The one place the two stores are read in the order the channel contract needs
/// them: the key the table is encrypted under comes from THIS service's store,
/// whether AWS KMS can answer for it is asked with no guard of this store held
/// ([`channel_failure`]), and the commit is applied under the guard again. An
/// engine this service is not mounted on, and a table it holds no record of,
/// answer that nothing blocks a channel — the caller's own lookup is what states
/// such a table is absent.
pub fn settle_due_channel_commit<Eng: Send + Sync + 'static>(
    engine: &Eng,
    region: &str,
    table_arn: &str,
    at: SystemTime,
) -> Option<ChannelErrorCode> {
    let state = service_state(engine)?;
    let encryption = {
        let store = state.lock();
        let bucket_arn = store.tables_by_arn.get(table_arn)?.table_bucket_arn.clone();
        let table = store.table_by_arn(table_arn)?;
        effective_table_encryption(
            table.encryption.as_ref(),
            store
                .table_buckets
                .get(&bucket_arn)
                .and_then(|bucket| bucket.encryption.as_ref()),
        )
    };
    let blocked = channel_failure(engine, region, &encryption);
    state
        .lock()
        .commit_due_channel_rows(table_arn, at, blocked.is_some());
    blocked
}
