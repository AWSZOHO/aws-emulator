// SPDX-License-Identifier: CC0-1.0

//! `ListNetworkMigrationAnalysisResults`, end to end over HTTP.
//!
//! The rule under test: the results of an execution's analyses are the analysis runs
//! recorded for that ONE execution of ONE network migration definition of the caller's
//! account — one result per run, reported in the order the runs were started, each naming
//! the run, the execution and the definition it belongs to and the one analyzer the model
//! declares, with a status read from the run's own stored instants (running, then
//! succeeded once the clock owes its completion) and findings only once it has finished.
//! The listing is a READ: it records nothing, so two reads at one instant answer the same
//! page. It resolves the definition and then the execution, refusing an id the account
//! holds no record of — a removed definition included — with 404
//! `ResourceNotFoundException`, and a `nextToken` it never issued with 400
//! `ValidationException`.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same
//! restJson1 deserialize → handle → serialize path a client drives. The store is reached
//! directly only to seed a precondition no sequence of calls can reach (another account's
//! records, a run whose work the clock has already finished), the way the other
//! network-migration suites do.
//!
//! The harness (`Mgn`, `error_code`, the region and account constants) is the one
//! `application_lifecycle.rs` defines; the definition/execution helpers are the ones
//! `network_migration_mapping_start.rs` defines, since this reader reads what that
//! pipeline recorded.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_mgn_applicationmigrationservice::ops::types::{
    TargetNetwork, TargetS3Configuration,
};
use service_com_amazonaws_mgn_applicationmigrationservice::state::{
    NetworkMigrationDefinition, NetworkMigrationDefinitionConfiguration, NetworkMigrationExecution,
    NETWORK_MIGRATION_ANALYSIS_NO_FINDINGS,
};

use crate::application_lifecycle::{error_code, Mgn, OTHER_ACCOUNT, REGION};
use crate::network_migration_mapping_start::{
    create_definition, execution_id_of, is_uuid_shaped, job_id_of, staged_execution, uuid_shaped,
};

/// The modelled `http.uri` of `ListNetworkMigrationAnalysisResults`
/// (`smithy_query(query="operation",operation="ListNetworkMigrationAnalysisResults")`),
/// without the leading slash the harness adds.
const LIST_RESULTS: &str = "network-migration/ListNetworkMigrationAnalysisResults";

/// Likewise for `StartNetworkMigrationAnalysis`, the call that records a run.
const START_ANALYSIS: &str = "network-migration/StartNetworkMigrationAnalysis";

/// Likewise for `DeleteNetworkMigrationDefinition`, which is how a definition stops
/// existing.
const DELETE_DEFINITION: &str = "network-migration/DeleteNetworkMigrationDefinition";

/// The `AnalyzerType` every result names. Source:
/// `smithy_query(query="shape",shape="AnalyzerType")` → `values`, which declares exactly
/// this one.
const ANALYZER_TYPE: &str = "REACHABILITY_ANALYZER";

/// The `NetworkMigrationAnalysisResultStatus` of a result whose run is still analysing.
/// Source: `smithy_query(query="shape",shape="NetworkMigrationAnalysisResultStatus")` →
/// `values` (`PENDING`, `STARTED`, `SUCCEEDED`, `FAILED`).
const RESULT_STATUS_STARTED: &str = "STARTED";

/// Likewise for a result whose run the clock has carried to its due instant.
const RESULT_STATUS_SUCCEEDED: &str = "SUCCEEDED";

/// The `ExecutionStatus`/`ExecutionStage` a seeded execution carries. Source:
/// `smithy_query(query="shape",shape="ExecutionStatus")` and `shape="ExecutionStage"` →
/// `values`.
const EXECUTION_STATUS_PENDING: &str = "PENDING";
const EXECUTION_STAGE_MAPPING: &str = "MAPPING";

/// `StartNetworkMigrationAnalysis` for `definition_id`/`execution_id`; the operation
/// models exactly these two members, both required. Answers the `jobID` it recorded.
async fn start_analysis(mgn: &Mgn, case: &str, definition_id: &str, execution_id: &str) -> String {
    let (status, body) = mgn
        .call(
            START_ANALYSIS,
            &json!({
                "networkMigrationDefinitionID": definition_id,
                "networkMigrationExecutionID": execution_id,
            }),
        )
        .await;
    assert_eq!(
        status, 202,
        "case {case:?}: StartNetworkMigrationAnalysis expected 202, got {status} with {body:?}"
    );
    job_id_of(case, &body)
}

/// Move the clock past the instant an analysis run's work is due to have finished, so the
/// execution has nothing in flight and the run has produced its result. Rewinding the
/// stored instant is the only way there: no call can reach it, and waiting for it would
/// make the test's outcome depend on how fast the host runs.
fn finish_analysis_run(mgn: &Mgn, job_id: &str) {
    let store = mgn.store();
    let mut guard = store.lock();
    let job = guard
        .network_migration_analysis_jobs
        .get_mut(job_id)
        .expect("the started analysis job is in the store");
    job.completes_at = SystemTime::now() - Duration::from_secs(1);
}

/// `ListNetworkMigrationAnalysisResults` with `request`, answering the status and body.
async fn list_results(mgn: &Mgn, request: &Value) -> (u16, Value) {
    mgn.call(LIST_RESULTS, request).await
}

/// The `items` of a listing that must have succeeded.
async fn results(mgn: &Mgn, case: &str, request: &Value) -> Vec<Value> {
    let (status, body) = list_results(mgn, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationAnalysisResults expected 200, got {status} with \
         {body:?}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items array in {body:?}"))
        .clone()
}

/// A request naming just the definition and the execution, the two required members.
fn request_for(definition_id: &str, execution_id: &str) -> Value {
    json!({
        "networkMigrationDefinitionID": definition_id,
        "networkMigrationExecutionID": execution_id,
    })
}

/// A definition with one execution, and `runs` analysis runs recorded against it: every
/// run but the last is carried to its due instant, because an execution runs one job at a
/// time. Answers the definition, the execution and the `jobID`s in the order they started.
async fn prepare(mgn: &Mgn, case: &str, name: &str, runs: usize) -> (String, String, Vec<String>) {
    let definition_id = create_definition(mgn, case, name).await;
    let execution_id = execution_id_of(case, &staged_execution(mgn, case, &definition_id).await);
    let mut jobs = Vec::new();
    for index in 0..runs {
        let job_id = start_analysis(mgn, case, &definition_id, &execution_id).await;
        if index + 1 < runs {
            finish_analysis_run(mgn, &job_id);
        }
        jobs.push(job_id);
    }
    (definition_id, execution_id, jobs)
}

/// Assert one reported result is the run `job_id` of `definition_id`/`execution_id`,
/// whose work has finished when `finished`.
fn assert_result(
    case: &str,
    result: &Value,
    job_id: &str,
    definition_id: &str,
    execution_id: &str,
    finished: bool,
) {
    assert_eq!(
        result["jobID"].as_str(),
        Some(job_id),
        "case {case:?}: the result must name the run that produced it, got {result:?}"
    );
    assert_eq!(
        result["networkMigrationExecutionID"].as_str(),
        Some(execution_id),
        "case {case:?}: the result must name the execution it belongs to, got {result:?}"
    );
    assert_eq!(
        result["networkMigrationDefinitionID"].as_str(),
        Some(definition_id),
        "case {case:?}: the result must name the definition it belongs to, got {result:?}"
    );
    assert_eq!(
        result["analyzerType"].as_str(),
        Some(ANALYZER_TYPE),
        "case {case:?}: the result must name the analyzer the run analysed with, got {result:?}"
    );
    let expected_status = if finished {
        RESULT_STATUS_SUCCEEDED
    } else {
        RESULT_STATUS_STARTED
    };
    assert_eq!(
        result["status"].as_str(),
        Some(expected_status),
        "case {case:?}: a {} run's result must be {expected_status:?}, got {result:?}",
        if finished { "finished" } else { "running" }
    );
    let findings = result["analysisResult"].as_str();
    if finished {
        assert_eq!(
            findings,
            Some(NETWORK_MIGRATION_ANALYSIS_NO_FINDINGS),
            "case {case:?}: a finished run reports the findings it raised, got {result:?}"
        );
    } else {
        assert_eq!(
            findings, None,
            "case {case:?}: a run still analysing has reported no findings, got {result:?}"
        );
    }
    // No VPC and no subnet of either environment is a record this service keeps, so a
    // result names neither rather than an id that resolves to nothing.
    for member in ["source", "target"] {
        assert!(
            result[member].is_null(),
            "case {case:?}: {member} names no resource this service holds, got {result:?}"
        );
    }
}

/// Every analysis run of an execution carries exactly one result, reported in the order
/// the runs started, and whether a run has finished is what decides its result's status —
/// read from the run's stored instants, so the listing records nothing.
#[tokio::test]
async fn each_analysis_run_of_an_execution_carries_one_result() {
    // Neither operation models an `accountID` member or an `UninitializedAccountException`,
    // so no `InitializeService` runs here.
    let mgn = Mgn::new();

    // The class the rule spans: how many runs the execution has recorded, of which the
    // recorded "one started run" is a single row.
    for (case, runs) in [
        ("no analysis run started", 0usize),
        ("one started run", 1),
        ("a finished run and a running one", 2),
        ("several finished runs and a running one", 4),
    ] {
        let (definition_id, execution_id, jobs) =
            prepare(&mgn, case, &format!("analysis-results-{runs}"), runs).await;

        let request = request_for(&definition_id, &execution_id);
        let items = results(&mgn, case, &request).await;
        assert_eq!(
            items.len(),
            jobs.len(),
            "case {case:?}: one result per recorded run, got {items:?}"
        );
        for (index, (result, job_id)) in items.iter().zip(jobs.iter()).enumerate() {
            assert!(
                is_uuid_shaped(job_id),
                "case {case:?}: jobID must match ^[0-9a-f]{{8}}-[0-9a-f]{{4}}-[0-9a-f]{{4}}-[0-9a-f]{{4}}-[0-9a-f]{{12}}$, got {job_id:?}"
            );
            assert_result(
                case,
                result,
                job_id,
                &definition_id,
                &execution_id,
                index + 1 < jobs.len(),
            );
        }
        assert_eq!(
            items.len(),
            jobs.len(),
            "case {case:?}: the page must report every recorded run, got {items:?}"
        );

        // A READ: the listing moved no run on and recorded nothing, so the same request
        // answers the same page and the store holds the same runs.
        let recorded = mgn.store().lock().network_migration_analysis_jobs.len();
        let again = results(&mgn, case, &request).await;
        assert_eq!(
            again, items,
            "case {case:?}: a second read must answer the same page, got {again:?}"
        );
        assert_eq!(
            mgn.store().lock().network_migration_analysis_jobs.len(),
            recorded,
            "case {case:?}: a read must record no run"
        );

        // The clock finishing the last run is what moves its result on, and the listing
        // reports that without anything having to run.
        if let Some(last) = jobs.last() {
            finish_analysis_run(&mgn, last);
            let finished = results(&mgn, case, &request).await;
            assert_result(
                case,
                &finished[jobs.len() - 1],
                last,
                &definition_id,
                &execution_id,
                true,
            );
        }
    }
}

/// The results are an execution's and the execution is a definition's, so a listing
/// naming an id the account holds no record of — one never minted, another account's, or
/// one a delete removed — is refused with 404 and reports no page.
#[tokio::test]
async fn a_listing_naming_no_recorded_definition_or_execution_is_refused() {
    let mgn = Mgn::new();
    let case = "a recorded definition";
    let (definition_id, execution_id, jobs) =
        prepare(&mgn, case, "analysis-results-refusals", 1).await;

    // Another account's definition, seeded because nothing this account can call creates
    // one, so "unknown to this account" is tested on a record that does exist elsewhere.
    let foreign = "nmd-ffffffffffffffbbb";
    let foreign_execution = uuid_shaped(0xf0f0);
    {
        let store = mgn.store();
        let mut guard = store.lock();
        let stored = guard.insert_network_migration_definition(NetworkMigrationDefinition {
            network_migration_definition_id: foreign.to_string(),
            arn: format!("arn:aws:mgn:{REGION}:{OTHER_ACCOUNT}:network-migration-definition/{foreign}"),
            account_id: OTHER_ACCOUNT.to_string(),
            created_at: SystemTime::now(),
            updated_at: SystemTime::now(),
            configuration: NetworkMigrationDefinitionConfiguration {
                name: "another-accounts-plan".to_string(),
                target_s3_configuration: TargetS3Configuration {
                    s3_bucket: "migration-artifacts".to_string(),
                    s3_bucket_owner: OTHER_ACCOUNT.to_string(),
                },
                target_network: TargetNetwork {
                    topology: "ISOLATED_VPC".to_string(),
                    ..TargetNetwork::default()
                },
                ..NetworkMigrationDefinitionConfiguration::default()
            },
        });
        assert!(stored, "seeding the other account's definition must store it");
        let staged = guard.insert_network_migration_execution(NetworkMigrationExecution {
            network_migration_execution_id: foreign_execution.clone(),
            network_migration_definition_id: foreign.to_string(),
            account_id: OTHER_ACCOUNT.to_string(),
            status: Some(EXECUTION_STATUS_PENDING.to_string()),
            stage: Some(EXECUTION_STAGE_MAPPING.to_string()),
            created_at: Some(SystemTime::now()),
            updated_at: Some(SystemTime::now()),
            ..NetworkMigrationExecution::default()
        });
        assert!(staged, "seeding the other account's execution must store it");
    }

    // (case, the definition the request names, the execution it names, the id the refusal
    // must report)
    let unknown_definition = "nmd-zzzzzzzzzzzzzzzzz";
    let unknown_execution = uuid_shaped(0x1234);
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "a definition id nothing minted",
            unknown_definition,
            execution_id.as_str(),
            unknown_definition,
        ),
        (
            "another account's definition",
            foreign,
            foreign_execution.as_str(),
            foreign,
        ),
        (
            "an execution id nothing minted",
            definition_id.as_str(),
            unknown_execution.as_str(),
            unknown_execution.as_str(),
        ),
        (
            "another definition's execution",
            definition_id.as_str(),
            foreign_execution.as_str(),
            foreign_execution.as_str(),
        ),
    ];
    for (case, definition, execution, reported) in rows {
        let (status, body) = list_results(&mgn, &request_for(definition, execution)).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected ResourceNotFoundException, got {body:?}"
        );
        assert_eq!(
            body["resourceId"].as_str(),
            Some(reported),
            "case {case:?}: the refusal must name the id asked for, got {body:?}"
        );
        assert!(
            body["items"].is_null(),
            "case {case:?}: a refusal reports no page, got {body:?}"
        );
    }

    // The results live as long as the definition does: once it is removed, the id names
    // nothing and the same listing is the not-found refusal. The removal waits for the
    // run in flight, which a definition's delete conflicts with.
    for job_id in &jobs {
        finish_analysis_run(&mgn, job_id);
    }
    let (status, _, removed) = mgn
        .call_reporting_error_type(
            DELETE_DEFINITION,
            &json!({"networkMigrationDefinitionID": definition_id}),
        )
        .await;
    assert_eq!(
        status, 204,
        "DeleteNetworkMigrationDefinition expected 204, got {status} with {removed:?}"
    );
    let (status, body) = list_results(&mgn, &request_for(&definition_id, &execution_id)).await;
    assert_eq!(
        status, 404,
        "a listing under a removed definition expected 404, got {status} with {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ResourceNotFoundException",
        "a listing under a removed definition expected ResourceNotFoundException, got {body:?}"
    );
    assert_eq!(
        body["resourceId"].as_str(),
        Some(definition_id.as_str()),
        "the refusal must name the definition asked for, got {body:?}"
    );
}

/// `maxResults` cuts the results into pages a `nextToken` resumes, every run reported
/// exactly once and in the same order; a token this operation never issued is refused.
#[tokio::test]
async fn the_results_are_paginated_by_max_results_and_resumed_by_the_token() {
    let mgn = Mgn::new();
    let case = "four recorded runs";
    let (definition_id, execution_id, jobs) =
        prepare(&mgn, case, "analysis-results-pages", 4).await;

    // The class the rule spans: page sizes under, at and over the number of results, and
    // one past the bound the answered list itself carries
    // (`NetworkMigrationAnalysisResultsList`, length 0..100).
    for size in [1usize, 2, 3, 4, 7, 100, 1000] {
        let case = &format!("maxResults {size}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut request = request_for(&definition_id, &execution_id);
            request["maxResults"] = json!(size);
            if let Some(token) = token.as_deref() {
                request["nextToken"] = json!(token);
            }
            let (status, body) = list_results(&mgn, &request).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} with {body:?}"
            );
            let items = body["items"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: no items array in {body:?}"))
                .clone();
            assert!(
                items.len() <= size.min(jobs.len()),
                "case {case:?}: a page carries at most the size asked for, got {} items",
                items.len()
            );
            for item in &items {
                seen.push(
                    item["jobID"]
                        .as_str()
                        .unwrap_or_else(|| panic!("case {case:?}: no jobID in {item:?}"))
                        .to_string(),
                );
            }
            token = body["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
            assert!(
                seen.len() <= jobs.len(),
                "case {case:?}: a token may only be issued while results remain, got {seen:?}"
            );
        }
        assert_eq!(
            seen, jobs,
            "case {case:?}: following the tokens must report every run exactly once, in order"
        );
    }

    // A token this operation never issued names no place in the selection, so it is the
    // modelled 400 rather than some other page.
    for (case, token) in [
        ("a string that is no cursor", "not-a-token"),
        (
            "a cursor of another listing",
            "mgn-network-migration-mappings-00000000-0000-4000-8000-000000000000",
        ),
        (
            "a cursor naming a run this selection does not hold",
            "mgn-network-migration-analysis-results-00000000-0000-4000-8000-000000000000",
        ),
    ] {
        let mut request = request_for(&definition_id, &execution_id);
        request["nextToken"] = json!(token);
        let (status, body) = list_results(&mgn, &request).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected ValidationException, got {body:?}"
        );
    }
}

/// A `vpcIDs` filter selects the results whose analysed source or target lies in one of
/// the VPCs it names; a result that names no VPC is outside every such filter, while an
/// absent or empty filter narrows nothing.
#[tokio::test]
async fn a_vpc_filter_selects_the_results_analysed_in_those_vpcs() {
    let mgn = Mgn::new();
    let case = "two recorded runs";
    let (definition_id, execution_id, jobs) =
        prepare(&mgn, case, "analysis-results-filter", 2).await;

    // (case, the `filters` member, how many results it selects). The VPC ids are in the
    // modelled `VpcID` form (`smithy_query(query="shape",shape="VpcID")` → pattern
    // `^vpc-([0-9a-f]){8}(([0-9a-f]){9})?$`), in both its 8- and 17-character widths.
    let rows: Vec<(&str, Value, usize)> = vec![
        ("no filters at all", Value::Null, jobs.len()),
        ("an empty vpcIDs list", json!({"vpcIDs": []}), jobs.len()),
        (
            "one VPC the results do not name",
            json!({"vpcIDs": ["vpc-0a1b2c3d"]}),
            0,
        ),
        (
            "several VPCs the results do not name",
            json!({"vpcIDs": ["vpc-0a1b2c3d4e5f60718", "vpc-deadbeef"]}),
            0,
        ),
    ];
    for (case, filters, expected) in rows {
        let mut request = request_for(&definition_id, &execution_id);
        if !filters.is_null() {
            request["filters"] = filters;
        }
        let items = results(&mgn, case, &request).await;
        assert_eq!(
            items.len(),
            expected,
            "case {case:?}: expected {expected} selected results, got {items:?}"
        );
    }
}
