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
//! the engine build the source cluster was RUNNING — the full, three-part
//! version this service publishes for that cluster's two-part `ClusterVersion` —
//! identically in EVERY envelope that carries the record (the create, the read,
//! the retention change and the delete), whatever the shape of the cluster and
//! whatever the retention the record carries. That running build is a published
//! datum of its own: it is NOT the build the VERSION CATALOG names as a
//! version's `ClusterVersion$Description`, which `DescribeClusterVersions` keeps
//! reporting unchanged.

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

/// Create the cluster `row` describes.
async fn create_cluster(emulator: &Emulator, row: &Row) {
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
}

/// Every envelope that carries a snapshot reports the engine build the source
/// cluster was running, over a table of cluster shapes and over the four
/// operations that answer with a `Snapshot`.
#[tokio::test]
async fn every_snapshot_envelope_reports_the_build_its_cluster_ran() {
    let emulator = Emulator::new();

    // The build a cluster of the published engine version is on, which is what
    // every envelope below has to carry.
    let published = state::engine_full_version_of(state::DEFAULT_CLUSTER_VERSION)
        .unwrap_or_else(|| {
            panic!(
                "case the published catalog: expected a build for engine version {}",
                state::DEFAULT_CLUSTER_VERSION
            )
        });

    for row in &ROWS {
        create_cluster(&emulator, row).await;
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
}

/// The build a cluster RUNS and the build the VERSION CATALOG names for its
/// version are two published values, each reported where it belongs.
#[tokio::test]
async fn the_running_build_is_published_apart_from_the_version_catalogs() {
    let emulator = Emulator::new();

    let running = state::engine_full_version_of(state::DEFAULT_CLUSTER_VERSION)
        .expect("the published engine version carries a running build");
    let catalog = state::engine_build_of(state::DEFAULT_CLUSTER_VERSION)
        .expect("the published engine version carries a catalog build");

    // Both are three-part builds OF the engine version they belong to: a
    // `<major>.<minor>.<build>` number whose first two components are the
    // version itself, as `Snapshot$EngineFullVersion`'s own example (1.0.15503)
    // and `ClusterVersion$Description`'s `PADB <build>` are.
    for (what, build) in [("the running build", running), ("the catalog build", catalog)] {
        assert!(
            build.starts_with(&format!("{}.", state::DEFAULT_CLUSTER_VERSION)),
            "case {what}: expected a build of engine version {}, got {build:?}",
            state::DEFAULT_CLUSTER_VERSION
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

    // They are TWO published data, not one seeded twice: Amazon Redshift answers
    // a snapshot of a version-1.0 cluster with a build later than the one its
    // version catalog entry names, so a store that collapsed either into the
    // other — the defect every case of this suite guards — fails here, however
    // the plumbing below resolves.
    assert_ne!(
        running, catalog,
        "case the two published builds: expected the build a cluster runs and the build the \
         version catalog names to be the two values they are, got {running:?} for both"
    );

    // The version catalog keeps naming ITS build, which the snapshot path does
    // not publish: one datum does not stand in for the other.
    let versions = emulator
        .call(
            "DescribeClusterVersions",
            &[("ClusterVersion", state::DEFAULT_CLUSTER_VERSION)],
        )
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

    // And a snapshot of a cluster of that version reports the RUNNING build.
    let created = emulator.create_minimal("engine-build-catalog").await;
    assert_eq!(
        created.status, 200,
        "case seed a cluster: expected 200, got {} with body {}",
        created.status, created.body
    );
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

/// The full version is read off the published table: every version the service
/// offers resolves to the build a cluster of it runs, and a version it does not
/// offer resolves to nothing — there is no build to report for it.
#[test]
fn only_a_published_engine_version_resolves_to_a_build() {
    // Every version this service offers, from the one table the catalog is built
    // from (`state::PUBLISHED_ENGINE_BUILDS`).
    for (version, _catalog_build) in state::PUBLISHED_ENGINE_BUILDS {
        let resolved = state::engine_full_version_of(version);
        assert_eq!(
            resolved,
            Some(state::PUBLISHED_ENGINE_FULL_VERSION),
            "case version {version}: expected the published running build, got {resolved:?}"
        );
        assert_eq!(
            state::snapshot_engine_full_version(Some(version)),
            Some(state::PUBLISHED_ENGINE_FULL_VERSION.to_string()),
            "case version {version}: expected a snapshot of such a cluster to report it, got {:?}",
            state::snapshot_engine_full_version(Some(version))
        );
    }

    // The rows differ along HOW a version misses the published set: a later
    // major, a later minor, a prefix of the published one, the full build in
    // place of the version, and the empty string.
    for version in ["2.0", "1.1", "1", "1.0.670567", ""] {
        assert_eq!(
            state::engine_full_version_of(version),
            None,
            "case version {version:?}: a version the service does not offer has no build, got {:?}",
            state::engine_full_version_of(version)
        );
        assert_eq!(
            state::snapshot_engine_full_version(Some(version)),
            None,
            "case version {version:?}: expected no build on a record carrying it, got {:?}",
            state::snapshot_engine_full_version(Some(version))
        );
    }

    // A record carrying no engine version at all names no build either.
    assert_eq!(
        state::snapshot_engine_full_version(None),
        None,
        "case no engine version: expected no build, got {:?}",
        state::snapshot_engine_full_version(None)
    );
}
