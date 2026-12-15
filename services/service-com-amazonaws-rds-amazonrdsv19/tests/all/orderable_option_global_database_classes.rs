// SPDX-License-Identifier: CC0-1.0

//! The CLASS half of the global-database capability an orderable option reports.
//!
//! `OrderableDBInstanceOption$SupportsGlobalDatabases` answers whether a global database can be
//! used "with a specific combination of other DB engine attributes" — the DB instance class the
//! option names among them — while the engine-version report's member of the same name answers
//! it for the VERSION alone. The two are different questions, so an option is not simply the
//! version's answer repeated: a cluster member ordered in a BURSTABLE class, whose vCPUs are
//! shared, is not one a global database is built from, so an option of such a class reports the
//! capability unavailable even where the version publishes it.
//!
//! The rule is asserted over a table spanning what it generalises over: every cluster engine
//! this one front door serves (its own Aurora engines and the engines of the two sibling control
//! planes it answers for), both burstable generations, the memory-optimised generations and the
//! serverless capacity class, and — for the graph engine, whose own report the issue was filed
//! about — a release of a line that publishes the capability beside one of a line published
//! before it.
//!
//! The harness (`emulator`, `call`, `expect_ok`) is the [`crate::db_instances`] suite's and the
//! option reader is [`crate::orderable_db_instance_options`]'s, reused rather than copied.

use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{emulator, text};
use crate::orderable_db_instance_options::{all_options, OrderableOption};

/// The serverless CAPACITY class, which is no family-and-size class: it is not burstable, so a
/// member ordered with it joins a global database wherever its version publishes one.
const SERVERLESS_CLASS: &str = "db.serverless";

/// The two BURSTABLE classes a cluster member of any of these engines can be ordered in: the
/// `medium` size of each burstable generation, which is the only burstable size a cluster member
/// is offered in.
const BURSTABLE_CLASSES: [&str; 2] = ["db.t3.medium", "db.t4g.medium"];

/// The CLUSTER engines this front door answers for, each with a memory-optimised class every one
/// of its published versions is orderable in.
///
/// The classes differ per control plane because the class lists do: the graph engine publishes
/// the current Graviton line, the document engine publishes its own, and this door's own Aurora
/// engines publish the Aurora list. Each row names a class that engine really offers, so the
/// comparison below is between two classes of ONE engine rather than between engines.
const CLUSTER_ENGINES: &[(&str, &str)] = &[
    ("neptune", "db.r8g.48xlarge"),
    ("docdb", "db.r5.large"),
    ("aurora-mysql", "db.r6g.large"),
    ("aurora-postgresql", "db.r6g.large"),
];

/// Whether an option reports the global-database capability.
fn global_databases(option: &OrderableOption) -> bool {
    text(&option.xml, "SupportsGlobalDatabases") == "true"
}

/// Every option offered for `engine` in `class`.
async fn options_in_class(
    router: &MultiServiceRouter,
    engine: &str,
    class: &str,
) -> Vec<OrderableOption> {
    all_options(
        router,
        &format!("{engine} options in {class}"),
        &[
            ("Engine", engine.to_string()),
            ("DBInstanceClass", class.to_string()),
            ("MaxRecords", "1000".to_string()),
        ],
    )
    .await
}

#[tokio::test]
async fn a_burstable_class_is_offered_no_global_database_by_any_cluster_engine() {
    let router = emulator();

    for (engine, memory_optimised) in CLUSTER_ENGINES {
        // The contrast row: the same engine's memory-optimised class, which must report the
        // capability for at least one of its options — otherwise "false on a burstable class"
        // would be satisfied by an engine that never publishes a global database at all.
        let case = format!("{engine} {memory_optimised}");
        let offered = options_in_class(&router, engine, memory_optimised).await;
        assert!(
            !offered.is_empty(),
            "case {case:?}: this class is one the engine publishes, so it must be orderable"
        );
        assert!(
            offered.iter().any(global_databases),
            "case {case:?}: a memory-optimised cluster member joins a global database where \
             its version publishes one, got none of {} options reporting it",
            offered.len()
        );

        for class in BURSTABLE_CLASSES {
            let case = format!("{engine} {class}");
            let offered = options_in_class(&router, engine, class).await;
            assert!(
                !offered.is_empty(),
                "case {case:?}: a cluster member is orderable in the burstable medium class, \
                 so the report must carry its options"
            );
            for option in &offered {
                assert!(
                    !global_databases(option),
                    "case {case:?}: a burstable cluster member is not one a global database is \
                     built from, so its option reports the capability unavailable, got {}",
                    option.xml
                );
            }
        }

        // The serverless capacity class is not burstable, so it keeps the version's answer.
        let case = format!("{engine} {SERVERLESS_CLASS}");
        let serverless = options_in_class(&router, engine, SERVERLESS_CLASS).await;
        assert!(
            !serverless.is_empty(),
            "case {case:?}: every cluster engine of this door offers the serverless capacity \
             class"
        );
        assert!(
            serverless.iter().any(global_databases),
            "case {case:?}: the capacity class is no burstable class, so it joins a global \
             database where its version publishes one, got none of {} options reporting it",
            serverless.len()
        );
    }
}

#[tokio::test]
async fn an_option_of_the_graph_engine_reports_the_capability_of_its_version_and_its_class() {
    let router = emulator();

    /// One (version, class, expected) row of the graph engine's own report.
    struct Case {
        /// The case name.
        case: &'static str,
        /// The release the options are offered for.
        version: &'static str,
        /// The class they are offered in.
        class: &'static str,
        /// Whether every option of that combination reports the capability.
        expected: bool,
    }

    // The rows differ along BOTH halves of the rule: the release line (one that publishes a
    // global database and one published before the engine offered one) and the class
    // (memory-optimised, the capacity class, and both burstable generations). `1.3.2.1` and
    // `db.r8g.24xlarge` are a release and a class the issue cited nothing about.
    let rows: &[Case] = &[
        Case {
            case: "a memory-optimised class of a line that publishes the capability",
            version: "1.4.8.0",
            class: "db.r5.large",
            expected: true,
        },
        Case {
            case: "the current Graviton line of the same release",
            version: "1.4.8.0",
            class: "db.r8g.24xlarge",
            expected: true,
        },
        Case {
            case: "the capacity class of the same release",
            version: "1.4.8.0",
            class: SERVERLESS_CLASS,
            expected: true,
        },
        Case {
            case: "the burstable class of the same release",
            version: "1.4.8.0",
            class: "db.t3.medium",
            expected: false,
        },
        Case {
            case: "the Graviton burstable class of the same release",
            version: "1.4.8.0",
            class: "db.t4g.medium",
            expected: false,
        },
        Case {
            case: "a release of another line that publishes the capability",
            version: "1.3.2.1",
            class: "db.r6i.32xlarge",
            expected: true,
        },
        Case {
            case: "a memory-optimised class of a line published before the capability",
            version: "1.1.1.0",
            class: "db.r5.large",
            expected: false,
        },
        Case {
            case: "a burstable class of a line published before the capability",
            version: "1.1.1.0",
            class: "db.t3.medium",
            expected: false,
        },
    ];

    for row in rows {
        let offered = all_options(
            &router,
            row.case,
            &[
                ("Engine", "neptune".to_string()),
                ("EngineVersion", row.version.to_string()),
                ("DBInstanceClass", row.class.to_string()),
                ("MaxRecords", "1000".to_string()),
            ],
        )
        .await;
        assert!(
            !offered.is_empty(),
            "case {:?}: {} is a published release and {} a class this engine publishes, so the \
             combination must be orderable",
            row.case,
            row.version,
            row.class
        );
        for option in &offered {
            assert_eq!(
                global_databases(option),
                row.expected,
                "case {:?}: expected SupportsGlobalDatabases {}, got {}",
                row.case,
                row.expected,
                option.xml
            );
        }
    }
}
