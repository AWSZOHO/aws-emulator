// SPDX-License-Identifier: CC0-1.0

//! What a DMS full load's output looks like when a client READS it, across two services on
//! one engine: Database Migration Service holds the task and its endpoints, and Amazon S3
//! holds the bucket the target endpoint names and serves the object out of it.
//!
//! RULE: a write that DECLARES the media type of the bytes it carries leaves an object whose
//! every later read reports that declared type, so the one full-load file a table's rows
//! arrive at an Amazon S3 target as — written as the opaque byte stream the load assembled,
//! under `application/octet-stream` — is served with that type, its stored bytes, and the
//! members Amazon S3 reports for any single-part write beside them (a range unit of `bytes`,
//! the entity tag of the stored bytes, the date they were stored and the encryption they are
//! stored under); only a key the store genuinely does not hold is refused.
//!
//! Only a cross-service suite can pin this: the task, its endpoints and the write are DMS's,
//! and the bucket, the object and the read are Amazon S3's, so the rule is observable only
//! with both mounted on one engine. The DMS crate's own suites reach the control plane alone,
//! and the Amazon S3 crate's read suites write their objects themselves.
//!
//! The rows vary what the rule generalises over: how many tables one task loads, whether
//! either endpoint carries a `BucketFolder`, how many bytes and rows each table holds,
//! whether a table's last row ends with a line break, what media type the SOURCE objects were
//! staged under (including none at all, and one that is not the loaded file's), and a selected
//! table the source holds nothing for — which is the only key the target refuses.

use bytes::Bytes;
use serde_json::{json, Value};

use aws_smithy_types::date_time::{DateTime, Format};

// The router carrying both services, the two wires' request writers, the setup every run
// starts from and the poll loops that wait for what the clock owes — written once for the
// suites of this rule rather than copied into each.
use crate::dms_s3_full_load_harness::*;

/// The media type a full-load file is written and therefore served under: the media type of
/// an undifferentiated stream of bytes, which is what the load declares for the rows it
/// assembled.
const FULL_LOAD_MEDIA_TYPE: &str = "application/octet-stream";

/// The range unit Amazon S3 reports it accepts for a stored object
/// (`GetObjectOutput$AcceptRanges`, bound to `accept-ranges`).
const BYTES: &str = "bytes";

/// The server-side encryption an object stored with no key of the caller's is encrypted
/// under: "Amazon S3 now applies server-side encryption with Amazon S3 managed keys (SSE-S3)
/// … as the base level of encryption" (`GetObjectOutput$ServerSideEncryption` reports it),
/// whose algorithm value is this one.
const AES256: &str = "AES256";

/// The error code Amazon S3 refuses a read of a key it does not hold with
/// (`NoSuchKey`, HTTP 404).
const NO_SUCH_KEY: &str = "NoSuchKey";

/// One table a row's task is asked to load: where it lives, what the source holds for it, and
/// the media type the source objects were staged under.
struct Table {
    schema: &'static str,
    table: &'static str,
    /// The rows the source holds for it, or `None` for a table the source holds nothing for.
    rows: Option<&'static str>,
    /// The `Content-Type` the source object was staged with, or `None` for a staging client
    /// that declared none.
    staged_as: Option<&'static str>,
}

/// One row of the rule: a full-load task over one pair of Amazon S3 endpoints.
struct Row {
    case: &'static str,
    source_folder: Option<&'static str>,
    target_folder: Option<&'static str>,
    tables: &'static [Table],
}

/// A table-mappings document selecting every table of `tables` outright.
fn table_mappings(tables: &[Table]) -> String {
    let rules: Vec<Value> = tables
        .iter()
        .enumerate()
        .map(|(index, table)| {
            json!({
                "rule-type": "selection",
                "rule-id": (index + 1).to_string(),
                "rule-name": (index + 1).to_string(),
                "object-locator": { "schema-name": table.schema, "table-name": table.table },
                "rule-action": "include",
            })
        })
        .collect();
    json!({ "rules": rules }).to_string()
}

/// RULE: the full-load file a completed load wrote to the target bucket is SERVED — HTTP 200
/// carrying the loaded bytes, under the media type the write declared for them
/// (`application/octet-stream`, whatever media type the source objects were staged under),
/// beside the range unit, entity tag, storage date, length and encryption Amazon S3 reports
/// for any single-part write; a read of the same key twice agrees with itself, and the only
/// key refused `NoSuchKey` is one the store genuinely does not hold.
#[tokio::test]
async fn a_finished_full_loads_object_is_served_with_the_declared_media_type() {
    let rows: &[Row] = &[
        Row {
            case: "one table, under a folder at either end, staged as a delimited text file",
            source_folder: Some("srcdata"),
            target_folder: Some("tgtdata"),
            tables: &[Table {
                schema: "hr",
                table: "employee",
                rows: Some("4,Ida,eng\n5,Bo,ops\n6,Yara,eng\n"),
                staged_as: Some("text/csv"),
            }],
        },
        Row {
            case: "three selected tables, no folder at either end, one absent at the source",
            source_folder: None,
            target_folder: None,
            tables: &[
                Table {
                    schema: "sales",
                    table: "baskets",
                    rows: Some("b-1,2,19.99\n"),
                    // A staging client that declared no media type at all.
                    staged_as: None,
                },
                Table {
                    schema: "sales",
                    table: "orders",
                    rows: Some("o-1,2026-02-03,41.00\no-2,2026-02-04,7.25\n"),
                    // A media type that is neither the loaded file's nor a text one.
                    staged_as: Some("application/json"),
                },
                Table {
                    schema: "sales",
                    table: "returns",
                    rows: None,
                    staged_as: None,
                },
            ],
        },
        Row {
            case: "a one-row table whose row carries no line break, beside a far larger one",
            source_folder: None,
            target_folder: Some("landing"),
            tables: &[
                Table {
                    schema: "stock",
                    table: "items",
                    rows: Some("sku-1,4"),
                    staged_as: Some("text/plain"),
                },
                Table {
                    schema: "stock",
                    table: "movements",
                    rows: Some(
                        "m-01,sku-1,in,120,2026-03-01\nm-02,sku-1,out,15,2026-03-02\n\
                         m-03,sku-2,in,640,2026-03-02\nm-04,sku-3,out,7,2026-03-03\n\
                         m-05,sku-1,out,33,2026-03-04\nm-06,sku-2,in,18,2026-03-05\n",
                    ),
                    staged_as: Some("text/csv"),
                },
            ],
        },
    ];

    let router = emulator();
    let instance_arn = available_instance(&router, "setup", "read-runner").await;

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let source_bucket = format!("dms-read-source-{index}");
        let target_bucket = format!("dms-read-target-{index}");
        bucket(&router, case, &source_bucket).await;
        bucket(&router, case, &target_bucket).await;
        for table in row.tables {
            let Some(staged) = table.rows else { continue };
            let key = under(
                row.source_folder,
                &format!("{}/{}/{FULL_LOAD_OBJECT}", table.schema, table.table),
            );
            stage(
                &router,
                case,
                &source_bucket,
                &key,
                table.staged_as,
                staged,
            )
            .await;
        }

        let source_arn = s3_endpoint(
            &router,
            case,
            &format!("read-src-{index}"),
            "source",
            &source_bucket,
            row.source_folder,
        )
        .await;
        let target_arn = s3_endpoint(
            &router,
            case,
            &format!("read-tgt-{index}"),
            "target",
            &target_bucket,
            row.target_folder,
        )
        .await;
        let task_arn = full_load_task(
            &router,
            case,
            &format!("read-task-{index}"),
            &instance_arn,
            &source_arn,
            &target_arn,
            &table_mappings(row.tables),
        )
        .await;
        dms_ok(
            &router,
            case,
            "StartReplicationTask",
            &json!({
                "ReplicationTaskArn": task_arn,
                "StartReplicationTaskType": "start-replication",
            }),
        )
        .await;
        loaded_task(&router, case, &task_arn).await;

        for table in row.tables {
            let key = under(
                row.target_folder,
                &format!("{}/{}/{FULL_LOAD_OBJECT}", table.schema, table.table),
            );
            let read = s3(&router, "GET", &format!("/{target_bucket}/{key}"), &[], Bytes::new())
                .await;

            let Some(loaded) = table.rows else {
                // The ONLY key refused: one the store genuinely does not hold, because the
                // load had nothing to write there.
                assert_eq!(
                    (read.status, xml_span(&read.text(), "Code")),
                    (404, NO_SUCH_KEY.to_string()),
                    "case {case:?}: expected a read of {key}, which no load wrote, to be \
                     refused 404 {NO_SUCH_KEY}, got {} with {:?}",
                    read.status,
                    read.text()
                );
                continue;
            };

            assert_eq!(
                (read.status, read.text()),
                (200, loaded.to_string()),
                "case {case:?}: expected a read of {key} to serve the loaded rows, got {} \
                 with {:?} among {:?}",
                read.status,
                read.text(),
                read.headers
            );
            assert_eq!(
                (
                    read.header("content-type"),
                    read.header("accept-ranges"),
                    read.header("x-amz-server-side-encryption"),
                    read.header("content-length"),
                ),
                (
                    FULL_LOAD_MEDIA_TYPE.to_string(),
                    BYTES.to_string(),
                    AES256.to_string(),
                    loaded.len().to_string(),
                ),
                "case {case:?}: expected the read of {key} to report the media type the load \
                 declared (not the source object's {:?}), the range unit, the encryption and \
                 the stored length, got {:?}",
                table.staged_as,
                read.headers
            );
            let etag = read.header("etag");
            assert!(
                etag.starts_with('"') && etag.ends_with('"') && etag.len() > 2,
                "case {case:?}: expected the read of {key} to report a quoted entity tag, got \
                 {etag:?} among {:?}",
                read.headers
            );
            let last_modified = read.header("last-modified");
            assert!(
                DateTime::from_str(&last_modified, Format::HttpDate).is_ok(),
                "case {case:?}: expected the read of {key} to report the date its bytes were \
                 stored as an HTTP date, got {last_modified:?}"
            );

            // A read changes nothing a later reader sees: the same key, read again, answers
            // the same bytes under the same reported members.
            let again = s3(&router, "GET", &format!("/{target_bucket}/{key}"), &[], Bytes::new())
                .await;
            assert_eq!(
                (
                    again.status,
                    again.text(),
                    again.header("content-type"),
                    again.header("etag"),
                    again.header("last-modified"),
                ),
                (
                    200,
                    loaded.to_string(),
                    FULL_LOAD_MEDIA_TYPE.to_string(),
                    etag.clone(),
                    last_modified.clone(),
                ),
                "case {case:?}: expected a second read of {key} to agree with the first, got \
                 {} with {:?} among {:?}",
                again.status,
                again.text(),
                again.headers
            );
        }
    }
}
