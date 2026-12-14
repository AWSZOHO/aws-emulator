// SPDX-License-Identifier: CC0-1.0

//! A table's Iceberg metadata, as this service stores it and as an Iceberg
//! catalog client reads it back.
//!
//! The control plane's `CreateTable` takes the table's own description — its
//! schema, its partition spec, its sort order and its properties — and S3 Tables
//! writes that description into the table's first metadata file. Everything an
//! Iceberg engine then asks the catalog about the table (its columns and their
//! field ids, where its files live, which sort order it writes in, what UUID
//! identifies it) is read out of that document, and so is the one precondition
//! the control plane itself reads from it: a compaction strategy that orders
//! records by the table's sort order needs the table to have one.
//!
//! The records below are therefore the table's metadata, held once and
//! projected two ways: [`IcebergTableMetadata::document`] renders the Iceberg
//! table metadata document a catalog read answers with, and
//! [`IcebergTableMetadata::carries_sort_order`] answers the control plane's
//! question about it. A commit through the catalog's own update endpoint goes
//! through [`IcebergTableMetadata::committed`], which applies the requested
//! updates to a COPY and hands it back, so a commit that cannot be applied
//! whole changes nothing.
//!
//! Nothing here is invented per read: a document is rendered from the stored
//! record, and the record only changes where a request changed it.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

/// The Iceberg table format version this service writes a table's metadata at.
/// S3 Tables creates Apache Iceberg v2 tables.
pub const ICEBERG_FORMAT_VERSION: i64 = 2;

/// The order id the Iceberg table specification reserves for the unsorted
/// order — the one order that names no field to sort by, which every table that
/// is not sorted carries.
pub const UNSORTED_ORDER_ID: i32 = 0;

/// The spec id the Iceberg table specification gives the first partition spec,
/// which for a table that partitions nothing is the empty spec.
pub const INITIAL_SPEC_ID: i32 = 0;

/// The schema id the first schema of a table carries.
pub const INITIAL_SCHEMA_ID: i32 = 0;

/// The first partition field id the Iceberg table specification assigns
/// (partition field ids are numbered from 1000), so a table that partitions
/// nothing has assigned none and its last assigned id is one below this.
pub const FIRST_PARTITION_FIELD_ID: i32 = 1000;

/// A sort order id an update may name to mean "the order this commit just
/// added", as the Iceberg REST catalog specification defines the value -1 for
/// the `set-default-sort-order`, `set-current-schema` and `set-default-spec`
/// updates.
pub const LAST_ADDED_ID: i32 = -1;

/// The most schemas, partition specs or sort orders this emulator keeps in one
/// table's metadata.
///
/// CHOSEN, not an AWS-published figure: a commit ADDS to the table's metadata
/// and nothing removes from it, so a caller that commits over and over would
/// otherwise grow the process's memory without limit. What matters is that the
/// document is BOUNDED; a commit that would pass the bound is refused as the
/// client request error it is.
pub const METADATA_ENTRIES_PER_KIND: usize = 100;

/// The most properties this emulator keeps in one table's metadata, bounded for
/// the same reason as [`METADATA_ENTRIES_PER_KIND`].
pub const PROPERTIES_PER_TABLE: usize = 1_000;

/// The table properties S3 Tables settles on every table it creates: the codec a
/// writer compresses the table's Parquet data files with, which S3 Tables sets
/// rather than leaving to the engine that writes the table.
///
/// A create that states a property of its own keeps it — the caller's document
/// is applied over these — and a commit may set or remove any of them
/// afterwards, so this is the state a table STARTS in and not a floor.
pub const CREATED_TABLE_PROPERTIES: &[(&str, &str)] =
    &[("write.parquet.compression-codec", "zstd")];

/// One entry of a table's metadata log: a metadata file the table was described
/// by before the current one, and when that description was last updated.
///
/// The Iceberg table specification records the PREVIOUS metadata file each time
/// a new one is written, which is how a reader walks back through the table's
/// descriptions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IcebergMetadataLogEntry {
    pub timestamp_ms: i64,
    pub metadata_file: String,
}

/// The reference a table's CURRENT snapshot is reached through: the main
/// branch, which is the reference a commit that names no other one moves.
pub const ICEBERG_MAIN_BRANCH: &str = "main";

/// The `current-snapshot-id` of a table that holds no snapshot at all: the
/// Iceberg table specification's own "no current snapshot" value.
pub const NO_CURRENT_SNAPSHOT: i64 = -1;

/// The `type` a reference that is a BRANCH carries, as against a tag.
const BRANCH_REFERENCE: &str = "branch";

/// The `operation` a commit that only ADDED data files states in its summary,
/// and the one a commit that only REMOVED them states: the Iceberg
/// specification's own operation vocabulary.
pub const SNAPSHOT_APPEND_OPERATION: &str = "append";
/// See [`SNAPSHOT_APPEND_OPERATION`].
pub const SNAPSHOT_DELETE_OPERATION: &str = "delete";

/// The summary keys the Iceberg table specification names for what a commit did
/// and for what the table holds after it. `total-records` is the one a reader
/// asks how many records the table holds.
pub const SUMMARY_OPERATION: &str = "operation";
/// See [`SUMMARY_OPERATION`].
pub const SUMMARY_ADDED_RECORDS: &str = "added-records";
/// See [`SUMMARY_OPERATION`].
pub const SUMMARY_DELETED_RECORDS: &str = "deleted-records";
/// See [`SUMMARY_OPERATION`].
pub const SUMMARY_TOTAL_RECORDS: &str = "total-records";
/// See [`SUMMARY_OPERATION`].
pub const SUMMARY_ADDED_DATA_FILES: &str = "added-data-files";
/// See [`SUMMARY_OPERATION`].
pub const SUMMARY_DELETED_DATA_FILES: &str = "deleted-data-files";
/// See [`SUMMARY_OPERATION`].
pub const SUMMARY_TOTAL_DATA_FILES: &str = "total-data-files";

/// One SNAPSHOT of a table: the data the table holds as one commit left it.
///
/// The Iceberg table specification records one snapshot per commit — its own
/// id, the snapshot it was committed on top of, the sequence number the commit
/// took, the instant it was made, the manifest list that names the data files
/// it holds, the schema the data was written under, and a summary of what the
/// commit did and what the table holds after it. Everything a reader learns
/// about the table's data it learns from here, which is why the counts in the
/// summary are the ones the commit really moved rather than a figure made up
/// per read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IcebergSnapshot {
    pub snapshot_id: i64,
    /// The snapshot this one was committed on top of, and `None` for the first
    /// snapshot of a table.
    pub parent_snapshot_id: Option<i64>,
    pub sequence_number: i64,
    pub timestamp_ms: i64,
    /// Where the commit wrote the manifest list naming this snapshot's data
    /// files: under the table's own location, as every file of the table is.
    pub manifest_list: String,
    /// The schema the snapshot's data was written under.
    pub schema_id: i32,
    /// What the commit did and what the table holds after it, by the summary
    /// keys the specification names ([`SUMMARY_OPERATION`]).
    pub summary: BTreeMap<String, String>,
}

impl IcebergSnapshot {
    /// The snapshot as the metadata document carries it.
    fn document(&self) -> Value {
        let mut members = Map::new();
        members.insert("snapshot-id".to_string(), Value::from(self.snapshot_id));
        if let Some(parent) = self.parent_snapshot_id {
            members.insert("parent-snapshot-id".to_string(), Value::from(parent));
        }
        members.insert(
            "sequence-number".to_string(),
            Value::from(self.sequence_number),
        );
        members.insert("timestamp-ms".to_string(), Value::from(self.timestamp_ms));
        members.insert(
            "manifest-list".to_string(),
            Value::from(self.manifest_list.clone()),
        );
        members.insert("schema-id".to_string(), Value::from(self.schema_id));
        members.insert(
            "summary".to_string(),
            Value::Object(
                self.summary
                    .iter()
                    .map(|(key, value)| (key.clone(), Value::from(value.clone())))
                    .collect(),
            ),
        );
        Value::Object(members)
    }

    /// What `key` of this snapshot's summary counts, and zero for a key it
    /// states nothing for — the summary carries its counts as text, which is
    /// how the specification writes them.
    pub fn counted(&self, key: &str) -> u64 {
        self.summary
            .get(key)
            .and_then(|counted| counted.parse().ok())
            .unwrap_or(0)
    }
}

/// One entry of a table's snapshot log: a snapshot the table's current
/// reference pointed at, and when it was made current.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IcebergSnapshotLogEntry {
    pub timestamp_ms: i64,
    pub snapshot_id: i64,
}

/// `at` as Unix epoch milliseconds, which is how the Iceberg table metadata
/// document carries an instant.
pub fn epoch_millis(at: SystemTime) -> i64 {
    at.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| i64::try_from(elapsed.as_millis()).ok())
        .unwrap_or_default()
}

/// One column of a table's schema.
///
/// `field_type` is the column's Iceberg type as the document states it: the
/// text of a primitive (`"string"`, `"decimal(10, 2)"`) or the object a nested
/// type is spelled as, held as the document it was declared with so what the
/// catalog reads back is the type the table was created with.
#[derive(Debug, Clone, PartialEq)]
pub struct IcebergField {
    pub id: i32,
    pub name: String,
    pub field_type: Value,
    pub required: bool,
    pub doc: Option<String>,
}

impl IcebergField {
    /// The field as the metadata document carries it.
    fn document(&self) -> Value {
        let mut members = Map::new();
        members.insert("id".to_string(), Value::from(self.id));
        members.insert("name".to_string(), Value::from(self.name.clone()));
        members.insert("required".to_string(), Value::from(self.required));
        members.insert("type".to_string(), self.field_type.clone());
        if let Some(doc) = &self.doc {
            members.insert("doc".to_string(), Value::from(doc.clone()));
        }
        Value::Object(members)
    }
}

/// One schema of a table: the columns it declares, under the id the table
/// refers to it by.
#[derive(Debug, Clone, PartialEq)]
pub struct IcebergSchemaRecord {
    pub schema_id: i32,
    pub fields: Vec<IcebergField>,
    /// The columns that identify a row, by field id. Empty when the schema
    /// names none.
    pub identifier_field_ids: Vec<i32>,
}

impl IcebergSchemaRecord {
    /// The schema as the metadata document carries it: a struct of its fields.
    fn document(&self) -> Value {
        let mut members = Map::new();
        members.insert("type".to_string(), Value::from("struct"));
        members.insert("schema-id".to_string(), Value::from(self.schema_id));
        members.insert(
            "fields".to_string(),
            Value::Array(self.fields.iter().map(IcebergField::document).collect()),
        );
        if !self.identifier_field_ids.is_empty() {
            members.insert(
                "identifier-field-ids".to_string(),
                Value::Array(
                    self.identifier_field_ids
                        .iter()
                        .copied()
                        .map(Value::from)
                        .collect(),
                ),
            );
        }
        Value::Object(members)
    }

    /// The largest field id this schema assigns, or zero when it declares no
    /// column.
    fn last_column_id(&self) -> i32 {
        self.fields.iter().map(|field| field.id).max().unwrap_or(0)
    }
}

/// One partition field: a column, the transform applied to it and the name the
/// partition value is written under.
#[derive(Debug, Clone, PartialEq)]
pub struct IcebergPartitionFieldRecord {
    pub source_id: i32,
    pub field_id: i32,
    pub name: String,
    pub transform: String,
}

/// One partition spec of a table.
#[derive(Debug, Clone, PartialEq)]
pub struct IcebergPartitionSpecRecord {
    pub spec_id: i32,
    pub fields: Vec<IcebergPartitionFieldRecord>,
}

impl IcebergPartitionSpecRecord {
    /// The spec as the metadata document carries it.
    fn document(&self) -> Value {
        let fields = self
            .fields
            .iter()
            .map(|field| {
                let mut members = Map::new();
                members.insert("source-id".to_string(), Value::from(field.source_id));
                members.insert("field-id".to_string(), Value::from(field.field_id));
                members.insert("name".to_string(), Value::from(field.name.clone()));
                members.insert("transform".to_string(), Value::from(field.transform.clone()));
                Value::Object(members)
            })
            .collect();
        let mut members = Map::new();
        members.insert("spec-id".to_string(), Value::from(self.spec_id));
        members.insert("fields".to_string(), Value::Array(fields));
        Value::Object(members)
    }

    /// The largest partition field id this spec assigns, or `None` when it
    /// partitions nothing.
    fn last_partition_id(&self) -> Option<i32> {
        self.fields.iter().map(|field| field.field_id).max()
    }
}

/// One sort field: a column, the transform applied to it and the order its
/// values and nulls are written in.
#[derive(Debug, Clone, PartialEq)]
pub struct IcebergSortFieldRecord {
    pub source_id: i32,
    pub transform: String,
    pub direction: String,
    pub null_order: String,
}

/// One sort order of a table. An order with no field is the unsorted order.
#[derive(Debug, Clone, PartialEq)]
pub struct IcebergSortOrderRecord {
    pub order_id: i32,
    pub fields: Vec<IcebergSortFieldRecord>,
}

impl IcebergSortOrderRecord {
    /// The unsorted order: the order every table that is not sorted writes in.
    pub fn unsorted() -> Self {
        Self {
            order_id: UNSORTED_ORDER_ID,
            fields: Vec::new(),
        }
    }

    /// The order as the metadata document carries it.
    fn document(&self) -> Value {
        let fields = self
            .fields
            .iter()
            .map(|field| {
                let mut members = Map::new();
                members.insert("source-id".to_string(), Value::from(field.source_id));
                members.insert("transform".to_string(), Value::from(field.transform.clone()));
                members.insert("direction".to_string(), Value::from(field.direction.clone()));
                members.insert(
                    "null-order".to_string(),
                    Value::from(field.null_order.clone()),
                );
                Value::Object(members)
            })
            .collect();
        let mut members = Map::new();
        members.insert("order-id".to_string(), Value::from(self.order_id));
        members.insert("fields".to_string(), Value::Array(fields));
        Value::Object(members)
    }
}

/// A table's Iceberg metadata.
///
/// One record per table, written when the table's first metadata file is and
/// replaced by what a catalog commit makes of it. `metadata_version` counts the
/// metadata files written for the table, so each commit names a new file under
/// the table's warehouse location.
#[derive(Debug, Clone, PartialEq)]
pub struct IcebergTableMetadata {
    /// The UUID that identifies this table for the life of the record, whatever
    /// the table is renamed to.
    pub table_uuid: String,
    /// The warehouse location the table's data and metadata files live under.
    pub location: String,
    pub last_updated_ms: i64,
    pub schemas: Vec<IcebergSchemaRecord>,
    pub current_schema_id: i32,
    pub partition_specs: Vec<IcebergPartitionSpecRecord>,
    pub default_spec_id: i32,
    pub sort_orders: Vec<IcebergSortOrderRecord>,
    pub default_sort_order_id: i32,
    pub properties: BTreeMap<String, String>,
    /// The metadata files this table was described by before the current one,
    /// oldest first, each beside the instant that description was last updated.
    /// Empty on a table whose first metadata file is still its current one.
    pub metadata_log: Vec<IcebergMetadataLogEntry>,
    /// The version prefix of the table's current metadata file: zero for the
    /// file the create wrote, one higher for each commit after it.
    pub metadata_version: u32,
    /// The snapshots committed to this table, oldest first. Empty on a table
    /// nothing has committed data to, which is what a table reads as until a
    /// commit puts data in it.
    pub snapshots: Vec<IcebergSnapshot>,
    /// The snapshot the table's main branch points at, and `None` for a table
    /// that holds none — the one the document states as its current snapshot.
    pub current_snapshot_id: Option<i64>,
    /// Which snapshot the main branch pointed at and when, oldest first.
    pub snapshot_log: Vec<IcebergSnapshotLogEntry>,
    /// The sequence number of the last commit made to the table, which the
    /// specification counts from zero for a table nothing has committed to.
    pub last_sequence_number: i64,
}

impl IcebergTableMetadata {
    /// The schema the table currently writes under, when the record holds one.
    pub fn current_schema(&self) -> Option<&IcebergSchemaRecord> {
        self.schemas
            .iter()
            .find(|schema| schema.schema_id == self.current_schema_id)
    }

    /// The sort order the table currently writes in, when the record holds one.
    pub fn default_sort_order(&self) -> Option<&IcebergSortOrderRecord> {
        self.sort_orders
            .iter()
            .find(|order| order.order_id == self.default_sort_order_id)
    }

    /// Whether the table's metadata carries a sort order: a default order that
    /// names at least one field to sort by. The unsorted order names none, so a
    /// table carrying only it is a table with no sort order.
    pub fn carries_sort_order(&self) -> bool {
        self.default_sort_order()
            .is_some_and(|order| !order.fields.is_empty())
    }

    /// The largest field id any schema of the table has assigned.
    fn last_column_id(&self) -> i32 {
        self.schemas
            .iter()
            .map(IcebergSchemaRecord::last_column_id)
            .max()
            .unwrap_or(0)
    }

    /// The largest partition field id any spec of the table has assigned, which
    /// for a table that partitions nothing is one below the first id the
    /// specification assigns.
    fn last_partition_id(&self) -> i32 {
        self.partition_specs
            .iter()
            .filter_map(IcebergPartitionSpecRecord::last_partition_id)
            .max()
            .unwrap_or(FIRST_PARTITION_FIELD_ID.saturating_sub(1))
    }

    /// The Iceberg table metadata document for this record: what a catalog read
    /// answers with, and what a commit answers with once applied.
    ///
    /// The snapshots are the commits really made to the table: a table nothing
    /// has committed data to states no current snapshot and no snapshot at all,
    /// and a table a commit put data in states that commit's snapshot, the
    /// reference pointing at it and the log of both.
    pub fn document(&self) -> Value {
        let mut members = Map::new();
        members.insert(
            "format-version".to_string(),
            Value::from(ICEBERG_FORMAT_VERSION),
        );
        members.insert(
            "table-uuid".to_string(),
            Value::from(self.table_uuid.clone()),
        );
        members.insert("location".to_string(), Value::from(self.location.clone()));
        members.insert(
            "last-sequence-number".to_string(),
            Value::from(self.last_sequence_number),
        );
        members.insert(
            "last-updated-ms".to_string(),
            Value::from(self.last_updated_ms),
        );
        members.insert(
            "last-column-id".to_string(),
            Value::from(self.last_column_id()),
        );
        members.insert(
            "schemas".to_string(),
            Value::Array(
                self.schemas
                    .iter()
                    .map(IcebergSchemaRecord::document)
                    .collect(),
            ),
        );
        members.insert(
            "current-schema-id".to_string(),
            Value::from(self.current_schema_id),
        );
        members.insert(
            "partition-specs".to_string(),
            Value::Array(
                self.partition_specs
                    .iter()
                    .map(IcebergPartitionSpecRecord::document)
                    .collect(),
            ),
        );
        members.insert(
            "default-spec-id".to_string(),
            Value::from(self.default_spec_id),
        );
        members.insert(
            "last-partition-id".to_string(),
            Value::from(self.last_partition_id()),
        );
        members.insert(
            "sort-orders".to_string(),
            Value::Array(
                self.sort_orders
                    .iter()
                    .map(IcebergSortOrderRecord::document)
                    .collect(),
            ),
        );
        members.insert(
            "default-sort-order-id".to_string(),
            Value::from(self.default_sort_order_id),
        );
        members.insert(
            "properties".to_string(),
            Value::Object(
                self.properties
                    .iter()
                    .map(|(key, value)| (key.clone(), Value::from(value.clone())))
                    .collect(),
            ),
        );
        // The snapshot the table's main branch points at, and the value the
        // specification reserves for a table that holds none.
        members.insert(
            "current-snapshot-id".to_string(),
            Value::from(self.current_snapshot_id.unwrap_or(NO_CURRENT_SNAPSHOT)),
        );
        let mut refs = Map::new();
        if let Some(current) = self.current_snapshot_id {
            let mut branch = Map::new();
            branch.insert("snapshot-id".to_string(), Value::from(current));
            branch.insert("type".to_string(), Value::from(BRANCH_REFERENCE));
            refs.insert(ICEBERG_MAIN_BRANCH.to_string(), Value::Object(branch));
        }
        members.insert("refs".to_string(), Value::Object(refs));
        members.insert(
            "snapshots".to_string(),
            Value::Array(self.snapshots.iter().map(IcebergSnapshot::document).collect()),
        );
        members.insert(
            "snapshot-log".to_string(),
            Value::Array(
                self.snapshot_log
                    .iter()
                    .map(|entry| {
                        let mut logged = Map::new();
                        logged.insert(
                            "timestamp-ms".to_string(),
                            Value::from(entry.timestamp_ms),
                        );
                        logged.insert("snapshot-id".to_string(), Value::from(entry.snapshot_id));
                        Value::Object(logged)
                    })
                    .collect(),
            ),
        );
        members.insert(
            "metadata-log".to_string(),
            Value::Array(
                self.metadata_log
                    .iter()
                    .map(|entry| {
                        let mut logged = Map::new();
                        logged.insert(
                            "timestamp-ms".to_string(),
                            Value::from(entry.timestamp_ms),
                        );
                        logged.insert(
                            "metadata-file".to_string(),
                            Value::from(entry.metadata_file.clone()),
                        );
                        Value::Object(logged)
                    })
                    .collect(),
            ),
        );
        Value::Object(members)
    }

    /// Record that `metadata_file`, last updated at `timestamp_ms`, was the
    /// table's description before this record: what a new metadata file written
    /// for the table logs about the one it replaces.
    ///
    /// BOUNDED, for the reason [`METADATA_ENTRIES_PER_KIND`] states: a table
    /// committed to over and over keeps the most recent entries and forgets the
    /// oldest, rather than growing the process's memory without limit.
    pub fn record_previous_metadata_file(&mut self, metadata_file: String, timestamp_ms: i64) {
        self.metadata_log.push(IcebergMetadataLogEntry {
            timestamp_ms,
            metadata_file,
        });
        let logged = self.metadata_log.len();
        if logged > METADATA_ENTRIES_PER_KIND {
            self.metadata_log.drain(..logged - METADATA_ENTRIES_PER_KIND);
        }
    }

    /// The snapshot the table's main branch points at, when it holds one.
    pub fn current_snapshot(&self) -> Option<&IcebergSnapshot> {
        let current = self.current_snapshot_id?;
        self.snapshots
            .iter()
            .find(|snapshot| snapshot.snapshot_id == current)
    }

    /// How many RECORDS the table holds, as its current snapshot summarises
    /// them, and none for a table nothing has committed data to.
    pub fn total_records(&self) -> u64 {
        self.current_snapshot()
            .map_or(0, |snapshot| snapshot.counted(SUMMARY_TOTAL_RECORDS))
    }

    /// How many DATA FILES the table holds, read the same way.
    pub fn total_data_files(&self) -> u64 {
        self.current_snapshot()
            .map_or(0, |snapshot| snapshot.counted(SUMMARY_TOTAL_DATA_FILES))
    }

    /// Commit the table's data as `total_records` records held in
    /// `total_data_files` data files: a new snapshot of the table, made `at`,
    /// named by `snapshot_id` and by the manifest list `manifest_list`.
    ///
    /// What the commit DID is the difference between what the table held and
    /// what it holds now: a commit that carries more records than the table held
    /// added them, and one that carries fewer deleted them — which is what a
    /// migration sync does when source objects were removed ("the changes in the
    /// source table since the previous start or sync, such as added and deleted
    /// source objects"). The snapshot becomes the table's current one, the main
    /// branch moves to it and the sequence number counts up, exactly as the
    /// Iceberg table specification has a commit leave the table.
    ///
    /// BOUNDED, as the rest of the metadata is ([`METADATA_ENTRIES_PER_KIND`]):
    /// a table committed to over and over keeps the most recent snapshots and
    /// forgets the oldest.
    pub fn commit_data_snapshot(
        &mut self,
        snapshot_id: i64,
        manifest_list: String,
        total_records: u64,
        total_data_files: u64,
        at: SystemTime,
    ) {
        let held_records = self.total_records();
        let held_files = self.total_data_files();
        let added_records = total_records.saturating_sub(held_records);
        let deleted_records = held_records.saturating_sub(total_records);
        let added_files = total_data_files.saturating_sub(held_files);
        let deleted_files = held_files.saturating_sub(total_data_files);
        let operation = if deleted_records > 0 || deleted_files > 0 {
            SNAPSHOT_DELETE_OPERATION
        } else {
            SNAPSHOT_APPEND_OPERATION
        };
        let mut summary = BTreeMap::new();
        summary.insert(SUMMARY_OPERATION.to_string(), operation.to_string());
        summary.insert(
            SUMMARY_ADDED_RECORDS.to_string(),
            added_records.to_string(),
        );
        if deleted_records > 0 {
            summary.insert(
                SUMMARY_DELETED_RECORDS.to_string(),
                deleted_records.to_string(),
            );
        }
        summary.insert(
            SUMMARY_TOTAL_RECORDS.to_string(),
            total_records.to_string(),
        );
        summary.insert(SUMMARY_ADDED_DATA_FILES.to_string(), added_files.to_string());
        if deleted_files > 0 {
            summary.insert(
                SUMMARY_DELETED_DATA_FILES.to_string(),
                deleted_files.to_string(),
            );
        }
        summary.insert(
            SUMMARY_TOTAL_DATA_FILES.to_string(),
            total_data_files.to_string(),
        );
        let timestamp_ms = epoch_millis(at);
        let sequence_number = self.last_sequence_number.saturating_add(1);
        self.snapshots.push(IcebergSnapshot {
            snapshot_id,
            parent_snapshot_id: self.current_snapshot_id,
            sequence_number,
            timestamp_ms,
            manifest_list,
            schema_id: self.current_schema_id,
            summary,
        });
        let held = self.snapshots.len();
        if held > METADATA_ENTRIES_PER_KIND {
            self.snapshots.drain(..held - METADATA_ENTRIES_PER_KIND);
        }
        self.current_snapshot_id = Some(snapshot_id);
        self.last_sequence_number = sequence_number;
        self.snapshot_log.push(IcebergSnapshotLogEntry {
            timestamp_ms,
            snapshot_id,
        });
        let logged = self.snapshot_log.len();
        if logged > METADATA_ENTRIES_PER_KIND {
            self.snapshot_log.drain(..logged - METADATA_ENTRIES_PER_KIND);
        }
        self.last_updated_ms = timestamp_ms;
    }

    /// This record with `updates` applied, or the reason the commit was not
    /// applied.
    ///
    /// Applied to a COPY: a commit is all of its updates or none of them, so a
    /// commit this refuses leaves the table's metadata exactly as it was.
    /// `at` is the instant the commit is made, which the new metadata records as
    /// the table's last update.
    pub fn committed(
        &self,
        updates: Vec<MetadataUpdate>,
        at: SystemTime,
    ) -> Result<Self, String> {
        let mut draft = self.clone();
        // The ids the updates of THIS commit added, which is what an update
        // naming [`LAST_ADDED_ID`] refers to.
        let mut added_schema: Option<i32> = None;
        let mut added_spec: Option<i32> = None;
        let mut added_order: Option<i32> = None;
        for update in updates {
            match update {
                MetadataUpdate::AssignUuid(uuid) => {
                    if uuid != draft.table_uuid {
                        return Err(format!(
                            "Cannot assign UUID {uuid}: the table already has UUID {held}",
                            held = draft.table_uuid
                        ));
                    }
                }
                MetadataUpdate::UpgradeFormatVersion(version) => {
                    if version != ICEBERG_FORMAT_VERSION {
                        return Err(format!(
                            "Cannot upgrade to format version {version}: this catalog serves \
                             format version {ICEBERG_FORMAT_VERSION} tables"
                        ));
                    }
                }
                MetadataUpdate::AddSchema(schema) => {
                    bounded(draft.schemas.len(), "schemas")?;
                    let schema_id = draft.next_schema_id();
                    draft.schemas.push(IcebergSchemaRecord {
                        schema_id,
                        ..schema
                    });
                    added_schema = Some(schema_id);
                }
                MetadataUpdate::SetCurrentSchema(schema_id) => {
                    let schema_id = resolve(schema_id, added_schema, "schema")?;
                    if !draft
                        .schemas
                        .iter()
                        .any(|schema| schema.schema_id == schema_id)
                    {
                        return Err(format!("Cannot set current schema to unknown schema: {schema_id}"));
                    }
                    draft.current_schema_id = schema_id;
                }
                MetadataUpdate::AddPartitionSpec(spec) => {
                    bounded(draft.partition_specs.len(), "partition specs")?;
                    let spec_id = draft.next_spec_id();
                    // A spec added by a commit numbers its partition fields from
                    // the first id the table has not assigned yet, as the
                    // specification requires. The ids a table already holds came
                    // from a request, so the arithmetic saturates rather than
                    // wrapping, and a table that has assigned the whole range
                    // cannot number another field — which the refusal states.
                    let first_field_id = draft.last_partition_id().saturating_add(1);
                    if first_field_id == i32::MAX {
                        return Err("Cannot add a partition spec: the table has assigned every \
                                    partition field id"
                            .to_string());
                    }
                    let fields = spec
                        .fields
                        .into_iter()
                        .enumerate()
                        .map(|(position, field)| IcebergPartitionFieldRecord {
                            field_id: first_field_id
                                .saturating_add(i32::try_from(position).unwrap_or(i32::MAX)),
                            ..field
                        })
                        .collect();
                    draft
                        .partition_specs
                        .push(IcebergPartitionSpecRecord { spec_id, fields });
                    added_spec = Some(spec_id);
                }
                MetadataUpdate::SetDefaultSpec(spec_id) => {
                    let spec_id = resolve(spec_id, added_spec, "partition spec")?;
                    if !draft.partition_specs.iter().any(|spec| spec.spec_id == spec_id) {
                        return Err(format!(
                            "Cannot set default partition spec to unknown spec: {spec_id}"
                        ));
                    }
                    draft.default_spec_id = spec_id;
                }
                MetadataUpdate::AddSortOrder(order) => {
                    bounded(draft.sort_orders.len(), "sort orders")?;
                    let order_id = draft.next_sort_order_id();
                    draft
                        .sort_orders
                        .push(IcebergSortOrderRecord { order_id, ..order });
                    added_order = Some(order_id);
                }
                MetadataUpdate::SetDefaultSortOrder(order_id) => {
                    let order_id = resolve(order_id, added_order, "sort order")?;
                    if !draft.sort_orders.iter().any(|order| order.order_id == order_id) {
                        return Err(format!(
                            "Cannot set default sort order to unknown order: {order_id}"
                        ));
                    }
                    draft.default_sort_order_id = order_id;
                }
                MetadataUpdate::SetProperties(properties) => {
                    draft.properties.extend(properties);
                    if draft.properties.len() > PROPERTIES_PER_TABLE {
                        return Err(format!(
                            "Cannot set properties: a table holds at most \
                             {PROPERTIES_PER_TABLE} properties"
                        ));
                    }
                }
                MetadataUpdate::RemoveProperties(keys) => {
                    for key in keys {
                        draft.properties.remove(&key);
                    }
                }
                MetadataUpdate::SetLocation(location) => {
                    // S3 Tables owns where a table's files live: the create
                    // settles the table's warehouse location and no commit
                    // moves it, so a commit that names the location the table
                    // already has changes nothing and one that names another
                    // location is refused.
                    if location != draft.location {
                        return Err(
                            "Cannot set location: the table's location is managed by the service"
                                .to_string(),
                        );
                    }
                }
            }
        }
        draft.last_updated_ms = epoch_millis(at);
        draft.metadata_version = draft.metadata_version.saturating_add(1);
        Ok(draft)
    }

    /// Whether this record satisfies `requirement`, or the reason it does not.
    ///
    /// The reason is the sentence a commit is refused with, so it names the
    /// requirement that failed and the value the table holds instead.
    pub fn satisfies(&self, requirement: &MetadataRequirement) -> Result<(), String> {
        match requirement {
            // The table exists — this record IS the table's metadata — so a
            // commit that requires it not to exist cannot be applied.
            MetadataRequirement::AssertCreate => {
                Err("Requirement failed: table already exists".to_string())
            }
            MetadataRequirement::AssertTableUuid(uuid) => {
                if uuid == &self.table_uuid {
                    Ok(())
                } else {
                    Err(format!(
                        "Requirement failed: UUID does not match: expected {held} != {uuid}",
                        held = self.table_uuid
                    ))
                }
            }
            MetadataRequirement::AssertCurrentSchemaId(schema_id) => {
                if *schema_id == self.current_schema_id {
                    Ok(())
                } else {
                    Err(format!(
                        "Requirement failed: current schema changed: expected id {schema_id} != \
                         {held}",
                        held = self.current_schema_id
                    ))
                }
            }
            MetadataRequirement::AssertDefaultSortOrderId(order_id) => {
                if *order_id == self.default_sort_order_id {
                    Ok(())
                } else {
                    Err(format!(
                        "Requirement failed: default sort order changed: expected id {order_id} \
                         != {held}",
                        held = self.default_sort_order_id
                    ))
                }
            }
            MetadataRequirement::AssertDefaultSpecId(spec_id) => {
                if *spec_id == self.default_spec_id {
                    Ok(())
                } else {
                    Err(format!(
                        "Requirement failed: default partition spec changed: expected id \
                         {spec_id} != {held}",
                        held = self.default_spec_id
                    ))
                }
            }
            MetadataRequirement::AssertLastAssignedFieldId(field_id) => {
                if *field_id == self.last_column_id() {
                    Ok(())
                } else {
                    Err(format!(
                        "Requirement failed: last assigned field id changed: expected id \
                         {field_id} != {held}",
                        held = self.last_column_id()
                    ))
                }
            }
            MetadataRequirement::AssertLastAssignedPartitionId(partition_id) => {
                if *partition_id == self.last_partition_id() {
                    Ok(())
                } else {
                    Err(format!(
                        "Requirement failed: last assigned partition id changed: expected id \
                         {partition_id} != {held}",
                        held = self.last_partition_id()
                    ))
                }
            }
            // A reference of this table names a snapshot only where the table
            // holds one: the main branch points at the table's current snapshot
            // once a commit has put data in it, and a table nothing has
            // committed to holds no reference at all.
            MetadataRequirement::AssertRefSnapshotId {
                reference,
                snapshot_id,
            } => {
                let held = (reference == ICEBERG_MAIN_BRANCH)
                    .then_some(self.current_snapshot_id)
                    .flatten();
                match (snapshot_id, held) {
                    (None, None) => Ok(()),
                    (None, Some(held)) => Err(format!(
                        "Requirement failed: branch or tag {reference} exists, expected it to be \
                         missing: {held}"
                    )),
                    (Some(snapshot_id), None) => Err(format!(
                        "Requirement failed: branch or tag {reference} is missing, expected \
                         {snapshot_id}"
                    )),
                    (Some(snapshot_id), Some(held)) if *snapshot_id == held => Ok(()),
                    (Some(snapshot_id), Some(held)) => Err(format!(
                        "Requirement failed: branch or tag {reference} has changed: expected id \
                         {snapshot_id} != {held}"
                    )),
                }
            }
        }
    }

    /// The id the next schema added to the table takes.
    fn next_schema_id(&self) -> i32 {
        self.schemas
            .iter()
            .map(|schema| schema.schema_id)
            .max()
            .map_or(INITIAL_SCHEMA_ID, |highest| highest.saturating_add(1))
    }

    /// The id the next partition spec added to the table takes.
    fn next_spec_id(&self) -> i32 {
        self.partition_specs
            .iter()
            .map(|spec| spec.spec_id)
            .max()
            .map_or(INITIAL_SPEC_ID, |highest| highest.saturating_add(1))
    }

    /// The id the next sort order added to the table takes. Order id zero is the
    /// unsorted order's, so an added order never takes it.
    fn next_sort_order_id(&self) -> i32 {
        self.sort_orders
            .iter()
            .map(|order| order.order_id)
            .max()
            .unwrap_or(UNSORTED_ORDER_ID)
            .saturating_add(1)
    }
}

/// The id an update names, with [`LAST_ADDED_ID`] resolved to the id this commit
/// added — or the reason it names nothing this commit added.
fn resolve(named: i32, added: Option<i32>, kind: &str) -> Result<i32, String> {
    if named != LAST_ADDED_ID {
        return Ok(named);
    }
    added.ok_or_else(|| format!("Cannot set last added {kind}: no {kind} has been added"))
}

/// Whether one more entry of `kind` fits in a table's metadata, or the reason a
/// commit that would add it is refused ([`METADATA_ENTRIES_PER_KIND`]).
fn bounded(held: usize, kind: &str) -> Result<(), String> {
    if held < METADATA_ENTRIES_PER_KIND {
        return Ok(());
    }
    Err(format!(
        "Cannot add to the table metadata: it already holds the maximum of \
         {METADATA_ENTRIES_PER_KIND} {kind}"
    ))
}

/// One update an Iceberg catalog commit makes to a table's metadata.
///
/// The variants are the metadata updates of the Iceberg REST catalog
/// specification this catalog applies. The updates that commit a SNAPSHOT are
/// not among them: a snapshot names data files, and this emulator serves no
/// Iceberg data plane that could have written any, so such a commit is refused
/// as unserved rather than recorded as if it had happened.
#[derive(Debug, Clone, PartialEq)]
pub enum MetadataUpdate {
    AssignUuid(String),
    UpgradeFormatVersion(i64),
    AddSchema(IcebergSchemaRecord),
    SetCurrentSchema(i32),
    AddPartitionSpec(IcebergPartitionSpecRecord),
    SetDefaultSpec(i32),
    AddSortOrder(IcebergSortOrderRecord),
    SetDefaultSortOrder(i32),
    SetProperties(BTreeMap<String, String>),
    RemoveProperties(Vec<String>),
    /// The location the commit states the table's files live under, which the
    /// service owns: a commit may restate it and may not change it.
    SetLocation(String),
}

/// One precondition an Iceberg catalog commit states about the table it commits
/// to, as the Iceberg REST catalog specification defines them.
#[derive(Debug, Clone, PartialEq)]
pub enum MetadataRequirement {
    AssertCreate,
    AssertTableUuid(String),
    AssertCurrentSchemaId(i32),
    AssertDefaultSortOrderId(i32),
    AssertDefaultSpecId(i32),
    AssertLastAssignedFieldId(i32),
    AssertLastAssignedPartitionId(i32),
    AssertRefSnapshotId {
        reference: String,
        snapshot_id: Option<i64>,
    },
}

/// The field ids a schema's columns or a partition spec's fields take: the id
/// one states, else the lowest id from `first` upwards that none of them has
/// taken.
///
/// `SchemaField.id` is optional and documented as "If not specified, S3 Tables
/// automatically assigns field IDs"
/// (`smithy_query(query="doc", shape="SchemaField", member="id")`), and
/// `IcebergPartitionField.fieldId` carries the same sentence; the ids assigned
/// run in the order the fields are declared in. `first` is where the numbering
/// starts, which for a schema's columns is 1 and for a partition spec's fields
/// is [`FIRST_PARTITION_FIELD_ID`].
pub fn assigned_ids(stated: &[Option<i32>], first: i32) -> Vec<i32> {
    let taken: ::std::collections::BTreeSet<i32> = stated.iter().flatten().copied().collect();
    let mut next = first;
    stated
        .iter()
        .map(|stated| match stated {
            Some(id) => *id,
            None => {
                // `taken` holds at most one id per field, so the search passes
                // at most that many ids before it finds a free one; the
                // arithmetic saturates so a document whose ids reach the end of
                // the range cannot wrap it.
                while taken.contains(&next) {
                    next = next.saturating_add(1);
                }
                let assigned = next;
                next = next.saturating_add(1);
                assigned
            }
        })
        .collect()
}
