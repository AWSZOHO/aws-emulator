// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the RECORD a DB parameter group family publishes for a parameter whose
//! published record an engine release redefined.
//!
//! RULE: a DB parameter group family is one release line of one engine, and the record it
//! publishes for a parameter is the definition that line carries — so a parameter an engine
//! redefined at a release reports the new `DataType`, `AllowedValues`, `Description` and
//! published value from that line on and the earlier definition before it, in the family's
//! engine defaults and in every group of that family alike. That record is also
//! SELF-CONSISTENT: the value it publishes is one the domain it publishes beside that value
//! admits, so a caller that reads a family's record can write it back.
//!
//! The one record these catalogs carry a redefinition of is PostgreSQL's connection logging,
//! which the engine turned from an on/off switch into a selection of the aspects of connection
//! establishment to log at its 18 release line, and whose value from that line is the empty
//! selection — no value at all, which the record reports as no `ParameterValue` member.
//!
//! The table spans what the rule generalises over: the line that redefined the parameter and
//! three lines before it (two of RDS for PostgreSQL and one of another PostgreSQL-compatible
//! engine), each read both ways — the family's engine defaults and a group of that family.
//!
//! The sibling suite `refused_request_values_are_not_stored` owns the VALUE half of the same
//! rule for this parameter: which selections a list-typed parameter admits, how an element
//! outside the published set is refused, and that the earlier release line holds a value to the
//! switch it still publishes.

use service_com_amazonaws_rds_amazonrdsv19::state::{
    published_db_parameter, published_spec_for_family, ClusterParameterSpec, DATA_TYPE_BOOLEAN,
    DATA_TYPE_LIST, PARAMETER_SOURCE_USER,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::db_instances::{call, emulator, expect_ok, REGION};
use crate::db_parameters::{create_group, describe, modify_in};
use crate::engine_default_parameters::{reported, row_of, Reported};

/// The parameter whose published record a release redefined; see this module's header.
const PARAMETER: &str = "log_connections";

/// One record row: the case, the DB parameter group family, and the `DataType` that family's
/// release line publishes for [`PARAMETER`].
type RecordRow = (&'static str, &'static str, &'static str);

/// The families the record rule is asserted over: the line that redefined the parameter and
/// three lines that precede it.
const RECORD_ROWS: [RecordRow; 4] = [
    ("the release line that redefined the parameter", "postgres18", DATA_TYPE_LIST),
    ("the line immediately before it", "postgres17", DATA_TYPE_BOOLEAN),
    ("a line well before it", "postgres13", DATA_TYPE_BOOLEAN),
    (
        "a line of another PostgreSQL-compatible engine, before it",
        "aurora-postgresql16",
        DATA_TYPE_BOOLEAN,
    ),
];

/// The record `family` publishes for [`PARAMETER`], resolved for that family: the
/// expectation every read of it is held to.
fn published(case: &str, family: &str) -> ClusterParameterSpec {
    let spec = published_db_parameter(family, PARAMETER)
        .unwrap_or_else(|| panic!("case {case:?}: {family} must publish a record for {PARAMETER}"));
    published_spec_for_family(family, spec)
}

/// The row `DescribeEngineDefaultParameters` reports for [`PARAMETER`] in `family`.
async fn engine_default_row(router: &MultiServiceRouter, case: &str, family: &str) -> Reported {
    let body = expect_ok(
        case,
        call(
            router,
            "DescribeEngineDefaultParameters",
            &[
                ("DBParameterGroupFamily", family),
                ("Filters.Filter.1.Name", "parameter-name"),
                ("Filters.Filter.1.Values.Value.1", PARAMETER),
            ],
        )
        .await,
    );
    let rows = reported(&body);
    row_of(&rows, PARAMETER)
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: the engine defaults of {family} must carry {PARAMETER}, got \
                 {rows:?}"
            )
        })
        .clone()
}

/// The row `DescribeDBParameters` reports for [`PARAMETER`] in `group`, under `source` where
/// the request names one, or `None` where that half of the report carries it not at all.
async fn group_row(
    router: &MultiServiceRouter,
    case: &str,
    group: &str,
    source: Option<&str>,
) -> Option<Reported> {
    let mut extra: Vec<(&str, String)> = vec![
        ("Filters.Filter.1.Name", "parameter-name".to_string()),
        ("Filters.Filter.1.Values.Value.1", PARAMETER.to_string()),
    ];
    if let Some(source) = source {
        extra.push(("Source", source.to_string()));
    }
    let body = expect_ok(case, describe(router, group, &extra).await);
    row_of(&reported(&body), PARAMETER).cloned()
}

/// The three definition members of a reported row, which is what a redefinition moves beside
/// the published value.
fn definition(row: &Reported) -> (Option<String>, Option<String>, Option<String>) {
    (
        row.data_type.clone(),
        row.allowed_values.clone(),
        row.description.clone(),
    )
}

/// The record a family publishes for the redefined parameter is the definition its own
/// release line carries — in the family's engine defaults and in a group of that family alike,
/// since the group read repeats the engine default until a caller overrides the value — and
/// that record is self-consistent: the value it publishes is admitted by the domain published
/// beside it, and a caller may write it back.
#[tokio::test]
async fn the_record_a_family_publishes_is_the_one_its_release_line_carries() {
    let router = emulator();

    for (index, (case, family, data_type)) in RECORD_ROWS.into_iter().enumerate() {
        let case = format!("{case} ({family})");
        let spec = published(&case, family);
        assert_eq!(
            spec.data_type, data_type,
            "case {case:?}: this line publishes {data_type:?} for {PARAMETER}, got {:?}",
            spec.data_type
        );
        // The value the record publishes is one its own published domain admits.
        assert!(
            spec.default_value.is_empty() || spec.admits(spec.default_value),
            "case {case:?}: the published value {:?} must be admitted by the domain {:?} \
             published beside it",
            spec.default_value,
            spec.allowed_values
        );

        let expected = (
            Some(spec.data_type.to_string()),
            Some(spec.allowed_values.to_string()),
            Some(spec.description.to_string()),
        );
        // A record publishing no value reports no `ParameterValue` member at all.
        let expected_value =
            (!spec.default_value.is_empty()).then(|| spec.default_value.to_string());
        let engine_default = engine_default_row(&router, &case, family).await;
        assert_eq!(
            definition(&engine_default),
            expected,
            "case {case:?}: the engine defaults must publish this line's definition, got \
             {engine_default:?}"
        );
        assert_eq!(
            engine_default.value, expected_value,
            "case {case:?}: the engine defaults must publish this line's own value, got \
             {engine_default:?}"
        );

        let group = create_group(
            &router,
            &case,
            &format!("emu-redefined-record-{index}"),
            family,
        )
        .await;
        let reported = group_row(&router, &case, &group, None)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: a group of {family} must carry {PARAMETER}"));
        assert_eq!(
            (definition(&reported), reported.value.clone()),
            (expected, expected_value.clone()),
            "case {case:?}: a group of the family must report the same record as the engine \
             defaults, got {reported:?}"
        );

        // And the published value is one a caller may write back on a group of that family.
        if let Some(value) = &expected_value {
            let case = format!("{case}, writing the published value {value:?} back");
            expect_ok(
                &case,
                modify_in(&router, REGION, &group, &[(PARAMETER, value, None)]).await,
            );
            let own = group_row(&router, &case, &group, Some(PARAMETER_SOURCE_USER))
                .await
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the caller's half of the report must carry {PARAMETER}")
                });
            assert_eq!(
                own.value.clone(),
                Some(value.clone()),
                "case {case:?}: the published value must be stored as sent, got {own:?}"
            );
        }
    }
}
