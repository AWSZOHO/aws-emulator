// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the cluster lifecycle of EVERY build the engine-version report
//! offers for an Aurora PostgreSQL family — discover, create, read back, delete.
//!
//! Every call goes over the wire through `db_instances::emulator`, the one mounting helper
//! this test target has, as a real awsQuery form POST carrying the SigV4 credential scope
//! the router keys on, so every assertion reads the XML the emulator itself answered with.
//!
//! The rules under test:
//!
//! * a major-version line of the engine is carried in every build it is offered in, so the
//!   catalogue's membership of that line — not only whatever the report happens to answer —
//!   is what the rules below are held to ([`PUBLISHED_LINES`]);
//! * every build a major-version family of the engine is offered in is DISCOVERABLE on its
//!   own: `DescribeDBEngineVersions` filtered to the engine and that one version answers
//!   exactly one entry, in the line's own `DBParameterGroupFamily`, described the way this
//!   engine describes a version (the community PostgreSQL release it is compatible with) and
//!   offering the `provisioned` engine mode — a build the catalogue skips can be discovered
//!   by no client that reads the report before it provisions;
//! * every such build is one `CreateDBCluster` may NAME: the cluster is stored on that
//!   build, carries the default DB cluster parameter group of the build's own family, and is
//!   reported until the clock settles it `available`;
//! * and the cluster a create stored is DELETED by identifier, answering the cluster
//!   envelope rather than the `DBClusterNotFoundFault` the model declares for an identifier
//!   that names no cluster.
//!
//! The tables are the report's OWN answer rather than a version an issue cited: each row is
//! a build the emulator publishes, so the rows span every family of the engine and every
//! position in a line — its first build, the builds inside it and the one it has moved to.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_clusters::the_cluster;
use crate::db_engine_versions::{all_versions_of, list_members, versions};
use crate::db_instances::{call, emulator, expect_error, expect_ok, text};
use crate::lifecycle_poll_loops::poll_until;

/// The cluster engine whose published builds are the rows below.
const ENGINE: &str = "aurora-postgresql";

/// The status the report carries for a build a create may name.
const OFFERED: &str = "available";

/// The statuses a DB cluster reports while its create is still owed, and the one it settles
/// on.
const CREATING: &str = "creating";
const AVAILABLE: &str = "available";

/// The engine mode an Aurora cluster of a provisioned build runs in, which such a build has
/// to publish for a create of one to be possible.
const PROVISIONED: &str = "provisioned";

/// One published build: the version, its major-version line and the DB parameter group
/// family of that line.
#[derive(Debug, Clone)]
struct Build {
    engine_version: String,
    major_engine_version: String,
    parameter_group_family: String,
}

/// Every build the report OFFERS for `ENGINE`, read from the report itself.
async fn offered_builds(router: &MultiServiceRouter) -> Vec<Build> {
    let builds: Vec<Build> = all_versions_of(router, ENGINE)
        .await
        .into_iter()
        .filter(|version| version.status == OFFERED)
        .map(|version| Build {
            engine_version: version.engine_version,
            major_engine_version: version.major_engine_version,
            parameter_group_family: version.parameter_group_family,
        })
        .collect();
    assert!(
        builds.len() >= 2,
        "the report must offer several builds of {ENGINE}, got {builds:?}"
    );
    builds
}

/// How this engine describes one of its versions: the community PostgreSQL release the
/// build is compatible with, since an Aurora PostgreSQL version string IS that release.
fn expected_description(engine_version: &str) -> String {
    format!("Aurora PostgreSQL (Compatible with PostgreSQL {engine_version})")
}

/// The builds each of the two newest major-version lines of the engine is offered in, as
/// `(the line, its builds)`.
///
/// Source: the Aurora PostgreSQL release list AWS publishes per major-version family — the
/// list `DescribeDBEngineVersions(Engine="aurora-postgresql")` answers for the real service —
/// whose minors are the community PostgreSQL releases the family packages. Written out here
/// so the rules below are held to the MEMBERSHIP of those lines and not only to whatever the
/// report happens to answer: a build dropped from a line fails this table.
const PUBLISHED_LINES: &[(&str, &[&str])] = &[
    ("16", &["16.4", "16.6", "16.8", "16.9", "16.13"]),
    ("17", &["17.4", "17.7", "17.9"]),
];

#[tokio::test]
async fn each_published_line_carries_the_builds_the_engine_is_offered_in() {
    let router = emulator();
    let builds = offered_builds(&router).await;

    for (line, published) in PUBLISHED_LINES {
        let carried: Vec<&str> = builds
            .iter()
            .filter(|build| build.major_engine_version == *line)
            .map(|build| build.engine_version.as_str())
            .collect();
        for build in *published {
            assert!(
                carried.contains(build),
                "case {ENGINE} {line} line: the line must be offered in {build}, it carries \
                 {carried:?}"
            );
        }
    }
}

#[tokio::test]
async fn every_offered_build_is_discoverable_on_its_own() {
    let router = emulator();
    let builds = offered_builds(&router).await;
    // The rows have to span the engine's families, not one of them.
    let mut families: Vec<&str> = builds
        .iter()
        .map(|build| build.major_engine_version.as_str())
        .collect();
    families.sort_unstable();
    families.dedup();
    assert!(
        families.len() >= 2,
        "the report must offer builds of several families of {ENGINE}, got {families:?}"
    );

    for build in &builds {
        let version = build.engine_version.as_str();
        let case = format!("{ENGINE} {version}");
        let body = expect_ok(
            &case,
            call(
                &router,
                "DescribeDBEngineVersions",
                &[("Engine", ENGINE), ("EngineVersion", version)],
            )
            .await,
        );
        let reported = versions(&body);
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}: a build the engine is offered in must be exactly one entry, got \
             {reported:?}"
        );
        let entry = &reported[0];
        let shape = (
            entry.engine.as_str(),
            entry.engine_version.as_str(),
            entry.major_engine_version.as_str(),
            entry.parameter_group_family.as_str(),
        );
        let expected = (
            ENGINE,
            version,
            build.major_engine_version.as_str(),
            build.parameter_group_family.as_str(),
        );
        assert_eq!(
            shape, expected,
            "case {case:?}: expected the build in its own line and family {expected:?}, got \
             {shape:?}"
        );
        let description = text(&entry.scalars, "DBEngineVersionDescription");
        let wanted = expected_description(version);
        assert_eq!(
            description, wanted,
            "case {case:?}: expected the description {wanted:?}, got {description:?}"
        );
        let modes = list_members(&entry.scalars, "SupportedEngineModes");
        assert!(
            modes.iter().any(|mode| mode == PROVISIONED),
            "case {case:?}: a build a provisioned cluster runs on must publish the \
             {PROVISIONED:?} engine mode, got {modes:?}"
        );
    }
}

/// `CreateDBCluster` for `identifier` on `version`, with the members an Aurora create
/// carries.
async fn create_cluster(
    router: &MultiServiceRouter,
    identifier: &str,
    version: &str,
) -> (u16, String) {
    call(
        router,
        "CreateDBCluster",
        &[
            ("DBClusterIdentifier", identifier.to_string()),
            ("Engine", ENGINE.to_string()),
            ("EngineVersion", version.to_string()),
            ("MasterUsername", "emuadmin".to_string()),
            ("MasterUserPassword", "a-strong-password".to_string()),
        ],
    )
    .await
}

/// `DescribeDBClusters` narrowed to one identifier.
async fn describe_cluster(router: &MultiServiceRouter, identifier: &str) -> (u16, String) {
    call(
        router,
        "DescribeDBClusters",
        &[("DBClusterIdentifier", identifier.to_string())],
    )
    .await
}

#[tokio::test]
async fn a_cluster_on_every_offered_build_is_created_read_back_and_deleted() {
    let router = emulator();
    let builds = offered_builds(&router).await;

    // Every cluster is created FIRST, so the spans the clock owes them run together rather
    // than one after another, and each is then polled for the condition it must reach.
    let mut created: Vec<(String, String, Build)> = Vec::new();
    for (index, build) in builds.iter().enumerate() {
        let version = build.engine_version.as_str();
        let case = format!("a cluster on {ENGINE} {version}");
        let identifier = format!("emu-apgl-{index}");
        let body = expect_ok(&case, create_cluster(&router, &identifier, version).await);
        let group = format!("default.{}", build.parameter_group_family);
        for (member, expected) in [
            ("DBClusterIdentifier", identifier.as_str()),
            ("Engine", ENGINE),
            ("EngineVersion", version),
            ("Status", CREATING),
            // The cluster's default parameter group is named after the FAMILY of the build
            // the version resolved to, so the two reports cannot disagree about the build.
            ("DBClusterParameterGroup", group.as_str()),
        ] {
            let actual = text(&body, member);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {member} {expected:?}, got {actual:?} in {body}"
            );
        }
        created.push((case, identifier, build.clone()));
    }

    for (case, identifier, build) in created {
        let version = build.engine_version.as_str();
        // The read-back is answered from the moment the create stored the cluster: the poll
        // is for the STATUS it settles on, so an answer that is not a 200 carrying the
        // cluster fails the case rather than being waited out.
        let (body, _polls) = poll_until(
            &case,
            "the cluster reaches `available`",
            || describe_cluster(&router, &identifier),
            |status, body| status == 200 && text(body, "Status") == AVAILABLE,
        )
        .await;
        let cluster = the_cluster(&case, &body);
        let reported = text(&cluster, "EngineVersion");
        assert_eq!(
            reported, version,
            "case {case:?}: the settled cluster must still run the build it was created on, \
             got {reported:?} in {cluster}"
        );

        // And the teardown: the delete resolves the cluster the create stored and answers
        // its envelope, rather than the fault the model declares for an unknown identifier.
        let deleted = expect_ok(
            &case,
            call(
                &router,
                "DeleteDBCluster",
                &[
                    ("DBClusterIdentifier", identifier.as_str()),
                    ("SkipFinalSnapshot", "true"),
                ],
            )
            .await,
        );
        for (member, expected) in [
            ("DBClusterIdentifier", identifier.as_str()),
            ("Engine", ENGINE),
            ("EngineVersion", version),
        ] {
            let actual = text(&deleted, member);
            assert_eq!(
                actual, expected,
                "case {case:?}: the delete must answer the cluster it deleted, expected \
                 {member} {expected:?}, got {actual:?} in {deleted}"
            );
        }
    }

    // The contrast: an identifier no create stored is the fault the model declares for this
    // engine's reads, so the envelopes above are the create's own state and not a shape the
    // service answers to anything.
    expect_error(
        "an identifier no create stored",
        describe_cluster(&router, "emu-apgl-absent").await,
        404,
        "DBClusterNotFoundFault",
    );
}
