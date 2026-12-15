// SPDX-License-Identifier: CC0-1.0

//! The DATA a table migration commits into its destination table, end to end
//! over HTTP.
//!
//! The rule under test: a migration that reaches `succeeded` has committed the
//! records of the source objects its plan covered into the table it created — so
//! `GetTableMetadataLocation` reports where the table's Iceberg metadata
//! document stands, and that document's CURRENT snapshot summarises exactly
//! those records — and a later sync commits a FURTHER snapshot of the source as
//! it then stands, whether that source grew or shrank.
//!
//! The rows span what the rule generalises over: how many records and how many
//! objects the plan covered (including a plan that covered nothing), which
//! columns the source table declared, and whether the sync's source held more
//! records than the start's or fewer.
//!
//! What the SOURCE holds is counted where those objects stand, by the scan the
//! start and the sync perform ([`s3tables::state::scanned_source`]); the cases
//! below stand the migration's record up with counts of their own, so the commit
//! the clock owes is exercised without a Data Catalog and an object store in the
//! harness.

use std::time::{Duration, SystemTime};

use serde_json::Value;
use service_com_amazonaws_s3tables_s3tablebuckets as s3tables;

use super::harness::{
    await_migration_state, migration_role_arn, served, Emulator, MIGRATION_REPORT_BUCKET,
};

use s3tables::state::{
    service_state, DataMigration, GlueTableSourceRecord, Migration, MigrationReports,
    MigrationSource, MigrationState, MigrationType, SourceObjects, SourceTableColumn,
    WrittenReports,
};

/// The Region every case is addressed in.
const REGION: &str = "us-east-1";

/// How far in the past a seeded migration was accepted, so that every state the
/// clock owes it — up to and including its success, and the data commit that
/// success stands for — is already due at the first read. Nothing sleeps.
const STARTED_AGO: Duration = Duration::from_secs(600);

/// One column of a case's source table: the name the catalog declares and the
/// type it declares for it, beside the Iceberg type the destination table's
/// metadata document states for it.
struct Column {
    name: &'static str,
    declared: &'static str,
    iceberg: &'static str,
}

/// One row of the table below.
struct Case {
    case: &'static str,
    bucket: &'static str,
    namespace: &'static str,
    table: &'static str,
    columns: &'static [Column],
    /// The records and the planned objects the START migrated.
    started: (u64, u64),
    /// The records and the planned objects the SYNC migrated, counted over the
    /// source as it then stood.
    synced: (u64, u64),
}

/// The rows: they differ along the record and object counts the plan covered,
/// the columns the source declares, and whether the sync's source grew or shrank.
fn cases() -> Vec<Case> {
    vec![
        Case {
            case: "a source holding one object, then a second one beside it",
            bucket: "migration-commit-grown",
            namespace: "inventory",
            table: "parts",
            columns: &[
                Column {
                    name: "item_id",
                    declared: "bigint",
                    iceberg: "long",
                },
                Column {
                    name: "label",
                    declared: "string",
                    iceberg: "string",
                },
            ],
            started: (3, 1),
            synced: (5, 2),
        },
        Case {
            case: "a source whose objects were taken away between the two runs",
            bucket: "migration-commit-shrunk",
            namespace: "events",
            table: "clicks",
            columns: &[Column {
                name: "at",
                declared: "timestamp",
                iceberg: "timestamp",
            }],
            started: (9, 3),
            synced: (4, 1),
        },
        Case {
            case: "a source whose planned objects hold no record at all",
            bucket: "migration-commit-empty",
            namespace: "staging",
            table: "rows",
            columns: &[Column {
                name: "id",
                declared: "int",
                iceberg: "int",
            }],
            started: (0, 1),
            synced: (2, 1),
        },
    ]
}

/// Create the table bucket `bucket` holding `namespace`, and answer its ARN.
async fn create_bucket(emulator: &Emulator, bucket: &str, namespace: &str) -> String {
    let created = served(
        emulator
            .create_table_bucket(REGION, &serde_json::json!({ "name": bucket }))
            .await,
        "CreateTableBucket",
        bucket,
    );
    let bucket_arn = created.text("arn");
    served(
        emulator
            .create_namespace(
                REGION,
                &bucket_arn,
                &serde_json::json!({ "namespace": [namespace] }),
            )
            .await,
        "CreateNamespace",
        namespace,
    );
    bucket_arn
}

/// Stand up the record a start migration of `columns` into `namespace`/`table`
/// leaves behind, with the destination table it creates, and answer
/// `(migrationId, tableARN)`.
///
/// The record is the one `StartTableMigration` writes — accepted in the state the
/// model documents, with the counts its scan of the source found — dated far
/// enough back that every state the clock owes it is already due.
fn seed_start(
    emulator: &Emulator,
    bucket_arn: &str,
    namespace: &str,
    table: &str,
    columns: &[Column],
    counts: (u64, u64),
) -> (String, String) {
    let state = service_state(&*emulator.engine).expect("the S3 Tables store is mounted");
    let mut store = state.lock();
    let accepted = SystemTime::now() - STARTED_AGO;
    let table_arn = store
        .create_migration_table(
            bucket_arn,
            namespace,
            table,
            None,
            None,
            std::collections::BTreeMap::new(),
            accepted,
        )
        .expect("the bucket and the namespace were just created");
    let id = store.mint_migration_id();
    let migration_id = store.record_migration(Migration {
        id,
        migration_type: MigrationType::Start,
        table_bucket_arn: bucket_arn.to_string(),
        namespace: namespace.to_string(),
        name: table.to_string(),
        table_arn: table_arn.clone(),
        role_arn: migration_role_arn(),
        review_migration_plan: false,
        source: MigrationSource::GlueTable(GlueTableSourceRecord {
            catalog_id: "000000000000".to_string(),
            database_name: namespace.to_string(),
            table_name: table.to_string(),
        }),
        data_migration: DataMigration::default(),
        reports: MigrationReports {
            bucket: MIGRATION_REPORT_BUCKET.to_string(),
            table_compatibility_prefix: None,
            object_compatibility_prefix: None,
            object_migration_prefix: None,
        },
        created_at: accepted,
        state: MigrationState::New,
        state_updated_at: accepted,
        has_valid_plan: None,
        sequence: 0,
        source_objects: Some(source_objects(counts)),
        source_columns: source_columns(columns),
        scanned_objects: Vec::new(),
        attempted_data_migration: false,
        committed_at: None,
        report_objects: WrittenReports::default(),
    });
    (migration_id, table_arn)
}

/// Stand up the record a SYNC of the table `table_arn` leaves behind, the way
/// `SyncTableMigration` writes one: the source, destination and settings of the
/// table's earlier migration, with the counts this sync's own scan found.
fn seed_sync(
    emulator: &Emulator,
    table_arn: &str,
    columns: &[Column],
    counts: (u64, u64),
) -> String {
    let state = service_state(&*emulator.engine).expect("the S3 Tables store is mounted");
    let mut store = state.lock();
    let accepted = SystemTime::now() - STARTED_AGO;
    let latest = store
        .latest_migration_of_table(table_arn)
        .expect("the table was migrated into")
        .clone();
    let id = store.mint_migration_id();
    store.record_migration(Migration {
        id,
        migration_type: MigrationType::Sync,
        created_at: accepted,
        state: MigrationState::New,
        state_updated_at: accepted,
        has_valid_plan: None,
        sequence: 0,
        source_objects: Some(source_objects(counts)),
        source_columns: source_columns(columns),
        scanned_objects: Vec::new(),
        attempted_data_migration: false,
        committed_at: None,
        report_objects: WrittenReports::default(),
        ..latest
    })
}

/// What a scan of a source holding `(records, planned)` counted there: every
/// object it found is one its plan covers, standing under an unpartitioned
/// table's location.
fn source_objects((records, planned): (u64, u64)) -> SourceObjects {
    SourceObjects {
        scanned: planned,
        planned,
        partitions: 0,
        records,
    }
}

/// The same columns, as the scan of the source table reports them.
fn source_columns(columns: &[Column]) -> Vec<SourceTableColumn> {
    columns
        .iter()
        .map(|column| SourceTableColumn {
            name: column.name.to_string(),
            data_type: column.declared.to_string(),
        })
        .collect()
}

/// The Iceberg metadata document the catalog loads for `namespace`/`table`.
async fn loaded_metadata(
    emulator: &Emulator,
    bucket_arn: &str,
    namespace: &str,
    table: &str,
    case: &str,
) -> Value {
    let loaded = served(
        emulator
            .load_table(REGION, bucket_arn, namespace, table)
            .await,
        "LoadTable",
        case,
    );
    loaded.body["metadata"].clone()
}

/// The snapshot `metadata` states as its current one.
fn current_snapshot(metadata: &Value, case: &str) -> Value {
    let current = metadata["current-snapshot-id"].as_i64().unwrap_or_else(|| {
        panic!("case {case:?}: the document states a current snapshot id, got {metadata}")
    });
    assert!(
        current > 0,
        "case {case:?}: expected the table to hold a snapshot, got current-snapshot-id {current} \
         in {metadata}"
    );
    let snapshots = metadata["snapshots"].as_array().cloned().unwrap_or_default();
    snapshots
        .into_iter()
        .find(|snapshot| snapshot["snapshot-id"].as_i64() == Some(current))
        .unwrap_or_else(|| {
            panic!("case {case:?}: the current snapshot stands among the snapshots: {metadata}")
        })
}

/// What `key` of a snapshot's summary counts, as text — the way the Iceberg table
/// specification writes a summary's counts.
fn summarised(snapshot: &Value, key: &str, case: &str) -> String {
    snapshot["summary"][key]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the snapshot summary states {key:?}, got {snapshot}")
        })
        .to_string()
}

#[tokio::test]
async fn a_succeeded_migration_commits_its_source_records_into_the_destination_table() {
    let emulator = Emulator::new();
    for case in cases() {
        let Case {
            case: name,
            bucket,
            namespace,
            table,
            columns,
            started,
            synced,
        } = case;
        let bucket_arn = create_bucket(&emulator, bucket, namespace).await;
        let (migration_id, table_arn) =
            seed_start(&emulator, &bucket_arn, namespace, table, columns, started);

        // The migration reaches its terminal success on the clock, and reports
        // every planned object as migrated.
        let read = await_migration_state(&emulator, REGION, &migration_id, "succeeded", name).await;
        assert_eq!(
            read.body["migrationStats"]["objectsMigrated"].as_u64(),
            Some(started.1),
            "case {name:?}: expected every planned object migrated, got {body}",
            body = read.body
        );

        // The destination table is described by a metadata document from that
        // instant: the control plane reports where it stands, under the table's
        // own warehouse location and at the first metadata file of the table.
        let located = served(
            emulator
                .get_table_metadata_location(REGION, &bucket_arn, namespace, table)
                .await,
            "GetTableMetadataLocation",
            name,
        );
        let warehouse = located.text("warehouseLocation");
        let first_location = located.optional_text("metadataLocation").unwrap_or_else(|| {
            panic!(
                "case {name:?}: expected a metadataLocation for the migrated table, got {body}",
                body = located.body
            )
        });
        assert!(
            first_location.starts_with(&format!("{warehouse}/metadata/00000-"))
                && first_location.ends_with(".metadata.json"),
            "case {name:?}: expected the table's first metadata file under {warehouse}, got \
             {first_location:?}"
        );

        // And the document that location names holds the records the migration
        // moved, as the summary of its current snapshot.
        let metadata = loaded_metadata(&emulator, &bucket_arn, namespace, table, name).await;
        let snapshot = current_snapshot(&metadata, name);
        assert_eq!(
            summarised(&snapshot, "total-records", name),
            started.0.to_string(),
            "case {name:?}: expected the records of every migrated source object, got {snapshot}"
        );
        assert_eq!(
            summarised(&snapshot, "total-data-files", name),
            started.1.to_string(),
            "case {name:?}: expected one data file per migrated object, got {snapshot}"
        );
        // The table's schema is the source table's own, in the Iceberg
        // vocabulary, numbered from one.
        let fields = metadata["schemas"][0]["fields"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            fields.len(),
            columns.len(),
            "case {name:?}: expected one field per source column, got {metadata}"
        );
        for (position, column) in columns.iter().enumerate() {
            let field = &fields[position];
            assert_eq!(
                field["name"].as_str(),
                Some(column.name),
                "case {name:?}: expected the source column {name_of:?}, got {field}",
                name_of = column.name
            );
            assert_eq!(
                field["type"].as_str(),
                Some(column.iceberg),
                "case {name:?}: expected the Iceberg type {wanted:?} for {declared:?}, got {field}",
                wanted = column.iceberg,
                declared = column.declared
            );
            assert_eq!(
                field["id"].as_u64(),
                Some(position as u64 + 1),
                "case {name:?}: expected field ids numbered from one, got {field}"
            );
        }

        // A sync of the same table commits a FURTHER snapshot: the table moves to
        // the next metadata file, the file it was described by before is logged
        // on the new one, and the current snapshot summarises the source as the
        // sync found it.
        let sync_id = seed_sync(&emulator, &table_arn, columns, synced);
        await_migration_state(&emulator, REGION, &sync_id, "succeeded", name).await;
        let synced_metadata = loaded_metadata(&emulator, &bucket_arn, namespace, table, name).await;
        let synced_snapshot = current_snapshot(&synced_metadata, name);
        assert_eq!(
            summarised(&synced_snapshot, "total-records", name),
            synced.0.to_string(),
            "case {name:?}: expected the records of every object the start and the sync migrated, \
             got {synced_snapshot}"
        );
        assert_ne!(
            synced_snapshot["snapshot-id"].as_i64(),
            snapshot["snapshot-id"].as_i64(),
            "case {name:?}: expected the sync to commit a snapshot of its own, got \
             {synced_metadata}"
        );
        assert_eq!(
            synced_snapshot["parent-snapshot-id"].as_i64(),
            snapshot["snapshot-id"].as_i64(),
            "case {name:?}: expected the sync's snapshot on top of the start's, got \
             {synced_metadata}"
        );
        assert_eq!(
            synced_metadata["snapshots"].as_array().map(Vec::len),
            Some(2),
            "case {name:?}: expected the table to hold both commits' snapshots, got \
             {synced_metadata}"
        );
        // What the sync DID beside what the table holds: the records that
        // arrived are added, and the records that went are deleted.
        let (added, deleted) = (
            synced.0.saturating_sub(started.0),
            started.0.saturating_sub(synced.0),
        );
        assert_eq!(
            summarised(&synced_snapshot, "added-records", name),
            added.to_string(),
            "case {name:?}: expected the records the sync added, got {synced_snapshot}"
        );
        assert_eq!(
            synced_snapshot["summary"]["deleted-records"].as_str(),
            (deleted > 0).then(|| deleted.to_string()).as_deref(),
            "case {name:?}: expected the records the sync deleted, got {synced_snapshot}"
        );
        assert_eq!(
            synced_metadata["metadata-log"]
                .as_array()
                .map(|logged| logged
                    .iter()
                    .filter_map(|entry| entry["metadata-file"].as_str())
                    .collect::<Vec<&str>>()),
            Some(vec![first_location.as_str()]),
            "case {name:?}: expected the superseded metadata file logged, got {synced_metadata}"
        );
        let relocated = served(
            emulator
                .get_table_metadata_location(REGION, &bucket_arn, namespace, table)
                .await,
            "GetTableMetadataLocation",
            name,
        );
        let second_location = relocated.optional_text("metadataLocation").unwrap_or_default();
        assert!(
            second_location.starts_with(&format!("{warehouse}/metadata/00001-")),
            "case {name:?}: expected the sync's commit at the next metadata file, got \
             {second_location:?}"
        );
        assert_ne!(
            relocated.text("versionToken"),
            located.text("versionToken"),
            "case {name:?}: expected a commit into the table to advance its version token"
        );
    }
}

#[tokio::test]
async fn a_migration_whose_source_could_not_be_read_commits_nothing() {
    let emulator = Emulator::new();
    let case = "a migration whose planning found no counts at all";
    let bucket_arn = create_bucket(&emulator, "migration-commit-unread", "inventory").await;
    let migration_id = {
        let state = service_state(&*emulator.engine).expect("the S3 Tables store is mounted");
        let mut store = state.lock();
        let accepted = SystemTime::now() - STARTED_AGO;
        let table_arn = store
            .create_migration_table(
                &bucket_arn,
                "inventory",
                "parts",
                None,
                None,
                std::collections::BTreeMap::new(),
                accepted,
            )
            .expect("the bucket and the namespace were just created");
        let id = store.mint_migration_id();
        store.record_migration(Migration {
            id,
            migration_type: MigrationType::Start,
            table_bucket_arn: bucket_arn.clone(),
            namespace: "inventory".to_string(),
            name: "parts".to_string(),
            table_arn,
            role_arn: migration_role_arn(),
            review_migration_plan: false,
            source: MigrationSource::GlueTable(GlueTableSourceRecord {
                catalog_id: "000000000000".to_string(),
                database_name: "sales".to_string(),
                table_name: "orders".to_string(),
            }),
            data_migration: DataMigration::default(),
            reports: MigrationReports {
                bucket: MIGRATION_REPORT_BUCKET.to_string(),
                table_compatibility_prefix: None,
                object_compatibility_prefix: None,
                object_migration_prefix: None,
            },
            created_at: accepted,
            state: MigrationState::New,
            state_updated_at: accepted,
            has_valid_plan: None,
            sequence: 0,
            // The source could not be READ at all, so planning established no
            // counts — there is nothing for the migration to commit.
            source_objects: None,
            source_columns: Vec::new(),
            scanned_objects: Vec::new(),
            attempted_data_migration: false,
            committed_at: None,
            report_objects: WrittenReports::default(),
        })
    };

    await_migration_state(&emulator, REGION, &migration_id, "succeeded", case).await;
    let located = served(
        emulator
            .get_table_metadata_location(REGION, &bucket_arn, "inventory", "parts")
            .await,
        "GetTableMetadataLocation",
        case,
    );
    assert_eq!(
        located.optional_text("metadataLocation"),
        None,
        "case {case:?}: expected no metadata document for a migration that moved nothing, got \
         {body}",
        body = located.body
    );
}
