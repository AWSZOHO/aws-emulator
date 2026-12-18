// SPDX-License-Identifier: CC0-1.0

//! Which releases of a published engine line the engine-version catalogue carries, and what a
//! create that names one of them is held to.
//!
//! The rules under test:
//!
//! 1. A release line the engine publishes is carried by the catalogue up to the builds the
//!    engine is being created with today, with no release of that line skipped:
//!    `DescribeDBEngineVersions(Engine, EngineVersion)` answers with exactly ONE row, in the
//!    line's own `DBParameterGroupFamily`, for every release the line was offered in — so a
//!    client that pins a supported minor can discover it, and can tell "that release does not
//!    exist" (an empty answer) from "the catalogue does not carry it".
//! 2. A release the catalogue carries is orderable: `DescribeOrderableDBInstanceOptions`
//!    offers it on the DB instance classes the engine publishes.
//! 3. Once the version RESOLVES, a create that also names a DB parameter group of another
//!    family is refused for THAT — "The parameter group `<group>` with DBParameterGroupFamily
//!    `<carried>` can't be used for this instance. Use a parameter group with
//!    DBParameterGroupFamily `<wanted>`." — rather than for a version the catalogue cannot
//!    find, so the caller is told the thing it has to fix.
//!
//! Each rule is asserted over a TABLE: several engines, several release lines of one engine,
//! the newest build of a line and an earlier one, both of the two PostgreSQL-compatible
//! control planes, and — as the contrast row — a release no published line of the engine has,
//! which the catalogue answers with nothing.
//!
//! Every call goes over the wire through `db_instances::emulator`, as a real awsQuery form
//! POST, so every assertion reads the XML the emulator itself answered with.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_error, expect_ok, subtrees, text, texts};

/// One release the catalogue must carry: the engine, the release, its DB parameter group
/// family and a DB instance class the engine is ordered in.
struct Release {
    case: &'static str,
    engine: &'static str,
    version: &'static str,
    family: &'static str,
    /// A class the engine publishes options in, or `""` for an engine whose instances are
    /// cluster members and which this rule orders nothing for.
    class: &'static str,
}

/// The releases the rules are asserted over.
///
/// Source: the release lists Amazon RDS publishes per engine, as the engine-version catalogue
/// carries them — the current build of each PostgreSQL major line, an earlier build of the
/// same line, and the Aurora PostgreSQL builds the same community releases are packaged in.
const RELEASES: &[Release] = &[
    Release {
        case: "the current build of the PostgreSQL 18 line",
        engine: "postgres",
        version: "18.4",
        family: "postgres18",
        class: "db.t4g.micro",
    },
    Release {
        case: "an earlier build of the same line",
        engine: "postgres",
        version: "18.3",
        family: "postgres18",
        class: "db.t4g.micro",
    },
    Release {
        case: "the current build of the PostgreSQL 17 line",
        engine: "postgres",
        version: "17.9",
        family: "postgres17",
        class: "db.m5.large",
    },
    Release {
        case: "a build inside the Aurora PostgreSQL 16 line",
        engine: "aurora-postgresql",
        version: "16.8",
        family: "aurora-postgresql16",
        class: "",
    },
    Release {
        case: "the build that line has moved to",
        engine: "aurora-postgresql",
        version: "16.13",
        family: "aurora-postgresql16",
        class: "",
    },
    Release {
        case: "a MySQL release, so the rule is not keyed to one engine",
        engine: "mysql",
        version: "8.0.40",
        family: "mysql8.0",
        class: "db.t4g.micro",
    },
];

/// Releases no published line of the engine has, which the catalogue answers with nothing.
const NO_SUCH_RELEASES: &[(&str, &str)] = &[
    ("an unknown minor of a published Aurora line", "16.99"),
    ("an unknown minor of a published RDS line", "18.99"),
];

/// The engine-version report for one `(engine, version)` pair.
async fn versions_of(
    router: &MultiServiceRouter,
    case: &str,
    engine: &str,
    version: &str,
) -> Vec<String> {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeDBEngineVersions",
            &[("Engine", engine), ("EngineVersion", version)],
        )
        .await,
    );
    subtrees(&body, "DBEngineVersion")
}

/// Rule 1: each published release is exactly one row, in its line's own family.
#[tokio::test]
async fn each_published_release_is_one_catalogue_row_in_its_lines_family() {
    let router = emulator();
    for release in RELEASES {
        let case = release.case;
        let rows = versions_of(&router, case, release.engine, release.version).await;
        assert_eq!(
            rows.len(),
            1,
            "case {case:?}: {} {} must be exactly one entry in family {}; got {rows:?}",
            release.engine,
            release.version,
            release.family
        );
        let shape: Vec<(String, String, String)> = rows
            .iter()
            .map(|row| {
                (
                    text(row, "Engine"),
                    text(row, "EngineVersion"),
                    text(row, "DBParameterGroupFamily"),
                )
            })
            .collect();
        assert_eq!(
            shape,
            vec![(
                release.engine.to_string(),
                release.version.to_string(),
                release.family.to_string()
            )],
            "case {case:?}: expected the release in its own family, got {shape:?}"
        );
    }
    for (case, version) in NO_SUCH_RELEASES {
        for engine in ["aurora-postgresql", "postgres"] {
            let rows = versions_of(&router, case, engine, version).await;
            assert!(
                rows.is_empty(),
                "case {case:?}: {engine} {version} is no release of a published line, so the \
                 catalogue answers nothing; got {rows:?}"
            );
        }
    }
}

/// Rule 2: a release the catalogue carries is orderable on the classes the engine publishes.
#[tokio::test]
async fn a_published_release_is_orderable_on_the_engines_classes() {
    let router = emulator();
    for release in RELEASES.iter().filter(|release| !release.class.is_empty()) {
        let case = release.case;
        let body = expect_ok(
            case,
            call(
                &router,
                "DescribeOrderableDBInstanceOptions",
                &[
                    ("Engine", release.engine),
                    ("EngineVersion", release.version),
                    ("DBInstanceClass", release.class),
                ],
            )
            .await,
        );
        let offered: Vec<(String, String, String)> = subtrees(&body, "OrderableDBInstanceOption")
            .iter()
            .map(|row| {
                (
                    text(row, "Engine"),
                    text(row, "EngineVersion"),
                    text(row, "DBInstanceClass"),
                )
            })
            .collect();
        assert!(
            offered.iter().any(|(engine, version, class)| engine
                == release.engine
                && version == release.version
                && class == release.class),
            "case {case:?}: {} {} must be orderable on {}; got {offered:?}",
            release.engine,
            release.version,
            release.class
        );
    }
}

/// Rule 3: with the version resolved, a group of another family is refused for the family.
#[tokio::test]
async fn a_parameter_group_of_another_family_is_refused_for_the_family() {
    /// `(case, the engine, the version the instance would run, that version's family, the
    /// family of the group the request names)`.
    const CASES: &[(&str, &str, &str, &str, &str)] = &[
        (
            "a group of the previous major line",
            "postgres",
            "18.4",
            "postgres18",
            "postgres17",
        ),
        (
            "a group of the next major line",
            "postgres",
            "17.9",
            "postgres17",
            "postgres18",
        ),
        (
            "a group of another engine's family altogether",
            "mysql",
            "8.0.40",
            "mysql8.0",
            "postgres17",
        ),
    ];

    let router = emulator();
    for (index, (case, engine, version, wanted, carried)) in CASES.iter().enumerate() {
        let group = format!("emu-family-mismatch-{index}");
        let identifier = format!("emu-family-{index}");
        expect_ok(
            case,
            call(
                &router,
                "CreateDBParameterGroup",
                &[
                    ("DBParameterGroupName", group.as_str()),
                    ("DBParameterGroupFamily", carried),
                    ("Description", "a group of another family"),
                ],
            )
            .await,
        );
        let body = expect_error(
            case,
            call(
                &router,
                "CreateDBInstance",
                &[
                    ("DBInstanceIdentifier", identifier.as_str()),
                    ("Engine", engine),
                    ("EngineVersion", version),
                    ("DBInstanceClass", "db.t4g.micro"),
                    ("DBParameterGroupName", group.as_str()),
                    ("MasterUsername", "emuadmin"),
                    ("MasterUserPassword", "a-password-1"),
                ],
            )
            .await,
            400,
            "InvalidParameterCombination",
        );
        let message = text(&body, "Message");
        let expected = format!(
            "The parameter group {group} with DBParameterGroupFamily {carried} can't be used \
             for this instance. Use a parameter group with DBParameterGroupFamily {wanted}."
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}

/// A release line is carried with no gap in it: every minor the catalogue publishes between
/// the first and the last build of a line is a row of that line, so a client walking the line
/// finds each release the engine was offered in.
#[tokio::test]
async fn a_published_line_carries_its_releases_without_a_gap() {
    /// `(case, engine, major version, the releases the line publishes, in order)`.
    const LINES: &[(&str, &str, &str, &[&str])] = &[
        (
            "the Aurora PostgreSQL 16 line",
            "aurora-postgresql",
            "16",
            &["16.4", "16.6", "16.8", "16.9", "16.13"],
        ),
        (
            "the PostgreSQL 18 line",
            "postgres",
            "18",
            &["18.3", "18.4"],
        ),
    ];

    let router = emulator();
    for (case, engine, major, releases) in LINES {
        let body = expect_ok(
            case,
            call(
                &router,
                "DescribeDBEngineVersions",
                &[
                    ("Engine", *engine),
                    ("MaxRecords", "100"),
                    ("IncludeAll", "true"),
                ],
            )
            .await,
        );
        let published: Vec<String> = subtrees(&body, "DBEngineVersion")
            .iter()
            .filter(|row| text(row, "MajorEngineVersion") == *major)
            .map(|row| text(row, "EngineVersion"))
            .collect();
        for release in *releases {
            assert!(
                published.iter().any(|version| version == release),
                "case {case:?}: the line must carry {release}; it carries {published:?}"
            );
        }
        // And the report is a list of distinct versions: a line publishes each release once.
        let mut unique = published.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(
            unique.len(),
            published.len(),
            "case {case:?}: a line publishes each release once, got {published:?}"
        );
        // The engine's own catalogue is what the report reads, so every version string it
        // answers with belongs to the line the row names.
        for version in &published {
            assert!(
                version.starts_with(&format!("{major}.")) || version == *major,
                "case {case:?}: {version} is reported in the {major} line but is no release of \
                 it; the line carries {published:?}"
            );
        }
        assert!(
            !texts(&body, "DBEngineVersion").is_empty() || !published.is_empty(),
            "case {case:?}: the engine must publish versions, got none"
        );
    }
}
