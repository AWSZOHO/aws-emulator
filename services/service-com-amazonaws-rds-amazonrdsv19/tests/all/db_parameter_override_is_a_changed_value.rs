// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH of a DB parameter group's settings the caller's half of the report
//! carries — the question a `DescribeDBParameters` read narrowed to `Source` `user` answers.
//!
//! RULE: `Parameter$Source` is "the source of the parameter value", so it reports WHERE the value
//! in force came from: a parameter a caller applied to the group is reported under the caller's
//! source, at the value applied, whether or not that value is the one the parameter's published
//! record carries — the value came from the caller either way, and only a reset takes the setting
//! away and returns the parameter to its published row. The ONE value that came from the published
//! record rather than from the caller is that record's own FORMULA handed back: an expression over
//! the instance class's hardware is evaluated by the SERVICE, so a group carrying the very formula
//! its family publishes leaves the published value in force. A parameter the group holds no setting
//! for reports under the source its published value comes from.
//!
//! What this suite pins, and the sibling suites do not: the CONTENT of the caller's half as a
//! whole after a group has been modified (the read a client makes to ask "what has this group had
//! applied to it?"), and the PARTITION of a filled group's whole report across the three sources.
//! `parameter_value_source_of_a_setting` pins one named row's source before and after a write,
//! `db_parameter_written_value_is_kept` that the value is kept byte for byte, and
//! `db_parameter_user_report_composition` the pages and the `Marker` of the caller's half.
//!
//! The tables span what the rule generalises over: NAMED rows over four engine vocabularies and
//! the forms a published value takes (a default published as a FORMULA over the DB instance
//! class's hardware, a word enumeration, a boolean switch, a numeric range, a value the managed
//! SERVICE supplies rather than the engine, and a record whose published value is the FAMILY's
//! own), then the same class DERIVED from two families' whole published catalogues, with every
//! value read from the catalogue the report itself serves rather than written out here.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    parameter_formula, published_db_parameter, published_spec_for_family, ClusterParameterSpec,
    PARAMETER_SOURCE_ENGINE_DEFAULT, PARAMETER_SOURCE_SYSTEM, PARAMETER_SOURCE_USER,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{emulator, expect_ok, REGION};
use crate::db_parameter_catalog_rows::{an_admitted_value, page, writable, write_all};
use crate::db_parameters::{create_group, modify_in};
use crate::engine_default_parameters::{published_source, Reported};

/// One named row: the case, the family and the parameter whose published value a caller writes.
type Row = (&'static str, &'static str, &'static str);

/// The named rows.
///
/// Source of every parameter: the published parameter list of its family — the catalogue
/// `DescribeEngineDefaultParameters` reports — out of which this suite reads each row's published
/// VALUE, so no row can pass on a value baked into the test.
const ROWS: [Row; 6] = [
    // The InnoDB buffer pool, whose published default is a FORMULA over the instance class's
    // hardware rather than a number.
    (
        "a default published as a formula over the instance class",
        "mysql8.0",
        "innodb_buffer_pool_size",
    ),
    // A word enumeration, on the same vocabulary.
    (
        "a word enumeration",
        "mysql8.0",
        "binlog_row_image",
    ),
    // A parameter whose published value the managed SERVICE supplies, so the half the setting
    // takes it out of is that source's rather than the engine's.
    (
        "a value the managed service supplies",
        "mysql8.0",
        "binlog_format",
    ),
    // A boolean switch of another engine's vocabulary.
    (
        "a boolean switch of another engine's vocabulary",
        "mariadb10.11",
        "slow_query_log",
    ),
    // A numeric run published as a range.
    (
        "an integer run published as a range",
        "mysql8.4",
        "innodb_flush_neighbors",
    ),
    // The one record whose published value MOVES with the engine version, so the value the row
    // writes is the family's own.
    (
        "a record whose published value is the family's own",
        "postgres16",
        "rds.force_ssl",
    ),
];

/// The families the derived table is read from: two engine vocabularies whose whole published
/// catalogues drive the partition.
const DERIVED_FAMILIES: [&str; 2] = ["mysql8.0", "mariadb10.11"];

/// How many parameters of a derived family's catalogue the partition is driven over: enough to
/// carry settings of both kinds either side of a page boundary, and small enough to keep the
/// walk to a handful of requests.
const DERIVED_SETTINGS: usize = 24;

/// Every row of `group`'s report under `source`, paged to the end.
///
/// The sibling suites read ONE row through the `parameter-name` filter or page the caller's half
/// at a named `MaxRecords`; what is wanted here is the whole of one source's half, so the walk is
/// over this report's own pages.
async fn half(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    source: Option<&str>,
) -> Vec<Reported> {
    let mut rows: Vec<Reported> = Vec::new();
    let mut marker: Option<String> = None;
    // A page carries a hundred rows by default and the longest published catalogue of this front
    // door is well inside sixteen of them; the loop is bounded so a marker that never clears
    // fails rather than hangs.
    for _ in 0..16 {
        let mut extra: Vec<(&str, String)> = Vec::new();
        if let Some(source) = source {
            extra.push(("Source", source.to_string()));
        }
        if let Some(marker) = &marker {
            extra.push(("Marker", marker.clone()));
        }
        let (page_rows, next) = page(router, case, group, &extra).await;
        rows.extend(page_rows);
        marker = next;
        if marker.is_none() {
            return rows;
        }
    }
    panic!("case {case:?}: the parameter report of {group} never finished paging");
}

/// The parameter names `rows` carries, sorted.
fn names(rows: &[Reported]) -> Vec<String> {
    let mut names: Vec<String> = rows.iter().map(|row| row.name.clone()).collect();
    names.sort_unstable();
    names
}

/// The row `rows` carries for `name`, if any.
fn row_for<'a>(rows: &'a [Reported], name: &str) -> Option<&'a Reported> {
    rows.iter().find(|row| row.name == name)
}

/// The record `family` publishes for `name`, resolved for that family — a record the engine moved
/// between versions reads as that family's own release carries it.
fn published(family: &str, name: &str) -> ClusterParameterSpec {
    let spec = published_db_parameter(family, name)
        .unwrap_or_else(|| panic!("{family} must publish a record for {name}"));
    published_spec_for_family(family, spec)
}

// ---------------------------------------------------------------------------
// Rule 1: a setting is the caller's value, whether or not it repeats the published one
// ---------------------------------------------------------------------------

/// For each named row: a group whose only setting writes the very value its family publishes
/// reports that parameter in the caller's half, at that value, and the published half carries it
/// no more — the value came from the caller. A second write, of a value the parameter admits that
/// differs from the published one, leaves the caller's half exactly that one row at the new value.
#[tokio::test]
async fn a_setting_is_the_callers_value_whether_or_not_it_repeats_the_published_one() {
    let router = emulator();

    for (index, (case, family, name)) in ROWS.into_iter().enumerate() {
        let case = format!("{case} ({family} {name})");
        let spec = published(family, name);
        let published_value = spec.default_value;
        assert!(
            !published_value.is_empty(),
            "case {case:?}: this row is about a parameter its family publishes a value for, got \
             {spec:?}"
        );
        let own_value = an_admitted_value(&spec);
        assert!(
            own_value != published_value,
            "case {case:?}: the second write must differ from the published value \
             {published_value:?}, got {own_value:?}"
        );
        let source = published_source(name);
        let group = create_group(&router, &case, &format!("emu-no-override-{index}"), family).await;

        // Writing the value the family already publishes. Whose the value in force then is: the
        // caller's for a published value the caller can state, and the published record's where
        // that value is the record's own FORMULA, which the service evaluates itself.
        let the_callers = !parameter_formula::is_formula(published_value);
        let source_in_force = if the_callers {
            PARAMETER_SOURCE_USER
        } else {
            source
        };
        expect_ok(
            &case,
            modify_in(&router, REGION, &group, &[(name, published_value, None)]).await,
        );
        let own = half(&router, &case, &group, Some(PARAMETER_SOURCE_USER)).await;
        assert_eq!(
            own.iter()
                .map(|row| (row.name.clone(), row.value.clone(), row.source.clone()))
                .collect::<Vec<(String, Option<String>, Option<String>)>>(),
            if the_callers {
                vec![(
                    name.to_string(),
                    Some(published_value.to_string()),
                    Some(PARAMETER_SOURCE_USER.to_string()),
                )]
            } else {
                Vec::new()
            },
            "case {case:?}: the caller's half is exactly the values the caller applied, at the \
             values applied"
        );
        let whole = half(&router, &case, &group, None).await;
        let carried = row_for(&whole, name);
        assert_eq!(
            carried.map(|row| (row.value.as_deref(), row.source.as_deref())),
            Some((Some(published_value), Some(source_in_force))),
            "case {case:?}: the whole report carries the value in force under the source it \
             comes from, got {carried:?}"
        );
        assert_eq!(
            whole.iter().filter(|row| row.name == name).count(),
            1,
            "case {case:?}: a parameter is reported once, under the one source its value comes \
             from, got {:?}",
            whole
                .iter()
                .filter(|row| row.name == name)
                .collect::<Vec<&Reported>>()
        );
        let published_half = half(&router, &case, &group, Some(source)).await;
        assert_eq!(
            row_for(&published_half, name).is_some(),
            !the_callers,
            "case {case:?}: the sources partition the group's parameters, so {source:?} carries \
             the parameter exactly while the published value is the one in force, got {:?}",
            names(&published_half)
        );

        // …and then a value of the caller's own, which is the caller's by the same rule.
        expect_ok(
            &case,
            modify_in(&router, REGION, &group, &[(name, &own_value, None)]).await,
        );
        let own = half(&router, &case, &group, Some(PARAMETER_SOURCE_USER)).await;
        assert_eq!(
            own.iter()
                .map(|row| (row.name.clone(), row.value.clone(), row.source.clone()))
                .collect::<Vec<(String, Option<String>, Option<String>)>>(),
            vec![(
                name.to_string(),
                Some(own_value.clone()),
                Some(PARAMETER_SOURCE_USER.to_string())
            )],
            "case {case:?}: the caller's half is exactly the parameter the group now sets"
        );
        let published_half = half(&router, &case, &group, Some(source)).await;
        assert!(
            row_for(&published_half, name).is_none(),
            "case {case:?}: the sources partition the group's parameters, so {source:?} carries \
             it no more"
        );
    }
}

// ---------------------------------------------------------------------------
// Rule 2: the sources partition a filled group's whole report
// ---------------------------------------------------------------------------

/// The same class DERIVED from two whole published catalogues: a group filled with settings of
/// both kinds reports the caller's half as exactly the settings it was written with — the ones
/// repeating a published value among them — the published halves as exactly the rest of its
/// family's list, and every parameter once, each at the value in force.
#[tokio::test]
async fn the_sources_partition_a_filled_groups_report() {
    let router = emulator();

    for (index, family) in DERIVED_FAMILIES.into_iter().enumerate() {
        let case = format!("the whole published catalogue of {family}");
        // Every other parameter is written with the value its family publishes and the rest with
        // a value of the caller's own, so the group carries settings of both kinds. A parameter
        // the catalogue publishes no value for cannot repeat one.
        let mut repeating: Vec<&str> = Vec::new();
        let mut differing: Vec<&str> = Vec::new();
        let mut unvalued = 0usize;
        let mut written: Vec<(String, String)> = Vec::new();
        for (position, (spec, own_value)) in
            writable(family).into_iter().take(DERIVED_SETTINGS).enumerate()
        {
            let published = published_spec_for_family(family, spec);
            // A parameter the catalogue publishes no value for cannot repeat one, and neither
            // can one whose published value is a FORMULA: handing that expression back leaves
            // the published value in force rather than stating a value of the caller's own.
            let repeat = position % 2 == 0
                && !published.default_value.is_empty()
                && !parameter_formula::is_formula(published.default_value);
            if published.default_value.is_empty() {
                unvalued += 1;
            }
            let value = if repeat {
                repeating.push(spec.name);
                published.default_value.to_string()
            } else {
                differing.push(spec.name);
                own_value
            };
            written.push((spec.name.to_string(), value));
        }
        assert!(
            !repeating.is_empty() && !differing.is_empty() && unvalued > 0,
            "case {case:?}: the derived table must span both kinds of setting and carry a \
             parameter the catalogue publishes no value for, got {} repeating, {} differing and \
             {unvalued} unvalued",
            repeating.len(),
            differing.len()
        );

        let group = create_group(&router, &case, &format!("emu-partition-{index}"), family).await;
        write_all(&router, &case, &group, &written).await;

        let own = half(&router, &case, &group, Some(PARAMETER_SOURCE_USER)).await;
        let mut expected: Vec<String> = written.iter().map(|(name, _)| name.clone()).collect();
        expected.sort_unstable();
        assert_eq!(
            names(&own),
            expected,
            "case {case:?}: the caller's half is exactly the settings the group was written with"
        );
        for (name, value) in &written {
            let row = row_for(&own, name);
            assert_eq!(
                row.and_then(|row| row.value.clone()),
                Some(value.clone()),
                "case {case:?}: {name} is reported at the value the caller wrote, got {row:?}"
            );
        }

        // The three halves PARTITION the whole report: every row of it is in exactly one of
        // them, and nothing is in two.
        let whole = half(&router, &case, &group, None).await;
        let engine = half(
            &router,
            &case,
            &group,
            Some(PARAMETER_SOURCE_ENGINE_DEFAULT),
        )
        .await;
        let system = half(&router, &case, &group, Some(PARAMETER_SOURCE_SYSTEM)).await;
        let mut halves: Vec<String> = own
            .iter()
            .chain(engine.iter())
            .chain(system.iter())
            .map(|row| row.name.clone())
            .collect();
        halves.sort_unstable();
        let mut once = halves.clone();
        once.dedup();
        assert_eq!(
            halves, once,
            "case {case:?}: no parameter is reported under two sources at once"
        );
        assert_eq!(
            halves,
            names(&whole),
            "case {case:?}: the three halves together are the whole report"
        );
        // And a setting that repeats a published value is in the CALLER's half, at that value.
        for name in &repeating {
            let row = row_for(&own, name);
            assert_eq!(
                row.and_then(|row| row.value.clone()),
                Some(published(family, name).default_value.to_string()),
                "case {case:?}: {name} repeats the published value, which is still a value the \
                 caller applied, so the caller's half carries it at that value, got {row:?}"
            );
        }
    }
}
