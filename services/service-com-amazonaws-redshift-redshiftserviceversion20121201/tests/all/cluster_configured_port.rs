// SPDX-License-Identifier: CC0-1.0

//! The PORT a cluster is CONFIGURED to accept connections on, and the pair it
//! PUBLISHES, end to end over the awsQuery wire.
//!
//! Two rules, which are about two different values:
//!
//! 1. **The port a cluster is configured on is the `Port` member of the write
//!    that allocated or last changed it, and the documented default when no
//!    write ever named one — a property of the cluster's own configuration,
//!    refused outside the published range, and reported wherever the service
//!    reports that configuration: the port a snapshot of the cluster records
//!    (`Snapshot$Port`) and the port a managed VPC endpoint of it answers on
//!    (`EndpointAccess$Port`).**
//! 2. **What the cluster publishes in `Cluster$Endpoint` is the pair a client
//!    DIALS: the host this emulator serves the cluster's data plane at and the
//!    port the cluster is CONFIGURED on.** `Endpoint$Address` is "the DNS
//!    address of the cluster" and `Endpoint$Port` "the port that the database
//!    engine is listening on", so the address half has to be a host a client can
//!    reach — the core owns the interface its listeners are bound on, so that
//!    half is not a value this emulator mints — while the port half is the
//!    cluster's own configuration, the value rule 1 owns, published as the port
//!    the cluster answers on and recorded as an address this plane answers at for
//!    a client of this emulator. The socket the core assigned keeps answering
//!    beside it.
//!
//! Sources for the values: `smithy_query(query="doc",
//! shape="CreateClusterMessage", member="Port")` — "Default: 5439", "For clusters
//! with RG or RA3 nodes - Select a port within the ranges 5431-5455 or
//! 8191-8215. … For clusters with dc2 nodes - Select a port within the range
//! 1150-65535" — `smithy_query(query="doc", shape="ModifyClusterMessage",
//! member="Port")` ("the option to change the port of an Amazon Redshift
//! cluster"), `smithy_query(query="doc",
//! shape="RestoreFromClusterSnapshotMessage", member="Port")` ("Default: The same
//! port as the original cluster") and `smithy_query(query="doc", shape="Snapshot",
//! member="Port")` ("the port that the cluster is listening on").
//!
//! The rows span what the rules generalise over: a create that names no port, one
//! at each published band's lower and upper bound, one past the widest bound in
//! both directions, a modify that moves the port, a restore that takes the
//! source's port and one that names its own, and a restore that stands on the
//! SNAPSHOT alone because the cluster it was taken of has been deleted.

use std::sync::atomic::{AtomicUsize, Ordering};

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;
use tokio::net::TcpStream;

use crate::cluster_engine_endpoint::{
    available_cluster, published_plane, served_endpoint, MASTER_PASSWORD, MASTER_USER,
};
use crate::cluster_lifecycle::{Answer, Emulator};

/// The address every endpoint of this emulator carries: the loopback interface
/// the core binds its listeners on.
const LOOPBACK: &str = "127.0.0.1";

/// The `Port` one answer reports, as a client reads it.
fn reported_port(case: &str, answer: &Answer) -> u16 {
    answer
        .text("Port")
        .and_then(|port| port.parse::<u16>().ok())
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected the answer to report a port, got body {}",
                answer.body
            )
        })
}

/// The port the cluster `identifier` is CONFIGURED on, as a client observes it:
/// the port a snapshot of that cluster records.
async fn configured_port(case: &str, emulator: &Emulator, identifier: &str) -> u16 {
    // One snapshot per observation, under an identifier no other observation
    // takes, because a snapshot identifier is unique per account.
    let taken = SNAPSHOTS_TAKEN.fetch_add(1, Ordering::Relaxed);
    let snapshot_identifier = format!("{identifier}-configured-{taken}");
    let snapshot = emulator
        .call(
            "CreateClusterSnapshot",
            &[
                ("SnapshotIdentifier", snapshot_identifier.as_str()),
                ("ClusterIdentifier", identifier),
            ],
        )
        .await;
    assert_eq!(
        snapshot.status, 200,
        "case {case}: expected the snapshot that reads the cluster's configured port to be \
         taken, got {} with body {}",
        snapshot.status, snapshot.body
    );
    reported_port(case, &snapshot)
}

/// How many snapshots the observations above have taken, so each takes one under
/// an identifier of its own.
static SNAPSHOTS_TAKEN: AtomicUsize = AtomicUsize::new(0);

/// Assert that the endpoint `described` publishes is the host this emulator SERVES
/// the cluster `identifier`'s data plane at and the port the cluster is `configured`
/// on — the pair a client dials — and that both that pair and the socket the core
/// assigned answer for a client of this emulator.
async fn assert_published_pair_is_the_configured_endpoint(
    case: &str,
    emulator: &Emulator,
    identifier: &str,
    described: &Answer,
    configured: u16,
) -> u16 {
    let address = described.text("Address").unwrap_or_else(|| {
        panic!(
            "case {case}: expected a serving cluster to publish an endpoint address, got body {}",
            described.body
        )
    });
    let port = reported_port(case, described);
    let (served_address, served_port) = served_endpoint(emulator, identifier);
    assert_eq!(
        port, configured,
        "case {case}: expected the cluster to publish the port it is configured on \
         ({configured}), got {port}"
    );
    assert_eq!(
        address, served_address,
        "case {case}: expected the host this emulator serves the cluster at \
         ({served_address}), got {address:?}"
    );
    assert_eq!(
        address, LOOPBACK,
        "case {case}: expected the address this emulator serves the cluster on, got {address:?}"
    );
    // The published pair ANSWERS: a client of this emulator that reads it out of
    // the control plane reaches this cluster's own wire there …
    assert!(
        published_plane(emulator, LOOPBACK, port).is_some(),
        "case {case}: expected {LOOPBACK}:{port} to be an address that answers"
    );
    // … and so does the socket the CORE assigned the cluster's listener, which a
    // client outside this process opens.
    assert!(
        published_plane(emulator, LOOPBACK, served_port).is_some(),
        "case {case}: expected the served {LOOPBACK}:{served_port} to be an address that answers"
    );
    // And that socket accepts a connection, which is what makes the plane behind
    // the published pair reachable at all.
    let connected = TcpStream::connect(("127.0.0.1", served_port)).await; // this emulator's own loopback
    assert!(
        connected.is_ok(),
        "case {case}: expected the socket the cluster is served on \
         {LOOPBACK}:{served_port} to accept a connection, got {:?}",
        connected.err()
    );
    port
}

/// One create case: the port the request names, and the port the cluster must be
/// configured on from then on.
struct Row {
    case: &'static str,
    identifier: &'static str,
    /// The `Port` member the create carries, or `None` for a create that names
    /// none.
    port: Option<&'static str>,
    /// The port the cluster must be configured on: the request's own value, or
    /// the documented default.
    expected: u16,
}

/// The create cases: no port at all, and each published band read off the
/// `CreateClusterMessage$Port` documentation — the RG/RA3 bands 5431-5455 and
/// 8191-8215 at both bounds, and the dc2 range 1150-65535 at both bounds, plus a
/// value inside it that is in no narrower band.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a create naming no port, which takes the documented default",
            identifier: "port-default",
            port: None,
            expected: 5439,
        },
        Row {
            case: "the lower bound of the first RG/RA3 band",
            identifier: "port-band-one-low",
            port: Some("5431"),
            expected: 5431,
        },
        Row {
            case: "the upper bound of the first RG/RA3 band",
            identifier: "port-band-one-high",
            port: Some("5455"),
            expected: 5455,
        },
        Row {
            case: "the lower bound of the second RG/RA3 band",
            identifier: "port-band-two-low",
            port: Some("8191"),
            expected: 8191,
        },
        Row {
            case: "the upper bound of the second RG/RA3 band",
            identifier: "port-band-two-high",
            port: Some("8215"),
            expected: 8215,
        },
        Row {
            case: "the lower bound of the dc2 range",
            identifier: "port-dc2-low",
            port: Some("1150"),
            expected: 1150,
        },
        Row {
            case: "the upper bound of the dc2 range",
            identifier: "port-dc2-high",
            port: Some("65535"),
            expected: 65535,
        },
        Row {
            case: "a port inside the dc2 range and outside every narrower band",
            identifier: "port-dc2-middle",
            port: Some("7777"),
            expected: 7777,
        },
    ]
}

/// RULE: a cluster is configured on the port its request names — or the
/// documented default — carries that configuration from then on, and publishes
/// the pair a client dials it at: the host and port this emulator serves it on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_cluster_records_its_configured_port_and_publishes_it() {
    let emulator = Emulator::new();
    for row in rows() {
        let case = row.case;
        let mut params: Vec<(&str, &str)> = vec![("ClusterType", "single-node")];
        if let Some(port) = row.port {
            params.push(("Port", port));
        }
        let described = available_cluster(&emulator, row.identifier, &params).await;
        let configured = configured_port(case, &emulator, row.identifier).await;
        assert_eq!(
            configured, row.expected,
            "case {case}: expected the cluster to be configured on port {}, got {configured}",
            row.expected
        );

        let port = assert_published_pair_is_the_configured_endpoint(
            case,
            &emulator,
            row.identifier,
            &described,
            row.expected,
        )
        .await;

        // STABLE: a second read of the same cluster publishes the same pair, and
        // so does every other answer that carries the cluster.
        let again = emulator
            .call(
                "DescribeClusters",
                &[("ClusterIdentifier", row.identifier)],
            )
            .await;
        assert_eq!(
            reported_port(case, &again),
            port,
            "case {case}: expected two reads to publish one port, got {:?}",
            again.text("Port")
        );
    }
}

/// RULE: a port outside the widest published range is refused with
/// `InvalidParameterValue` naming the value and the range, and no cluster is
/// created — on the create, on the modify and on the restore alike.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_port_outside_the_published_range_is_refused() {
    let emulator = Emulator::new();
    // The bounds come from `CreateClusterMessage$Port`'s widest documented range
    // (1150-65535): one past each end, and the two values no port number is.
    for (case, port) in [
        ("one below the lowest port a cluster may take", "1149"),
        ("one above the highest port a cluster may take", "65536"),
        ("no port at all", "0"),
        ("a negative port", "-1"),
    ] {
        let refused = emulator
            .call(
                "CreateCluster",
                &[
                    ("ClusterIdentifier", "port-refused"),
                    ("NodeType", "ra3.xlplus"),
                    ("MasterUsername", MASTER_USER),
                    ("MasterUserPassword", MASTER_PASSWORD),
                    ("Port", port),
                ],
            )
            .await;
        assert_eq!(
            (refused.status, refused.error_code().as_deref()),
            (400, Some("InvalidParameterValue")),
            "case {case}: expected 400 InvalidParameterValue, got {} / {:?} with body {}",
            refused.status,
            refused.error_code(),
            refused.body
        );
        let message = refused.text("Message").unwrap_or_default();
        assert_eq!(
            message,
            format!(
                "Invalid endpoint port: {port}. Valid range is {}-{}",
                state::CLUSTER_PORT_RANGE.0,
                state::CLUSTER_PORT_RANGE.1
            ),
            "case {case}: expected the refusal to name the port and the range, got {message:?}"
        );
        // Nothing was created under that identifier.
        let read = emulator
            .call("DescribeClusters", &[("ClusterIdentifier", "port-refused")])
            .await;
        assert_eq!(
            read.status, 404,
            "case {case}: expected the refused create to leave no cluster, got {} with body {}",
            read.status, read.body
        );
    }

    // The same range on the two other writes that take a port, against a cluster
    // that does exist.
    available_cluster(&emulator, "port-range-cluster", &[("ClusterType", "single-node")]).await;
    let modified = emulator
        .call(
            "ModifyCluster",
            &[
                ("ClusterIdentifier", "port-range-cluster"),
                ("Port", "65536"),
            ],
        )
        .await;
    assert_eq!(
        (modified.status, modified.error_code().as_deref()),
        (400, Some("InvalidParameterValue")),
        "case a modify past the range: expected 400 InvalidParameterValue, got {} / {:?} with \
         body {}",
        modified.status,
        modified.error_code(),
        modified.body
    );
    let snapshot = emulator
        .call(
            "CreateClusterSnapshot",
            &[
                ("SnapshotIdentifier", "port-range-snapshot"),
                ("ClusterIdentifier", "port-range-cluster"),
            ],
        )
        .await;
    assert_eq!(
        snapshot.status, 200,
        "case a restore past the range: the snapshot must be taken, got {} with body {}",
        snapshot.status, snapshot.body
    );
    let restored = emulator
        .call(
            "RestoreFromClusterSnapshot",
            &[
                ("ClusterIdentifier", "port-range-restored"),
                ("SnapshotIdentifier", "port-range-snapshot"),
                ("Port", "1149"),
            ],
        )
        .await;
    assert_eq!(
        (restored.status, restored.error_code().as_deref()),
        (400, Some("InvalidParameterValue")),
        "case a restore past the range: expected 400 InvalidParameterValue, got {} / {:?} with \
         body {}",
        restored.status,
        restored.error_code(),
        restored.body
    );

    // The cluster that was there is untouched by either refusal: it is still
    // configured on the port it was created with.
    let configured =
        configured_port("the cluster the refusals left alone", &emulator, "port-range-cluster")
            .await;
    assert_eq!(
        configured,
        u16::try_from(state::DEFAULT_PORT).expect("the documented default fits"),
        "case the cluster the refusals left alone: expected the default port, got {configured}"
    );
}

/// RULE: a `ModifyCluster` that names a `Port` moves the port the cluster is
/// CONFIGURED on and therefore the port it PUBLISHES, while the socket its engine
/// is served on does not move: the cluster's open sessions stay exactly where they
/// are.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_modify_moves_the_configured_port_and_leaves_the_served_socket_alone() {
    let emulator = Emulator::new();
    let described =
        available_cluster(&emulator, "port-modified", &[("ClusterType", "single-node")]).await;
    let before = configured_port("before the modify", &emulator, "port-modified").await;
    assert_eq!(
        before,
        u16::try_from(state::DEFAULT_PORT).expect("the documented default fits"),
        "case before the modify: expected the documented default, got {before}"
    );
    assert_published_pair_is_the_configured_endpoint(
        "before the modify",
        &emulator,
        "port-modified",
        &described,
        before,
    )
    .await;
    // The socket the core bound for the cluster, which no modify moves.
    let (_, served) = served_endpoint(&emulator, "port-modified");

    // Each row moves the port again, so the rule holds of a cluster that has
    // already been moved once, and across both published bands.
    for (case, port) in [
        ("a move inside the first band", 5445u16),
        ("a move into the second band", 8215u16),
        ("a move back onto the default", 5439u16),
    ] {
        let value = port.to_string();
        let modified = emulator
            .call(
                "ModifyCluster",
                &[
                    ("ClusterIdentifier", "port-modified"),
                    ("Port", value.as_str()),
                ],
            )
            .await;
        assert_eq!(
            modified.status, 200,
            "case {case}: expected the modify to be served, got {} with body {}",
            modified.status, modified.body
        );
        let configured = configured_port(case, &emulator, "port-modified").await;
        assert_eq!(
            configured, port,
            "case {case}: expected the cluster to be configured on the port it moved to, got \
             {configured}"
        );
        let read = emulator
            .call(
                "DescribeClusters",
                &[("ClusterIdentifier", "port-modified")],
            )
            .await;
        let after = assert_published_pair_is_the_configured_endpoint(
            case,
            &emulator,
            "port-modified",
            &read,
            port,
        )
        .await;
        let (_, still_served) = served_endpoint(&emulator, "port-modified");
        assert_eq!(
            after, port,
            "case {case}: expected the published port to move with the configuration, got {after}"
        );
        assert_eq!(
            still_served, served,
            "case {case}: expected the cluster to stay served on the socket its listener is bound \
             on ({served}), got {still_served}"
        );
    }
}

/// RULE: a restore takes the port the request names, and the SOURCE's port when
/// it names none — "Default: The same port as the original cluster" — and the
/// restored cluster publishes that port beside the host its own data plane is
/// served on.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_restore_takes_the_requests_port_or_the_sources() {
    let emulator = Emulator::new();
    available_cluster(
        &emulator,
        "port-source",
        &[("ClusterType", "single-node"), ("Port", "8192")],
    )
    .await;
    let snapshot = emulator
        .call(
            "CreateClusterSnapshot",
            &[
                ("SnapshotIdentifier", "port-source-snapshot"),
                ("ClusterIdentifier", "port-source"),
            ],
        )
        .await;
    assert_eq!(
        snapshot.status, 200,
        "case the snapshot: expected 200, got {} with body {}",
        snapshot.status, snapshot.body
    );
    assert_eq!(
        snapshot.text("Port").as_deref(),
        Some("8192"),
        "case the snapshot: expected it to record the port its cluster is configured on, got {:?}",
        snapshot.text("Port")
    );
    // A restore reads a snapshot that has finished being taken, so the case waits
    // for the snapshot's own clock-owed transition before restoring from it.
    emulator
        .poll_until(
            "the snapshot",
            "DescribeClusterSnapshots",
            &[("SnapshotIdentifier", "port-source-snapshot")],
            |answer| answer.text("Status").as_deref() == Some(state::STATUS_AVAILABLE),
        )
        .await;

    // (case, the Port the restore names, the port the restored cluster is
    // configured on)
    for (case, named, expected) in [
        (
            "a restore naming no port, which takes the source's",
            None,
            8192u16,
        ),
        ("a restore naming a port of its own", Some("5433"), 5433u16),
    ] {
        let identifier = match named {
            None => "port-restored-default",
            Some(_) => "port-restored-named",
        };
        let mut params: Vec<(&str, &str)> = vec![
            ("ClusterIdentifier", identifier),
            ("SnapshotIdentifier", "port-source-snapshot"),
        ];
        if let Some(port) = named {
            params.push(("Port", port));
        }
        let restored = emulator.call("RestoreFromClusterSnapshot", &params).await;
        assert_eq!(
            restored.status, 200,
            "case {case}: expected the restore to be served, got {} with body {}",
            restored.status, restored.body
        );
        let (read, _polls) = emulator
            .poll_until(
                case,
                "DescribeClusters",
                &[("ClusterIdentifier", identifier)],
                |answer| {
                    answer.text("ClusterStatus").as_deref() == Some(state::STATUS_AVAILABLE)
                },
            )
            .await;
        let configured = configured_port(case, &emulator, identifier).await;
        assert_eq!(
            configured, expected,
            "case {case}: expected the restored cluster to be configured on port {expected}, got \
             {configured}"
        );
        assert_published_pair_is_the_configured_endpoint(case, &emulator, identifier, &read, expected)
            .await;
    }

    // Every cluster publishes the port it is CONFIGURED on, so the three clusters
    // publish the three ports their own writes named — the source's, the one the
    // restore inherited from it, and the one the other restore named.
    let all = emulator.call("DescribeClusters", &[]).await;
    let mut published = crate::cluster_lifecycle::all_text(&all.body, "Port");
    published.sort();
    let mut expected_published: Vec<String> = ["8192", "8192", "5433"]
        .into_iter()
        .map(str::to_string)
        .collect();
    expected_published.sort();
    assert_eq!(
        published, expected_published,
        "case every cluster: expected each cluster to publish the port it is configured on, got \
         {published:?}"
    );
    let source_port =
        configured_port("the source after the restores", &emulator, "port-source").await;
    assert_eq!(
        source_port, 8192,
        "case the source after the restores: expected its own configured port, got {source_port}"
    );
}

/// One row of the "the source cluster is gone" table: where the port the restored
/// cluster publishes has to come from when the only record of it left is the
/// snapshot.
struct GoneSourceRow {
    case: &'static str,
    /// The cluster the snapshot is taken of, deleted before the restore runs.
    source: &'static str,
    /// The cluster the snapshot is restored into.
    restored: &'static str,
    /// The `Port` the SOURCE was created with, or `None` for a create that named
    /// none and so took the documented default.
    source_port: Option<&'static str>,
    /// The `Port` the RESTORE names, or `None` for a restore that names none and
    /// so takes "the same port as the original cluster".
    restore_port: Option<&'static str>,
    /// The port the restored cluster must be configured on and publish.
    expected: u16,
}

/// The rows: the source's own port inherited by a restore that names none, the
/// documented default inherited the same way, and a restore that names a port of
/// its own in a different published band — each read off the
/// `CreateClusterMessage$Port` / `RestoreFromClusterSnapshotMessage$Port`
/// documentation, and each with the source cluster deleted before the restore.
fn gone_source_rows() -> Vec<GoneSourceRow> {
    vec![
        GoneSourceRow {
            case: "a deleted source inside the first RG/RA3 band",
            source: "port-gone-band-one",
            restored: "port-gone-band-one-restored",
            source_port: Some("5441"),
            restore_port: None,
            expected: 5441,
        },
        GoneSourceRow {
            case: "a deleted source that named no port, whose default is inherited",
            source: "port-gone-default",
            restored: "port-gone-default-restored",
            source_port: None,
            restore_port: None,
            expected: 5439,
        },
        GoneSourceRow {
            case: "a restore naming its own port with the source already deleted",
            source: "port-gone-named",
            restored: "port-gone-named-restored",
            source_port: Some("8215"),
            restore_port: Some("1150"),
            expected: 1150,
        },
    ]
}

/// RULE: the port a restored cluster is configured on — and therefore the port it
/// publishes once it is serving — is the `Port` the restore named, or the port
/// recorded for the cluster the snapshot was taken OF when it named none, so it
/// holds just as well when that cluster no longer exists and the snapshot is the
/// only record of it left.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_restore_inherits_the_sources_port_once_the_source_is_deleted() {
    let emulator = Emulator::new();
    for row in gone_source_rows() {
        let case = row.case;
        let mut create: Vec<(&str, &str)> = vec![("ClusterType", "single-node")];
        if let Some(port) = row.source_port {
            create.push(("Port", port));
        }
        available_cluster(&emulator, row.source, &create).await;

        let snapshot_identifier = format!("{}-snap", row.source);
        let snapshot = emulator
            .call(
                "CreateClusterSnapshot",
                &[
                    ("SnapshotIdentifier", snapshot_identifier.as_str()),
                    ("ClusterIdentifier", row.source),
                ],
            )
            .await;
        assert_eq!(
            snapshot.status, 200,
            "case {case}: expected the snapshot to be taken, got {} with body {}",
            snapshot.status, snapshot.body
        );
        emulator
            .poll_until(
                case,
                "DescribeClusterSnapshots",
                &[("SnapshotIdentifier", snapshot_identifier.as_str())],
                |answer| answer.text("Status").as_deref() == Some(state::STATUS_AVAILABLE),
            )
            .await;

        // The source goes away, so the restore stands on the snapshot alone: the
        // port it inherits can only come from the record the snapshot holds.
        let deleted = emulator
            .call(
                "DeleteCluster",
                &[
                    ("ClusterIdentifier", row.source),
                    ("SkipFinalClusterSnapshot", "true"),
                ],
            )
            .await;
        assert_eq!(
            deleted.status, 200,
            "case {case}: expected the source to be deleted, got {} with body {}",
            deleted.status, deleted.body
        );
        let gone = emulator
            .call("DescribeClusters", &[("ClusterIdentifier", row.source)])
            .await;
        assert_eq!(
            gone.error_code().as_deref(),
            Some("ClusterNotFound"),
            "case {case}: expected the source cluster to be gone, got {} with body {}",
            gone.status,
            gone.body
        );

        let mut params: Vec<(&str, &str)> = vec![
            ("ClusterIdentifier", row.restored),
            ("SnapshotIdentifier", snapshot_identifier.as_str()),
        ];
        if let Some(port) = row.restore_port {
            params.push(("Port", port));
        }
        let restored = emulator.call("RestoreFromClusterSnapshot", &params).await;
        assert_eq!(
            restored.status, 200,
            "case {case}: expected the restore to be served, got {} with body {}",
            restored.status, restored.body
        );
        let (read, _polls) = emulator
            .poll_until(
                case,
                "DescribeClusters",
                &[("ClusterIdentifier", row.restored)],
                |answer| {
                    answer.text("ClusterStatus").as_deref() == Some(state::STATUS_AVAILABLE)
                },
            )
            .await;

        let configured = configured_port(case, &emulator, row.restored).await;
        assert_eq!(
            configured, row.expected,
            "case {case}: expected the restored cluster to be configured on port {}, got \
             {configured}",
            row.expected
        );
        let published = assert_published_pair_is_the_configured_endpoint(
            case,
            &emulator,
            row.restored,
            &read,
            row.expected,
        )
        .await;
        // The published port is the cluster's CONFIGURATION and not the socket the
        // core bound for it, which is an allocation of this process.
        let (_, served) = served_endpoint(&emulator, row.restored);
        assert_eq!(
            published, row.expected,
            "case {case}: expected the restored cluster to publish the port it inherits ({}), got \
             {published} beside the served {served}",
            row.expected
        );
    }
}
