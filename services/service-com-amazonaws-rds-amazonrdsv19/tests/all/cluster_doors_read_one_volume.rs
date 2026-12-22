// SPDX-License-Identifier: CC0-1.0

//! EVERY door of a DB cluster reads the ONE volume that cluster holds — and only that
//! cluster's.
//!
//! RULE: an Aurora DB cluster holds one database per name on its own cluster volume, and every
//! address the cluster publishes is a door onto that volume: the cluster's writer endpoint, its
//! reader endpoint ("load-balances connections across the Aurora Replicas that are available in
//! a DB cluster"), each member DB instance's own endpoint, and — for a cluster whose HTTP
//! endpoint is on — the RDS Data API, whose `ExecuteStatement` "runs a SQL statement against a
//! database" of that same cluster. So a row committed through any one of them is a row every
//! other one reads back under the same database name, while a cluster's volume is its OWN: a
//! second cluster created with the same `DatabaseName` holds none of the first's rows.
//!
//! The sibling suite [`crate::cluster_data_api_and_engine_surfaces`] pins the crossing between
//! the Data API and the cluster's WRITER endpoint — both directions, and the transaction
//! isolation between them — and owns the harness this suite provisions its clusters with. What
//! is asserted here is the other axis of the same rule: WHICH door the client dials. Its rows
//! are the addresses a native client of one cluster can be handed beyond that writer endpoint —
//! the reader endpoint and the endpoint of a member DB instance, which runs no engine of its own
//! — each read against what the Data API committed, with the member door also WRITING and the
//! Data API reading that back. The cluster-boundary case is the other half of the rule, and the
//! one that tells a shared volume from a shared process: two clusters, the same database name,
//! no row in common.
//!
//! Both engine families the Data API serves are rows, so the rule is asserted on both wires
//! this emulator speaks rather than on one. Every control-plane and Data API call goes over the
//! wire through the harness in `db_instances.rs`; every native session is a real client speaking
//! the engine's own protocol on the address the control plane published; and every wait is for
//! the CONDITION through the poll loop this test target shares
//! ([`crate::lifecycle_poll_loops::poll_until`]), never for a span.

use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_data_api_and_engine_surfaces::{
    available_cluster, data_api_rows, emulator, execute, Cluster, Row, Wire,
};
use crate::db_clusters::{describe_one, dialable_endpoint};
use crate::db_instance_engine_endpoint::{mysql_login, postgres_login, Rows, Transport};
use crate::db_instances::{call, text};
use crate::lifecycle_poll_loops::poll_until;

/// The table every door of a cluster reads, created through that cluster's Data API door.
const TABLE: &str = "volume_rows";

/// The statement every door reads that table back with.
const SELECT_ROWS: &str = "SELECT id, label FROM volume_rows ORDER BY id";

/// The status a member DB instance reports once the transition its create owes has settled,
/// which is the state a client dials it in.
const AVAILABLE: &str = "available";

/// The clusters whose doors are read, one per engine family the Data API serves.
const CLUSTERS: &[Row] = &[
    Row {
        case: "an Aurora PostgreSQL cluster",
        identifier: "emu-doors-pg",
        engine: "aurora-postgresql",
        master_username: "pgadmin",
        database: "appdb",
        wire: Wire::Postgres,
        catalog_query: "SELECT count(*) FROM pg_class",
    },
    Row {
        case: "an Aurora MySQL cluster",
        identifier: "emu-doors-mysql",
        engine: "aurora-mysql",
        master_username: "myadmin",
        database: "shopdb",
        wire: Wire::MySql,
        catalog_query: "SELECT count(*) FROM information_schema.SCHEMATA",
    },
];

/// The SECOND cluster of each engine: same `DatabaseName`, same table name, its own volume.
const OTHER_CLUSTERS: &[Row] = &[
    Row {
        case: "a second Aurora PostgreSQL cluster of the same database name",
        identifier: "emu-doors-pg-other",
        engine: "aurora-postgresql",
        master_username: "pgadmin",
        database: "appdb",
        wire: Wire::Postgres,
        catalog_query: "SELECT count(*) FROM pg_class",
    },
    Row {
        case: "a second Aurora MySQL cluster of the same database name",
        identifier: "emu-doors-mysql-other",
        engine: "aurora-mysql",
        master_username: "myadmin",
        database: "shopdb",
        wire: Wire::MySql,
        catalog_query: "SELECT count(*) FROM information_schema.SCHEMATA",
    },
];

/// The `(id, label)` pairs a result set off the engine's own wire carries: both wires report
/// the values as text, which is what the comparison is made on.
fn rows_of(rows: &Rows) -> Vec<(i64, String)> {
    rows.rows
        .iter()
        .map(|row| {
            (
                row.first()
                    .cloned()
                    .flatten()
                    .unwrap_or_default()
                    .parse()
                    .unwrap_or_default(),
                row.get(1).cloned().flatten().unwrap_or_default(),
            )
        })
        .collect()
}

/// Open a native session on `host:port` as the cluster's master user, run `sql`, and answer
/// its rows.
///
/// One session per statement, which is what a client that connects, reads and disconnects
/// does — and what makes each door below an address dialled on its own.
async fn on_the_door(
    row: &Row,
    cluster: &Cluster,
    door: &str,
    host: &str,
    port: u16,
    sql: &str,
) -> Rows {
    let case = format!("{} ({door})", row.case);
    match row.wire {
        Wire::Postgres => {
            let mut session = postgres_login(
                host,
                port,
                Transport::Tls,
                row.master_username,
                &cluster.password,
                Some(row.database),
            )
            .await
            .unwrap_or_else(|refusal| {
                panic!(
                    "case {case:?}: the master user must be admitted at {host}:{port}, got \
                     {refusal:?}"
                )
            });
            session.query(sql).await.unwrap_or_else(|refusal| {
                panic!("case {case:?}: the engine must run {sql:?}, got {refusal:?}")
            })
        }
        Wire::MySql => {
            let mut session = mysql_login(
                host,
                port,
                Transport::Plaintext,
                row.master_username,
                &cluster.password,
                Some(row.database),
            )
            .await
            .unwrap_or_else(|refusal| {
                panic!(
                    "case {case:?}: the master user must be admitted at {host}:{port}, got \
                     {refusal:?}"
                )
            });
            session.query(sql).await.unwrap_or_else(|refusal| {
                panic!("case {case:?}: the engine must run {sql:?}, got {refusal:?}")
            })
        }
    }
}

/// The `(host, port)` the cluster's READER endpoint is dialled at: the address that member
/// publishes, beside the cluster's one `Port` where the member carries no port of its own.
async fn reader_door(router: &MultiServiceRouter, row: &Row) -> (String, u16) {
    let settled = describe_one(router, row.case, row.identifier).await;
    let published = text(&settled, "Port");
    let port: u16 = published.parse().unwrap_or_else(|_| {
        panic!(
            "case {:?}: expected the port the cluster's engine listens on, got {published:?}",
            row.case
        )
    });
    dialable_endpoint(&text(&settled, "ReaderEndpoint"), port)
}

/// The `(host, port)` a MEMBER instance of the cluster is dialled at, once that member reports
/// [`AVAILABLE`] — the condition is polled for, never waited out.
async fn member_door(router: &MultiServiceRouter, row: &Row) -> (String, u16) {
    let member = format!("{}-writer", row.identifier);
    let lookup = [("DBInstanceIdentifier", member.clone())];
    let (body, _polls) = poll_until(
        row.case,
        &format!("{member} reaching {AVAILABLE}"),
        || call(router, "DescribeDBInstances", &lookup),
        |status, body| status == 200 && text(body, "DBInstanceStatus") == AVAILABLE,
    )
    .await;
    let published = text(&body, "Port");
    let port: u16 = published.parse().unwrap_or_else(|_| {
        panic!(
            "case {:?}: expected the port the member's engine listens on, got {published:?}",
            row.case
        )
    });
    dialable_endpoint(&text(&body, "Address"), port)
}

/// Create [`TABLE`] through `cluster`'s Data API door and seed it with the row `label` names.
async fn seeded_through_the_data_api(
    router: &MultiServiceRouter,
    row: &Row,
    cluster: &Cluster,
    id: i64,
    label: &str,
) {
    execute(
        router,
        row.case,
        cluster,
        row.database,
        &format!("CREATE TABLE {TABLE} (id INT PRIMARY KEY, label VARCHAR(32) NOT NULL)"),
        None,
    )
    .await;
    execute(
        router,
        row.case,
        cluster,
        row.database,
        &format!("INSERT INTO {TABLE} (id, label) VALUES ({id}, '{label}')"),
        None,
    )
    .await;
}

/// The `(id, label)` pairs `cluster`'s Data API door reports for [`TABLE`].
async fn through_the_data_api(
    router: &MultiServiceRouter,
    row: &Row,
    cluster: &Cluster,
) -> Vec<(i64, String)> {
    let answered = execute(router, row.case, cluster, row.database, SELECT_ROWS, None).await;
    data_api_rows(&answered)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_door_of_a_cluster_reads_the_one_volume_it_holds() {
    let router = emulator();

    for (row, other) in CLUSTERS.iter().zip(OTHER_CLUSTERS) {
        let case = row.case;
        let cluster = available_cluster(&router, row).await;
        seeded_through_the_data_api(&router, row, &cluster, 1, "through the data api").await;
        let seeded = vec![(1, "through the data api".to_string())];

        // The cluster's WRITER endpoint, the address its own `Endpoint`/`Port` publish.
        let read = on_the_door(
            row,
            &cluster,
            "the writer endpoint",
            &cluster.address,
            cluster.port,
            SELECT_ROWS,
        )
        .await;
        assert_eq!(
            rows_of(&read),
            seeded,
            "case {case:?}: the writer endpoint must read what the Data API committed, got {:?}",
            read.rows
        );

        // The cluster's READER endpoint: a second address onto the same volume, so a reader
        // reads the row the HTTP door committed.
        let (reader_host, reader_port) = reader_door(&router, row).await;
        assert_ne!(
            (reader_host.as_str(), reader_port),
            (cluster.address.as_str(), cluster.port),
            "case {case:?}: the reader endpoint must be an address of its own, not the writer's"
        );
        let read = on_the_door(
            row,
            &cluster,
            "the reader endpoint",
            &reader_host,
            reader_port,
            SELECT_ROWS,
        )
        .await;
        assert_eq!(
            rows_of(&read),
            seeded,
            "case {case:?}: the reader endpoint must read what the Data API committed, got {:?}",
            read.rows
        );

        // A MEMBER instance's own endpoint: a third kind of address onto that one volume, and
        // the door the cluster writes THROUGH, so a row it commits is the cluster's as well.
        let (member_host, member_port) = member_door(&router, row).await;
        let read = on_the_door(
            row,
            &cluster,
            "a member instance's endpoint",
            &member_host,
            member_port,
            SELECT_ROWS,
        )
        .await;
        assert_eq!(
            rows_of(&read),
            seeded,
            "case {case:?}: a member's endpoint must read what the Data API committed, got {:?}",
            read.rows
        );
        on_the_door(
            row,
            &cluster,
            "a member instance's endpoint",
            &member_host,
            member_port,
            &format!("INSERT INTO {TABLE} (id, label) VALUES (2, 'through the member')"),
        )
        .await;
        let both = vec![
            (1, "through the data api".to_string()),
            (2, "through the member".to_string()),
        ];
        assert_eq!(
            through_the_data_api(&router, row, &cluster).await,
            both,
            "case {case:?}: the Data API must read the row a member's endpoint committed"
        );

        // And the volume is the CLUSTER's own: a second cluster of the same database name and
        // the same table name holds its own row and none of the first's.
        let second = available_cluster(&router, other).await;
        seeded_through_the_data_api(&router, other, &second, 9, "the other cluster").await;
        assert_eq!(
            through_the_data_api(&router, other, &second).await,
            vec![(9, "the other cluster".to_string())],
            "case {:?}: a cluster of its own holds only what was written to it",
            other.case
        );
        assert_eq!(
            through_the_data_api(&router, row, &cluster).await,
            both,
            "case {case:?}: the first cluster's volume must hold only its own rows"
        );
        let read = on_the_door(
            row,
            &cluster,
            "the reader endpoint after a second cluster was written",
            &reader_host,
            reader_port,
            SELECT_ROWS,
        )
        .await;
        assert_eq!(
            rows_of(&read),
            both,
            "case {case:?}: every door of the first cluster still reads its own volume, got {:?}",
            read.rows
        );
    }
}
