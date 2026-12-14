// SPDX-License-Identifier: CC0-1.0

//! How the Data API DESCRIBES a column of a table a restore created — end to end
//! over the wire, with the Redshift Data API mounted beside this control plane on
//! one engine.
//!
//! The RULE these cases assert: `RestoreTableFromClusterSnapshot` "creates a new
//! table from a table in an Amazon Redshift cluster snapshot", so the new table
//! holds the source table's COLUMNS as the source declares them — every reader of
//! a column therefore describes a column of the copy exactly as it describes the
//! source's, with only the relation it names differing. That is what makes a
//! statement over a restored table report, for each of its columns,
//! `ColumnMetadata.schemaName` ("the name of the schema that contains the table
//! that includes the column"), `tableName` ("the name of the table that includes
//! the column") and `precision` ("the precision value of a decimal number column,
//! or the column length for a non-numeric column") — rather than the description
//! of a column that belongs to no relation and declares no size.
//!
//! The rows differ along what the rule generalises over: the declared types of
//! the columns, the options those declarations carry (`NOT NULL`, `DEFAULT`), the
//! schema the table lives in, and the form of the projection the statement reads
//! it through (named columns, a qualified column, a wildcard).
//!
//! The control-plane harness and the Data API harness are shared with
//! [`crate::cluster_lifecycle`] and [`crate::snapshot_data`], which own them.

use serde_json::{json, Value};
use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::Emulator;
use crate::snapshot_data::{create_cluster, create_snapshot, run_sql};

/// The database every cluster in this suite serves, and the one every table lives
/// in.
const DATABASE: &str = "devdb";

/// The schema an unqualified table of a Redshift database is in, which is what a
/// column of such a table reports as its `schemaName`.
const DEFAULT_SCHEMA: &str = "public";

/// One row of the table: the statements that create and seed the source table,
/// the restore that copies it, and the two reads that describe a column of each.
struct MetadataCase {
    /// What this row varies, named in every assertion.
    case: &'static str,
    /// The statements creating and seeding the source table.
    writes: &'static [&'static str],
    /// The members the restore carries beside the cluster and the snapshot.
    restore: &'static [(&'static str, &'static str)],
    /// The schema both tables are in, which every described column must name.
    schema: &'static str,
    /// The table the copy was made from, as a statement names it.
    source: &'static str,
    /// The table the copy is, as a statement names it.
    restored: &'static str,
    /// What each read projects, applied to both relations in turn.
    projection: &'static str,
    /// The `precision` each described column must report, in projection order:
    /// the size each column's own declaration calls for, from the Amazon Redshift
    /// *Data types* documentation
    /// (<https://docs.aws.amazon.com/redshift/latest/dg/c_Supported_data_types.html>)
    /// — a declared length or precision where the declaration names one, the
    /// digits of `INTEGER` (10) and `BIGINT` (19) where it does not.
    precision: &'static [i64],
}

/// The table of cases.
const CASES: &[MetadataCase] = &[
    MetadataCase {
        case: "named columns of an integer and a bounded character type",
        writes: &[
            "CREATE TABLE orders (order_id INTEGER, customer VARCHAR(16))",
            "INSERT INTO orders (order_id, customer) VALUES (1, 'ada'), (2, 'alan')",
        ],
        restore: &[
            ("SourceTableName", "orders"),
            ("NewTableName", "orders_restored"),
        ],
        schema: DEFAULT_SCHEMA,
        source: "orders",
        restored: "orders_restored",
        projection: "order_id, customer",
        precision: &[10, 16],
    },
    MetadataCase {
        case: "a wildcard projection over a fixed-length and an exact-numeric column",
        writes: &[
            "CREATE TABLE items (sku CHAR(8), price NUMERIC(10,2))",
            "INSERT INTO items (sku, price) VALUES ('sku-0001', '10.25')",
        ],
        restore: &[
            ("SourceTableName", "items"),
            ("NewTableName", "items_restored"),
        ],
        schema: DEFAULT_SCHEMA,
        source: "items",
        restored: "items_restored",
        projection: "*",
        precision: &[8, 10],
    },
    MetadataCase {
        case: "columns declared NOT NULL and with a default",
        writes: &[
            "CREATE TABLE people (id BIGINT NOT NULL, name VARCHAR(24) DEFAULT 'anon')",
            "INSERT INTO people (id, name) VALUES (7, 'grace')",
        ],
        restore: &[
            ("SourceTableName", "people"),
            ("NewTableName", "people_restored"),
        ],
        schema: DEFAULT_SCHEMA,
        source: "people",
        restored: "people_restored",
        projection: "id, name",
        precision: &[19, 24],
    },
    MetadataCase {
        case: "a qualified projection over a table of a named schema",
        writes: &[
            "CREATE SCHEMA analytics",
            "CREATE TABLE analytics.visits (day VARCHAR(10), hits INTEGER)",
            "INSERT INTO analytics.visits (day, hits) VALUES ('monday', 7)",
        ],
        restore: &[
            ("SourceSchemaName", "analytics"),
            ("SourceTableName", "visits"),
            ("TargetSchemaName", "analytics"),
            ("NewTableName", "visits_restored"),
        ],
        schema: "analytics",
        source: "analytics.visits",
        restored: "analytics.visits_restored",
        projection: "day, hits",
        precision: &[10, 10],
    },
];

/// Wait until the cluster is serving and the snapshot is available: a restore
/// needs both, and both are transitions the clock owes.
async fn settled(emulator: &Emulator, case: &str, cluster: &str, snapshot: &str) {
    emulator
        .poll_until(
            case,
            "DescribeClusters",
            &[("ClusterIdentifier", cluster)],
            |answer| answer.text("ClusterStatus").as_deref() == Some(state::STATUS_AVAILABLE),
        )
        .await;
    emulator
        .poll_until(
            case,
            "DescribeClusterSnapshots",
            &[("SnapshotIdentifier", snapshot)],
            |answer| answer.text("Status").as_deref() == Some(state::STATUS_AVAILABLE),
        )
        .await;
}

/// The `ColumnMetadata` the Data API reports for `SELECT <projection> FROM
/// <relation>` on this cluster.
async fn described_columns(
    emulator: &Emulator,
    case: &str,
    cluster: &str,
    projection: &str,
    relation: &str,
) -> Vec<Value> {
    let sql = format!("SELECT {projection} FROM {relation}");
    let id = run_sql(emulator, case, cluster, DATABASE, &sql).await;
    let (status, body) = emulator
        .call_data_api("GetStatementResult", &json!({ "Id": id }))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: GetStatementResult for {sql:?} expected 200, got {status} with {body}"
    );
    body["ColumnMetadata"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// A statement over a restored table describes each of its columns as a column of
/// that table: the schema and the table it is read from, and the size its own
/// declaration calls for — and describes it exactly as the same statement
/// describes the source table's column, bar the table it names.
#[tokio::test]
async fn a_restored_table_describes_its_columns_as_the_source_table_does() {
    let emulator = Emulator::with_data_api();
    let cluster = "restore-metadata-cluster";
    let snapshot = "restore-metadata-snapshot";
    create_cluster(&emulator, "a restored table's columns", cluster, DATABASE).await;

    for case in CASES {
        for sql in case.writes {
            run_sql(&emulator, case.case, cluster, DATABASE, sql).await;
        }
    }

    create_snapshot(&emulator, "a restored table's columns", cluster, snapshot).await;
    settled(&emulator, "a restored table's columns", cluster, snapshot).await;

    for case in CASES {
        let mut params: Vec<(&str, &str)> = vec![
            ("ClusterIdentifier", cluster),
            ("SnapshotIdentifier", snapshot),
            ("SourceDatabaseName", DATABASE),
        ];
        params.extend(case.restore.iter().copied());
        let restored = emulator
            .call("RestoreTableFromClusterSnapshot", &params)
            .await;
        assert_eq!(
            restored.status, 200,
            "case {:?}: RestoreTableFromClusterSnapshot expected 200, got {} with body {}",
            case.case, restored.status, restored.body
        );

        let source = described_columns(
            &emulator,
            case.case,
            cluster,
            case.projection,
            case.source,
        )
        .await;
        let copy = described_columns(
            &emulator,
            case.case,
            cluster,
            case.projection,
            case.restored,
        )
        .await;

        assert_eq!(
            copy.len(),
            case.precision.len(),
            "case {:?}: expected {} described columns, got {copy:?}",
            case.case,
            case.precision.len()
        );
        assert_eq!(
            copy.len(),
            source.len(),
            "case {:?}: expected the copy to describe as many columns as the source \
             ({source:?}), got {copy:?}",
            case.case
        );

        // The table a restore created is the table its columns are read from: each
        // one names the schema that contains it and the table that includes it,
        // and carries the size its own declaration calls for.
        let table = case
            .restored
            .rsplit('.')
            .next()
            .unwrap_or(case.restored);
        for (index, (column, precision)) in copy.iter().zip(case.precision.iter()).enumerate() {
            assert_eq!(
                column["schemaName"],
                json!(case.schema),
                "case {:?}: column {index} expected schemaName {:?}, got {column}",
                case.case,
                case.schema
            );
            assert_eq!(
                column["tableName"],
                json!(table),
                "case {:?}: column {index} expected tableName {table:?}, got {column}",
                case.case
            );
            assert_eq!(
                column["precision"],
                json!(precision),
                "case {:?}: column {index} expected precision {precision}, got {column}",
                case.case
            );
        }

        // … and it is described exactly as the source's column is, which is the
        // rule the three members above are consequences of: the copy declares
        // what the source declares, so only the table the column is read from
        // differs.
        for (index, (column, origin)) in copy.iter().zip(source.iter()).enumerate() {
            let mut expected = origin.clone();
            expected["tableName"] = json!(table);
            assert_eq!(
                column, &expected,
                "case {:?}: column {index} expected the source's description \
                 {expected}, got {column}",
                case.case
            );
        }
    }
}
