// SPDX-License-Identifier: CC0-1.0

//! WHERE a client is sent for EVERY engine a DB cluster of this front door can run.
//!
//! The rule under test: **an endpoint member the control plane publishes for a DB cluster whose
//! data plane this emulator ANSWERS is the ADDRESS that plane is answered at — the interface the
//! core bound the cluster's listeners on, beside the one `DBCluster$Port` ("the port that the
//! database engine is listening on") — while a cluster this emulator answers NO plane for keeps
//! the names AWS publishes for it, under the endpoint domain of the control plane that owns its
//! engine.** `DBCluster$Endpoint` is "the connection endpoint for the primary instance of the DB
//! cluster" (`smithy_query(query="shape",shape="DBCluster")`): a value a client RESOLVES and then
//! DIALS, so a host nothing on this machine answers is no connection endpoint at all, however
//! well formed it reads.
//!
//! The dimension these rows span, which the sibling dialability suites leave out: the WHOLE value
//! list `CreateDBClusterMessage$Engine` admits
//! (`service_com_amazonaws_rds_amazonrdsv19::state::DB_CLUSTER_ENGINES`, read here so a drift in
//! it fails this suite), one row per engine — both Aurora engines, BOTH community engines whose
//! cluster form is a Multi-AZ DB cluster, the document engine of the sibling control plane this
//! front door serves, and the graph engine, which this emulator answers no plane for at the host
//! these requests reach it on. The suites beside this one span the cluster type, the membership,
//! the identifier shape and the operation that published the envelope; none of them covers every
//! engine the list admits.
//!
//! Every call goes over the wire as a real awsQuery form POST through the harness this test
//! target shares, every wait is a poll for the CONDITION under that harness's generous deadline,
//! and each engine whose cluster speaks a SQL wire is then DIALLED over a real TCP connection
//! with a row round-tripped through it — so an engine whose published pair nothing answers on
//! could not pass.

use crate::db_clusters::{assert_endpoint_name_pair, assert_served_address_pair, the_cluster};
use crate::db_instance_engine_endpoint::{
    wire_login, Wire, DATABASE, MASTER_PASSWORD, MASTER_USER,
};
use crate::db_instances::{call, emulator, expect_ok, text, REGION};
use crate::lifecycle_poll_loops::poll_until;

/// The settings a Multi-AZ DB cluster is required to be created with, with an `Iops` inside the
/// documented ratio of the allocated storage.
const MULTI_AZ_SETTINGS: &[(&str, &str)] = &[
    ("AllocatedStorage", "400"),
    ("DBClusterInstanceClass", "db.m5d.large"),
    ("Iops", "3000"),
    ("StorageType", "gp3"),
];

/// What one engine's cluster publishes for its two endpoint members.
enum Published {
    /// The ADDRESS this emulator answers the cluster's plane at, and the wire a session on it
    /// speaks where that plane is a SQL one this suite can dial. `None` for a plane served over
    /// another protocol — the document wire, dialled by the suite that owns it
    /// (`docdb_document_plane`) — whose published address is asserted here all the same.
    OwnAddress(Option<Wire>),
    /// The names AWS publishes for a cluster this emulator answers no plane for, under the
    /// endpoint domain of the control plane that owns its engine.
    AwsNames(&'static str),
}

/// One engine of the table.
struct Row {
    case: &'static str,
    /// The `Engine` the create names, which is one entry of the published value list.
    engine: &'static str,
    /// The `DBClusterIdentifier` the create names, stored and reported as it is written here.
    identifier: &'static str,
    /// Where a client of this cluster is sent.
    published: Published,
    /// Whether the create names a master user: "Not supported by Neptune"
    /// (`CreateDBClusterMessage$MasterUserPassword`), so the graph row names none.
    master_user: bool,
    /// What the create sends beyond the identity, the engine and the master user.
    extra: &'static [(&'static str, &'static str)],
}

const ROWS: &[Row] = &[
    Row {
        case: "an Aurora PostgreSQL cluster",
        engine: "aurora-postgresql",
        identifier: "emu-ecepre-aurora-pg",
        published: Published::OwnAddress(Some(Wire::Postgres)),
        master_user: true,
        extra: &[],
    },
    Row {
        case: "an Aurora MySQL cluster, the other wire",
        engine: "aurora-mysql",
        identifier: "emu-ecepre-aurora-mysql",
        published: Published::OwnAddress(Some(Wire::MySql)),
        master_user: true,
        extra: &[],
    },
    Row {
        case: "a Multi-AZ DB cluster of the community PostgreSQL engine",
        engine: "postgres",
        identifier: "emu-ecepre-multiaz-pg",
        published: Published::OwnAddress(Some(Wire::Postgres)),
        master_user: true,
        extra: MULTI_AZ_SETTINGS,
    },
    Row {
        // The entry of the list no dialability suite covers: the community MySQL engine, whose
        // cluster form is a Multi-AZ DB cluster.
        case: "a Multi-AZ DB cluster of the community MySQL engine",
        engine: "mysql",
        identifier: "emu-ecepre-multiaz-mysql",
        published: Published::OwnAddress(Some(Wire::MySql)),
        master_user: true,
        extra: MULTI_AZ_SETTINGS,
    },
    Row {
        // The document control plane's engine, served HERE because an AWS SDK DocumentDB client
        // signs `rds`: its plane is the document wire, answered on a socket of this emulator's,
        // so the published pair is that socket's address even though this suite speaks no
        // document protocol.
        case: "a cluster of the document control plane's engine",
        engine: "docdb",
        identifier: "emu-ecepre-docdb",
        published: Published::OwnAddress(None),
        master_user: true,
        extra: &[],
    },
    Row {
        // The contrast row: this emulator answers the graph plane as an AWS API at the address a
        // caller reached it at, and these requests are addressed to this service's own AWS host,
        // which is no address of this process's — so the cluster has no local plane to lead a
        // client to and keeps the names AWS publishes for it.
        case: "a cluster of an engine this emulator answers no plane for here",
        engine: "neptune",
        identifier: "emu-ecepre-neptune",
        published: Published::AwsNames("neptune.amazonaws.com"),
        master_user: false,
        extra: &[],
    },
];

/// Create the row's cluster, answering the envelope the create published.
async fn create_cluster(
    router: &smithy_server_runtime::MultiServiceRouter,
    row: &Row,
) -> String {
    let mut request: Vec<(&str, String)> = vec![
        ("DBClusterIdentifier", row.identifier.to_string()),
        ("Engine", row.engine.to_string()),
    ];
    if row.master_user {
        request.extend([
            ("MasterUsername", MASTER_USER.to_string()),
            ("MasterUserPassword", MASTER_PASSWORD.to_string()),
        ]);
    }
    // The database a session below opens is the one the cluster was created with; the document
    // and graph rows open no SQL session, so neither names one.
    if matches!(row.published, Published::OwnAddress(Some(_))) {
        request.push(("DatabaseName", DATABASE.to_string()));
    }
    request.extend(
        row.extra
            .iter()
            .map(|(name, value)| (*name, (*value).to_string())),
    );
    the_cluster(
        row.case,
        &expect_ok(row.case, call(router, "CreateDBCluster", &request).await),
    )
}

/// Read the cluster until it reports `available`, which is the state a client dials it in, and
/// answer with the envelope it settled on.
async fn available_cluster(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    identifier: &str,
) -> String {
    let params = [("DBClusterIdentifier", identifier)];
    let (body, _polls) = poll_until(
        case,
        "the cluster",
        || call(router, "DescribeDBClusters", &params),
        |status, body| status == 200 && text(body, "Status") == "available",
    )
    .await;
    the_cluster(case, &body)
}

/// The coordinates a client builds out of one cluster envelope: both endpoint members and the
/// one `Port` beside them.
fn published_pair(case: &str, cluster: &str) -> (String, String, u16) {
    let writer = text(cluster, "Endpoint");
    let reader = text(cluster, "ReaderEndpoint");
    let reported = text(cluster, "Port");
    let port: u16 = reported.parse().unwrap_or_else(|_| {
        panic!("case {case:?}: expected the port the engine is listening on, got {reported:?}")
    });
    assert!(
        port != 0,
        "case {case:?}: expected a port a client can dial, got {port}"
    );
    (writer, reader, port)
}

/// RULE: every engine the cluster create's published value list admits has a row here, so an
/// engine added to that list is one this suite has nothing to say about until it is given one.
#[test]
fn every_engine_the_create_admits_is_a_row_of_this_table() {
    for engine in service_com_amazonaws_rds_amazonrdsv19::state::DB_CLUSTER_ENGINES {
        assert!(
            ROWS.iter().any(|row| row.engine == engine),
            "case {engine:?}: every engine CreateDBCluster admits must be a row of this table, \
             and {engine:?} is not among {:?}",
            ROWS.iter().map(|row| row.engine).collect::<Vec<_>>()
        );
    }
    for row in ROWS {
        assert!(
            service_com_amazonaws_rds_amazonrdsv19::state::DB_CLUSTER_ENGINES
                .contains(&row.engine),
            "case {:?}: this table drives only engines the create admits, and {:?} is not one",
            row.case,
            row.engine
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_cluster_engine_publishes_an_endpoint_that_leads_where_its_plane_is() {
    let router = emulator();
    for row in ROWS {
        let created = create_cluster(&router, row).await;
        let from_create = published_pair(row.case, &created);
        let settled = available_cluster(&router, row.case, row.identifier).await;
        let from_describe = published_pair(row.case, &settled);
        assert_eq!(
            from_create, from_describe,
            "case {:?}: the coordinates the create published must be the ones the read reports",
            row.case
        );
        let (writer, reader, port) = from_describe;

        match row.published {
            // A cluster this emulator answers no plane for: the names AWS publishes are what it
            // keeps, there being no plane of its own to lead a client to.
            Published::AwsNames(domain) => {
                assert_endpoint_name_pair(
                    row.case,
                    row.identifier,
                    REGION,
                    domain,
                    &writer,
                    &reader,
                );
            }
            // A plane this emulator answers: both members are the ADDRESS it answers that plane
            // at, which is what a client resolves and dials.
            Published::OwnAddress(wire) => {
                assert_served_address_pair(row.case, &writer, &reader);
                assert!(
                    !writer.contains(row.identifier),
                    "case {:?}: expected the address the cluster's plane is answered at rather \
                     than a name derived from its identifier, got {writer:?}",
                    row.case
                );
                // And for a SQL wire, the pair is really dialled: a plain TCP connection to the
                // published host and port, the engine's own handshake on it, and a row written
                // and read back.
                if let Some(wire) = wire {
                    let table = format!("reachable_{}", row.identifier.replace('-', "_"));
                    let mut session = wire_login(row.case, wire, &writer, port, DATABASE).await;
                    session
                        .run(
                            row.case,
                            &format!(
                                "CREATE TABLE {table} (id integer PRIMARY KEY, note varchar(64))"
                            ),
                        )
                        .await;
                    session
                        .run(
                            row.case,
                            &format!(
                                "INSERT INTO {table} (id, note) VALUES (1, 'dialled the \
                                 published pair')"
                            ),
                        )
                        .await;
                    let read = session
                        .run(row.case, &format!("SELECT note FROM {table} WHERE id = 1"))
                        .await;
                    assert_eq!(
                        read.only(),
                        Some("dialled the published pair"),
                        "case {:?}: expected the row the session wrote, got {read:?}",
                        row.case
                    );
                }
            }
        }
    }
}
