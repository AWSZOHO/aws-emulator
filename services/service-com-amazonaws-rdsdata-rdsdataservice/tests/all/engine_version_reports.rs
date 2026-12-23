// SPDX-License-Identifier: CC0-1.0

//! What a statement asking the server WHICH ENGINE it is talking to is answered with, driven
//! end to end against the service that owns that fact (the `Cloud` harness of
//! `tests/all/call_preconditions.rs`, which mounts Amazon RDS, Secrets Manager, KMS, IAM and
//! STS beside the Data API over one engine).
//!
//! The rule under test: the version a statement reads is the version the CONTROL PLANE
//! publishes for the cluster the call addresses — so a client that identifies the engine
//! through the Data API and a client that reads `DBCluster$EngineVersion` are told the same
//! thing — worded as the engine that cluster runs words it.

use serde_json::{json, Value};

use crate::call_preconditions::{Cloud, DATABASE};

/// The engine version the control plane publishes for the cluster `identifier`.
async fn published_version(cloud: &Cloud, identifier: &str) -> String {
    cloud
        .rds()
        .describe_db_clusters()
        .db_cluster_identifier(identifier)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!(
                "DescribeDBClusters {identifier} must be served: {}",
                aws_smithy_types::error::display::DisplayErrorContext(&error)
            )
        })
        .db_clusters()
        .first()
        .and_then(aws_sdk_rds::types::DbCluster::engine_version)
        .unwrap_or_else(|| panic!("the cluster {identifier} publishes an engine version"))
        .to_string()
}

/// The one value a statement of this suite reads.
fn read(answered: &Value) -> String {
    answered["records"][0][0]["stringValue"]
        .as_str()
        .unwrap_or_else(|| panic!("the statement answers one string, got {answered}"))
        .to_string()
}

/// RULE: `version()` answers the version of the engine the addressed cluster RUNS, as the
/// control plane publishes it — a PostgreSQL server as the banner naming the product and that
/// version, a MySQL server as the community version it is — and `aurora_version()` answers the
/// Aurora release that published version names. A PostgreSQL cluster reports the same version
/// as a configuration parameter, in text and as the integer a client compares.
///
/// The rows are the two engines the Data API serves, each with the facts of a real cluster of
/// the Amazon RDS control plane.
#[tokio::test]
async fn a_statement_reads_the_engine_version_the_control_plane_publishes() {
    // (case, the cluster's identifier, the engine it runs)
    let rows: &[(&str, &str, &str)] = &[
        (
            "an Aurora PostgreSQL cluster",
            "version-postgresql",
            "aurora-postgresql",
        ),
        ("an Aurora MySQL cluster", "version-mysql", "aurora-mysql"),
    ];

    for (case, identifier, engine) in rows {
        let cloud = Cloud::new();
        let (cluster, secret) = cloud
            .create_cluster_running(identifier, engine, true)
            .await;
        let published = published_version(&cloud, identifier).await;
        let statement = |sql: &str| {
            json!({
                "resourceArn": cluster,
                "secretArn": secret,
                "database": DATABASE,
                "sql": sql,
            })
        };

        let answered = cloud.run(statement("SELECT version() AS reported")).await;
        let reported = read(&answered);
        assert!(
            reported.contains(&published) || reported.starts_with(community_line(&published)),
            "case {case:?}: expected version() to report the published {published:?}, got \
             {reported:?}"
        );
        if *engine == "aurora-postgresql" {
            // A PostgreSQL server answers a BANNER: the product, then the version, then the
            // platform it was built for.
            assert!(
                reported.starts_with(&format!("PostgreSQL {published} on ")),
                "case {case:?}: expected the PostgreSQL banner for {published:?}, got \
                 {reported:?}"
            );
            // ... and the same version is the configuration parameter a client reads.
            let answered = cloud
                .run(statement("SELECT current_setting('server_version') AS held"))
                .await;
            assert_eq!(
                read(&answered),
                published,
                "case {case:?}: expected the server_version parameter to be the published \
                 version, got {answered}"
            );
            // ... as the number it compares, which is that version's own parts.
            let answered = cloud
                .run(statement("SELECT current_setting('server_version_num') AS held"))
                .await;
            let (major, minor) = published
                .split_once('.')
                .expect("an Aurora PostgreSQL version names a major release and a minor one");
            let expected = major.parse::<i64>().expect("the major release is a number") * 10_000
                + minor.parse::<i64>().expect("the minor release is a number");
            assert_eq!(
                read(&answered),
                expected.to_string(),
                "case {case:?}: expected the server_version_num parameter to be {expected}, \
                 got {answered}"
            );
        } else {
            // A MySQL server answers the COMMUNITY version it is: the line its published
            // version names, in that product's three-part form. The published version names
            // no patch level within that line — the Aurora release after the marker is what
            // `AURORA_VERSION()` answers — so the line's first release is what it carries.
            assert_eq!(
                reported,
                format!("{}.0", community_line(&published)),
                "case {case:?}: expected the community version of {published:?}, got \
                 {reported:?}"
            );
        }

        // And the Aurora release that published version names, which is what tells a client
        // which Aurora build it is talking to.
        let answered = cloud
            .run(statement("SELECT aurora_version() AS reported"))
            .await;
        let reported = read(&answered);
        assert!(
            published.ends_with(&reported),
            "case {case:?}: expected aurora_version() to report the Aurora release the \
             published {published:?} names, got {reported:?}"
        );
    }
}

/// The COMMUNITY version line a published engine version names: everything before the marker
/// an Aurora MySQL version writes its own release after, and the whole version for one that
/// names no separate release.
fn community_line(published: &str) -> &str {
    published
        .split_once(".mysql_aurora.")
        .map_or(published, |(line, _)| line)
}
