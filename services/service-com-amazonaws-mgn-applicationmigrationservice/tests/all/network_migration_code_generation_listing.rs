// SPDX-License-Identifier: CC0-1.0

//! `ListNetworkMigrationCodeGenerations`, end to end over HTTP: WHICH runs one request
//! selects.
//!
//! The rule under test: the listing reports exactly the code-generation runs recorded for
//! the ONE execution of the ONE network migration definition of the caller's account that
//! the request names, in the order they were started — a run of another execution, or of
//! another definition, is neither reported under this pair nor addressable through it, so an
//! execution the named definition holds no record of is refused with 404
//! `ResourceNotFoundException` naming that execution even when another definition of the
//! same account does hold it, and `filters.jobIDs` narrows the selection to the runs of this
//! pair whose ids it names, selecting nothing for an id this pair carries no run for.
//! Reading changes nothing a later caller sees.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and reads the recorded runs back
//! through the listing's own operation. The store is reached directly only to carry a stored
//! instant into the past — waiting for one would make the outcome depend on how fast the host
//! runs.
//!
//! The harness (`Mgn`, `error_code`) is the one `application_lifecycle.rs` defines; the
//! definition and execution helpers are the ones `network_migration_mapping_start.rs`
//! defines.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, Mgn};
use crate::network_migration_mapping_start::{
    create_definition, execution_id_of, job_id_of, staged_execution, start_mapping, uuid_shaped,
    START_MAPPING_SUCCESS,
};

/// The modelled `http.uri` of each operation this suite drives
/// (`smithy_query(query="operation",operation="…")`), without the leading slash the harness
/// adds.
const START_CODE_GENERATION: &str = "network-migration/StartNetworkMigrationCodeGeneration";
const LIST_CODE_GENERATIONS: &str = "network-migration/ListNetworkMigrationCodeGenerations";

/// The status `StartNetworkMigrationCodeGeneration` answers a success with, as
/// `network_migration_pipeline_progress.rs` states it from the wire side.
const START_CODE_GENERATION_SUCCESS: u16 = 201;

/// The `CodeGenerationOutputFormatType` values a run can generate code in. Source:
/// `smithy_query(query="shape",shape="CodeGenerationOutputFormatType")` → `values`
/// (`CDK_L1` | `CDK_L2` | `TERRAFORM` | `LZA`).
const OUTPUT_FORMATS: [&str; 4] = ["CDK_L1", "CDK_L2", "TERRAFORM", "LZA"];

/// The `resourceType` a refusal names an execution with, as this service words it for every
/// network-migration job listing.
const EXECUTION_RESOURCE_TYPE: &str = "NetworkMigrationExecution";

/// Carry a stored instant into the past, so what the clock owes at it is already due.
fn settled() -> SystemTime {
    SystemTime::now() - Duration::from_secs(1)
}

/// The execution of `definition_id` whose mapping stage has completed: a code-generation run
/// has nothing to generate from until then. Answers its `networkMigrationExecutionID`.
async fn mapped_execution(mgn: &Mgn, case: &str, definition_id: &str) -> String {
    let execution_id = execution_id_of(case, &staged_execution(mgn, case, definition_id).await);
    let (status, started) = start_mapping(mgn, definition_id, &execution_id, None).await;
    assert_eq!(
        status, START_MAPPING_SUCCESS,
        "case {case:?}: the mapping start expected {START_MAPPING_SUCCESS}, got {status} with \
         {started:?}"
    );
    let job_id = job_id_of(case, &started);
    let store = mgn.store();
    let mut guard = store.lock();
    let instant = settled();
    guard
        .network_migration_mapping_jobs
        .get_mut(&job_id)
        .expect("the started mapping job is in the store")
        .completes_at = instant;
    if let Some(execution) = guard.network_migration_executions.get_mut(&execution_id) {
        execution.work_due_at = Some(instant);
    }
    execution_id
}

/// Carry a code-generation run to the instant its completion is owed at, so the next run of
/// the same execution is a start rather than a conflict.
fn finish_code_generation_run(mgn: &Mgn, job_id: &str, execution_id: &str) {
    let store = mgn.store();
    let mut guard = store.lock();
    let instant = settled();
    guard
        .network_migration_code_generation_jobs
        .get_mut(job_id)
        .expect("the started code-generation run is in the store")
        .completes_at = instant;
    if let Some(execution) = guard.network_migration_executions.get_mut(execution_id) {
        execution.work_due_at = Some(instant);
    }
}

/// `StartNetworkMigrationCodeGeneration` for `definition_id`/`execution_id` generating
/// `formats`, carried to its due instant. Answers the run's minted `jobID`.
async fn recorded_run(
    mgn: &Mgn,
    case: &str,
    definition_id: &str,
    execution_id: &str,
    formats: &[&str],
) -> String {
    let (status, started) = mgn
        .call(
            START_CODE_GENERATION,
            &json!({
                "networkMigrationDefinitionID": definition_id,
                "networkMigrationExecutionID": execution_id,
                "codeGenerationOutputFormatTypes": formats,
            }),
        )
        .await;
    assert_eq!(
        status, START_CODE_GENERATION_SUCCESS,
        "case {case:?}: StartNetworkMigrationCodeGeneration expected \
         {START_CODE_GENERATION_SUCCESS}, got {status} with {started:?}"
    );
    let job_id = job_id_of(case, &started);
    finish_code_generation_run(mgn, &job_id, execution_id);
    job_id
}

/// A definition of this account whose one execution has run code generation `runs` times,
/// each run generating one more of the modelled output formats than the last so no start is
/// the `@idempotent` retry of the one before it. Answers the definition id, the execution id
/// and the run ids in the order they were started.
async fn definition_with_runs(
    mgn: &Mgn,
    case: &str,
    name: &str,
    runs: usize,
) -> (String, String, Vec<String>) {
    let definition_id = create_definition(mgn, case, name).await;
    let execution_id = mapped_execution(mgn, case, &definition_id).await;
    let mut job_ids = Vec::new();
    for round in 0..runs {
        let formats = &OUTPUT_FORMATS[..=round.min(OUTPUT_FORMATS.len() - 1)];
        job_ids.push(recorded_run(mgn, case, &definition_id, &execution_id, formats).await);
    }
    (definition_id, execution_id, job_ids)
}

/// `ListNetworkMigrationCodeGenerations` for one pair, with whatever members `extra` carries
/// beyond the two required ids.
async fn list_code_generations(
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
    mgn.call(LIST_CODE_GENERATIONS, &request).await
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
    let (status, body) = list_code_generations(mgn, definition_id, execution_id, extra).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationCodeGenerations expected 200, got {status} with \
         {body:?}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items array in {body:?}"))
        .iter()
        .map(|item| {
            item["jobID"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case:?}: no jobID in {item:?}"))
                .to_string()
        })
        .collect()
}

/// The runs a listing reports are the ones recorded for the pair the request names, and a
/// pair the account holds no record of is refused rather than answered — including an
/// execution that exists, but under ANOTHER definition of the same account.
#[tokio::test]
async fn the_listing_reports_the_named_pairs_runs_and_refuses_a_foreign_execution() {
    let mgn = Mgn::new();
    let (first, first_execution, first_runs) =
        definition_with_runs(&mgn, "the first definition", "code-generation-listing-first", 2)
            .await;
    let (second, second_execution, second_runs) = definition_with_runs(
        &mgn,
        "the second definition",
        "code-generation-listing-second",
        1,
    )
    .await;

    // Each pair reports its own runs, in the order they were started, and nothing else.
    for (case, definition_id, execution_id, expected) in [
        (
            "the first definition's execution",
            &first,
            &first_execution,
            &first_runs,
        ),
        (
            "the second definition's execution",
            &second,
            &second_execution,
            &second_runs,
        ),
    ] {
        let listed = listed_run_ids(&mgn, case, definition_id, execution_id, json!({})).await;
        assert_eq!(
            &listed, expected,
            "case {case:?}: expected the pair's own runs {expected:?} in start order, got \
             {listed:?}"
        );

        // Every item names the pair it belongs to, and a second listing answers the same
        // page: reading records nothing.
        let (_, body) = list_code_generations(&mgn, definition_id, execution_id, json!({})).await;
        let items = body["items"].as_array().cloned().unwrap_or_default();
        for item in &items {
            assert_eq!(
                (
                    item["networkMigrationDefinitionID"].as_str(),
                    item["networkMigrationExecutionID"].as_str(),
                ),
                (Some(definition_id.as_str()), Some(execution_id.as_str())),
                "case {case:?}: every run must name the pair it was recorded for, got {item:?}"
            );
        }
        let (_, again) = list_code_generations(&mgn, definition_id, execution_id, json!({})).await;
        assert_eq!(
            again, body,
            "case {case:?}: a second listing must answer the same page, got {again:?}"
        );
    }

    // The runs are an execution's, and the execution is a definition's: an execution the
    // named definition does not hold is a refusal naming that execution, whether no account
    // holds it or another definition of this one does.
    let unknown_execution = uuid_shaped(0x5eed);
    for (case, definition_id, execution_id) in [
        (
            "an execution no definition holds",
            &first,
            &unknown_execution,
        ),
        (
            "the other definition's execution",
            &first,
            &second_execution,
        ),
        (
            "this definition's execution under the other definition",
            &second,
            &first_execution,
        ),
    ] {
        let (status, body) = list_code_generations(&mgn, definition_id, execution_id, json!({})).await;
        assert_eq!(
            (
                status,
                error_code(&body),
                body["resourceType"].as_str().unwrap_or_default(),
                body["resourceId"].as_str().unwrap_or_default(),
            ),
            (
                404,
                "ResourceNotFoundException",
                EXECUTION_RESOURCE_TYPE,
                execution_id.as_str(),
            ),
            "case {case:?}: expected a 404 naming the execution the request addressed, got \
             {status} with {body:?}"
        );
    }

    // A refused listing recorded nothing, and the pairs that do exist still report exactly
    // the runs they did before it.
    for (case, definition_id, execution_id, expected) in [
        ("the first definition after the refusals", &first, &first_execution, &first_runs),
        (
            "the second definition after the refusals",
            &second,
            &second_execution,
            &second_runs,
        ),
    ] {
        let listed = listed_run_ids(&mgn, case, definition_id, execution_id, json!({})).await;
        assert_eq!(
            &listed, expected,
            "case {case:?}: expected {expected:?} unchanged by the refusals, got {listed:?}"
        );
    }
}

/// `filters.jobIDs` selects the runs of THIS pair whose ids it names — and nothing for an id
/// this pair carries no run for, including one another execution's run carries.
#[tokio::test]
async fn the_listing_narrows_to_the_job_ids_the_filter_names() {
    let case = "three runs of one execution";
    let mgn = Mgn::new();
    let (definition_id, execution_id, runs) =
        definition_with_runs(&mgn, case, "code-generation-filter", 3).await;
    let (_, _, other_runs) = definition_with_runs(
        &mgn,
        "another definition's run",
        "code-generation-filter-other",
        1,
    )
    .await;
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
