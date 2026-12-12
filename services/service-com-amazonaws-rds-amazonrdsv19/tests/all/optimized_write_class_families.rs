// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the DB instance class scope of Amazon RDS OPTIMIZED WRITES, as an
//! orderable option reports it (`SupportsOptimizedWrites`).
//!
//! The rule under test: an option reports Optimized Writes only where all three parts of the
//! feature's published scope hold — the engine is one that publishes it, the option's engine
//! VERSION is at or past that engine's published floor, and the option's DB instance class
//! belongs to a family the published supported-class list names. That list names every
//! MEMORY OPTIMIZED family and no compute-optimized or burstable family at all; of the
//! GENERAL PURPOSE families it names the generations from the sixth on, and below them only
//! the line that carries local NVMe SSD storage — so two classes of one purpose and one
//! generation can answer differently, and no size of a family the list omits reports the
//! feature.
//!
//! The table spans what that rule generalises over: EVERY DB instance family this service
//! offers a provisioned DB instance in, at a size of each, rather than one row — the burstable
//! and compute-optimized families the list names none of, the general-purpose families on
//! either side of the gap, and every memory-optimized family — crossed with both engines that
//! publish the feature and with the published version floor of each.
//!
//! Every call goes over the wire through the router the production emulator mounts, as a real
//! awsQuery form POST, so every assertion reads the XML the emulator itself produced.

use crate::db_instances::{call, emulator, expect_ok, optional_text, subtrees, text};

/// One (engine, version, class) combination and what its options must report.
struct Row {
    /// Why this row is in the table.
    case: &'static str,
    engine: &'static str,
    version: &'static str,
    class: &'static str,
    /// What `SupportsOptimizedWrites` must report for every option of the combination.
    offered: bool,
}

/// An engine version of RDS for MySQL at or past that engine's published Optimized Writes
/// floor, so each row below varies the CLASS alone.
const MYSQL_VERSION: &str = "8.0.39";

/// Every DB instance family this service offers a provisioned DB instance in, at one size of
/// each, with what the published supported-class list says about that family.
///
/// Source for the expected column: the supported DB instance classes of "Improving write
/// performance with Amazon RDS Optimized Writes". The list names no burstable (`t`) and no
/// compute-optimized (`c`) family; of the general-purpose families it names the local-NVMe
/// `m5d` line and the sixth generation and later, and not the plain fifth-generation `m5`
/// line; and it names every memory-optimized family.
const FAMILIES: &[Row] = &[
    Row {
        case: "a burstable family",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.t3.medium",
        offered: false,
    },
    Row {
        case: "the Graviton burstable family",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.t4g.large",
        offered: false,
    },
    Row {
        case: "the fifth-generation general-purpose family, which the list omits",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.m5.12xlarge",
        offered: false,
    },
    Row {
        case: "its local-NVMe sibling of the same generation, which the list names",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.m5d.4xlarge",
        offered: true,
    },
    Row {
        case: "the sixth-generation Intel general-purpose family",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.m6i.large",
        offered: true,
    },
    Row {
        case: "the sixth-generation Graviton general-purpose family",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.m6g.2xlarge",
        offered: true,
    },
    Row {
        case: "its local-NVMe sibling",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.m6gd.2xlarge",
        offered: true,
    },
    Row {
        case: "the seventh-generation Graviton general-purpose family",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.m7g.large",
        offered: true,
    },
    Row {
        case: "a compute-optimized family with local NVMe storage",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.c6gd.12xlarge",
        offered: false,
    },
    Row {
        case: "the fifth-generation memory-optimized family",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.r5.12xlarge",
        offered: true,
    },
    Row {
        case: "its block-express sibling",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.r5b.4xlarge",
        offered: true,
    },
    Row {
        case: "its local-NVMe sibling",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.r5d.8xlarge",
        offered: true,
    },
    Row {
        case: "the sixth-generation Intel memory-optimized family",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.r6i.large",
        offered: true,
    },
    Row {
        case: "the sixth-generation Graviton memory-optimized family",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.r6g.large",
        offered: true,
    },
    Row {
        case: "its local-NVMe sibling",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.r6gd.large",
        offered: true,
    },
    Row {
        case: "the seventh-generation Graviton memory-optimized family",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.r7g.16xlarge",
        offered: true,
    },
    Row {
        case: "the memory-optimized line with a generation number of its own",
        engine: "mysql",
        version: MYSQL_VERSION,
        class: "db.x2iedn.32xlarge",
        offered: true,
    },
    // The other engine that publishes the feature answers the same class list, at its own
    // published floor.
    Row {
        case: "the omitted general-purpose family on RDS for MariaDB",
        engine: "mariadb",
        version: "10.6.20",
        class: "db.m5.large",
        offered: false,
    },
    Row {
        case: "a named memory-optimized family on RDS for MariaDB",
        engine: "mariadb",
        version: "10.6.20",
        class: "db.r6i.large",
        offered: true,
    },
    // One release below the published MySQL floor, on a class the list DOES name: the version
    // part of the scope is read beside the class part rather than instead of it.
    Row {
        case: "a named family one release below the MySQL floor",
        engine: "mysql",
        version: "8.0.28",
        class: "db.r6i.large",
        offered: false,
    },
    // An engine that publishes the feature on no class at all still answers the element, so a
    // client reads a definite value rather than an absence.
    Row {
        case: "a named family on an engine that publishes no Optimized Writes",
        engine: "postgres",
        version: "16.4",
        class: "db.r6i.large",
        offered: false,
    },
];

/// Every option of every family this service offers reports the Optimized Writes answer of
/// its own (engine, version, class) combination, on every storage type the combination is
/// ordered with.
#[tokio::test]
async fn every_orderable_family_reports_the_published_optimized_writes_answer() {
    let router = emulator();

    for row in FAMILIES {
        let body = expect_ok(
            row.case,
            call(
                &router,
                "DescribeOrderableDBInstanceOptions",
                &[
                    ("Engine", row.engine),
                    ("EngineVersion", row.version),
                    ("DBInstanceClass", row.class),
                    ("MaxRecords", "100"),
                ],
            )
            .await,
        );
        let options = subtrees(&body, "OrderableDBInstanceOption");
        assert!(
            !options.is_empty(),
            "case {:?}: {} {} is a combination this service offers, so it must be reported, \
             got {body}",
            row.case,
            row.engine,
            row.class
        );
        let expected = if row.offered { "true" } else { "false" };
        for option in &options {
            let case = format!(
                "{} ({} {} {} on {})",
                row.case,
                row.engine,
                row.version,
                row.class,
                text(option, "StorageType")
            );
            let reported = optional_text(option, "SupportsOptimizedWrites");
            assert_eq!(
                reported.as_deref(),
                Some(expected),
                "case {case:?}: expected SupportsOptimizedWrites {expected:?}, got \
                 {reported:?} in {option}"
            );
        }
    }
}
