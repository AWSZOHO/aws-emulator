// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the MINOR-version upgrade path an engine's published release lines
//! offer, read through `DescribeDBEngineVersions` and `DescribeOrderableDBInstanceOptions`.
//!
//! The rule under test: a release LINE this front door still offers publishes the successive
//! builds it offers of that line, so a build of the line carries the later builds of its own
//! line in `ValidUpgradeTarget` with `IsMajorVersionUpgrade` `false` — the same-major target
//! a minor-version upgrade is chosen from — and both ends of that step are orderable on the
//! instance classes the engine offers. A line published with a single build offers a client
//! no minor upgrade at all, so every upgrade workflow (the snapshot upgrade, the engine
//! version modify, a console listing of available targets) has nothing to offer for it.
//!
//! The table spans what the rule generalises over: the engines whose releases the SERVICE
//! versions (MariaDB, whose own lines this suite is about) beside two engines versioned on
//! the upstream release (MySQL, PostgreSQL) and an Aurora engine, each at a line this front
//! door reports as `available`; the assertion itself is driven by the report's OWN entries
//! rather than by a version written down here, so a catalogue change moves with it.
//!
//! Every call goes over the wire through `crate::db_instances::emulator`, so every assertion
//! reads the XML the emulator itself answered with.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_engine_versions::{all_versions_of, Version};
use crate::db_instances::{emulator, subtrees, text};
use crate::orderable_db_instance_options::all_options;

/// One row: an engine, the major-version line under test, and an instance class the engine
/// offers that line on.
struct Row {
    case: &'static str,
    engine: &'static str,
    major_engine_version: &'static str,
    db_instance_class: &'static str,
}

/// The lines the rule is asserted over.
///
/// Source: the engine-version catalogue this front door publishes, whose entries carry each
/// build's `MajorEngineVersion` and `Status`; the classes are ones the same front door
/// reports as orderable for the engine.
const ROWS: &[Row] = &[
    Row {
        case: "the MariaDB 11.4 line",
        engine: "mariadb",
        major_engine_version: "11.4",
        db_instance_class: "db.t4g.micro",
    },
    Row {
        case: "the MariaDB 10.6 line",
        engine: "mariadb",
        major_engine_version: "10.6",
        db_instance_class: "db.t4g.micro",
    },
    Row {
        case: "the MariaDB 10.11 line",
        engine: "mariadb",
        major_engine_version: "10.11",
        db_instance_class: "db.t4g.micro",
    },
    Row {
        case: "the MySQL 8.0 line",
        engine: "mysql",
        major_engine_version: "8.0",
        db_instance_class: "db.t4g.micro",
    },
    Row {
        case: "the PostgreSQL 17 line",
        engine: "postgres",
        major_engine_version: "17",
        db_instance_class: "db.t4g.micro",
    },
    Row {
        case: "the Aurora MySQL 8.0 line",
        engine: "aurora-mysql",
        major_engine_version: "8.0",
        db_instance_class: "db.r6g.large",
    },
];

/// The status a build this front door still offers reports.
const AVAILABLE: &str = "available";

/// The `(EngineVersion, IsMajorVersionUpgrade)` of every `ValidUpgradeTarget` of `entry`.
fn upgrade_targets(entry: &Version) -> Vec<(String, String)> {
    subtrees(&entry.xml, "UpgradeTarget")
        .into_iter()
        .map(|target| {
            (
                text(&target, "EngineVersion"),
                text(&target, "IsMajorVersionUpgrade"),
            )
        })
        .collect()
}

/// The versions of `engine` that are orderable on `class`.
async fn orderable_versions(
    router: &MultiServiceRouter,
    case: &str,
    engine: &str,
    class: &str,
) -> Vec<String> {
    let options = all_options(
        router,
        case,
        &[
            ("Engine", engine.to_string()),
            ("DBInstanceClass", class.to_string()),
        ],
    )
    .await;
    let mut versions: Vec<String> = options
        .into_iter()
        .map(|option| option.engine_version)
        .collect();
    versions.sort();
    versions.dedup();
    versions
}

#[tokio::test]
async fn a_published_release_line_offers_a_same_major_upgrade_target() {
    let router = emulator();

    for row in ROWS {
        let case = row.case;
        let orderable =
            orderable_versions(&router, case, row.engine, row.db_instance_class).await;
        let reported = all_versions_of(&router, row.engine).await;
        let line: Vec<&Version> = reported
            .iter()
            .filter(|entry| entry.major_engine_version == row.major_engine_version)
            .collect();
        assert!(
            line.len() >= 2,
            "case {case:?}: a line this front door offers publishes the successive builds it \
             offers, got {:?}",
            line.iter()
                .map(|entry| entry.engine_version.as_str())
                .collect::<Vec<&str>>()
        );

        // At least one build of the line is orderable on the class AND carries a same-major
        // target that is orderable too: that is the pair a minor upgrade is chosen from.
        let mut pairs: Vec<(String, String)> = Vec::new();
        for entry in &line {
            if entry.status != AVAILABLE || !orderable.contains(&entry.engine_version) {
                continue;
            }
            for (target, is_major) in upgrade_targets(entry) {
                if is_major == "true" || !orderable.contains(&target) {
                    continue;
                }
                assert!(
                    target != entry.engine_version,
                    "case {case:?}: a build is no upgrade target of itself, got {target}"
                );
                pairs.push((entry.engine_version.clone(), target));
            }
        }
        assert!(
            !pairs.is_empty(),
            "case {case:?}: expected an orderable build of the line with an orderable \
             same-major upgrade target on {}, got none out of {:?}",
            row.db_instance_class,
            line.iter()
                .map(|entry| (entry.engine_version.as_str(), entry.status.as_str()))
                .collect::<Vec<(&str, &str)>>()
        );

        // Every same-major target of every build of the line is a build of that same line,
        // and a LATER one: a minor upgrade never leaves the line and never goes backwards.
        let builds: Vec<&str> = line
            .iter()
            .map(|entry| entry.engine_version.as_str())
            .collect();
        for entry in &line {
            for (target, is_major) in upgrade_targets(entry) {
                if is_major == "true" {
                    continue;
                }
                assert!(
                    builds.contains(&target.as_str()),
                    "case {case:?}: {target} is reported as a same-major target of {} but is \
                     no build of the {} line ({builds:?})",
                    entry.engine_version,
                    row.major_engine_version
                );
                let (from, onto) = (
                    builds.iter().position(|build| *build == entry.engine_version),
                    builds.iter().position(|build| *build == target),
                );
                assert!(
                    from < onto,
                    "case {case:?}: {} offers {target} as a minor upgrade, which the line \
                     publishes before it",
                    entry.engine_version
                );
            }
        }
    }
}
