// SPDX-License-Identifier: CC0-1.0

//! The WRITE LOCK a table's own migration holds on it, and where the rows a
//! write accepts end up, end to end over HTTP.
//!
//! The rules under test:
//!
//! * a table a migration migrated into belongs to that migration until
//!   `CompleteTableMigration` is called for it — only completing it hands the
//!   table over, after which "you can write to and maintain the table as you do
//!   any other table" (`CompleteTableMigration`). So while the migration is
//!   still open, a write of rows to that table is refused with the modelled
//!   `AccessDeniedException` (HTTP 403) and changes nothing; once the migration
//!   is complete, and for a table no migration migrated into at all, the same
//!   write is accepted;
//! * the rows such a write accepts reach the TABLE when the channel's commit
//!   falls due: the table's current snapshot then counts them beside the records
//!   the table already held, so a write reports no row the table does not come
//!   to hold.
//!
//! The tables below span what the rules generalise over: the STATE the table's
//! migration stands in (one still waiting on the caller, one still running, and
//! each of the three states a migration ends in), the payload format the write
//! states, whether the payload is one this service would read at all — the
//! refusal is about the table, so it precedes anything the payload says — and
//! how the table came to hold the records it held before a write.
//!
//! What the SOURCE held is counted where its objects stand, which needs a Data
//! Catalog and an object store the harness does not carry: the cases stand the
//! migration's record up with counts and columns of their own, the way the
//! suite for the data a migration commits does, so the lock is exercised against
//! a table a migration really created.

use std::collections::BTreeMap;
use std::time::{Duration, Instant, SystemTime};

use serde_json::json;
use service_com_amazonaws_s3tables_s3tablebuckets as s3tables;

use s3tables::state::{
    service_state, DataMigration, GlueTableSourceRecord, Migration, MigrationReports,
    MigrationSource, MigrationState, MigrationType, SourceObjects, SourceTableColumn,
    WrittenReports,
};

use super::harness::{
    migration_role_arn, served, sync_migration_request, Emulator, Reply, MIGRATION_REPORT_BUCKET,
};

/// The Region every case is addressed in.
const REGION: &str = "us-east-1";

/// The namespace every case's destination table stands in.
const NAMESPACE: &str = "inventory";

/// The name every case's destination table carries.
const TABLE: &str = "parts";

/// The error code a refused write carries: the shape this service's model
/// declares for the class (`smithy_query(query="operation",
/// operation="PutRows")`).
const ACCESS_DENIED: &str = "AccessDeniedException";

/// The sentence that class carries, which the model documents for the shape in
/// its entirety (`smithy_query(query="shape", shape="AccessDeniedException")`).
const ACCESS_DENIED_MESSAGE: &str =
    "The action cannot be performed because you do not have the required permission.";

/// How far in the past a seeded migration that has ENDED was accepted, so the
/// data commit its success stands for is already due at the first call. Nothing
/// sleeps.
const STARTED_AGO: Duration = Duration::from_secs(600);

/// The columns the source table a case migrates declares, as the catalog
/// declares them: the names a row's fields must match once the migration has
/// committed its data.
const SOURCE_COLUMNS: [(&str, &str); 2] = [("sku", "string"), ("quantity", "bigint")];

/// One row of the source, as newline-delimited JSON — a row of the columns
/// above, so a write this service takes at all is not refused for its fields.
fn json_payload(rows: usize) -> Vec<u8> {
    let mut payload = String::new();
    for index in 0..rows {
        payload.push_str(
            &json!({ "sku": format!("part-{index}"), "quantity": 4 + index as i64 }).to_string(),
        );
        payload.push('\n');
    }
    payload.into_bytes()
}

/// The same rows as a single Apache Avro Object Container File, written by the
/// Avro implementation itself — the form the model admits for that
/// `payloadFormat`.
fn avro_payload(rows: usize) -> Vec<u8> {
    use ::apache_avro::types::Value as AvroValue;

    let schema = ::apache_avro::Schema::parse_str(
        &json!({
            "type": "record",
            "name": "part",
            "fields": [
                { "name": "sku", "type": "string" },
                { "name": "quantity", "type": "long" },
            ],
        })
        .to_string(),
    )
    .expect("the writer schema parses");
    let mut writer = ::apache_avro::Writer::new(&schema, Vec::new());
    for index in 0..rows {
        writer
            .append(AvroValue::Record(vec![
                ("sku".to_string(), AvroValue::String(format!("part-{index}"))),
                ("quantity".to_string(), AvroValue::Long(4 + index as i64)),
            ]))
            .expect("the writer takes a row of its own schema");
    }
    writer.into_inner().expect("the container file is written")
}

/// The query members that address the default channel of `table_arn`.
fn channel_query(table_arn: &str) -> Vec<(&'static str, String)> {
    vec![("tableArn", table_arn.to_string())]
}

/// Create the table bucket `bucket` holding the namespace every case migrates
/// into, and answer its ARN.
async fn create_bucket(emulator: &Emulator, bucket: &str) -> String {
    let created = served(
        emulator
            .create_table_bucket(REGION, &json!({ "name": bucket }))
            .await,
        "CreateTableBucket",
        bucket,
    );
    let bucket_arn = created.text("arn");
    served(
        emulator
            .create_namespace(REGION, &bucket_arn, &json!({ "namespace": [NAMESPACE] }))
            .await,
        "CreateNamespace",
        bucket,
    );
    bucket_arn
}

/// Stand up a table migration of `SOURCE_COLUMNS` into the namespace of
/// `bucket_arn`, standing in `state`, with the destination table it creates, and
/// answer that table's ARN.
///
/// The record is the one `StartTableMigration` writes — the source and the
/// settings of the request, with the counts its scan of the source found — moved
/// to the state the case is about. A migration that has ENDED is dated far
/// enough back that the commit its ending owes is already due; one that has not
/// is dated now, so the clock owes it nothing yet.
fn seed_migration(emulator: &Emulator, bucket_arn: &str, state: MigrationState) -> String {
    let state_handle = service_state(&*emulator.engine).expect("the S3 Tables store is mounted");
    let mut store = state_handle.lock();
    let accepted = if state.has_ended() {
        SystemTime::now() - STARTED_AGO
    } else {
        SystemTime::now()
    };
    let table_arn = store
        .create_migration_table(
            bucket_arn,
            NAMESPACE,
            TABLE,
            None,
            None,
            BTreeMap::new(),
            accepted,
        )
        .expect("the bucket and the namespace were just created");
    let id = store.mint_migration_id();
    store.record_migration(Migration {
        id,
        migration_type: MigrationType::Start,
        table_bucket_arn: bucket_arn.to_string(),
        namespace: NAMESPACE.to_string(),
        name: TABLE.to_string(),
        table_arn: table_arn.clone(),
        role_arn: migration_role_arn(),
        review_migration_plan: state == MigrationState::PendingReview,
        source: MigrationSource::GlueTable(GlueTableSourceRecord {
            catalog_id: "000000000000".to_string(),
            database_name: NAMESPACE.to_string(),
            table_name: TABLE.to_string(),
        }),
        data_migration: DataMigration::default(),
        reports: MigrationReports {
            bucket: MIGRATION_REPORT_BUCKET.to_string(),
            table_compatibility_prefix: None,
            object_compatibility_prefix: None,
            object_migration_prefix: None,
        },
        created_at: accepted,
        state,
        state_updated_at: accepted,
        // Planning produced a plan the migration could run, which is what makes
        // the counts of its source answerable at all.
        has_valid_plan: Some(true),
        sequence: 0,
        source_objects: Some(SourceObjects {
            scanned: 1,
            planned: 1,
            partitions: 0,
            records: 3,
        }),
        source_columns: SOURCE_COLUMNS
            .iter()
            .map(|(name, data_type)| SourceTableColumn {
                name: (*name).to_string(),
                data_type: (*data_type).to_string(),
            })
            .collect(),
        scanned_objects: Vec::new(),
        attempted_data_migration: true,
        committed_at: None,
        report_objects: WrittenReports::default(),
    });
    table_arn
}

/// Write `payload` to the default channel of `table_arn`.
async fn put_rows(emulator: &Emulator, table_arn: &str, format: &str, payload: Vec<u8>) -> Reply {
    emulator
        .put_rows(REGION, &channel_query(table_arn), format, payload)
        .await
}

/// RULE: while a table's migration is still open — whatever state that migration
/// stands in — a write of rows to the table is refused with the modelled
/// `AccessDeniedException`, and the table is left exactly as it was.
#[tokio::test]
async fn a_write_to_a_table_whose_migration_is_open_is_refused() {
    let emulator = Emulator::new();

    // (case, the bucket of the case, the state the table's migration stands in).
    // A case about a migration that has not ended does not depend on which state
    // the clock has moved it to by the time the write arrives: every state short
    // of a completed migration is an open one.
    let migrations: Vec<(&str, &str, MigrationState)> = vec![
        (
            "a migration waiting for its plan to be reviewed",
            "open-migration-pending-review",
            MigrationState::PendingReview,
        ),
        (
            "a migration running its plan",
            "open-migration-migrating",
            MigrationState::Migrating,
        ),
        (
            "a migration that succeeded and was never completed",
            "open-migration-succeeded",
            MigrationState::Succeeded,
        ),
        (
            "a migration that failed and was never completed",
            "open-migration-failed",
            MigrationState::Failed,
        ),
        (
            "a migration that was cancelled and never completed",
            "open-migration-cancelled",
            MigrationState::Cancelled,
        ),
    ];
    for (case, bucket, state) in migrations {
        let bucket_arn = create_bucket(&emulator, bucket).await;
        let table_arn = seed_migration(&emulator, &bucket_arn, state);

        // (what the write carries, the format it states, the payload) — the
        // refusal is about the TABLE, so it covers both modelled formats and
        // precedes whether the payload is one this service would read.
        let writes: Vec<(&str, &str, Vec<u8>)> = vec![
            ("one JSON row", "JSON", json_payload(1)),
            ("several JSON rows", "JSON", json_payload(4)),
            ("an Avro container of rows", "AVRO", avro_payload(2)),
            (
                "a payload this service would not read",
                "JSON",
                b"{\"sku\": \n".to_vec(),
            ),
        ];
        for (write, format, payload) in writes {
            let refused = put_rows(&emulator, &table_arn, format, payload).await;
            assert_eq!(
                refused.status, 403,
                "case {case:?} ({write}): expected the write to be refused, got {status} {body}",
                status = refused.status,
                body = refused.body
            );
            assert_eq!(
                refused.error_code.as_deref(),
                Some(ACCESS_DENIED),
                "case {case:?} ({write}): expected the class this service states that refusal \
                 with, got {actual:?}",
                actual = refused.error_code
            );
            assert_eq!(
                refused.message(),
                ACCESS_DENIED_MESSAGE,
                "case {case:?} ({write}): expected the sentence the model documents for that \
                 class, got {actual:?}",
                actual = refused.message()
            );
        }

        // A refused write opens no channel: nothing of it reached the table.
        let read = emulator.get_channel(REGION, &channel_query(&table_arn)).await;
        assert_eq!(
            read.status, 404,
            "case {case:?}: a refused write leaves the table as it was, got {status} {body}",
            status = read.status,
            body = read.body
        );
    }
}

/// RULE: a table whose migration is complete — and a table no migration migrated
/// into at all — takes the write, answering the rows its payload holds; and a
/// completed migration takes no further sync, which is the client-input refusal
/// of a request the resource cannot carry out at all.
#[tokio::test]
async fn a_table_no_open_migration_holds_takes_the_write() {
    let emulator = Emulator::new();

    // (case, the bucket of the case, the state the table's migration ended in,
    // and `None` for a table no migration created). Only a migration that has
    // ENDED can be completed, which is the three states below.
    let tables: Vec<(&str, &str, Option<MigrationState>)> = vec![
        (
            "a completed migration that had succeeded",
            "completed-migration-succeeded",
            Some(MigrationState::Succeeded),
        ),
        (
            "a completed migration that had failed",
            "completed-migration-failed",
            Some(MigrationState::Failed),
        ),
        (
            "a completed migration that had been cancelled",
            "completed-migration-cancelled",
            Some(MigrationState::Cancelled),
        ),
        (
            "a table no migration migrated into",
            "no-migration-at-all",
            None,
        ),
    ];
    for (case, bucket, ended) in tables {
        let bucket_arn = create_bucket(&emulator, bucket).await;
        let table_arn = match ended {
            Some(state) => {
                let table_arn = seed_migration(&emulator, &bucket_arn, state);
                let completed = emulator
                    .complete_table_migration(REGION, &table_arn)
                    .await;
                assert_eq!(
                    completed.status, 204,
                    "case {case:?}: CompleteTableMigration answers its modelled 204, got {status} \
                     {body}",
                    status = completed.status,
                    body = completed.body
                );
                // "You can sync a table until you call CompleteTableMigration
                // for it": after that the sync is refused, and nothing a retry
                // could settle makes it a conflict.
                let synced = emulator
                    .sync_table_migration(REGION, &sync_migration_request(&table_arn))
                    .await;
                assert_eq!(
                    (synced.status, synced.message()),
                    (
                        400,
                        "You can't sync this table, because it wasn't created by a migration or \
                         its migration is already complete."
                            .to_string()
                    ),
                    "case {case:?}: expected a further sync of a completed migration to be \
                     refused, got {status} {body}",
                    status = synced.status,
                    body = synced.body
                );
                table_arn
            }
            None => served(
                emulator
                    .create_table(
                        REGION,
                        &bucket_arn,
                        NAMESPACE,
                        &json!({ "name": TABLE, "format": "ICEBERG" }),
                    )
                    .await,
                "CreateTable",
                case,
            )
            .text("tableARN"),
        };

        // (what the write carries, the format it states, the rows it holds)
        let writes: Vec<(&str, &str, usize)> = vec![
            ("one JSON row", "JSON", 1),
            ("several JSON rows", "JSON", 3),
            ("an Avro container of rows", "AVRO", 2),
        ];
        let mut accepted_so_far = 0i64;
        for (write, format, rows) in writes {
            let payload = match format {
                "JSON" => json_payload(rows),
                _ => avro_payload(rows),
            };
            let accepted = served(
                put_rows(&emulator, &table_arn, format, payload).await,
                "PutRows",
                case,
            );
            assert_eq!(
                accepted.body["acceptedRows"].as_i64(),
                Some(rows as i64),
                "case {case:?} ({write}): expected the payload's own row count, got {body}",
                body = accepted.body
            );
            accepted_so_far += rows as i64;
        }

        // The rows really reached the table's channel, which the write opened.
        let read = served(
            emulator.get_channel(REGION, &channel_query(&table_arn)).await,
            "GetChannel",
            case,
        );
        let buffered = read.body["approximateNumberOfBufferedRows"]
            .as_i64()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the read of an opened channel reports a count, got {body}",
                    body = read.body
                )
            });
        assert!(
            buffered > 0 && buffered <= accepted_so_far,
            "case {case:?}: expected at most the {accepted_so_far} rows written to be buffered, \
             got {buffered}"
        );
    }
}

/// How long a case keeps looking for the rows a write accepted to reach the
/// table before it gives up. GENEROUS on purpose: it polls for the condition and
/// asserts nothing about how long it took, so a loaded host only makes it poll
/// more often.
const COMMIT_DEADLINE: Duration = Duration::from_secs(120);

/// How long a case waits between two polls of the table's data.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// What the current snapshot of the table's metadata document counts under
/// `key`, and `None` while the table holds no snapshot at all — the way the
/// Iceberg table specification writes a summary's counts.
async fn summarised(
    emulator: &Emulator,
    bucket_arn: &str,
    key: &str,
    case: &str,
) -> Option<String> {
    let loaded = served(
        emulator
            .load_table(REGION, bucket_arn, NAMESPACE, TABLE)
            .await,
        "LoadTable",
        case,
    );
    let metadata = &loaded.body["metadata"];
    let current = metadata["current-snapshot-id"].as_i64()?;
    metadata["snapshots"]
        .as_array()?
        .iter()
        .find(|snapshot| snapshot["snapshot-id"].as_i64() == Some(current))?["summary"][key]
        .as_str()
        .map(str::to_string)
}

/// The table's record count, once it reaches `wanted`, looked for until it does.
///
/// A channel commits its buffer to the table asynchronously: the write answers
/// while the rows are still buffered, so a case that needs them in the table
/// waits for that CONDITION — never for a span.
async fn await_total_records(emulator: &Emulator, bucket_arn: &str, wanted: u64, case: &str) {
    let deadline = Instant::now() + COMMIT_DEADLINE;
    loop {
        let counted = summarised(emulator, bucket_arn, "total-records", case).await;
        if counted.as_deref() == Some(wanted.to_string().as_str()) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the table to hold {wanted} record(s), got {counted:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the rows a write accepted reach the TABLE when the channel's commit
/// falls due — the table's current snapshot then counts them beside the records
/// the table already held, under a new metadata file.
#[tokio::test]
async fn the_rows_a_write_accepts_become_records_of_the_table() {
    let emulator = Emulator::new();

    // (case, the bucket of the case, the records the table holds before any
    // write, how many rows each of the two writes carries)
    let tables: Vec<(&str, &str, u64, [u64; 2])> = vec![
        (
            "a table a completed migration filled",
            "committed-rows-migrated",
            // What the seeded migration's source held, which its commit put in
            // the table before any write reached it.
            3,
            [1, 2],
        ),
        (
            "a table created with a schema of its own",
            "committed-rows-created",
            0,
            [2, 3],
        ),
    ];
    for (case, bucket, held, writes) in tables {
        let bucket_arn = create_bucket(&emulator, bucket).await;
        let table_arn = if held > 0 {
            let table_arn = seed_migration(&emulator, &bucket_arn, MigrationState::Succeeded);
            let completed = emulator
                .complete_table_migration(REGION, &table_arn)
                .await;
            assert_eq!(
                completed.status, 204,
                "case {case:?}: CompleteTableMigration answers its modelled 204, got {status} \
                 {body}",
                status = completed.status,
                body = completed.body
            );
            table_arn
        } else {
            served(
                emulator
                    .create_table(
                        REGION,
                        &bucket_arn,
                        NAMESPACE,
                        &json!({
                            "name": TABLE,
                            "format": "ICEBERG",
                            "metadata": { "iceberg": { "schema": { "fields": [
                                { "name": "sku", "type": "string", "required": true },
                                { "name": "quantity", "type": "long", "required": false },
                            ]}}},
                        }),
                    )
                    .await,
                "CreateTable",
                case,
            )
            .text("tableARN")
        };

        // What the table holds before any write: the records its own history put
        // there, and nothing of a write yet.
        let counted = summarised(&emulator, &bucket_arn, "total-records", case).await;
        let expected = (held > 0).then(|| held.to_string());
        assert_eq!(
            counted, expected,
            "case {case:?}: expected the table to hold the records of its own history before any \
             write, got {counted:?}"
        );

        // Each write's rows reach the table, counted beside the records it
        // already held.
        let mut total = held;
        for rows in writes {
            let accepted = served(
                put_rows(&emulator, &table_arn, "JSON", json_payload(rows as usize)).await,
                "PutRows",
                case,
            );
            assert_eq!(
                accepted.body["acceptedRows"].as_i64(),
                Some(rows as i64),
                "case {case:?}: expected the payload's own row count, got {body}",
                body = accepted.body
            );
            total += rows;
            await_total_records(&emulator, &bucket_arn, total, case).await;
            // What that commit DID is what it added: the rows of the write, in
            // the one data file the batch became.
            assert_eq!(
                summarised(&emulator, &bucket_arn, "added-records", case).await,
                Some(rows.to_string()),
                "case {case:?}: expected the commit to add exactly the rows of the write"
            );
            assert_eq!(
                summarised(&emulator, &bucket_arn, "added-data-files", case).await,
                Some("1".to_string()),
                "case {case:?}: expected the batch the channel committed to be one data file"
            );
        }

        // The rows are in the table, so the channel buffers none of them any
        // more: the two records agree about where the rows went.
        let read = served(
            emulator.get_channel(REGION, &channel_query(&table_arn)).await,
            "GetChannel",
            case,
        );
        assert_eq!(
            read.body["approximateNumberOfBufferedRows"].as_i64(),
            Some(0),
            "case {case:?}: expected the channel to buffer nothing once its rows reached the \
             table, got {body}",
            body = read.body
        );
    }
}
