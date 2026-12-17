// SPDX-License-Identifier: CC0-1.0

//! The `Endpoint.Port` published by the REST of the write surface that answers
//! with a `Cluster`, end to end over the awsQuery wire.
//!
//! The rule under test: **`Cluster$Endpoint.Port` is the port the cluster is
//! CONFIGURED to accept connections on — the `Port` the write that allocated or
//! last changed it named, or the documented default when no write named one —
//! whichever operation answers with the cluster, and never the port the core
//! happened to bind this process's listener for that cluster's data plane on.**
//! `Endpoint$Port` is "The port that the database engine is listening on"
//! (`smithy_query(query="shape", shape="Endpoint")`) and the port a cluster
//! accepts connections on is a property of the CLUSTER
//! (`smithy_query(query="doc", shape="CreateClusterMessage", member="Port")`:
//! "The port number on which the cluster accepts incoming connections. …
//! Default: 5439", "For clusters with RG or RA3 nodes - Select a port within the
//! ranges 5431-5455 or 8191-8215"), so a value belonging to the PROCESS serving
//! the cluster — an ephemeral socket that differs on every run — is never the
//! published one.
//!
//! Two sibling suites own the operations where the rule was first observed:
//! [`crate::cluster_configured_port`] owns the configured value's whole rule and
//! the create and restore paths, and
//! [`crate::cluster_write_path_cluster_projection`] the role change, the
//! configuration change, the restart, the pause, the resume and the delete. This
//! one covers the REMAINDER of the operations whose output carries a `Cluster`,
//! so the rule is asserted per operation across the whole surface and not only
//! where it was first seen: the maintenance change, the resize, the key
//! rotation, the failover of the primary compute, and the three cross-Region
//! snapshot-copy writes.
//!
//! `ModifyClusterDbRevision` is the one remaining member of that surface with no
//! row here: a cluster publishes no later revision to move onto
//! (`crate::modify_cluster_db_revision`), so that operation answers with no
//! cluster to read a port off.
//!
//! The rows span what the rule generalises over: a create that names no port,
//! which takes the documented default, and one at the lower bound of each
//! published band — and every row drives every operation, because the port the
//! cluster is configured on is the same value in each of their answers.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_engine_endpoint::served_endpoint;
use crate::cluster_lifecycle::{Answer, Emulator};

/// The admin user and password every cluster here is created with. A test
/// credential, and the only place in this suite it appears.
const MASTER_USER: &str = "adminuser";
const MASTER_PASSWORD: &str = "Pw9xZqWriteSurf1";

/// The Region the cross-Region copy writes name as their destination — another
/// Region than the one the harness signs its requests for, which is what makes
/// the copy cross-Region at all.
const COPY_DESTINATION: &str = "us-east-1";

/// One cluster a case drives: the `Port` its create names (`None` for a create
/// that names none) and the port that leaves the cluster configured on.
struct PortRow {
    case: &'static str,
    identifier: &'static str,
    port: Option<&'static str>,
    configured: u16,
}

/// The port configurations the rows span, read off `CreateClusterMessage$Port`'s
/// documented default and published ranges.
fn port_rows() -> Vec<PortRow> {
    vec![
        PortRow {
            case: "a cluster whose create named no port",
            identifier: "write-surface-default-port",
            port: None,
            configured: u16::try_from(state::DEFAULT_PORT).expect("the documented default fits"),
        },
        PortRow {
            case: "a cluster on the lower bound of the first published band",
            identifier: "write-surface-band-one",
            port: Some("5431"),
            configured: 5431,
        },
        PortRow {
            case: "a cluster on the lower bound of the second published band",
            identifier: "write-surface-band-two",
            port: Some("8191"),
            configured: 8191,
        },
    ]
}

/// One operation of the write surface this suite covers: how a case names it,
/// the action, and the members a request of it carries beside the cluster.
type Write = (
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// Every operation whose output carries a `Cluster` that the two sibling suites
/// named in this module's docs do not drive.
///
/// The order is one a serving cluster takes them in: the copy's retention period
/// is a member of a copy that has been enabled, and the disable ends that
/// configuration again.
const WRITES: &[Write] = &[
    (
        "a maintenance change",
        "ModifyClusterMaintenance",
        &[("DeferMaintenance", "false")],
    ),
    ("a resize", "ResizeCluster", &[("NumberOfNodes", "3")]),
    ("a key rotation", "RotateEncryptionKey", &[]),
    (
        "a failover of the primary compute",
        "FailoverPrimaryCompute",
        &[],
    ),
    (
        "enabling the cross-Region snapshot copy",
        "EnableSnapshotCopy",
        &[("DestinationRegion", COPY_DESTINATION)],
    ),
    (
        "a change to the copy's retention period",
        "ModifySnapshotCopyRetentionPeriod",
        &[("RetentionPeriod", "14")],
    ),
    (
        "disabling the cross-Region snapshot copy",
        "DisableSnapshotCopy",
        &[],
    ),
];

/// Create one cluster with the port `port` names and bring it up, by ADVANCING
/// this emulator's own clock across the provisioning span rather than waiting for
/// it — so no case here depends on how fast the host runs.
///
/// Multi-AZ, because one of the operations under test is the failover of a
/// cluster's primary compute, which only a cluster deployed in two Availability
/// Zones has.
async fn available_cluster(emulator: &Emulator, case: &str, identifier: &str, port: Option<&str>) {
    let mut params: Vec<(&str, &str)> = vec![
        ("ClusterIdentifier", identifier),
        ("NodeType", "ra3.xlplus"),
        ("MasterUsername", MASTER_USER),
        ("MasterUserPassword", MASTER_PASSWORD),
        ("ClusterType", "multi-node"),
        ("NumberOfNodes", "2"),
        ("MultiAZ", "true"),
    ];
    if let Some(port) = port {
        params.push(("Port", port));
    }
    let created = emulator.call("CreateCluster", &params).await;
    assert_eq!(
        created.status, 200,
        "case {case}: expected the create to be served, got {} with body {}",
        created.status, created.body
    );
    emulator.advance_clock(state::PROVISIONING_SPAN);
}

/// The `Endpoint.Port` one answer publishes, as a client reads it.
fn published_port(case: &str, answer: &Answer) -> u16 {
    answer
        .text("Port")
        .and_then(|port| port.parse::<u16>().ok())
        .unwrap_or_else(|| {
            panic!(
                "case {case}: expected the answer to publish the cluster's endpoint port, got \
                 body {}",
                answer.body
            )
        })
}

/// Assert that `answer` was served and publishes `configured` — and not the port
/// the core bound this cluster's listener on, which is this process's own and
/// differs on every run.
fn assert_publishes_the_configured_port(
    case: &str,
    answer: &Answer,
    configured: u16,
    listener: u16,
) {
    assert_eq!(
        answer.status, 200,
        "case {case}: expected the call to be served, got {} with body {}",
        answer.status, answer.body
    );
    let published = published_port(case, answer);
    assert_eq!(
        published, configured,
        "case {case}: expected the cluster's configured endpoint port {configured}, got \
         {published} (the core bound this cluster's listener on port {listener})"
    );
    if listener != configured {
        assert_ne!(
            published, listener,
            "case {case}: expected the published port to be the cluster's own and not this \
             process's listener port {listener}"
        );
    }
}

/// Every remaining operation that answers with a `Cluster` publishes the port
/// the cluster is CONFIGURED on, for every port configuration a create can leave
/// behind.
#[tokio::test]
async fn every_remaining_write_that_answers_with_a_cluster_publishes_the_configured_port() {
    let emulator = Emulator::new();

    for row in port_rows() {
        let case = row.case;
        let identifier = row.identifier;
        available_cluster(&emulator, case, identifier, row.port).await;
        let configured = row.configured;
        // Where the core actually bound this cluster's data plane: the port the
        // defect published, read out of the store the handlers write so the
        // assertions can tell the two values apart.
        let (_, listener) = served_endpoint(&emulator, identifier);

        // The read is the baseline every write below has to agree with.
        let read = emulator
            .call("DescribeClusters", &[("ClusterIdentifier", identifier)])
            .await;
        assert_publishes_the_configured_port(
            &format!("{case}: the read"),
            &read,
            configured,
            listener,
        );

        for (write_case, action, extra) in WRITES {
            let mut params: Vec<(&str, &str)> = vec![("ClusterIdentifier", identifier)];
            params.extend(extra.iter().copied());
            let answer = emulator.call(action, &params).await;
            assert_publishes_the_configured_port(
                &format!("{case}: {write_case}"),
                &answer,
                configured,
                listener,
            );
            // Whatever work the write started is owed at a due instant, crossed
            // here so the next write finds a serving cluster.
            emulator.advance_clock(state::PROVISIONING_SPAN);
        }

        // And the read after the whole surface has run reports the same port:
        // none of those writes moved what the cluster publishes.
        let after = emulator
            .call("DescribeClusters", &[("ClusterIdentifier", identifier)])
            .await;
        assert_publishes_the_configured_port(
            &format!("{case}: the read after every write"),
            &after,
            configured,
            listener,
        );
    }
}
