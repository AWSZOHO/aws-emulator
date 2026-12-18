// SPDX-License-Identifier: CC0-1.0

//! The CLUSTER parameter catalogue a DB cluster parameter group family publishes, as a group
//! of that family reports it through `DescribeDBClusterParameters`.
//!
//! The rule under test: a DB cluster parameter group inherits its family's WHOLE published
//! cluster-parameter list the moment it is created, so the report over a fresh group is a
//! window onto that list — longer than one page at the smallest page the model admits, each
//! row served exactly once across the walk, and wide enough that a caller enumerating the
//! parameters it may tune finds more of them than one `ModifyDBClusterParameterGroup` request
//! may carry ("A maximum of 20 parameters can be modified in a single request"), so the
//! per-request cap can be reached at all.
//!
//! The table spans every cluster family of the MySQL-compatible vocabulary this front door
//! serves — the Aurora MySQL families and the Amazon RDS for MySQL family that runs the same
//! server in a Multi-AZ DB cluster — rather than the one family a recorded walk used.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    family_carries_parameter, published_cluster_parameters, ClusterParameterSpec,
    APPLY_TYPE_DYNAMIC, MAX_PARAMETERS_PER_MODIFY,
};

use crate::cluster_parameter_groups::create_group;
use crate::db_instances::emulator;
use crate::engine_default_parameters::walk_parameter_report;

/// The smallest page `MaxRecords` admits ("Minimum 20, maximum 100"), which is the page a
/// caller walking a whole catalogue reads it in.
const SMALLEST_PAGE: usize = 20;

/// The families this suite walks: both Aurora MySQL lines, the Amazon RDS for MySQL family
/// that runs the same server inside a Multi-AZ DB cluster, and the two PostgreSQL-compatible
/// cluster families — so neither assertion can be keyed to one family, one engine vocabulary
/// or one control plane.
const FAMILIES: &[(&str, &str)] = &[
    ("an Aurora MySQL 8.0 family", "aurora-mysql8.0"),
    ("an Aurora MySQL 5.7 family", "aurora-mysql5.7"),
    (
        "an RDS for MySQL family in a Multi-AZ DB cluster",
        "mysql8.0",
    ),
    ("an Aurora PostgreSQL family", "aurora-postgresql16"),
    (
        "an RDS for PostgreSQL family in a Multi-AZ DB cluster",
        "postgres17",
    ),
];

/// Whether a published entry is one a caller can TUNE to a value inside a numeric range: a
/// modifiable integer whose change takes effect at once and whose published `AllowedValues`
/// is the hyphenated run between two bounds.
fn is_a_tunable_range(spec: &ClusterParameterSpec) -> bool {
    spec.is_modifiable
        && spec.apply_type == APPLY_TYPE_DYNAMIC
        && spec.data_type == "integer"
        && spec.publishes_a_range()
}

/// A fresh group of each family reports its family's whole published list, paged: more than
/// one page at the smallest page the model admits, and every published name exactly once.
#[tokio::test]
async fn a_fresh_group_pages_over_its_familys_whole_published_list() {
    for (case, family) in FAMILIES {
        let router = emulator();
        let group = create_group(
            &router,
            case,
            &format!("emu-cpg-walk-{}", family.replace('.', "-")),
            family,
        )
        .await;
        let (rows, pages) = walk_parameter_report(
            &router,
            case,
            "DescribeDBClusterParameters",
            "DBClusterParameterGroupName",
            &group,
            SMALLEST_PAGE,
        )
        .await;
        assert!(
            pages >= 2,
            "case {case:?}: a fresh group answered {pages} page(s) of {SMALLEST_PAGE}; a \
             family's published cluster list is longer than one such page"
        );
        let mut names: Vec<String> = rows.iter().map(|row| row.name.clone()).collect();
        let walked = names.len();
        names.sort();
        names.dedup();
        assert_eq!(
            names.len(),
            walked,
            "case {case:?}: the walk served {walked} rows but only {} distinct names, so a page \
             boundary repeated a parameter",
            names.len()
        );
        let published = published_cluster_parameters(family)
            .unwrap_or_else(|| panic!("case {case:?}: the family must publish a cluster catalog"));
        for spec in published
            .iter()
            .filter(|spec| family_carries_parameter(family, spec))
        {
            assert!(
                names.iter().any(|name| name == spec.name),
                "case {case:?}: the walk over the group never served the published parameter \
                 {:?}; it served {names:?}",
                spec.name
            );
        }
    }
}

/// Each family offers MORE parameters a caller can tune to a value inside a published range
/// than one modify request may carry, so the per-request cap is reachable.
#[test]
fn a_family_offers_more_tunable_ranges_than_one_request_may_carry() {
    for (case, family) in FAMILIES {
        let published = published_cluster_parameters(family)
            .unwrap_or_else(|| panic!("case {case:?}: the family must publish a cluster catalog"));
        let tunable: Vec<&str> = published
            .iter()
            .filter(|spec| family_carries_parameter(family, spec))
            .filter(|spec| is_a_tunable_range(spec))
            .map(|spec| spec.name)
            .collect();
        assert!(
            tunable.len() > MAX_PARAMETERS_PER_MODIFY,
            "case {case:?}: the family offers {} parameters tunable inside a published range, \
             which is not more than the {MAX_PARAMETERS_PER_MODIFY} one request may carry: \
             {tunable:?}",
            tunable.len()
        );
    }
}
