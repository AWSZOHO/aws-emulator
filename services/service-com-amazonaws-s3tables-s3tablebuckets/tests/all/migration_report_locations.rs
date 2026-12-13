// SPDX-License-Identifier: CC0-1.0

//! Where a migration reports its reports: the prefix each one is configured
//! under, and the object each one was WRITTEN to.
//!
//! The rule under test: a read reports a report's `key` and its
//! `checksumCRC64NVME` only for a report whose object really stands in the bucket
//! the migration named — "This value is returned after the migration writes the
//! report" (`ReportOverview$key`) — while the prefix the start named for that
//! report is reported whatever was written. This emulator is assembled here
//! WITHOUT an object store to write to, so no report object exists, and every
//! report of every migration reports its prefix and no location at all: a key
//! derived from the configuration rather than from a stored object would be a
//! location a client cannot fetch.
//!
//! The table spans what the rule generalises over: which report prefixes the
//! start names (none at all, one for every report, one report only, prefixes
//! spelled with the layout's own separator at their end), and the state the
//! migration is read in — the one its planning left it waiting in, and the one it
//! ended in. The reports an object store DOES hold, read back out of it with the
//! checksum it computed, are
//! `core/router/tests/all/s3tables_migration_statistics_count_the_source_objects.rs`,
//! which needs the Data Catalog and Amazon S3 beside this service.

use serde_json::{json, Value};

use super::harness::{
    await_migration_state, served, start_migration_request, Emulator, MIGRATION_REPORT_BUCKET,
};

/// The reports `MigrationOutputOverview` names, in the order it names them.
const REPORTS: [&str; 3] = [
    "tableCompatibilityReport",
    "objectCompatibilityReport",
    "objectMigrationReport",
];

/// One row: the prefixes a start names for its reports, whether it asks for a
/// plan review, the state the migration then rests in, and the prefix each report
/// must be reported under.
struct Row {
    case: &'static str,
    /// The destination table of this row's migration.
    name: &'static str,
    /// The `prefixes` member the start carries, or `None` when it names none.
    prefixes: Option<Value>,
    /// Whether the start asks for the plan to be reviewed, which is what decides
    /// the state the migration rests in.
    review: bool,
    /// The state the migration rests in, where this row reads it.
    rests_in: &'static str,
    /// The prefix each report must be reported under, in the order
    /// [`REPORTS`] names them.
    reported_prefixes: [Option<&'static str>; 3],
}

/// The rows: they differ along which prefixes the start names and the state the
/// migration is read in.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "no prefixes at all, read where planning left the migration",
            name: "orders",
            prefixes: None,
            review: true,
            rests_in: "pendingReview",
            reported_prefixes: [None, None, None],
        },
        Row {
            case: "one prefix for every report, read in the state the migration ended in",
            name: "clicks",
            prefixes: Some(json!({
                "tableCompatibilityReport": "reports",
                "objectCompatibilityReport": "reports",
                "objectMigrationReport": "reports",
            })),
            review: false,
            rests_in: "succeeded",
            reported_prefixes: [Some("reports"), Some("reports"), Some("reports")],
        },
        Row {
            case: "a prefix for one report only",
            name: "hits",
            prefixes: Some(json!({ "objectCompatibilityReport": "audit/objects" })),
            review: false,
            rests_in: "succeeded",
            reported_prefixes: [None, Some("audit/objects"), None],
        },
        Row {
            case: "prefixes spelled with the layout's own separator at their end",
            name: "sessions",
            prefixes: Some(json!({
                "tableCompatibilityReport": "tables/",
                "objectMigrationReport": "migrated/",
            })),
            review: true,
            rests_in: "pendingReview",
            reported_prefixes: [Some("tables/"), None, Some("migrated/")],
        },
    ]
}

/// A table bucket holding the namespace every migration of this suite migrates
/// into, and its ARN.
async fn given_table_bucket(emulator: &Emulator, region: &str, namespace: &str) -> String {
    let created = served(
        emulator
            .create_table_bucket(region, &json!({ "name": "migration-report-locations" }))
            .await,
        "CreateTableBucket",
        "the destination bucket",
    );
    let bucket_arn = created.text("arn");
    served(
        emulator
            .create_namespace(region, &bucket_arn, &json!({ "namespace": [namespace] }))
            .await,
        "CreateNamespace",
        "the destination namespace",
    );
    bucket_arn
}

/// RULE: a read reports the prefix the start named for each report, and reports a
/// `key` and a `checksumCRC64NVME` only for a report whose object really stands
/// in the bucket — so with nothing holding that bucket, no report names an
/// object, in the state planning left the migration in and in the state it ended
/// in alike.
#[tokio::test]
async fn a_report_names_an_object_only_once_one_was_written() {
    let region = "us-east-1";
    let namespace = "sales";
    let emulator = Emulator::new();
    let bucket_arn = given_table_bucket(&emulator, region, namespace).await;
    let rows = rows();

    // Every migration is started before any of them is polled, so they run their
    // clock-owed states alongside each other.
    let mut started: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        let mut request = start_migration_request(&bucket_arn, namespace, row.name);
        request["reviewMigrationPlan"] = Value::Bool(row.review);
        if let Some(prefixes) = row.prefixes.clone() {
            request["migrationOutput"]["prefixes"] = prefixes;
        }
        let accepted = emulator.start_table_migration(region, &request).await;
        assert_eq!(
            accepted.status,
            202,
            "case {case:?}: StartTableMigration answers its modelled 202, got {status} {body}",
            case = row.case,
            status = accepted.status,
            body = accepted.body
        );
        started.push((row, accepted.text("migrationId")));
    }

    for (row, migration_id) in &started {
        let case = row.case;
        let read = await_migration_state(&emulator, region, migration_id, row.rests_in, case).await;
        // The state the migration rests in is one its planning finished in, which
        // is the instant a written report would be reported from.
        assert!(
            read.body.get("hasValidPlan").is_some(),
            "case {case:?}: planning has finished where this row reads the migration, got {body}",
            body = read.body
        );
        let output = read
            .body
            .get("migrationOutput")
            .unwrap_or_else(|| panic!("case {case:?}: a read reports the migration's output"));
        assert_eq!(
            output.get("bucket").and_then(Value::as_str),
            Some(MIGRATION_REPORT_BUCKET),
            "case {case:?}: the read names the bucket the reports go to, got {output}"
        );
        for (report, prefix) in REPORTS.iter().zip(row.reported_prefixes) {
            let overview = output
                .get(report)
                .unwrap_or_else(|| panic!("case {case:?}: {report} has an overview"));
            assert_eq!(
                overview.get("prefix").and_then(Value::as_str),
                prefix,
                "case {case:?}: {report} is reported under the prefix the start named, got \
                 {overview}"
            );
            // No object store holds the bucket these reports were configured for,
            // so no report object exists and neither member that names one is
            // reported — not even the key the configuration alone would spell.
            assert_eq!(
                (overview.get("key"), overview.get("checksumCRC64NVME")),
                (None, None),
                "case {case:?}: {report} names no object until the migration wrote one, got \
                 {overview}"
            );
        }
    }
}
