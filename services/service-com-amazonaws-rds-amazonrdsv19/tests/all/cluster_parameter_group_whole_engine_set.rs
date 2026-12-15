// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH parameters a DB cluster parameter group of an open-source
//! engine holds, read through `DescribeDBClusterParameters` and
//! `DescribeEngineDefaultClusterParameters`.
//!
//! The rule under test: a DB cluster parameter group of a family whose parameters are the
//! engine's own configuration settings reports that engine's WHOLE published parameter set —
//! the cluster-wide settings together with the per-instance settings the cluster supplies
//! its DB instances — which is the same membership a modify of the group is held to, so
//! every parameter a caller may set on the group is a parameter the group reports. A family
//! whose list the SERVICE defines and publishes closed (Amazon DocumentDB) reports that
//! closed list and nothing merged into it.
//!
//! Two consequences a client depends on follow, and are what each table row asserts:
//!
//! * the listing does not fit in the smallest page the model admits, so a walk at
//!   `MaxRecords=20` answers MORE than one page, each but the last carrying a `Marker`, and
//!   the pages cover each parameter of the group exactly once;
//! * the family exposes the TUNABLE parameters the engine has — modifiable, `ApplyType`
//!   `dynamic`, `DataType` `integer`, with a numeric `<lo>-<hi>` `AllowedValues` range — so a
//!   client enumerating them to build a configuration change finds more of them than one
//!   modify request may carry.
//!
//! The table spans what the rule generalises over: both engine vocabularies this front door
//! samples (MySQL-compatible and PostgreSQL-compatible), two release lines of each, both
//! control planes a family of them serves (an Aurora cluster and a Multi-AZ DB cluster), and
//! a service-defined closed vocabulary as the contrast row. Each row is asserted through the
//! GROUP's own listing and through the family's engine defaults, which publish one list.
//!
//! Every call goes over the wire through `crate::db_instances::emulator`, so every assertion
//! reads the XML the emulator itself answered with.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    APPLY_TYPE_DYNAMIC, MAX_PARAMETERS_PER_MODIFY,
};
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
    /// cluster-wide list carries.
    cluster_wide: &'static str,
    /// A setting that is settled per DB INSTANCE, whose value in the cluster parameter group
    /// is the default the cluster supplies its instances; `""` for a family whose vocabulary
    /// the service defines closed, which carries no such entry.
    per_instance: &'static str,
    /// Whether the family's whole set is larger than one page, so the walk owes a `Marker`.
    pages_more_than_once: bool,
    /// The fewest tunable integer parameters the family must expose (see the module docs);
    /// `0` for a row the rule does not bound.
    tunable_at_least: usize,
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
        // The recorded behaviour of this family: a client can pick more tunable integer
        // parameters than one modify request may carry.
        tunable_at_least: MAX_PARAMETERS_PER_MODIFY + 1,
    },
    Row {
        case: "an Aurora MySQL 5.7 family",
        family: "aurora-mysql5.7",
        cluster_wide: "aurora_binlog_read_buffer_size",
        per_instance: "autocommit",
        pages_more_than_once: true,
        tunable_at_least: MAX_PARAMETERS_PER_MODIFY + 1,
    },
    Row {
        case: "a MySQL family, whose Multi-AZ DB cluster carries one",
        family: "mysql8.0",
        cluster_wide: "aurora_enhanced_binlog",
        per_instance: "autocommit",
        pages_more_than_once: true,
        tunable_at_least: MAX_PARAMETERS_PER_MODIFY + 1,
    },
    Row {
        case: "an Aurora PostgreSQL family",
        family: "aurora-postgresql16",
        cluster_wide: "rds.logical_replication",
        per_instance: "log_statement",
        pages_more_than_once: true,
        tunable_at_least: 0,
    },
    Row {
        case: "a PostgreSQL family, whose Multi-AZ DB cluster carries one",
        family: "postgres17",
        cluster_wide: "rds.force_ssl",
        per_instance: "log_statement",
        pages_more_than_once: true,
        tunable_at_least: 0,
    },
    Row {
        case: "a service-defined closed vocabulary",
        family: "docdb5.0",
        cluster_wide: "tls",
        // Amazon DocumentDB publishes no DB (instance) parameter group at all, so its
        // cluster list is the whole of what such a group carries.
        per_instance: "",
        pages_more_than_once: false,
        tunable_at_least: 0,
    },
];

/// Every parameter `group` reports, walked page by page at `MaxRecords=20` through the one
/// walker this test target owns (`engine_default_parameters::walk_parameter_report`, which
/// asserts the paging invariants): the rows in report order and how many pages the walk took.
async fn walk_group(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
) -> (Vec<Reported>, usize) {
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

/// [`walk_group`] over the family's engine defaults.
async fn walk_defaults(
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

/// Whether `row` is one of the TUNABLE integer parameters the rule counts: modifiable,
/// applied without a reboot, integer, and bounded by a numeric `<lo>-<hi>` range whose high
/// end is above its low end.
fn is_a_tunable_integer(row: &Reported) -> bool {
    if row.is_modifiable.as_deref() != Some("true")
        || row.apply_type.as_deref() != Some(APPLY_TYPE_DYNAMIC)
        || row.data_type.as_deref() != Some("integer")
    {
        return false;
    }
    let Some(allowed) = row.allowed_values.as_deref() else {
        return false;
    };
    let Some((low, high)) = allowed.split_once('-') else {
        return false;
    };
    match (low.parse::<u64>(), high.parse::<u64>()) {
        (Ok(low), Ok(high)) => high > low,
        _ => false,
    }
}

#[tokio::test]
async fn a_cluster_parameter_group_reports_its_engines_whole_parameter_set() {
    let router = emulator();

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let group = create_group(
            &router,
            case,
            &format!("emu-whole-set-{index}"),
            row.family,
        )
        .await;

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

        // The cluster-wide settings and the per-instance defaults are both in the set.
        assert!(
            names.contains(&row.cluster_wide),
            "case {case:?}: expected the cluster-wide setting {} in the group's listing, got \
             {names:?}",
            row.cluster_wide
        );
        if !row.per_instance.is_empty() {
            assert!(
                names.contains(&row.per_instance),
                "case {case:?}: expected the per-instance default {} in the group's listing, \
                 got {names:?}",
                row.per_instance
            );
        }

        // The paging the set's SIZE owes.
        if row.pages_more_than_once {
            assert!(
                pages >= 2,
                "case {case:?}: the group answered {pages} page(s) of {PAGE}; the engine's \
                 whole set does not fit in one"
            );
        } else {
            assert_eq!(
                pages, 1,
                "case {case:?}: this family's closed list fits in one page, got {pages}"
            );
        }

        // The tunable integer parameters a client can pick a bulk change from.
        let tunable: Vec<&str> = listed
            .iter()
            .filter(|entry| is_a_tunable_integer(entry))
            .map(|entry| entry.name.as_str())
            .collect();
        assert!(
            tunable.len() >= row.tunable_at_least,
            "case {case:?}: expected at least {} tunable integer parameters, got {} ({:?})",
            row.tunable_at_least,
            tunable.len(),
            tunable
        );

        // One list per family, whichever door is asked: the engine defaults of the family
        // report the same parameters as a fresh group of it.
        let (defaults, default_pages) = walk_defaults(&router, case, row.family).await;
        let default_names: Vec<&str> = defaults.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(
            default_names, names,
            "case {case:?}: the family's engine defaults and a fresh group of it are one \
             list, got {default_names:?} against {names:?}"
        );
        assert_eq!(
            default_pages, pages,
            "case {case:?}: one list is paged the same way through either door, got \
             {default_pages} pages against {pages}"
        );
    }
}
