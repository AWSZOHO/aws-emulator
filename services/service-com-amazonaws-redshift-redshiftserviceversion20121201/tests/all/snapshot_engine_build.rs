// SPDX-License-Identifier: CC0-1.0

//! The engine BUILD a snapshot reports for the cluster it was taken of, end to
//! end over the awsQuery wire.
//!
//! Every case drives a real HTTP request through the same `MultiServiceRouter`
//! the production router builds (the harness is shared with
//! [`crate::cluster_lifecycle`]), so each assertion covers the whole walk:
//! form-urlencoded deserialize -> handler -> XML serialize.
//!
//! The RULE these cases assert, over a table rather than over one recorded
//! request: a snapshot reports as its `Snapshot$EngineFullVersion` ("The cluster
//! version of the cluster used to create the snapshot. For example, 1.0.15503")
//! the FULL engine version the source cluster was RUNNING — the two-part
//! `ClusterVersion` that cluster reports patched to the database revision it is
//! on (`Cluster$ClusterRevisionNumber`, the revision
//! `DescribeClusterDbRevisions` reports as current) — identically in EVERY
//! envelope that carries the record (the create, the read, the retention change
//! and the delete), whatever the shape of the cluster and whatever the retention
//! the record carries. Two clusters on different revisions are therefore running
//! different builds, and that build is NOT the build the VERSION CATALOG names
//! as a version's `ClusterVersion$Description`, which `DescribeClusterVersions`
//! keeps reporting unchanged.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{all_text, Answer, Emulator};

/// One row of the cluster table: the case, the cluster's identifier and the
/// members it is created with.
struct Row {
    case: &'static str,
    identifier: &'static str,
    params: &'static [(&'static str, &'static str)],
}

/// The rows differ along the SHAPE of the cluster the snapshot is taken of — its
/// node type, its generation and its node count — none of which the engine build
/// a cluster runs depends on, so a value keyed to one cluster's shape fails
/// here.
const ROWS: [Row; 3] = [
    Row {
        case: "a single-node ra3 cluster",
        identifier: "engine-build-single",
        params: &[("NodeType", "ra3.xlplus"), ("ClusterType", "single-node")],
    },
    Row {
        case: "a two-node ra3 cluster",
        identifier: "engine-build-two-node",
        params: &[
            ("NodeType", "ra3.4xlarge"),
            ("ClusterType", "multi-node"),
            ("NumberOfNodes", "2"),
        ],
    },
    Row {
        case: "a cluster of the previous node generation",
        identifier: "engine-build-dc2",
        params: &[("NodeType", "dc2.large"), ("ClusterType", "single-node")],
    },
];

/// The text one member of the answer carries, or a panic naming the case.
fn member(case: &str, answer: &Answer, name: &str) -> String {
    answer.text(name).unwrap_or_else(|| {
        panic!(
            "case {case}: expected <{name}> on the answer, got body {}",
            answer.body
        )
    })
}

/// Create the cluster `row` describes, and answer the FULL engine version it
/// reports it is running: the two-part version and the database revision it is
/// on, composed the one way this service composes a build.
async fn create_cluster(emulator: &Emulator, row: &Row) -> String {
    let mut params: Vec<(&str, &str)> = vec![
        ("ClusterIdentifier", row.identifier),
        ("MasterUsername", "admin"),
        ("MasterUserPassword", "Probe-Passw0rd"),
    ];
    params.extend_from_slice(row.params);
    let created = emulator.call("CreateCluster", &params).await;
    assert_eq!(
        created.status, 200,
        "case {}: CreateCluster expected 200, got {} with body {}",
        row.case, created.status, created.body
    );
    state::engine_full_version(
        &member(row.case, &created, "ClusterVersion"),
        &member(row.case, &created, "ClusterRevisionNumber"),
    )
}

/// Every envelope that carries a snapshot reports the engine build the source
/// cluster was running, over a table of cluster shapes and over the four
/// operations that answer with a `Snapshot`.
#[tokio::test]
async fn every_snapshot_envelope_reports_the_build_its_cluster_ran() {
    let emulator = Emulator::new();

    let mut builds: Vec<String> = Vec::new();
    for row in &ROWS {
        // The build THIS cluster is running, read off its own create answer:
        // every envelope below has to carry that one.
        let published = create_cluster(&emulator, row).await;
        builds.push(published.clone());
        let published = published.as_str();
        let snapshot = format!("{}-snap", row.identifier);

        // The CREATE envelope.
        let taken = emulator
            .call(
                "CreateClusterSnapshot",
                &[
                    ("SnapshotIdentifier", snapshot.as_str()),
                    ("ClusterIdentifier", row.identifier),
                ],
            )
            .await;
        assert_eq!(
            taken.status, 200,
            "case {}: CreateClusterSnapshot expected 200, got {} with body {}",
            row.case, taken.status, taken.body
        );
        assert_eq!(
            member(row.case, &taken, "EngineFullVersion"),
            published,
            "case {}: the create envelope must report the build the cluster ran, got {:?}",
            row.case,
            taken.text("EngineFullVersion")
        );
        // The record carries the cluster's two-part engine version beside the
        // three-part build, so the build is not a restatement of it.
        assert_eq!(
            member(row.case, &taken, "ClusterVersion"),
            state::DEFAULT_CLUSTER_VERSION,
            "case {}: expected the cluster's engine version beside the build, got {:?}",
            row.case,
            taken.text("ClusterVersion")
        );

        // The READ envelope, once the clock-owed `creating` -> `available`
        // transition has fallen due — the read is where tooling enumerates
        // snapshots and filters them by build.
        let (read, _polls) = emulator
            .poll_until(
                row.case,
                "DescribeClusterSnapshots",
                &[("SnapshotIdentifier", snapshot.as_str())],
                |answer| answer.text("Status").as_deref() == Some(state::STATUS_AVAILABLE),
            )
            .await;
        assert_eq!(
            member(row.case, &read, "EngineFullVersion"),
            published,
            "case {}: the read must report the same build as the create, got {:?}",
            row.case,
            read.text("EngineFullVersion")
        );

        // The MODIFY envelope: changing a snapshot's retention does not change
        // the build of the cluster it was taken from.
        let modified = emulator
            .call(
                "ModifyClusterSnapshot",
                &[
                    ("SnapshotIdentifier", snapshot.as_str()),
                    ("ManualSnapshotRetentionPeriod", "10"),
                ],
            )
            .await;
        assert_eq!(
            modified.status, 200,
            "case {}: ModifyClusterSnapshot expected 200, got {} with body {}",
            row.case, modified.status, modified.body
        );
        assert_eq!(
            member(row.case, &modified, "EngineFullVersion"),
            published,
            "case {}: a retention change must leave the build as it was, got {:?}",
            row.case,
            modified.text("EngineFullVersion")
        );

        // The DELETE envelope, the snapshot's final record.
        let deleted = emulator
            .call(
                "DeleteClusterSnapshot",
                &[("SnapshotIdentifier", snapshot.as_str())],
            )
            .await;
        assert_eq!(
            deleted.status, 200,
            "case {}: DeleteClusterSnapshot expected 200, got {} with body {}",
            row.case, deleted.status, deleted.body
        );
        assert_eq!(
            member(row.case, &deleted, "EngineFullVersion"),
            published,
            "case {}: the deletion envelope must report the build the snapshot held, got {:?}",
            row.case,
            deleted.text("EngineFullVersion")
        );
    }

    // Each cluster reports its OWN build: the rows are different clusters, each
    // on its own database revision, so a value that did not come from the
    // cluster would be the same for every one of them.
    let mut distinct = builds.clone();
    distinct.sort();
    distinct.dedup();
    assert_eq!(
        distinct.len(),
        builds.len(),
        "case the builds of every cluster: expected one build per cluster, got {builds:?}"
    );
}

/// The build a cluster RUNS and the build the VERSION CATALOG names for its
/// engine version are two values, each reported where it belongs.
#[tokio::test]
async fn the_running_build_is_reported_apart_from_the_version_catalogs() {
    let emulator = Emulator::new();

    // A cluster, and the build IT is running: its engine version patched to the
    // database revision it is on, both read off its own answer.
    let created = emulator.create_minimal("engine-build-catalog").await;
    assert_eq!(
        created.status, 200,
        "case seed a cluster: expected 200, got {} with body {}",
        created.status, created.body
    );
    let cluster_version = member("seed a cluster", &created, "ClusterVersion");
    let running = state::engine_full_version(
        &cluster_version,
        &member("seed a cluster", &created, "ClusterRevisionNumber"),
    );
    let catalog = state::engine_build_of(&cluster_version)
        .expect("the published engine version carries a catalog build");

    // Both are three-part builds OF the engine version they belong to: a
    // `<major>.<minor>.<build>` number whose first two components are the
    // version itself, as `Snapshot$EngineFullVersion`'s own example (1.0.15503)
    // and `ClusterVersion$Description`'s `PADB <build>` are.
    for (what, build) in [
        ("the running build", running.as_str()),
        ("the catalog build", catalog),
    ] {
        assert!(
            build.starts_with(&format!("{cluster_version}.")),
            "case {what}: expected a build of engine version {cluster_version}, got {build:?}"
        );
        assert_eq!(
            build.split('.').count(),
            3,
            "case {what}: expected a <major>.<minor>.<build> number, got {build:?}"
        );
        assert!(
            build.split('.').all(|part| part.parse::<u64>().is_ok()),
            "case {what}: expected a numeric build, got {build:?}"
        );
    }

    // They are TWO values, not one seeded twice: the build a cluster runs
    // carries that cluster's own database revision, while the catalog entry keeps
    // naming the build its version was published as — so a store that collapsed
    // either into the other fails here, however the plumbing below resolves.
    assert_ne!(
        running, catalog,
        "case the two builds: expected the build this cluster runs and the build the version \
         catalog names to be the two values they are, got {running:?} for both"
    );

    // The version catalog keeps naming ITS build, which the snapshot path does
    // not publish: one datum does not stand in for the other.
    let versions = emulator
        .call("DescribeClusterVersions", &[("ClusterVersion", &cluster_version)])
        .await;
    assert_eq!(
        versions.status, 200,
        "case the version catalog: expected 200, got {} with body {}",
        versions.status, versions.body
    );
    assert_eq!(
        all_text(&versions.body, "Description"),
        vec![state::engine_build_description(catalog)],
        "case the version catalog: expected the catalog build's description, got {:?}",
        all_text(&versions.body, "Description")
    );

    // And a snapshot of that cluster reports the RUNNING build.
    let taken = emulator
        .call(
            "CreateClusterSnapshot",
            &[
                ("SnapshotIdentifier", "engine-build-catalog-snap"),
                ("ClusterIdentifier", "engine-build-catalog"),
            ],
        )
        .await;
    assert_eq!(
        taken.status, 200,
        "case a snapshot of that cluster: expected 200, got {} with body {}",
        taken.status, taken.body
    );
    assert_eq!(
        member("a snapshot of that cluster", &taken, "EngineFullVersion"),
        running,
        "case a snapshot of that cluster: expected the build the cluster runs, got {:?}",
        taken.text("EngineFullVersion")
    );
}

/// The build a cluster is running is COMPOSED of the two facts the cluster
/// reports about its engine: the two-part version it runs and the revision its
/// database is on. Nothing else enters it, and a record missing either part
/// reports no build at all — there is none to report for it.
#[test]
fn a_clusters_build_is_its_engine_version_patched_to_its_database_revision() {
    use service_com_amazonaws_redshift_redshiftserviceversion20121201::ops::types::Cluster;

    // The rows differ along BOTH parts: the engine version (the one the service
    // offers and a later one) and the revision (the floor and the ceiling of the
    // six-digit revisions this service mints, and one between them).
    for (case, cluster_version, database_revision) in [
        ("the offered engine version, a revision between the bounds", state::DEFAULT_CLUSTER_VERSION, "157587"),
        ("the offered engine version, the lowest revision", state::DEFAULT_CLUSTER_VERSION, "100000"),
        ("the offered engine version, the highest revision", state::DEFAULT_CLUSTER_VERSION, "999999"),
        ("a later engine version", "2.0", "345678"),
    ] {
        let expected = format!("{cluster_version}.{database_revision}");
        assert_eq!(
            state::engine_full_version(cluster_version, database_revision),
            expected,
            "case {case}: expected the version patched to the revision"
        );
        let cluster = Cluster {
            cluster_version: Some(cluster_version.to_string()),
            cluster_revision_number: Some(database_revision.to_string()),
            ..Cluster::default()
        };
        assert_eq!(
            state::cluster_engine_full_version(&cluster),
            Some(expected.clone()),
            "case {case}: expected a cluster on that version and revision to report {expected:?}, \
             got {:?}",
            state::cluster_engine_full_version(&cluster)
        );
    }

    // The rows differ along WHICH part a record is missing: each on its own, and
    // both.
    for (case, cluster_version, database_revision) in [
        ("no engine version", None, Some("157587")),
        ("no database revision", Some(state::DEFAULT_CLUSTER_VERSION), None),
        ("neither", None, None),
    ] {
        let cluster = Cluster {
            cluster_version: cluster_version.map(str::to_string),
            cluster_revision_number: database_revision.map(str::to_string),
            ..Cluster::default()
        };
        assert_eq!(
            state::cluster_engine_full_version(&cluster),
            None,
            "case {case}: a record missing a part of the build reports none, got {:?}",
            state::cluster_engine_full_version(&cluster)
        );
    }
}
