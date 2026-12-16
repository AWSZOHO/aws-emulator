// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH parameter set a DB cluster parameter group holds, read through
//! `DescribeDBClusterParameters`, `DescribeEngineDefaultClusterParameters` and
//! `DescribeEngineDefaultParameters`.
//!
//! The rule under test: a parameter is published at the LEVEL whose group carries it, so a DB
//! cluster parameter group of a family reports that family's CLUSTER-level published list —
//! the settings that apply to the DB cluster as a whole — and not the engine's whole set. The
//! per-instance settings of the same engine are reported by the DB-parameter level of that
//! family and by neither of the cluster-level reports. A family whose list the SERVICE defines
//! and publishes closed (Amazon DocumentDB) reports that closed list.
//!
//! Three consequences a client depends on follow, and are what each table row asserts:
//!
//! * the GROUP's listing and the FAMILY's cluster engine defaults are one list, paged the same
//!   way through either door — a drift checker diffs a group against its family's defaults, so
//!   the two reports cannot answer different sets;
//! * the cluster-wide settings the family publishes are in that list, and the per-instance
//!   setting the same family publishes at the DB-parameter level is NOT — reading it from the
//!   cluster report would tell a client a parameter is settable on a DB cluster parameter group
//!   when it belongs to a DB parameter group;
//! * a list longer than the smallest page the model admits is walked with a `Marker`, and the
//!   pages cover each parameter of the group exactly once.
//!
//! The table spans what the rule generalises over: both engine vocabularies this front door
//! samples (MySQL-compatible and PostgreSQL-compatible), two release lines of one of them, both
//! control planes a family of them serves (an Aurora cluster and a Multi-AZ DB cluster), a list
//! that needs more than one page and lists that fit in one, and a service-defined closed
//! vocabulary as the contrast row.
//!
//! Every call goes over the wire through `crate::db_instances::emulator`, so every assertion
//! reads the XML the emulator itself answered with.

use smithy_server_runtime::MultiServiceRouter;

use crate::cluster_parameter_groups::create_group;
use crate::db_instances::emulator;
use crate::engine_default_parameters::{walk_parameter_report, Reported};

/// The smallest page `MaxRecords` admits: "Constraints: Minimum 20, maximum 100."
const PAGE: usize = 20;

/// One family under test.
struct Row {
    case: &'static str,
    family: &'static str,
    /// A setting the engine applies to the cluster as a WHOLE, which the family's
    /// cluster-level list carries.
    cluster_wide: &'static str,
    /// A setting that is settled per DB INSTANCE, which the family publishes at the
    /// DB-parameter level and a DB CLUSTER parameter group therefore does not carry; `""` for
    /// a family whose vocabulary the service defines closed, which publishes no DB parameter
    /// group at all.
    per_instance: &'static str,
    /// Whether the family's cluster-level list is larger than one page, so the walk owes a
    /// `Marker`.
    pages_more_than_once: bool,
}

/// The families the rule is asserted over.
///
/// Source: the engines' own published parameter lists, as this front door samples them —
/// the Aurora MySQL and Aurora PostgreSQL cluster-level lists, the MySQL and PostgreSQL
/// server settings a Multi-AZ DB cluster of those engines carries, and the closed Amazon
/// DocumentDB cluster list.
const ROWS: &[Row] = &[
    Row {
        case: "an Aurora MySQL 8.0 family",
        family: "aurora-mysql8.0",
        cluster_wide: "aurora_enhanced_binlog",
        per_instance: "autocommit",
        pages_more_than_once: true,
    },
    Row {
        case: "an Aurora MySQL 5.7 family",
        family: "aurora-mysql5.7",
        cluster_wide: "aurora_binlog_read_buffer_size",
        per_instance: "autocommit",
        pages_more_than_once: true,
    },
    Row {
        case: "a MySQL family, whose Multi-AZ DB cluster carries one",
        family: "mysql8.0",
        cluster_wide: "aurora_enhanced_binlog",
        per_instance: "autocommit",
        pages_more_than_once: true,
    },
    Row {
        case: "an Aurora PostgreSQL family",
        family: "aurora-postgresql16",
        cluster_wide: "rds.logical_replication",
        per_instance: "log_statement",
        pages_more_than_once: false,
    },
    Row {
        case: "a PostgreSQL family, whose Multi-AZ DB cluster carries one",
        family: "postgres17",
        cluster_wide: "rds.force_ssl",
        per_instance: "log_statement",
        pages_more_than_once: false,
    },
    Row {
        case: "a service-defined closed vocabulary",
        family: "docdb5.0",
        cluster_wide: "tls",
        // Amazon DocumentDB publishes no DB (instance) parameter group at all, so there is no
        // per-instance level of it to keep out of the cluster list.
        per_instance: "",
        pages_more_than_once: false,
    },
];

/// Every parameter `group` reports, walked page by page at `MaxRecords=20` through the one
/// walker this test target owns (`engine_default_parameters::walk_parameter_report`, which
/// asserts the paging invariants): the rows in report order and how many pages the walk took.
async fn walk_group(router: &MultiServiceRouter, case: &str, group: &str) -> (Vec<Reported>, usize) {
    walk_parameter_report(
        router,
        case,
        "DescribeDBClusterParameters",
        "DBClusterParameterGroupName",
        group,
        PAGE,
    )
    .await
}

/// [`walk_group`] over the family's CLUSTER-level engine defaults.
async fn walk_cluster_defaults(
    router: &MultiServiceRouter,
    case: &str,
    family: &str,
) -> (Vec<Reported>, usize) {
    walk_parameter_report(
        router,
        case,
        "DescribeEngineDefaultClusterParameters",
        "DBParameterGroupFamily",
        family,
        PAGE,
    )
    .await
}

/// [`walk_group`] over the family's PER-INSTANCE engine defaults — the level the cluster
/// reports must not carry.
async fn walk_instance_defaults(
    router: &MultiServiceRouter,
    case: &str,
    family: &str,
) -> Vec<Reported> {
    walk_parameter_report(
        router,
        case,
        "DescribeEngineDefaultParameters",
        "DBParameterGroupFamily",
        family,
        PAGE,
    )
    .await
    .0
}

#[tokio::test]
async fn a_cluster_parameter_group_reports_its_familys_cluster_level_set() {
    let router = emulator();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let group = create_group(&router, case, &format!("emu-whole-set-{index}"), row.family).await;

        let (listed, pages) = walk_group(&router, case, &group).await;
        let names: Vec<&str> = listed.iter().map(|entry| entry.name.as_str()).collect();
        assert!(
            !names.is_empty(),
            "case {case:?}: a fresh group reports its family's parameters, got none"
        );

        // Each parameter once, in ascending name order — the order the Marker walks.
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(
            names, sorted,
            "case {case:?}: the pages must cover each parameter once, in name order, got \
             {names:?}"
        );

        // The cluster-wide settings are in the set, and the per-instance level is not.
        assert!(
            names.contains(&row.cluster_wide),
            "case {case:?}: expected the cluster-wide setting {} in the group's listing, got \
             {names:?}",
            row.cluster_wide
        );
        if !row.per_instance.is_empty() {
            assert!(
                !names.contains(&row.per_instance),
                "case {case:?}: {} is settled per DB instance, so a DB cluster parameter \
                 group does not carry it, got {names:?}",
                row.per_instance
            );
            let instance_level = walk_instance_defaults(&router, case, row.family).await;
            assert!(
                instance_level
                    .iter()
                    .any(|entry| entry.name == row.per_instance),
                "case {case:?}: expected {} among the family's DB-parameter defaults, which \
                 is the level that publishes it",
                row.per_instance
            );
        }

        // The paging the set's SIZE owes.
        if row.pages_more_than_once {
            assert!(
                pages >= 2,
                "case {case:?}: the group answered {pages} page(s) of {PAGE}; this family's \
                 cluster-level list does not fit in one"
            );
        } else {
            assert_eq!(
                pages, 1,
                "case {case:?}: this family's cluster-level list fits in one page, got {pages}"
            );
        }

        // One list per family, whichever door is asked: the cluster engine defaults of the
        // family report the same parameters as a fresh group of it.
        let (defaults, default_pages) = walk_cluster_defaults(&router, case, row.family).await;
        let default_names: Vec<&str> = defaults.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(
            default_names, names,
            "case {case:?}: the family's cluster engine defaults and a fresh group of it are \
             one list, got {default_names:?} against {names:?}"
        );
        assert_eq!(
            default_pages, pages,
            "case {case:?}: one list is paged the same way through either door, got \
             {default_pages} pages against {pages}"
        );
    }
}
