// SPDX-License-Identifier: CC0-1.0

//! Which workgroups serve a query that names NO results location at all.
//!
//! The rule under test: a query needs somewhere for its results to go
//! (`ResultConfiguration$OutputLocation`: "If none of them is set, Athena issues an error
//! that no output location is provided"), and a workgroup that keeps its results in Athena's
//! OWN storage is the other way of satisfying that rule
//! (`ManagedQueryResultsConfiguration$Enabled`: "allows you to store query results in Athena
//! owned storage"). A workgroup whose selected engine serves its results out of that same
//! storage therefore needs no location either: a workgroup that selected Athena's DuckDB
//! engine delivers query results through Athena managed query results, so a submission to it
//! that names no location is ACCEPTED, runs, and reports the managed-results configuration it
//! ran under — while a workgroup on any other engine line is refused.
//!
//! The suite is a TABLE whose rows differ along the engine version the workgroup selected —
//! the DuckDB line in two spellings, the Auto option, Athena's SQL line, its PySpark line, and
//! a workgroup that selected nothing at all — so what decides the answer is seen to be the
//! engine selected and not the name, the statement or the request.
//!
//! Every call goes over this service's own wire through the same router the emulator boots.

use serde_json::{json, Value};
use service_com_amazonaws_athena_amazonathena::state::{
    MANAGED_QUERY_RESULTS_TTL_UNIT, MANAGED_QUERY_RESULTS_TTL_VALUE, QUERY_STATE_SUCCEEDED,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::{assert_refusal, call, router, settled};

/// The statement every row submits: one whose answer needs no stored data, so what a row
/// turns on is the workgroup it was submitted to.
const STATEMENT: &str = "SELECT CAST(7 AS INTEGER) AS whole";

/// The class a submission with nowhere to write its results is refused under.
const INVALID_INPUT: &str = "INVALID_INPUT";

/// The sentence that refusal states, word for word — the doubled space after "for"
/// included, which is how the service emits it.
const NO_OUTPUT_LOCATION: &str = concat!(
    "No output location provided. You did not provide an output location for  your query ",
    "results. Either specify an S3 bucket location or enable Athena managed query results ",
    "in your workgroup settings.",
);

/// One row: the engine version a workgroup selected, and whether a query that names no
/// results location runs in it.
struct Row {
    /// What the row is.
    case: &'static str,
    /// The workgroup it creates, which is also its name.
    work_group: &'static str,
    /// The `SelectedEngineVersion` it is created with, or `None` for a workgroup that
    /// selects nothing.
    selected: Option<&'static str>,
    /// Whether a submission naming no results location is served.
    served: bool,
}

/// The engine selections under test.
///
/// Source for the version names: this service's own catalog of selectable versions
/// (`ListEngineVersions`, `EngineVersion$SelectedEngineVersion`: "Possible values are
/// determined by the output of ListEngineVersions, including AUTO"), plus the DuckDB engine
/// a workgroup selects to run its queries on DuckDB.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the DuckDB engine",
            work_group: "duckdb-engine",
            selected: Some("DuckDB"),
            served: true,
        },
        Row {
            case: "the DuckDB engine, named in another case",
            work_group: "duckdb-lowercase",
            selected: Some("duckdb"),
            served: true,
        },
        Row {
            case: "the Auto option",
            work_group: "auto-engine",
            selected: Some("AUTO"),
            served: false,
        },
        Row {
            case: "Athena's own SQL line",
            work_group: "athena-sql-engine",
            selected: Some("Athena engine version 3"),
            served: false,
        },
        Row {
            case: "Athena's PySpark line",
            work_group: "pyspark-engine",
            selected: Some("PySpark engine version 3"),
            served: false,
        },
        Row {
            case: "a workgroup that selected nothing",
            work_group: "no-engine-selected",
            selected: None,
            served: false,
        },
    ]
}

/// Create the row's workgroup, with its engine selection and nothing else — no result
/// configuration, so nothing of the workgroup's names a location.
async fn create(router: &MultiServiceRouter, row: &Row) {
    let mut configuration = json!({ "PublishCloudWatchMetricsEnabled": false });
    if let Some(selected) = row.selected {
        configuration["EngineVersion"] = json!({ "SelectedEngineVersion": selected });
    }
    let (status, created) = call(
        router,
        "CreateWorkGroup",
        &json!({ "Name": row.work_group, "Configuration": configuration }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {:?}: the workgroup must be created, got {status} with {created:?}",
        row.case
    );
}

/// Submit [`STATEMENT`] to the row's workgroup with NO result configuration at all.
async fn submit(router: &MultiServiceRouter, row: &Row) -> (u16, Value) {
    call(
        router,
        "StartQueryExecution",
        &json!({ "QueryString": STATEMENT, "WorkGroup": row.work_group }),
    )
    .await
}

/// A query that names no results location runs in a workgroup whose engine serves its
/// results out of Athena's own storage, and is refused in every other workgroup.
#[tokio::test]
async fn a_locationless_query_runs_only_where_athena_holds_the_results() {
    let router = router();
    let rows = rows();
    for row in &rows {
        create(&router, row).await;
    }

    for row in &rows {
        let (status, body) = submit(&router, row).await;
        if !row.served {
            assert_refusal(row.case, status, &body, INVALID_INPUT, NO_OUTPUT_LOCATION);
            continue;
        }
        assert_eq!(
            status, 200,
            "case {:?}: a query whose results Athena holds must be accepted, got {status} \
             with {body:?}",
            row.case
        );
        let id = body["QueryExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!("case {:?}: expected an execution id, got {body:?}", row.case)
            })
            .to_string();

        // It really RAN: the execution settles SUCCEEDED and its results are readable,
        // though nothing ever named a bucket for them.
        let execution = settled(&router, &id).await;
        assert_eq!(
            execution["Status"]["State"].as_str(),
            Some(QUERY_STATE_SUCCEEDED),
            "case {:?}: the query must succeed, got {execution}",
            row.case
        );
        // The configuration it ran under is what the read reports: Athena-owned storage,
        // enabled, with the retention that storage keeps results for.
        let managed = execution["ManagedQueryResultsConfiguration"].clone();
        assert_eq!(
            managed["Enabled"].as_bool(),
            Some(true),
            "case {:?}: the execution must report Athena-owned storage, got {managed}",
            row.case
        );
        assert_eq!(
            managed["TimeToLive"],
            json!({
                "Unit": MANAGED_QUERY_RESULTS_TTL_UNIT,
                "Value": MANAGED_QUERY_RESULTS_TTL_VALUE,
            }),
            "case {:?}: expected the retention of Athena-owned storage, got {managed}",
            row.case
        );

        let (status, results) = call(
            &router,
            "GetQueryResults",
            &json!({ "QueryExecutionId": id, "MaxResults": 10 }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {:?}: the results must be readable, got {status} with {results:?}",
            row.case
        );
        let labels = results["ResultSet"]["Rows"][0]["Data"][0]["VarCharValue"]
            .as_str()
            .map(str::to_string);
        assert_eq!(
            labels.as_deref(),
            Some("whole"),
            "case {:?}: expected the projected column back, got {results}",
            row.case
        );
    }
}
