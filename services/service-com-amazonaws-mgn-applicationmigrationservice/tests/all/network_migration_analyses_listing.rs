// SPDX-License-Identifier: CC0-1.0

//! `ListNetworkMigrationAnalyses`, end to end over HTTP.
//!
//! The rule under test: the listing reports the analysis jobs recorded for the ONE
//! execution of the ONE network migration definition of the caller's account that the
//! request names — one item per run, in the order the runs were started, each naming the
//! run, the execution and the definition it belongs to, with the status and `endedAt` read
//! from the run's own stored instants (running until the clock owes its completion,
//! succeeded from then on). It is a READ: it records nothing and moves nothing on, so two
//! reads at one instant answer the same page and the execution the runs belong to carries
//! the stage and status it carried before. An execution nothing started an analysis for
//! reports an empty page, while a definition or an execution the account holds no record of
//! is refused with 404 `ResourceNotFoundException`; `filters.jobIDs` narrows the selection
//! to the runs of this pair whose ids it names; `maxResults` cuts the selection into pages a
//! `nextToken` resumes, and a token this operation never issued is refused with 400
//! `ValidationException`.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives. The store is reached directly only
//! to carry a stored instant into the past — waiting for one would make the outcome depend
//! on how fast the host runs.
//!
//! The harness (`Mgn`, `error_code`, `reported_epoch_seconds`) is the one
//! `application_lifecycle.rs` defines; the definition and execution helpers are the ones
//! `network_migration_mapping_start.rs` defines, since this reader reads what that pipeline
//! recorded.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, reported_epoch_seconds, Mgn};
use crate::network_migration_mapping_start::{
    create_definition, execution_id_of, is_uuid_shaped, job_id_of, staged_execution, uuid_shaped,
    LIST_EXECUTIONS,
};

/// The modelled `http.uri` of each operation this suite drives
/// (`smithy_query(query="operation",operation="…")`), without the leading slash the harness
/// adds.
const LIST_ANALYSES: &str = "network-migration/ListNetworkMigrationAnalyses";
const START_ANALYSIS: &str = "network-migration/StartNetworkMigrationAnalysis";

/// The `NetworkMigrationJobStatus` values an analysis job moves through here. Source:
/// `smithy_query(query="shape",shape="NetworkMigrationJobStatus")` → `values` (`PENDING`,
/// `STARTED`, `SUCCEEDED`, `FAILED`).
const JOB_STATUS_STARTED: &str = "STARTED";
const JOB_STATUS_SUCCEEDED: &str = "SUCCEEDED";

/// The `resourceType` a refusal names an execution with, as this service words it for every
/// network-migration job listing.
const EXECUTION_RESOURCE_TYPE: &str = "NetworkMigrationExecution";

/// `StartNetworkMigrationAnalysis` for one pair; the operation models exactly these two
/// members, both required. Answers the `jobID` it recorded.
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

/// Carry an analysis run's stored completion instant into the past, so what the clock owes
/// at it is already due: the run has finished and the execution has nothing in flight, so
/// the next start is a start rather than the retry of this one. Rewinding the stored instant
/// is the only way there — no call reaches it, and waiting for it would make the outcome
/// depend on how fast the host runs.
fn finish_analysis_run(mgn: &Mgn, job_id: &str) {
    let store = mgn.store();
    let mut guard = store.lock();
    guard
        .network_migration_analysis_jobs
        .get_mut(job_id)
        .expect("the started analysis job is in the store")
        .completes_at = SystemTime::now() - Duration::from_secs(1);
}

/// A definition of this account with one execution and `runs` analysis runs recorded
/// against it, every run but the last carried to its due instant because an execution runs
/// one job at a time. Answers the definition id, the execution id and the run ids in the
/// order they were started.
async fn definition_with_runs(
    mgn: &Mgn,
    case: &str,
    name: &str,
    runs: usize,
) -> (String, String, Vec<String>) {
    let definition_id = create_definition(mgn, case, name).await;
    let execution_id = execution_id_of(case, &staged_execution(mgn, case, &definition_id).await);
    let mut job_ids = Vec::new();
    for index in 0..runs {
        let job_id = start_analysis(mgn, case, &definition_id, &execution_id).await;
        if index + 1 < runs {
            finish_analysis_run(mgn, &job_id);
        }
        job_ids.push(job_id);
    }
    (definition_id, execution_id, job_ids)
}

/// `ListNetworkMigrationAnalyses` for one pair, with whatever members `extra` carries beyond
/// the two required ids.
async fn list_analyses(
    mgn: &Mgn,
    definition_id: &str,
    execution_id: &str,
    extra: Value,
) -> (u16, Value) {
    let mut request = json!({
        "networkMigrationDefinitionID": definition_id,
        "networkMigrationExecutionID": execution_id,
    });
    if let Some(members) = extra.as_object() {
        for (member, value) in members {
            request[member] = value.clone();
        }
    }
    mgn.call(LIST_ANALYSES, &request).await
}

/// The `items` of a listing that must have succeeded.
async fn listed_items(
    mgn: &Mgn,
    case: &str,
    definition_id: &str,
    execution_id: &str,
    extra: Value,
) -> Vec<Value> {
    let (status, body) = list_analyses(mgn, definition_id, execution_id, extra).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationAnalyses expected 200, got {status} with {body:?}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items array in {body:?}"))
        .clone()
}

/// The `jobID` of every run a listing that must succeed reports, in the order it reports
/// them.
async fn listed_run_ids(
    mgn: &Mgn,
    case: &str,
    definition_id: &str,
    execution_id: &str,
    extra: Value,
) -> Vec<String> {
    listed_items(mgn, case, definition_id, execution_id, extra)
        .await
        .iter()
        .map(|item| {
            item["jobID"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no jobID in {item:?}"))
                .to_string()
        })
        .collect()
}

/// The one execution `ListNetworkMigrationExecutions` reports for `definition_id`.
async fn reported_execution(mgn: &Mgn, case: &str, definition_id: &str) -> Value {
    let (status, body) = mgn
        .call(
            LIST_EXECUTIONS,
            &json!({"networkMigrationDefinitionID": definition_id}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationExecutions expected 200, got {status} with {body:?}"
    );
    body["items"]
        .as_array()
        .and_then(|items| items.first().cloned())
        .unwrap_or_else(|| panic!("case {case:?}: no execution reported in {body:?}"))
}

/// Assert one reported item is the run `job_id` of `definition_id`/`execution_id`, whose
/// work has finished when `finished`.
fn assert_item(
    case: &str,
    item: &Value,
    job_id: &str,
    definition_id: &str,
    execution_id: &str,
    finished: bool,
) {
    assert_eq!(
        (
            item["jobID"].as_str(),
            item["networkMigrationExecutionID"].as_str(),
            item["networkMigrationDefinitionID"].as_str(),
        ),
        (Some(job_id), Some(execution_id), Some(definition_id)),
        "case {case:?}: the item must name the run and the pair it was recorded for, got {item:?}"
    );
    let expected_status = if finished {
        JOB_STATUS_SUCCEEDED
    } else {
        JOB_STATUS_STARTED
    };
    assert_eq!(
        item["status"].as_str(),
        Some(expected_status),
        "case {case:?}: a {} run must be {expected_status:?}, got {item:?}",
        if finished { "finished" } else { "running" }
    );
    let created_at = reported_epoch_seconds(&item["createdAt"]).unwrap_or_else(|| {
        panic!("case {case:?}: createdAt must be the instant the run was recorded, got {item:?}")
    });
    assert!(
        created_at > 0.0,
        "case {case:?}: expected createdAt after the epoch, got {created_at}"
    );
    match reported_epoch_seconds(&item["endedAt"]) {
        Some(ended_at) => {
            assert!(
                finished,
                "case {case:?}: a run still analysing has not ended, got endedAt {ended_at}"
            );
            // Only the presence of the instant is the rule here: the suite rewinds the
            // stored completion instant rather than waiting for it, so a finished run's
            // `endedAt` lies before the `createdAt` of the run the rewind finished.
            assert!(
                ended_at > 0.0,
                "case {case:?}: expected endedAt after the epoch, got {ended_at}"
            );
        }
        None => assert!(
            !finished,
            "case {case:?}: a finished run reports when it ended, got {item:?}"
        ),
    }
    assert_eq!(
        item["statusDetails"].as_str(),
        Some("[]"),
        "case {case:?}: a run the clock carried to its due instant reported no detail entries, \
         got {item:?}"
    );
}

/// The listing reports one item per analysis run of the named pair, in the order the runs
/// were started, with the status the clock owes each run — and records nothing, so the
/// execution those runs belong to carries the stage and status it carried before.
#[tokio::test]
async fn the_listing_reports_every_run_of_the_named_pair_as_of_one_instant() {
    // Neither operation models an `accountID` member or an `UninitializedAccountException`,
    // so no `InitializeService` runs here.
    let mgn = Mgn::new();

    // The class the rule spans: how many runs the execution has recorded, of which the
    // recorded "nothing started yet" call is a single row.
    for (case, runs) in [
        ("no analysis run started", 0usize),
        ("one running run", 1),
        ("a finished run and a running one", 2),
        ("several finished runs and a running one", 4),
    ] {
        let (definition_id, execution_id, jobs) =
            definition_with_runs(&mgn, case, &format!("analyses-listing-{runs}"), runs).await;

        let before = reported_execution(&mgn, case, &definition_id).await;
        let items = listed_items(&mgn, case, &definition_id, &execution_id, json!({})).await;
        assert_eq!(
            items.len(),
            jobs.len(),
            "case {case:?}: one item per recorded run, got {items:?}"
        );
        for (index, (item, job_id)) in items.iter().zip(jobs.iter()).enumerate() {
            assert!(
                is_uuid_shaped(job_id),
                "case {case:?}: jobID must match \
                 ^[0-9a-f]{{8}}-[0-9a-f]{{4}}-[0-9a-f]{{4}}-[0-9a-f]{{4}}-[0-9a-f]{{12}}$, got \
                 {job_id:?}"
            );
            assert_item(
                case,
                item,
                job_id,
                &definition_id,
                &execution_id,
                index + 1 < jobs.len(),
            );
        }

        // A READ: the same request answers the same page, the store holds the same runs, and
        // the execution the runs belong to is left exactly as the listing found it.
        let recorded = mgn.store().lock().network_migration_analysis_jobs.len();
        let again = listed_items(&mgn, case, &definition_id, &execution_id, json!({})).await;
        assert_eq!(
            again, items,
            "case {case:?}: a second read must answer the same page, got {again:?}"
        );
        assert_eq!(
            mgn.store().lock().network_migration_analysis_jobs.len(),
            recorded,
            "case {case:?}: a read must record no run"
        );
        let after = reported_execution(&mgn, case, &definition_id).await;
        assert_eq!(
            after, before,
            "case {case:?}: a read must leave the execution as it found it, got {after:?}"
        );

        // The clock finishing the last run is what moves it on, and the listing reports that
        // without anything having to run.
        if let Some(last) = jobs.last() {
            finish_analysis_run(&mgn, last);
            let finished = listed_items(&mgn, case, &definition_id, &execution_id, json!({})).await;
            assert_item(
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

/// `filters.jobIDs` selects the runs of THIS pair whose ids it names — and nothing for an id
/// this pair carries no run for, including one another execution's run carries.
#[tokio::test]
async fn the_listing_narrows_to_the_job_ids_the_filter_names() {
    let case = "three runs of one execution";
    let mgn = Mgn::new();
    let (definition_id, execution_id, runs) =
        definition_with_runs(&mgn, case, "analyses-filter", 3).await;
    let (_, _, other_runs) =
        definition_with_runs(&mgn, "another definition's run", "analyses-filter-other", 1).await;
    let foreign_run = other_runs[0].clone();
    let unknown_run = uuid_shaped(0xb0b);

    for (row, filters, expected) in [
        ("no filters member", json!({}), runs.clone()),
        (
            "an absent jobIDs list",
            json!({"filters": {}}),
            runs.clone(),
        ),
        (
            "an empty jobIDs list",
            json!({"filters": {"jobIDs": []}}),
            runs.clone(),
        ),
        (
            "one run named",
            json!({"filters": {"jobIDs": [runs[1]]}}),
            vec![runs[1].clone()],
        ),
        (
            "two runs named, out of start order",
            json!({"filters": {"jobIDs": [runs[2], runs[0]]}}),
            vec![runs[0].clone(), runs[2].clone()],
        ),
        (
            "every run named",
            json!({"filters": {"jobIDs": runs.clone()}}),
            runs.clone(),
        ),
        (
            "a run of another execution",
            json!({"filters": {"jobIDs": [foreign_run]}}),
            Vec::new(),
        ),
        (
            "an id no run carries",
            json!({"filters": {"jobIDs": [unknown_run]}}),
            Vec::new(),
        ),
        (
            "one run of this pair beside one of another",
            json!({"filters": {"jobIDs": [foreign_run, runs[0]]}}),
            vec![runs[0].clone()],
        ),
    ] {
        let listed = listed_run_ids(&mgn, row, &definition_id, &execution_id, filters).await;
        assert_eq!(
            listed, expected,
            "case {row:?}: expected the runs {expected:?} in start order, got {listed:?}"
        );
    }
}

/// The runs are an execution's, and the execution is a definition's: a listing naming an id
/// the account holds no record of is refused rather than answered with a page — including an
/// execution that exists, but under ANOTHER definition of the same account.
#[tokio::test]
async fn a_listing_naming_no_recorded_definition_or_execution_is_refused() {
    let mgn = Mgn::new();
    let (first, first_execution, first_runs) =
        definition_with_runs(&mgn, "the first definition", "analyses-refusals-first", 2).await;
    let (second, second_execution, _) =
        definition_with_runs(&mgn, "the second definition", "analyses-refusals-second", 1).await;

    // (case, the definition the request names, the execution it names, the id and the type
    // the refusal must report)
    let unknown_definition = "nmd-zzzzzzzzzzzzzzzzz";
    let unknown_execution = uuid_shaped(0x5eed);
    let rows: Vec<(&str, &str, &str, &str, &str)> = vec![
        (
            "a definition id nothing minted",
            unknown_definition,
            first_execution.as_str(),
            unknown_definition,
            "NetworkMigrationDefinition",
        ),
        (
            "an execution id nothing minted",
            first.as_str(),
            unknown_execution.as_str(),
            unknown_execution.as_str(),
            EXECUTION_RESOURCE_TYPE,
        ),
        (
            "the other definition's execution",
            first.as_str(),
            second_execution.as_str(),
            second_execution.as_str(),
            EXECUTION_RESOURCE_TYPE,
        ),
        (
            "this definition's execution under the other definition",
            second.as_str(),
            first_execution.as_str(),
            first_execution.as_str(),
            EXECUTION_RESOURCE_TYPE,
        ),
    ];
    for (case, definition, execution, reported, resource_type) in rows {
        let (status, body) = list_analyses(&mgn, definition, execution, json!({})).await;
        assert_eq!(
            (
                status,
                error_code(&body),
                body["resourceId"].as_str().unwrap_or_default(),
                body["resourceType"].as_str().unwrap_or_default(),
            ),
            (
                404,
                "ResourceNotFoundException",
                reported,
                resource_type,
            ),
            "case {case:?}: expected a 404 naming the resource the request addressed, got \
             {status} with {body:?}"
        );
        assert!(
            body["items"].is_null(),
            "case {case:?}: a refusal reports no page, got {body:?}"
        );
    }

    // A refused listing recorded nothing: the pair that does exist still reports exactly the
    // runs it did before.
    let listed = listed_run_ids(
        &mgn,
        "after the refusals",
        &first,
        &first_execution,
        json!({}),
    )
    .await;
    assert_eq!(
        listed, first_runs,
        "case \"after the refusals\": expected {first_runs:?} unchanged, got {listed:?}"
    );
}

/// `maxResults` cuts the runs into pages a `nextToken` resumes, every run reported exactly
/// once and in start order; a token this operation never issued is refused.
#[tokio::test]
async fn the_runs_are_paginated_by_max_results_and_resumed_by_the_token() {
    let mgn = Mgn::new();
    let case = "four recorded runs";
    let (definition_id, execution_id, jobs) =
        definition_with_runs(&mgn, case, "analyses-pages", 4).await;

    // The class the rule spans: page sizes under, at and over the number of runs, at the
    // bound the answered list itself carries (`NetworkMigrationAnalysesList`, length 0..100)
    // and at the top of the modelled `MaxResultsType` range (1..1000).
    for size in [1usize, 2, 3, 4, 7, 100, 1000] {
        let case = &format!("maxResults {size}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut extra = json!({"maxResults": size});
            if let Some(token) = token.as_deref() {
                extra["nextToken"] = json!(token);
            }
            let (status, body) = list_analyses(&mgn, &definition_id, &execution_id, extra).await;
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
                "case {case:?}: a token may only be issued while runs remain, got {seen:?}"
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
            "mgn-network-migration-analysis-results-00000000-0000-4000-8000-000000000000",
        ),
        (
            "a cursor naming a run this selection does not hold",
            "mgn-network-migration-analyses-00000000-0000-4000-8000-000000000000",
        ),
    ] {
        let (status, body) = list_analyses(
            &mgn,
            &definition_id,
            &execution_id,
            json!({"nextToken": token}),
        )
        .await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ValidationException"),
            "case {case:?}: expected a 400 ValidationException, got {status} with {body:?}"
        );
    }
}
