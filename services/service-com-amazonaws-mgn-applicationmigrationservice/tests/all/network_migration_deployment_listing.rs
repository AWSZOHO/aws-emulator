// SPDX-License-Identifier: CC0-1.0

//! `StartNetworkMigrationDeployment` and `ListNetworkMigrationDeployments`, end to end over
//! HTTP: WHICH deployment jobs one listing request selects, and what each one reports.
//!
//! The rule under test: a deployment start records a deployer job against the ONE execution
//! of the ONE network migration definition of the caller's account the request names, and
//! the listing reports exactly the jobs recorded for that pair, in the order they were
//! started, each with the status its stored instants give it — a job of another execution,
//! or of another definition, is neither reported under this pair nor addressable through it,
//! so an execution the named definition holds no record of is refused with 404
//! `ResourceNotFoundException` naming that execution even when another definition of the
//! same account does hold it. `filters.jobIDs` narrows the selection to the jobs of this
//! pair whose ids it names, `maxResults` pages the selection in that same order, and reading
//! changes nothing a later caller sees.
//!
//! Every assertion goes through the router's `dispatch`, so it exercises the same restJson1
//! deserialize → handle → serialize path a client drives, and reads the recorded jobs back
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
    JOB_STATUS_STARTED, JOB_STATUS_SUCCEEDED, START_MAPPING_SUCCESS,
};

/// The modelled `http.uri` of each operation this suite drives
/// (`smithy_query(query="operation",operation="…")`), without the leading slash the harness
/// adds.
const START_CODE_GENERATION: &str = "network-migration/StartNetworkMigrationCodeGeneration";
const START_DEPLOYMENT: &str = "network-migration/StartNetworkMigrationDeployment";
const LIST_DEPLOYMENTS: &str = "network-migration/ListNetworkMigrationDeployments";

/// The status `StartNetworkMigrationCodeGeneration` answers a success with, as
/// `network_migration_code_generation_listing.rs` states it from the wire side.
const START_CODE_GENERATION_SUCCESS: u16 = 201;

/// The status `StartNetworkMigrationDeployment` answers a success with: the model's own
/// `@http` code for the operation (`smithy_query(query="operation",
/// operation="StartNetworkMigrationDeployment")` → `http.code`).
const START_DEPLOYMENT_SUCCESS: u16 = 202;

/// The `resourceType` a refusal names an execution with, as this service words it for every
/// network-migration job listing.
const EXECUTION_RESOURCE_TYPE: &str = "NetworkMigrationExecution";

/// Carry a stored instant into the past, so what the clock owes at it is already due.
fn settled() -> SystemTime {
    SystemTime::now() - Duration::from_secs(1)
}

/// Carry the execution's own owed completion into the past, so the stage it is at counts as
/// finished for the start that reads it.
fn settle_execution(mgn: &Mgn, execution_id: &str) {
    let store = mgn.store();
    let mut guard = store.lock();
    if let Some(execution) = guard.network_migration_executions.get_mut(execution_id) {
        execution.work_due_at = Some(settled());
    }
}

/// The execution of `definition_id` whose mapping and code-generation stages have both
/// completed: a deployment has nothing to build from until the templates exist. Answers its
/// `networkMigrationExecutionID`.
async fn generated_execution(mgn: &Mgn, case: &str, definition_id: &str) -> String {
    let execution_id = execution_id_of(case, &staged_execution(mgn, case, definition_id).await);
    let (status, started) = start_mapping(mgn, definition_id, &execution_id, None).await;
    assert_eq!(
        status, START_MAPPING_SUCCESS,
        "case {case:?}: the mapping start expected {START_MAPPING_SUCCESS}, got {status} with \
         {started:?}"
    );
    let mapping_job = job_id_of(case, &started);
    {
        let store = mgn.store();
        let mut guard = store.lock();
        guard
            .network_migration_mapping_jobs
            .get_mut(&mapping_job)
            .expect("the started mapping job is in the store")
            .completes_at = settled();
    }
    settle_execution(mgn, &execution_id);

    let (status, generated) = mgn
        .call(
            START_CODE_GENERATION,
            &json!({
                "networkMigrationDefinitionID": definition_id,
                "networkMigrationExecutionID": execution_id,
                "codeGenerationOutputFormatTypes": ["CDK_L2"],
            }),
        )
        .await;
    assert_eq!(
        status, START_CODE_GENERATION_SUCCESS,
        "case {case:?}: the code-generation start expected {START_CODE_GENERATION_SUCCESS}, got \
         {status} with {generated:?}"
    );
    let code_generation_job = job_id_of(case, &generated);
    {
        let store = mgn.store();
        let mut guard = store.lock();
        guard
            .network_migration_code_generation_jobs
            .get_mut(&code_generation_job)
            .expect("the started code-generation run is in the store")
            .completes_at = settled();
    }
    settle_execution(mgn, &execution_id);
    execution_id
}

/// `StartNetworkMigrationDeployment` for `definition_id`/`execution_id`. Answers the status
/// and the body, so a case can assert a refusal as well as a success.
async fn start_deployment(mgn: &Mgn, definition_id: &str, execution_id: &str) -> (u16, Value) {
    mgn.call(
        START_DEPLOYMENT,
        &json!({
            "networkMigrationDefinitionID": definition_id,
            "networkMigrationExecutionID": execution_id,
        }),
    )
    .await
}

/// A deployment of that pair, left RUNNING. Answers the job's minted `jobID`.
async fn running_deployment(mgn: &Mgn, case: &str, definition_id: &str, execution_id: &str) -> String {
    let (status, started) = start_deployment(mgn, definition_id, execution_id).await;
    assert_eq!(
        status, START_DEPLOYMENT_SUCCESS,
        "case {case:?}: StartNetworkMigrationDeployment expected {START_DEPLOYMENT_SUCCESS}, got \
         {status} with {started:?}"
    );
    job_id_of(case, &started)
}

/// Carry a deployment to the instant its completion is owed at, so the next deployment of
/// the same execution is a start rather than the retry of this one.
fn finish_deployment(mgn: &Mgn, job_id: &str, execution_id: &str) {
    {
        let store = mgn.store();
        let mut guard = store.lock();
        guard
            .network_migration_deployer_jobs
            .get_mut(job_id)
            .expect("the started deployment is in the store")
            .completes_at = settled();
    }
    settle_execution(mgn, execution_id);
}

/// A definition of this account whose one execution has been deployed `deployments` times,
/// each deployment carried to its due instant so the next start is not the retry of it.
/// Answers the definition id, the execution id and the job ids in start order.
async fn definition_with_deployments(
    mgn: &Mgn,
    case: &str,
    name: &str,
    deployments: usize,
) -> (String, String, Vec<String>) {
    let definition_id = create_definition(mgn, case, name).await;
    let execution_id = generated_execution(mgn, case, &definition_id).await;
    let mut job_ids = Vec::new();
    for _ in 0..deployments {
        let job_id = running_deployment(mgn, case, &definition_id, &execution_id).await;
        finish_deployment(mgn, &job_id, &execution_id);
        job_ids.push(job_id);
    }
    (definition_id, execution_id, job_ids)
}

/// `ListNetworkMigrationDeployments` for one pair, with whatever members `extra` carries
/// beyond the two required ids.
async fn list_deployments(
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
    mgn.call(LIST_DEPLOYMENTS, &request).await
}

/// The `jobID` of every deployment a listing that must succeed reports, in the order it
/// reports them.
async fn listed_deployment_ids(
    mgn: &Mgn,
    case: &str,
    definition_id: &str,
    execution_id: &str,
    extra: Value,
) -> Vec<String> {
    let (status, body) = list_deployments(mgn, definition_id, execution_id, extra).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationDeployments expected 200, got {status} with {body:?}"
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

/// The deployments a listing reports are the ones recorded for the pair the request names,
/// and a pair the account holds no record of is refused rather than answered — including an
/// execution that exists, but under ANOTHER definition of the same account.
#[tokio::test]
async fn the_listing_reports_the_named_pairs_deployments_and_refuses_a_foreign_execution() {
    let mgn = Mgn::new();
    let (first, first_execution, first_jobs) =
        definition_with_deployments(&mgn, "the first definition", "deployment-listing-first", 2)
            .await;
    let (second, second_execution, second_jobs) =
        definition_with_deployments(&mgn, "the second definition", "deployment-listing-second", 1)
            .await;

    // Each pair reports its own deployments, in the order they were started, and nothing
    // else.
    for (case, definition_id, execution_id, expected) in [
        (
            "the first definition's execution",
            &first,
            &first_execution,
            &first_jobs,
        ),
        (
            "the second definition's execution",
            &second,
            &second_execution,
            &second_jobs,
        ),
    ] {
        let listed = listed_deployment_ids(&mgn, case, definition_id, execution_id, json!({})).await;
        assert_eq!(
            &listed, expected,
            "case {case:?}: expected the pair's own deployments {expected:?} in start order, got \
             {listed:?}"
        );

        // Every item names the pair it belongs to, and a second listing answers the same
        // page: reading records nothing.
        let (_, body) = list_deployments(&mgn, definition_id, execution_id, json!({})).await;
        let items = body["items"].as_array().cloned().unwrap_or_default();
        for item in &items {
            assert_eq!(
                (
                    item["networkMigrationDefinitionID"].as_str(),
                    item["networkMigrationExecutionID"].as_str(),
                ),
                (Some(definition_id.as_str()), Some(execution_id.as_str())),
                "case {case:?}: every deployment must name the pair it was recorded for, got \
                 {item:?}"
            );
        }
        let (_, again) = list_deployments(&mgn, definition_id, execution_id, json!({})).await;
        assert_eq!(
            again, body,
            "case {case:?}: a second listing must answer the same page, got {again:?}"
        );
    }

    // The deployments are an execution's, and the execution is a definition's: an execution
    // the named definition does not hold is a refusal naming that execution, whether no
    // account holds it or another definition of this one does.
    let unknown_execution = uuid_shaped(0x51e1);
    for (case, definition_id, execution_id) in [
        (
            "an execution no definition holds",
            &first,
            &unknown_execution,
        ),
        ("the other definition's execution", &first, &second_execution),
        (
            "this definition's execution under the other definition",
            &second,
            &first_execution,
        ),
    ] {
        let (status, body) = list_deployments(&mgn, definition_id, execution_id, json!({})).await;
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
    // the deployments they did before it.
    for (case, definition_id, execution_id, expected) in [
        (
            "the first definition after the refusals",
            &first,
            &first_execution,
            &first_jobs,
        ),
        (
            "the second definition after the refusals",
            &second,
            &second_execution,
            &second_jobs,
        ),
    ] {
        let listed = listed_deployment_ids(&mgn, case, definition_id, execution_id, json!({})).await;
        assert_eq!(
            &listed, expected,
            "case {case:?}: expected {expected:?} unchanged by the refusals, got {listed:?}"
        );
    }
}

/// `filters.jobIDs` selects the deployments of THIS pair whose ids it names — and nothing
/// for an id this pair carries no deployment for, including one another execution's
/// deployment carries.
#[tokio::test]
async fn the_listing_narrows_to_the_job_ids_the_filter_names() {
    let case = "three deployments of one execution";
    let mgn = Mgn::new();
    let (definition_id, execution_id, jobs) =
        definition_with_deployments(&mgn, case, "deployment-filter", 3).await;
    let (_, _, other_jobs) = definition_with_deployments(
        &mgn,
        "another definition's deployment",
        "deployment-filter-other",
        1,
    )
    .await;
    let foreign_job = other_jobs[0].clone();
    let unknown_job = uuid_shaped(0xb0b);

    for (row, filters, expected) in [
        ("no filters member", json!({}), jobs.clone()),
        (
            "an absent jobIDs list",
            json!({"filters": {}}),
            jobs.clone(),
        ),
        (
            "an empty jobIDs list",
            json!({"filters": {"jobIDs": []}}),
            jobs.clone(),
        ),
        (
            "one deployment named",
            json!({"filters": {"jobIDs": [jobs[1]]}}),
            vec![jobs[1].clone()],
        ),
        (
            "two deployments named, out of start order",
            json!({"filters": {"jobIDs": [jobs[2], jobs[0]]}}),
            vec![jobs[0].clone(), jobs[2].clone()],
        ),
        (
            "every deployment named",
            json!({"filters": {"jobIDs": jobs.clone()}}),
            jobs.clone(),
        ),
        (
            "a deployment of another execution",
            json!({"filters": {"jobIDs": [foreign_job]}}),
            Vec::new(),
        ),
        (
            "an id no deployment carries",
            json!({"filters": {"jobIDs": [unknown_job]}}),
            Vec::new(),
        ),
        (
            "one deployment of this pair beside one of another",
            json!({"filters": {"jobIDs": [foreign_job, jobs[0]]}}),
            vec![jobs[0].clone()],
        ),
    ] {
        let listed = listed_deployment_ids(&mgn, row, &definition_id, &execution_id, filters).await;
        assert_eq!(
            listed, expected,
            "case {row:?}: expected the deployments {expected:?} in start order, got {listed:?}"
        );
    }
}

/// Each listed deployment reports the status its stored instants give it: `STARTED` with no
/// `endedAt` while the work is running, `SUCCEEDED` with the instant it ended once its
/// completion is due. Two reads at one instant answer the same thing.
#[tokio::test]
async fn a_listed_deployment_reports_the_status_its_stored_instants_give_it() {
    let case = "one deployment of one execution";
    let mgn = Mgn::new();
    let definition_id = create_definition(&mgn, case, "deployment-status").await;
    let execution_id = generated_execution(&mgn, case, &definition_id).await;
    let job_id = running_deployment(&mgn, case, &definition_id, &execution_id).await;

    // While the work is in flight: STARTED, with the instant the call recorded and no end.
    let (_, body) = list_deployments(&mgn, &definition_id, &execution_id, json!({})).await;
    let item = body["items"][0].clone();
    assert_eq!(
        (
            item["jobID"].as_str(),
            item["status"].as_str(),
            item["endedAt"].is_null(),
        ),
        (Some(job_id.as_str()), Some(JOB_STATUS_STARTED), true),
        "case {case:?}: a running deployment must report {JOB_STATUS_STARTED} and no endedAt, got \
         {item:?}"
    );
    assert!(
        item["createdAt"].is_number(),
        "case {case:?}: every deployment must report the instant it was recorded, got {item:?}"
    );
    assert_eq!(
        item["statusDetails"].as_str(),
        Some("[]"),
        "case {case:?}: a deployment the emulator ran without incident has no detail entries, got \
         {item:?}"
    );

    // The same request again, while nothing has moved: the same answer.
    let (_, again) = list_deployments(&mgn, &definition_id, &execution_id, json!({})).await;
    assert_eq!(
        again["items"][0]["status"], item["status"],
        "case {case:?}: a second listing must answer the same status, got {again:?}"
    );

    // Once the completion the clock owes is due: SUCCEEDED, with the instant it ended.
    finish_deployment(&mgn, &job_id, &execution_id);
    let (_, settled_body) = list_deployments(&mgn, &definition_id, &execution_id, json!({})).await;
    let settled_item = settled_body["items"][0].clone();
    assert_eq!(
        (
            settled_item["jobID"].as_str(),
            settled_item["status"].as_str(),
        ),
        (Some(job_id.as_str()), Some(JOB_STATUS_SUCCEEDED)),
        "case {case:?}: a deployment past its due instant must report {JOB_STATUS_SUCCEEDED}, got \
         {settled_item:?}"
    );
    assert!(
        settled_item["endedAt"].is_number(),
        "case {case:?}: a finished deployment must report the instant it ended, got \
         {settled_item:?}"
    );
}

/// `maxResults` pages the selection in start order, every `nextToken` this operation issued
/// resumes where the previous page stopped, and a token it never issued is refused.
#[tokio::test]
async fn the_listing_pages_the_selection_and_refuses_a_token_it_never_issued() {
    let case = "three deployments paged";
    let mgn = Mgn::new();
    let (definition_id, execution_id, jobs) =
        definition_with_deployments(&mgn, case, "deployment-paging", 3).await;

    for (row, page_size, expected_pages) in [
        ("one deployment a page", 1usize, vec![1usize, 1, 1]),
        ("two deployments a page", 2, vec![2, 1]),
        ("every deployment in one page", 3, vec![3]),
        ("a page larger than the selection", 10, vec![3]),
    ] {
        let mut collected: Vec<String> = Vec::new();
        let mut pages: Vec<usize> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut extra = json!({"maxResults": page_size});
            if let Some(cursor) = token.as_ref() {
                extra["nextToken"] = json!(cursor);
            }
            let (status, body) =
                list_deployments(&mgn, &definition_id, &execution_id, extra).await;
            assert_eq!(
                status, 200,
                "case {row:?}: a page expected 200, got {status} with {body:?}"
            );
            let page: Vec<String> = body["items"]
                .as_array()
                .unwrap_or_else(|| panic!("case {row:?}: no items array in {body:?}"))
                .iter()
                .map(|item| item["jobID"].as_str().unwrap_or_default().to_string())
                .collect();
            pages.push(page.len());
            collected.extend(page);
            token = body["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            (pages.clone(), collected.clone()),
            (expected_pages.clone(), jobs.clone()),
            "case {row:?}: expected pages {expected_pages:?} covering {jobs:?}, got {pages:?} \
             with {collected:?}"
        );
    }

    // A cursor this operation never issued names no place in the selection, so it is
    // refused rather than served as some other page.
    for (row, token) in [
        ("a string of this service's other cursors", "mgn-network-migration-code-generations-x"),
        ("an opaque string", "not-a-token"),
        ("this operation's marker with an unknown anchor", "mgn-network-migration-deployments-00000000-0000-0000-0000-000000000000"),
    ] {
        let (status, body) = list_deployments(
            &mgn,
            &definition_id,
            &execution_id,
            json!({"nextToken": token}),
        )
        .await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ValidationException"),
            "case {row:?}: expected a 400 ValidationException for a token this operation never \
             issued, got {status} with {body:?}"
        );
    }
}

/// A deployment is built from the templates the execution's code generation produced, so a
/// start whose execution has not completed that stage is refused, and nothing is recorded
/// for it; a repeat of the start while the deployment is running is the retry of the call
/// that started it and records no second job.
#[tokio::test]
async fn a_deployment_start_needs_a_completed_stage_and_a_repeat_records_no_second_job() {
    let case = "an execution nothing has run yet";
    let mgn = Mgn::new();
    let definition_id = create_definition(&mgn, case, "deployment-preconditions").await;
    let staged = execution_id_of(
        case,
        &staged_execution(&mgn, case, &definition_id).await,
    );

    let (status, body) = start_deployment(&mgn, &definition_id, &staged).await;
    assert_eq!(
        (
            status,
            error_code(&body),
            body["resourceId"].as_str().unwrap_or_default(),
        ),
        (409, "ConflictException", staged.as_str()),
        "case {case:?}: expected a 409 naming the execution whose stage has not completed, got \
         {status} with {body:?}"
    );
    let listed = listed_deployment_ids(&mgn, case, &definition_id, &staged, json!({})).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: a refused start must record nothing, got {listed:?}"
    );

    // A definition or an execution no record exists for is a 404 rather than a job nothing
    // can be read back from.
    let unknown_execution = uuid_shaped(0xfade);
    let (status, body) = start_deployment(&mgn, &definition_id, &unknown_execution).await;
    assert_eq!(
        (status, error_code(&body), body["resourceId"].as_str()),
        (
            404,
            "ResourceNotFoundException",
            Some(unknown_execution.as_str())
        ),
        "case {case:?}: expected a 404 naming the execution the start addressed, got {status} \
         with {body:?}"
    );

    // Once the stage ahead of it has completed, the start records one job — and the same
    // request again, while that job runs, answers the job it started.
    let execution_id = generated_execution(&mgn, "a generated execution", &definition_id).await;
    let job_id = running_deployment(&mgn, "a generated execution", &definition_id, &execution_id)
        .await;
    let (status, repeated) = start_deployment(&mgn, &definition_id, &execution_id).await;
    assert_eq!(
        (status, repeated["jobID"].as_str()),
        (START_DEPLOYMENT_SUCCESS, Some(job_id.as_str())),
        "case {case:?}: a repeat of a running deployment must answer the job it started, got \
         {status} with {repeated:?}"
    );
    let listed =
        listed_deployment_ids(&mgn, "a generated execution", &definition_id, &execution_id, json!({}))
            .await;
    assert_eq!(
        listed,
        vec![job_id.clone()],
        "case {case:?}: the retry must record no second job, got {listed:?}"
    );
}
