// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ONE value a parameter group carries that is not a value of its own:
//! the FORMULA its family publishes for the parameter, handed back.
//!
//! RULE: a hardware-dependent parameter default is published as an EXPRESSION over the DB
//! instance class (`{DBInstanceClassMemory*3/4}`) which the SERVICE evaluates for the class the
//! engine runs on, so a group that carries, for such a parameter, the very formula its family
//! publishes has pinned nothing: the value in force is still the published one, the parameter
//! keeps the source and apply method of its published record, and a read narrowed to `Source`
//! `user` does not select it. Every OTHER value a caller writes is the caller's — another
//! expression of the same grammar, a number, and a literal that merely EQUALS a published
//! non-formula default — and is reported under `Source` `user` at the value written.
//!
//! The rows span what the rule generalises over: three parameters of three engine vocabularies
//! whose published default is a formula (the MySQL buffer pool and connection ceiling, the
//! PostgreSQL connection ceiling, each read out of the catalogue the report itself serves), a
//! parameter of each apply type (one dynamic, one static), a second formula of the same grammar
//! on one of them, a plain number inside the published range, and two published LITERALS written
//! back (a word enumeration and a switch of a second vocabulary), which stay the caller's.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    db_parameter_default_apply_method, parameter_formula, published_db_parameter,
    published_spec_for_family, APPLY_METHOD_PENDING_REBOOT, PARAMETER_SOURCE_USER,
};

use crate::db_instances::{emulator, expect_ok, REGION};
use crate::db_parameters::{create_group, describe, modify_in};
use crate::engine_default_parameters::{published_source, reported, Reported};

/// Which value a row writes on its parameter.
#[derive(Debug, Clone, Copy)]
enum Written {
    /// The value the parameter's own published record carries, read out of that record.
    Published,
    /// A value of the caller's own, written here.
    Own(&'static str),
}

/// One row: the case, the family, the parameter, the value written, and whether the group then
/// holds a value of its OWN for that parameter.
type Row = (&'static str, &'static str, &'static str, Written, bool);

/// The rows the rule is asserted over.
///
/// Source of every published value: the parameter's own record in the family's published list —
/// the catalogue `DescribeEngineDefaultParameters` reports — read by the test rather than
/// written out here, so no row can pass on a value baked into it. The values of the caller's own
/// are an expression of the "DB parameter formulas" grammar the Amazon RDS User Guide documents
/// and a number inside the parameter's published `AllowedValues` range.
const ROWS: [Row; 7] = [
    // A dynamic parameter whose published default is a formula: handing it back pins nothing.
    (
        "the published formula of the MySQL buffer pool",
        "mysql8.0",
        "innodb_buffer_pool_size",
        Written::Published,
        false,
    ),
    // A second parameter of the same family whose published default is a formula too, so the
    // rule is not about one entry.
    (
        "the published formula of the MySQL connection ceiling",
        "mysql8.0",
        "max_connections",
        Written::Published,
        false,
    ),
    // Another engine vocabulary, and a STATIC parameter, whose published default is a formula
    // with a ceiling function.
    (
        "the published formula of the PostgreSQL connection ceiling",
        "postgres16",
        "max_connections",
        Written::Published,
        false,
    ),
    // A formula of the same grammar that is NOT the published one: a value of the caller's own.
    (
        "another formula of the grammar on the same parameter",
        "mysql8.0",
        "innodb_buffer_pool_size",
        Written::Own("{DBInstanceClassMemory/2}"),
        true,
    ),
    // A number inside the published range of a parameter whose default is a formula.
    (
        "a number inside the published range",
        "mysql8.0",
        "innodb_buffer_pool_size",
        Written::Own("134217728"),
        true,
    ),
    // A published LITERAL written back: equal to the published value, and still the caller's,
    // because nothing about it is computed by the service.
    (
        "the published literal of a word enumeration",
        "mysql8.0",
        "binlog_row_image",
        Written::Published,
        true,
    ),
    // The same, on a switch of a second vocabulary.
    (
        "the published literal of a switch of another vocabulary",
        "mariadb10.11",
        "slow_query_log",
        Written::Published,
        true,
    ),
];

/// The row `group` reports for `name` under `source` (over the whole report where the request
/// names none), read through the `parameter-name` filter so the page carries that one row.
async fn row_for(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    group: &str,
    name: &str,
    source: Option<&str>,
) -> Option<Reported> {
    let mut extra: Vec<(&str, String)> = vec![
        ("Filters.Filter.1.Name", "parameter-name".to_string()),
        ("Filters.Filter.1.Values.Value.1", name.to_string()),
    ];
    if let Some(source) = source {
        extra.push(("Source", source.to_string()));
    }
    let body = expect_ok(case, describe(router, group, &extra).await);
    let rows = reported(&body);
    assert!(
        rows.len() <= 1,
        "case {case:?}: a parameter is reported once, under the one source its value comes from, \
         got {rows:?}"
    );
    rows.into_iter().next()
}

/// Rule: the published formula handed back is no value of the group's own, and every other value
/// a caller writes is.
#[tokio::test]
async fn a_group_carrying_its_familys_published_formula_holds_no_value_of_its_own() {
    let router = emulator();

    for (index, (case, family, name, written, the_callers)) in ROWS.into_iter().enumerate() {
        let case = format!("{case} ({family} {name})");
        let spec = published_db_parameter(family, name)
            .map(|spec| published_spec_for_family(family, spec))
            .unwrap_or_else(|| panic!("case {case:?}: this family must publish the parameter"));
        let published_value = spec.default_value;
        assert!(
            !published_value.is_empty(),
            "case {case:?}: this row is about a parameter its family publishes a value for, got \
             {spec:?}"
        );
        let value = match written {
            Written::Published => published_value.to_string(),
            Written::Own(value) => value.to_string(),
        };
        // The row says which side of the rule it is on; this states what makes it that side, so
        // a row cannot quietly change sides when a catalogue entry changes.
        assert_eq!(
            !(value == published_value && parameter_formula::is_formula(&value)),
            the_callers,
            "case {case:?}: a value is the caller's unless it IS the published formula, and \
             {value:?} against the published {published_value:?} says otherwise"
        );

        let group = create_group(
            &router,
            &case,
            &format!("emu-published-formula-{index}"),
            family,
        )
        .await;
        expect_ok(
            &case,
            modify_in(&router, REGION, &group, &[(name, &value, None)]).await,
        );

        // The caller's half carries the parameter exactly while the group holds a value of its
        // own for it, at the value written.
        let own_half = row_for(&router, &case, &group, name, Some(PARAMETER_SOURCE_USER)).await;
        assert_eq!(
            own_half
                .as_ref()
                .map(|row| (row.value.clone(), row.source.clone())),
            the_callers.then(|| (
                Some(value.clone()),
                Some(PARAMETER_SOURCE_USER.to_string())
            )),
            "case {case:?}: expected the caller's half to carry the parameter == {the_callers}, \
             got {own_half:?}"
        );

        // …and the published half carries it exactly while it does not.
        let source = published_source(name);
        let published_half = row_for(&router, &case, &group, name, Some(source)).await;
        assert_eq!(
            published_half.is_some(),
            !the_callers,
            "case {case:?}: expected {source:?} to carry the parameter == {}, got \
             {published_half:?}",
            !the_callers
        );

        // The whole report ("Default: All parameter types returned") carries the value in force
        // once, under the source it came from and at the apply method that source implies: the
        // method a change would take for a parameter nobody has changed, or the one the caller's
        // setting carries.
        let whole = row_for(&router, &case, &group, name, None).await;
        let expected_source = if the_callers {
            PARAMETER_SOURCE_USER
        } else {
            source
        };
        let expected_method = if the_callers {
            db_parameter_default_apply_method(family, name)
        } else {
            APPLY_METHOD_PENDING_REBOOT
        };
        assert_eq!(
            whole.as_ref().map(|row| (
                row.value.clone(),
                row.source.clone(),
                row.apply_method.clone()
            )),
            Some((
                Some(value.clone()),
                Some(expected_source.to_string()),
                Some(expected_method.to_string())
            )),
            "case {case:?}: the whole report carries the value in force under {expected_source:?} \
             at {expected_method:?}, got {whole:?}"
        );
    }
}
