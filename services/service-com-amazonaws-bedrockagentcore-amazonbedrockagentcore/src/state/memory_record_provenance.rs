// SPDX-License-Identifier: CC0-1.0

//! The PROVENANCE side of the long-term memory record plane: the metadata AgentCore itself
//! reports on every memory record, beside the entries a caller stored on it.
//!
//! A `metadata` map is "a map of metadata key-value pairs associated with a memory record"
//! (source: smithy_query query="shape" shape="MemoryRecord,MemoryRecordSummary"), and the
//! association AgentCore publishes under its own reserved keys is the record's PROVENANCE:
//! what kind of record it is, what kind of strategy produced it, and the two instants its
//! state carries — when it was created and when it was last written. So a record reports
//! those four entries whether or not the request that created it carried metadata of its
//! own, and a caller's own entries are reported beside them.
//!
//! Every entry is computed from the record as it is STORED: the two instants are the
//! record's own ([`super::StoredMemoryRecord::created_at`] and
//! [`super::StoredMemoryRecord::updated_at`], which a batch update moves), and the strategy
//! kind is the kind of the strategy that DERIVED the record ([`super::memory_extraction`]),
//! which is none for a record a caller wrote itself.
//!
//! The reserved keys are read by the SELECTION side as well
//! ([`super::MemoryRecordSelection`]): a `metadataFilters` expression names an entry of the
//! record's metadata, and the record's metadata is the map reported here — one notion of
//! what a record's metadata is, so a filter cannot disagree with the read it narrows.

use ::std::collections::HashMap;

use super::StoredMemoryRecord;
use crate::ops::types::MemoryRecordMetadataValue;

/// The reserved metadata key under which a record reports WHAT KIND of record it is.
///
/// Reserved keys are AgentCore's own (`x-amz-agentcore-memory-…`), and every one of them is
/// inside `MetadataKey`'s `@length(1..128)` and its pattern
/// `^[a-zA-Z0-9\s._:/=+@-]*$` (source: smithy_query query="shape"
/// shape="MemoryRecordMetadataMap"), so a reported entry is spelled the way a caller-stored
/// one has to be.
pub const METADATA_KEY_RECORD_TYPE: &str = "x-amz-agentcore-memory-recordType";

/// The reserved metadata key under which a record reports what kind of STRATEGY produced
/// it. See [`METADATA_KEY_RECORD_TYPE`].
pub const METADATA_KEY_STRATEGY_TYPE: &str = "x-amz-agentcore-memory-strategyType";

/// The reserved metadata key under which a record reports the instant it was CREATED. See
/// [`METADATA_KEY_RECORD_TYPE`].
pub const METADATA_KEY_CREATED_AT: &str = "x-amz-agentcore-memory-createdAt";

/// The reserved metadata key under which a record reports the instant it was last WRITTEN.
/// See [`METADATA_KEY_RECORD_TYPE`].
pub const METADATA_KEY_UPDATED_AT: &str = "x-amz-agentcore-memory-updatedAt";

/// The record kind every record of this plane is: one that holds remembered content as the
/// record itself.
///
/// This plane mints no other kind — a record a batch created holds the content its entry
/// carried, and a record extraction derived holds the content it derived — so the kind is
/// the same text for each, and what differs between them is the strategy kind beside it.
pub const RECORD_TYPE_BASE: &str = "BASE";

/// The strategy kind a record NO strategy produced reports: a record a caller wrote itself
/// was derived by no strategy at all.
pub const STRATEGY_TYPE_NONE: &str = "NONE";

impl StoredMemoryRecord {
    /// This record's metadata as a read or a listing of it reports it: the entries the
    /// request that wrote the record carried, plus AgentCore's own provenance entries.
    ///
    /// Always `Some`: the provenance entries are reported for every record, so a record a
    /// caller stored no metadata on still carries them. The reserved keys are written LAST,
    /// so a caller cannot shadow one of the service's own.
    #[must_use]
    pub fn reported_metadata(&self) -> HashMap<String, MemoryRecordMetadataValue> {
        let mut metadata = self.metadata.clone().unwrap_or_default();
        metadata.insert(
            METADATA_KEY_RECORD_TYPE.to_string(),
            MemoryRecordMetadataValue::stringValue(RECORD_TYPE_BASE.to_string()),
        );
        metadata.insert(
            METADATA_KEY_STRATEGY_TYPE.to_string(),
            MemoryRecordMetadataValue::stringValue(
                self.strategy_type
                    .clone()
                    .unwrap_or_else(|| STRATEGY_TYPE_NONE.to_string()),
            ),
        );
        metadata.insert(
            METADATA_KEY_CREATED_AT.to_string(),
            MemoryRecordMetadataValue::dateTimeValue(self.created_at),
        );
        metadata.insert(
            METADATA_KEY_UPDATED_AT.to_string(),
            MemoryRecordMetadataValue::dateTimeValue(self.updated_at),
        );
        metadata
    }
}
