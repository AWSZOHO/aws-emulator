// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the column-reference constraint of a CUSTOM configured-table
//! analysis rule over the members of `AnalysisRuleCustom` that carry an
//! `AnalysisRuleColumnList`/`AnalysisRuleColumnName` beside the two
//! `analysis_rule_column_reference_refusals` already covers.
//!
//! The rule under test: `allowedColumns` are "the columns of the underlying table that can
//! be used by collaborations or analysis rules", so EVERY column name an analysis rule
//! policy carries — in every member of the policy whose target is an analysis-rule column
//! name, not only the ones a particular request happens to use — has to be one of them,
//! and a request that would leave the rule naming any other column is refused with HTTP
//! 400 `ValidationException` whose message lists the referenced-but-not-allowed columns,
//! bracketed and comma separated in the order the policy names them.
//!
//! For `AnalysisRuleCustom` those members are, in the order the model declares them:
//! `disallowedOutputColumns`, `differentialPrivacy.columns[].name`,
//! `aggregationThresholds[].identityColumns`,
//! `aggregationThresholds[].outputColumnThresholds[].outputColumnName`, and
//! `comparisonControls`' `allowedLiteralComparisonColumns` and
//! `allowedColumnComparisonColumns`. The tables below drive the last four, which no other
//! suite reaches, and vary which member strands a column, how many columns are stranded
//! (one, two, four), in which order the policy names them, and which operation reaches the
//! constraint (`CreateConfiguredTableAnalysisRule`, `UpdateConfiguredTableAnalysisRule`
//! and the `UpdateConfiguredTable` that stops exposing a column the stored policy names).
//! A row that strands nothing is the positive control and round-trips through
//! `GetConfiguredTableAnalysisRule`. Every request goes over the wire through the same
//! `MultiServiceRouter` the production router uses.

use serde_json::{json, Value};

// The refusal this suite asserts is the one `analysis_rule_column_reference_refusals`
// already pins, so its sentence, its stranded-column set, its assertion and its table
// fixture are reached there rather than restated here; only the policy builder for the
// members that suite does not reach is new.
use super::analysis_rule_column_reference_refusals::{
    assert_column_reference_refusal, stranded, table_over,
};
use super::cleanrooms_collaboration_lifecycle::{account_id, Emulator};
use super::cleanrooms_configured_table::COLUMN_NAMES;

/// The columns the tables below expose through `allowedColumns`. `ColumnName` matches
/// `^[a-z0-9_](([a-z0-9_ ]+-)*([a-z0-9_ ]+))?$`, so the addition is valid.
const ALLOWED: [&str; 3] = [COLUMN_NAMES[0], COLUMN_NAMES[1], "shipping_zone"];

/// Column names no table below exposes, so a policy that names one strands it.
const OUTSIDE: [&str; 4] = [COLUMN_NAMES[2], "promo_code", "loyalty_tier", "basket_size"];

/// `AggregationThresholdType`, whose only value is `COUNT_DISTINCT` (model shape
/// `AggregationThresholdType`).
const AGGREGATION_THRESHOLD_TYPE: &str = "COUNT_DISTINCT";

/// One `AllowedAggregateExpressionType` (model shape `AllowedAggregateExpressionType`:
/// ANY_EXPRESSION | COLUMNS_ONLY); the member is required, and which value it carries is
/// nothing the column constraint depends on.
const ALLOWED_AGGREGATE_EXPRESSION_TYPE: &str = "COLUMNS_ONLY";

/// `AggregationThreshold$minimumIdentityCount` has range 2..100000; the smallest value in
/// it is enough for these rows.
const MINIMUM_IDENTITY_COUNT: i64 = 2;

/// `OutputColumnThreshold$minimumIdentityCount` has range 0..100000, and 0 "exempts the
/// column from the threshold".
const OUTPUT_COLUMN_MINIMUM_IDENTITY_COUNT: i64 = 0;

/// What one row asks a CUSTOM policy to name.
#[derive(Debug)]
struct Case {
    /// How the row differs from the others, used in every assertion message.
    label: &'static str,
    /// `aggregationThresholds[0]`: the one `identityColumns` entry the model admits
    /// (length 1..1) and the `outputColumnThresholds[].outputColumnName` overrides, or
    /// `None` for a policy that carries no threshold at all.
    threshold: Option<(&'static str, &'static [&'static str])>,
    /// `comparisonControls`' two required lists — literal first, then column — or `None`
    /// for a policy that carries no comparison controls.
    comparison: Option<(&'static [&'static str], &'static [&'static str])>,
}

impl Case {
    /// The policy this case asks for, and the column names it references in the order the
    /// model declares the members that carry them.
    fn policy(&self) -> (Value, Vec<&'static str>) {
        let mut custom = json!({
            "allowedAnalyses": ["ANY_QUERY"],
            "allowedAnalysisProviders": [account_id()],
        });
        let mut referenced: Vec<&'static str> = Vec::new();

        if let Some((identity, overrides)) = self.threshold {
            referenced.push(identity);
            referenced.extend(overrides.iter().copied());
            let output_column_thresholds: Vec<Value> = overrides
                .iter()
                .map(|column| {
                    json!({
                        "outputColumnName": column,
                        "minimumIdentityCount": OUTPUT_COLUMN_MINIMUM_IDENTITY_COUNT,
                    })
                })
                .collect();
            custom["aggregationThresholds"] = json!([{
                "identityColumns": [identity],
                "minimumIdentityCount": MINIMUM_IDENTITY_COUNT,
                "type": AGGREGATION_THRESHOLD_TYPE,
                "outputColumnThresholds": output_column_thresholds,
                "allowedAggregateExpressionType": ALLOWED_AGGREGATE_EXPRESSION_TYPE,
            }]);
        }
        if let Some((literal, column)) = self.comparison {
            referenced.extend(literal.iter().copied());
            referenced.extend(column.iter().copied());
            custom["comparisonControls"] = json!({
                "allowedLiteralComparisonColumns": literal,
                "allowedColumnComparisonColumns": column,
            });
        }

        (json!({ "v1": { "custom": custom } }), referenced)
    }
}

/// The row that strands nothing: every column it names is one the table exposes. It is
/// both the positive control of the first table and the stored rule the other rows update.
const CONTROL: Case = Case {
    label: "only allowed columns (positive control)",
    threshold: Some((ALLOWED[0], &[ALLOWED[1]])),
    comparison: Some((&[ALLOWED[1]], &[ALLOWED[2]])),
};

/// The rows: one per way a CUSTOM policy can strand a column through a threshold or a
/// comparison control, plus [`CONTROL`].
const CASES: [Case; 8] = [
    Case {
        label: "the threshold's identity column alone",
        threshold: Some((OUTSIDE[0], &[])),
        comparison: None,
    },
    Case {
        label: "one output-column threshold override",
        threshold: Some((ALLOWED[0], &[OUTSIDE[1]])),
        comparison: None,
    },
    Case {
        label: "the identity column and two overrides",
        threshold: Some((OUTSIDE[0], &[OUTSIDE[1], OUTSIDE[2]])),
        comparison: None,
    },
    Case {
        label: "the literal comparison columns alone",
        threshold: None,
        comparison: Some((&[OUTSIDE[1]], &[ALLOWED[1]])),
    },
    Case {
        label: "the column comparison columns alone",
        threshold: None,
        comparison: Some((&[ALLOWED[1]], &[OUTSIDE[2]])),
    },
    Case {
        label: "both comparison lists",
        threshold: None,
        comparison: Some((&[OUTSIDE[3]], &[OUTSIDE[0]])),
    },
    Case {
        label: "a threshold and comparison controls together",
        threshold: Some((OUTSIDE[0], &[OUTSIDE[1]])),
        comparison: Some((&[OUTSIDE[2]], &[OUTSIDE[3]])),
    },
    CONTROL,
];

#[tokio::test]
async fn custom_analysis_rule_writes_check_threshold_and_comparison_column_references() {
    let emulator = Emulator::new();

    for (row, case) in CASES.iter().enumerate() {
        let (policy, referenced) = case.policy();
        let expected = stranded(&referenced, &ALLOWED);

        // CreateConfiguredTableAnalysisRule: the policy itself names the columns.
        let label = format!("create a CUSTOM rule naming {}", case.label);
        let table_id = table_over(&emulator, &format!("threshold-create-{row}"), &ALLOWED).await;
        let (status, response) = emulator
            .create_analysis_rule(&table_id, "CUSTOM", policy.clone())
            .await;

        if expected.is_empty() {
            assert_eq!(
                status, 200,
                "case {label:?}: a policy naming only allowed columns must be accepted, got {status} with {response}"
            );
            // ROUND TRIP: the persisted rule reports back every column-bearing member the
            // request carried.
            let (status, read) = emulator.get_analysis_rule(&table_id, "CUSTOM").await;
            assert_eq!(
                status, 200,
                "case {label:?}: expected GetConfiguredTableAnalysisRule 200, got {status} with {read}"
            );
            assert_eq!(
                read["analysisRule"]["policy"], policy,
                "case {label:?}: expected the stored policy {policy}, got {}",
                read["analysisRule"]["policy"]
            );
            continue;
        }

        assert!(
            !referenced.is_empty(),
            "case {label:?}: this row must reference at least one column"
        );
        assert_column_reference_refusal(&label, &table_id, "CUSTOM", &expected, status, &response);
        let (status, read) = emulator.get_analysis_rule(&table_id, "CUSTOM").await;
        assert_eq!(
            status, 404,
            "case {label:?}: the refused create must persist no rule, got {status} with {read}"
        );

        // UpdateConfiguredTableAnalysisRule: the same policy replacing one whose columns
        // the table does expose.
        let label = format!("update a CUSTOM rule to name {}", case.label);
        let table_id = table_over(&emulator, &format!("threshold-update-{row}"), &ALLOWED).await;
        let (status, created) = emulator
            .create_analysis_rule(&table_id, "CUSTOM", CONTROL.policy().0)
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected CreateConfiguredTableAnalysisRule 200, got {status} with {created}"
        );
        let stored_rule = created["analysisRule"].clone();

        let (status, response) = emulator
            .update_analysis_rule(&table_id, "CUSTOM", policy.clone())
            .await;
        assert_column_reference_refusal(&label, &table_id, "CUSTOM", &expected, status, &response);
        let (status, read) = emulator.get_analysis_rule(&table_id, "CUSTOM").await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected the stored rule to still read back, got {status} with {read}"
        );
        assert_eq!(
            read["analysisRule"], stored_rule,
            "case {label:?}: the refused update must leave the rule at {stored_rule}, got {}",
            read["analysisRule"]
        );
    }
}

#[tokio::test]
async fn narrowing_allowed_columns_checks_threshold_and_comparison_column_references() {
    let emulator = Emulator::new();

    // Every column the stored policy names, plus one it names nowhere so a narrowing can
    // drop the named ones without emptying the list.
    let wide: [&str; 4] = [ALLOWED[0], ALLOWED[1], ALLOWED[2], OUTSIDE[0]];
    // What the narrowing leaves allowed: without the threshold's identity column, without
    // the compared columns, without any named column, and (the positive controls) without
    // only the column the policy names nowhere, and unchanged.
    let narrowings: [(&str, &[&str]); 5] = [
        (
            "drops the identity column",
            &[ALLOWED[1], ALLOWED[2], OUTSIDE[0]],
        ),
        ("drops the compared columns", &[ALLOWED[0], OUTSIDE[0]]),
        ("drops every named column", &[OUTSIDE[0]]),
        (
            "drops the unnamed column",
            &[ALLOWED[0], ALLOWED[1], ALLOWED[2]],
        ),
        ("keeps every column", &[ALLOWED[0], ALLOWED[1], ALLOWED[2], OUTSIDE[0]]),
    ];

    let (policy, referenced) = CONTROL.policy();

    for (row, (narrowing, kept)) in narrowings.iter().enumerate() {
        let label = format!("CUSTOM rule, update that {narrowing}");
        let table_id = table_over(&emulator, &format!("threshold-narrow-{row}"), &wide).await;
        let (status, created) = emulator
            .create_analysis_rule(&table_id, "CUSTOM", policy.clone())
            .await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected CreateConfiguredTableAnalysisRule 200, got {status} with {created}"
        );

        let expected = stranded(&referenced, kept);
        let (status, response) = emulator
            .call(
                "PATCH",
                &format!("/configuredTables/{table_id}"),
                Some(json!({ "allowedColumns": kept.to_vec() })),
            )
            .await;

        if expected.is_empty() {
            assert_eq!(
                status, 200,
                "case {label:?}: a narrowing that strands no reference must be accepted, got {status} with {response}"
            );
            assert_eq!(
                response["configuredTable"]["allowedColumns"],
                json!(kept.to_vec()),
                "case {label:?}: expected allowedColumns {kept:?}, got {}",
                response["configuredTable"]["allowedColumns"]
            );
            continue;
        }

        assert_column_reference_refusal(&label, &table_id, "CUSTOM", &expected, status, &response);

        // The refused update persisted nothing: the table still exposes every column the
        // create gave it.
        let (status, read) = emulator.get_configured_table(&table_id).await;
        assert_eq!(
            status, 200,
            "case {label:?}: expected GetConfiguredTable 200, got {status} with {read}"
        );
        assert_eq!(
            read["configuredTable"]["allowedColumns"],
            json!(wide.to_vec()),
            "case {label:?}: the refused update must leave allowedColumns at {wide:?}, got {}",
            read["configuredTable"]["allowedColumns"]
        );
    }
}
