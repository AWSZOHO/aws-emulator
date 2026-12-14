// SPDX-License-Identifier: CC0-1.0

//! `StartNetworkMigrationMappingUpdate` and `ListNetworkMigrationMappingUpdates`, end to
//! end over HTTP.
//!
//! The rule under test: a mapping update belongs to ONE execution of ONE network migration
//! definition of the caller's account — a start records a mapping update job under that
//! execution with the construct and segment updates it was asked to apply, moves the
//! execution onto the mapping-update activity and answers the job's minted `jobID`, and the
//! listing reports the jobs STORED for that execution, in the order they were started, each
//! with the status its stored instants give it. A definition or an execution the account
//! holds no record of is refused with 404 `ResourceNotFoundException` by both, rather than
//! started or answered with an empty page; `filters.jobIDs` narrows the listing to the ids
//! it names; `maxResults`/`nextToken` page it without repeating or dropping a job; a token
//! this service never issued is refused with 400 `ValidationException`; and reading changes
//! nothing a later caller sees.
//!
//! The harness (`Mgn`, `error_code`, the account constants) is the one
//! `application_lifecycle.rs` defines; the definition/execution helpers are the ones
//! `network_migration_mapping_start.rs` defines. The store is reached directly only to read
//! back what a call stored and to seed a precondition no sequence of calls can reach (a job
//! whose work the clock has already finished), the way the other network-migration suites
//! do.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};

use crate::application_lifecycle::{error_code, reported_instant, Mgn, EMULATOR_ACCOUNT};
use crate::network_migration_analysis_start::JOB_IN_PROGRESS_MESSAGE;
use crate::network_migration_mapping_start::{
    create_definition, execution_id_of, is_uuid_shaped, job_id_of, staged_execution, start_mapping,
    uuid_shaped, EXECUTION_STAGE_MAPPING, EXECUTION_STATUS_STARTED, JOB_STATUS_STARTED,
    JOB_STATUS_SUCCEEDED, START_MAPPING_SUCCESS,
};

/// The modelled `http.uri` of `StartNetworkMigrationMappingUpdate`
/// (`smithy_query(query="operation",operation="StartNetworkMigrationMappingUpdate")`),
/// without the leading slash the harness adds.
const START_MAPPING_UPDATE: &str = "network-migration/StartNetworkMigrationMappingUpdate";

/// The modelled `http.uri` of `ListNetworkMigrationMappingUpdates`, likewise.
const LIST_MAPPING_UPDATES: &str = "network-migration/ListNetworkMigrationMappingUpdates";

/// The status a `StartNetworkMigrationMappingUpdate` success carries: the `@http` code the
/// model declares for the operation (`202`), the run it starts being work the service
/// accepts rather than work it has finished.
const START_MAPPING_UPDATE_SUCCESS: u16 = 202;

/// The `ExecutionStageActivity` of a mapping update run. Source:
/// `smithy_query(query="shape",shape="ExecutionStageActivity")` → `values`.
const EXECUTION_ACTIVITY_MAPPING_UPDATE: &str = "MAPPING_UPDATE";

/// The one sentence the service answers for a start refused because the stage ahead of it
/// has not finished: fixed text, with no part taken from the request.
const PREVIOUS_STAGE_INCOMPLETE_MESSAGE: &str =
    "The previous stage did not complete successfully; unable to start a new job.";

/// A `constructType` in the modelled
/// `^AWS::([A-Z\d]){2,10}::[a-zA-Z\d]{2,47}$` shape
/// (`smithy_query(query="shape",shape="StartNetworkMigrationMappingUpdateConstruct")` →
/// `constructType`).
const CONSTRUCT_TYPE: &str = "AWS::EC2::VPC";

/// `StartNetworkMigrationMappingUpdate` for `definition_id`/`execution_id` with whatever
/// `updates` names beyond the two required ids.
async fn start_mapping_update(
    mgn: &Mgn,
    definition_id: &str,
    execution_id: &str,
    updates: &Value,
) -> (u16, Value) {
    let mut request = json!({
        "networkMigrationDefinitionID": definition_id,
        "networkMigrationExecutionID": execution_id,
    });
    if let Some(members) = updates.as_object() {
        for (member, value) in members {
            request[member] = value.clone();
        }
    }
    mgn.call(START_MAPPING_UPDATE, &request).await
}

/// `ListNetworkMigrationMappingUpdates` with whatever members `extra` carries beyond the two
/// required ids.
async fn list_mapping_updates(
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
    mgn.call(LIST_MAPPING_UPDATES, &request).await
}

/// The `items` of a listing that must succeed.
async fn items(
    mgn: &Mgn,
    case: &str,
    definition_id: &str,
    execution_id: &str,
    extra: Value,
) -> Vec<Value> {
    let (status, body) = list_mapping_updates(mgn, definition_id, execution_id, extra).await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListNetworkMigrationMappingUpdates expected 200, got {status} with {body:?}"
    );
    body["items"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: no items array in {body:?}"))
        .clone()
}

fn job_id_at(case: &str, item: &Value) -> String {
    item["jobID"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no jobID in {item:?}"))
        .to_string()
}

/// Move the clock past the instant a job's work is due to have finished, so nothing is in
/// flight for its execution any more. Rewinding the stored instant is the only way there:
/// waiting for it would make the test's outcome depend on how fast the host runs.
fn finish_mapping_job(mgn: &Mgn, job_id: &str) {
    let store = mgn.store();
    let mut guard = store.lock();
    let job = guard
        .network_migration_mapping_jobs
        .get_mut(job_id)
        .expect("the started mapping job is in the store");
    job.completes_at = SystemTime::now() - Duration::from_secs(1);
}

/// The same, for a mapping UPDATE job.
fn finish_mapping_update_job(mgn: &Mgn, job_id: &str) {
    let store = mgn.store();
    let mut guard = store.lock();
    let job = guard
        .network_migration_mapping_update_jobs
        .get_mut(job_id)
        .expect("the started mapping update job is in the store");
    job.completes_at = SystemTime::now() - Duration::from_secs(1);
}

/// A definition whose staged execution has a COMPLETED mapping run: the state a mapping
/// update applies its modifications to. Answers the definition and execution ids.
async fn mapped_execution(mgn: &Mgn, case: &str, name: &str) -> (String, String) {
    let definition_id = create_definition(mgn, case, name).await;
    let execution_id = execution_id_of(case, &staged_execution(mgn, case, &definition_id).await);
    let (status, started) = start_mapping(mgn, &definition_id, &execution_id, None).await;
    assert_eq!(
        status, START_MAPPING_SUCCESS,
        "case {case:?}: StartNetworkMigrationMapping expected {START_MAPPING_SUCCESS}, got {status} with {started:?}"
    );
    finish_mapping_job(mgn, &job_id_of(case, &started));
    (definition_id, execution_id)
}

/// The class a mapping update spans: the request members the model declares for the updates
/// it applies (`smithy_query(query="closure",
/// operation="StartNetworkMigrationMappingUpdate")` → `constructs`, `segments`), each with
/// one of the operation-union members the model declares for it — no updates at all, a
/// segment update, a construct update, a construct created under a segment created in the
/// same request, and several of each at once.
fn update_cases() -> Vec<(String, Value, usize, usize)> {
    let segment = uuid_shaped(0x5e6);
    let construct = uuid_shaped(0xc07);
    vec![
        ("no updates named".to_string(), json!({}), 0, 0),
        (
            "an empty constructs list".to_string(),
            json!({"constructs": []}),
            0,
            0,
        ),
        (
            "one segment update".to_string(),
            json!({"segments": [{
                "segmentID": segment,
                "operation": {"update": {"name": "production-vpc", "description": "the mapped VPC"}},
            }]}),
            0,
            1,
        ),
        (
            "one segment delete".to_string(),
            json!({"segments": [{"segmentID": segment, "operation": {"delete": {}}}]}),
            0,
            1,
        ),
        (
            "one construct update".to_string(),
            json!({"constructs": [{
                "segmentID": segment,
                "constructID": construct,
                "constructType": CONSTRUCT_TYPE,
                "operation": {"update": {"name": "vpc-a", "excluded": false}},
            }]}),
            1,
            0,
        ),
        (
            "a construct created under a segment created in the same request".to_string(),
            json!({
                "segments": [{
                    "segmentLogicalID": "nmdNewSegment",
                    "operation": {"create": {"name": "new-segment", "description": "created here"}},
                }],
                "constructs": [{
                    "segmentLogicalID": "nmdNewSegment",
                    "constructLogicalID": "NewVpc",
                    "constructType": CONSTRUCT_TYPE,
                    "operation": {"create": {"name": "new-vpc"}},
                }],
            }),
            1,
            1,
        ),
        (
            "several updates of each kind".to_string(),
            json!({
                "segments": [
                    {"segmentID": segment, "operation": {"update": {"targetAccount": EMULATOR_ACCOUNT}}},
                    {"segmentLogicalID": "nmdSecond", "operation": {"create": {"name": "second"}}},
                ],
                "constructs": [
                    {
                        "segmentID": segment,
                        "constructID": construct,
                        "constructType": CONSTRUCT_TYPE,
                        "operation": {"delete": {}},
                    },
                    {
                        "segmentID": segment,
                        "constructID": uuid_shaped(0xc08),
                        "constructType": CONSTRUCT_TYPE,
                        "operation": {"updateV2": {"name": "renamed", "propertiesToDelete": ["cidr"]}},
                    },
                ],
            }),
            2,
            2,
        ),
    ]
}

/// Every start records a job under the execution it runs, with the updates it was asked to
/// apply, moves that execution onto the mapping-update activity, and is read back through
/// the listing — and the same request again, while that job is running, answers the job it
/// started rather than a second one.
#[tokio::test]
async fn a_mapping_update_start_records_a_job_read_back_by_the_listing() {
    let mgn = Mgn::new();

    for (index, (case, updates, constructs, segments)) in update_cases().into_iter().enumerate() {
        let case = case.as_str();
        let (definition_id, execution_id) =
            mapped_execution(&mgn, case, &format!("mapping-update-plan-{index}")).await;

        let (status, started) =
            start_mapping_update(&mgn, &definition_id, &execution_id, &updates).await;
        assert_eq!(
            status, START_MAPPING_UPDATE_SUCCESS,
            "case {case:?}: StartNetworkMigrationMappingUpdate expected {START_MAPPING_UPDATE_SUCCESS}, got {status} with {started:?}"
        );
        let job_id = job_id_of(case, &started);
        assert!(
            is_uuid_shaped(&job_id),
            "case {case:?}: jobID must match the modelled NetworkMigrationJobID pattern, got {job_id:?}"
        );

        // The job is state, not a value computed for the answer: it is stored under the
        // execution it runs, with the updates the request stated.
        {
            let store = mgn.store();
            let guard = store.lock();
            let jobs = guard.network_migration_mapping_update_jobs_of(
                EMULATOR_ACCOUNT,
                &definition_id,
                &execution_id,
            );
            assert_eq!(
                jobs.len(),
                1,
                "case {case:?}: exactly one mapping update job must be recorded for the execution, got {jobs:?}"
            );
            let job = jobs[0];
            assert_eq!(
                job.job_id, job_id,
                "case {case:?}: the stored job must be the one the answer named, got {:?}",
                job.job_id
            );
            assert_eq!(
                job.constructs.len(),
                constructs,
                "case {case:?}: the stored job must carry the request's construct updates, got {:?}",
                job.constructs
            );
            assert_eq!(
                job.segments.len(),
                segments,
                "case {case:?}: the stored job must carry the request's segment updates, got {:?}",
                job.segments
            );
            // The work the job runs is owed at a later instant, so a caller reading the job
            // straight after this call still sees it running.
            assert!(
                job.completes_at > job.created_at,
                "case {case:?}: the mapping update work must take a non-zero span, got {:?} to {:?}",
                job.created_at,
                job.completes_at
            );
            assert_eq!(
                job.status(job.created_at),
                JOB_STATUS_STARTED,
                "case {case:?}: a running job's status must be STARTED, got {:?}",
                job.status(job.created_at)
            );
            assert_eq!(
                job.ended_at(job.created_at),
                None,
                "case {case:?}: a running job has not ended, got {:?}",
                job.ended_at(job.created_at)
            );
            assert_eq!(
                job.status(job.completes_at),
                JOB_STATUS_SUCCEEDED,
                "case {case:?}: a finished job's status must be SUCCEEDED, got {:?}",
                job.status(job.completes_at)
            );
            assert_eq!(
                job.ended_at(job.completes_at),
                Some(job.completes_at),
                "case {case:?}: a finished job ended when its work was due, got {:?}",
                job.ended_at(job.completes_at)
            );
        }

        // Round trip: the listing reports the job this start recorded, with the members the
        // model declares for it.
        let listed = items(&mgn, case, &definition_id, &execution_id, json!({})).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: the listing must report the one job the start recorded, got {listed:?}"
        );
        let item = &listed[0];
        assert_eq!(
            job_id_at(case, item),
            job_id,
            "case {case:?}: the listed job must be the one the start answered, got {item:?}"
        );
        assert_eq!(
            item["networkMigrationExecutionID"].as_str(),
            Some(execution_id.as_str()),
            "case {case:?}: the item must name the execution the job ran for, got {item:?}"
        );
        assert_eq!(
            item["networkMigrationDefinitionID"].as_str(),
            Some(definition_id.as_str()),
            "case {case:?}: the item must name the definition the execution belongs to, got {item:?}"
        );
        assert!(
            reported_instant(&item["createdAt"]).is_some(),
            "case {case:?}: createdAt must be an epoch-seconds number, got {item:?}"
        );
        assert_eq!(
            item["status"].as_str(),
            Some(JOB_STATUS_STARTED),
            "case {case:?}: a job whose work is still due must be reported STARTED, got {item:?}"
        );
        assert_eq!(
            reported_instant(&item["endedAt"]),
            None,
            "case {case:?}: a running job reports no endedAt, got {item:?}"
        );

        // Round trip: the execution the run belongs to now reports the activity this call
        // started, through the implemented reader.
        let execution = staged_execution(&mgn, case, &definition_id).await;
        for (member, expected) in [
            ("status", EXECUTION_STATUS_STARTED),
            ("stage", EXECUTION_STAGE_MAPPING),
            ("activity", EXECUTION_ACTIVITY_MAPPING_UPDATE),
        ] {
            assert_eq!(
                execution[member].as_str(),
                Some(expected),
                "case {case:?}: {member} must be {expected:?} once the mapping update started, got {:?}",
                execution[member]
            );
        }

        // The operation is `@idempotent` and models no idempotency token: the same request
        // again, while that job is running, answers the job it started.
        let (status, again) =
            start_mapping_update(&mgn, &definition_id, &execution_id, &updates).await;
        assert_eq!(
            status, START_MAPPING_UPDATE_SUCCESS,
            "case {case:?}: the retry expected {START_MAPPING_UPDATE_SUCCESS}, got {status} with {again:?}"
        );
        assert_eq!(
            job_id_of(case, &again),
            job_id,
            "case {case:?}: the retry must answer the job the first call started, got {again:?}"
        );
        assert_eq!(
            items(&mgn, case, &definition_id, &execution_id, json!({})).await,
            listed,
            "case {case:?}: the retry must record no second job"
        );
    }
}

/// The listing reports every job recorded for the execution in start order, `filters.jobIDs`
/// narrows it to the ids it names, and a read changes nothing a later caller sees.
#[tokio::test]
async fn the_listing_reports_the_jobs_recorded_for_the_execution_and_honours_the_job_id_filter() {
    let mgn = Mgn::new();
    let case = "three mapping updates of one execution";
    let (definition_id, execution_id) = mapped_execution(&mgn, case, "mapping-update-listing").await;
    let jobs = started_updates(&mgn, case, &definition_id, &execution_id, 3).await;

    let listed = items(&mgn, case, &definition_id, &execution_id, json!({})).await;
    assert_eq!(
        listed.iter().map(|item| job_id_at(case, item)).collect::<Vec<_>>(),
        jobs,
        "case {case:?}: the jobs must be listed in the order they were started, got {listed:?}"
    );
    for (index, item) in listed.iter().enumerate() {
        // The earlier jobs' work is done; only the last one started is still running, so
        // the status and `endedAt` follow from the stored instants rather than from the
        // order of the reads.
        let last = index + 1 == listed.len();
        assert_eq!(
            item["status"].as_str(),
            Some(if last { JOB_STATUS_STARTED } else { JOB_STATUS_SUCCEEDED }),
            "case {case:?} job {index}: status must follow the job's instants, got {item:?}"
        );
        assert_eq!(
            reported_instant(&item["endedAt"]).is_some(),
            !last,
            "case {case:?} job {index}: endedAt is reported exactly for a job whose work is done, got {item:?}"
        );
    }

    // A read changes nothing a later caller sees.
    let again = items(&mgn, case, &definition_id, &execution_id, json!({})).await;
    assert_eq!(
        again, listed,
        "case {case:?}: a second listing must answer the same page, got {again:?}"
    );

    // Source of the filter member: `smithy_query(query="shape",
    // shape="ListNetworkMigrationMappingUpdatesFilters")` → `jobIDs`.
    let cases: Vec<(String, Value, Vec<String>)> = vec![
        ("no filters".to_string(), json!({}), jobs.clone()),
        (
            "an empty filter structure".to_string(),
            json!({"filters": {}}),
            jobs.clone(),
        ),
        (
            "an empty jobIDs list".to_string(),
            json!({"filters": {"jobIDs": []}}),
            jobs.clone(),
        ),
        (
            "one job named".to_string(),
            json!({"filters": {"jobIDs": [jobs[1]]}}),
            vec![jobs[1].clone()],
        ),
        (
            "two jobs named, in the other order".to_string(),
            json!({"filters": {"jobIDs": [jobs[2], jobs[0]]}}),
            vec![jobs[0].clone(), jobs[2].clone()],
        ),
        (
            "a job of no execution".to_string(),
            json!({"filters": {"jobIDs": [uuid_shaped(0xfeed)]}}),
            Vec::new(),
        ),
    ];
    for (case, extra, expected) in cases {
        let case = case.as_str();
        let listed = items(&mgn, case, &definition_id, &execution_id, extra).await;
        assert_eq!(
            listed.iter().map(|item| job_id_at(case, item)).collect::<Vec<_>>(),
            expected,
            "case {case:?}: the filter must select exactly the named jobs, in start order, got {listed:?}"
        );
    }

    // The jobs of ANOTHER execution are not this execution's.
    let (other_definition, other_execution) =
        mapped_execution(&mgn, "another execution", "mapping-update-listing-other").await;
    assert!(
        items(
            &mgn,
            "another execution",
            &other_definition,
            &other_execution,
            json!({})
        )
        .await
        .is_empty(),
        "an execution nothing ran a mapping update for must be listed no jobs"
    );
}

/// Start `count` mapping updates of one execution, finishing each but the last, and answer
/// their `jobID`s in the order they were started. Each start asks for its own update, so no
/// one of them is the `@idempotent` retry of another.
async fn started_updates(
    mgn: &Mgn,
    case: &str,
    definition_id: &str,
    execution_id: &str,
    count: usize,
) -> Vec<String> {
    let mut jobs: Vec<String> = Vec::new();
    for index in 0..count {
        if let Some(previous) = jobs.last() {
            finish_mapping_update_job(mgn, previous);
        }
        let updates = json!({"segments": [{
            "segmentID": uuid_shaped(0x100 + u32::try_from(index).unwrap_or_default()),
            "operation": {"update": {"name": format!("segment-{index}")}},
        }]});
        let (status, body) = start_mapping_update(mgn, definition_id, execution_id, &updates).await;
        assert_eq!(
            status, START_MAPPING_UPDATE_SUCCESS,
            "case {case:?}: mapping update start {index} expected {START_MAPPING_UPDATE_SUCCESS}, got {status} with {body:?}"
        );
        jobs.push(job_id_of(case, &body));
    }
    jobs
}

/// Following `nextToken` sees every job exactly once, whatever page size the caller asks
/// for, and a token this service never issued is refused.
#[tokio::test]
async fn the_listing_pages_without_repeating_or_dropping_jobs() {
    let mgn = Mgn::new();
    let case = "paging";
    let (definition_id, execution_id) = mapped_execution(&mgn, case, "mapping-update-paging").await;
    let jobs = started_updates(&mgn, case, &definition_id, &execution_id, 4).await;

    for page_size in 1..=5usize {
        let case = format!("maxResults {page_size}");
        let case = case.as_str();
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        // One request per page plus one: a page size that covers the selection answers no
        // token at all, so the loop cannot run away.
        for _ in 0..=jobs.len() {
            let mut extra = json!({"maxResults": page_size});
            if let Some(token) = token.as_deref() {
                extra["nextToken"] = json!(token);
            }
            let (status, body) =
                list_mapping_updates(&mgn, &definition_id, &execution_id, extra).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200, got {status} with {body:?}"
            );
            let page = body["items"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: no items array in {body:?}"))
                .clone();
            assert!(
                page.len() <= page_size,
                "case {case:?}: a page must hold at most maxResults jobs, got {page:?}"
            );
            seen.extend(page.iter().map(|item| job_id_at(case, item)));
            token = body["nextToken"].as_str().map(str::to_string);
            if token.is_none() {
                break;
            }
        }
        assert!(
            token.is_none(),
            "case {case:?}: following the tokens must end, got {token:?}"
        );
        assert_eq!(
            seen, jobs,
            "case {case:?}: paging must see every job exactly once, in start order, got {seen:?}"
        );
    }

    // Each published bound of the modelled `MaxResultsType` range (1..1000) is accepted: the
    // lower one is a page of one, the upper one more than the selection holds, so it answers
    // every job at once with no token.
    for page_size in [1usize, 1000] {
        let case = format!("published bound maxResults {page_size}");
        let case = case.as_str();
        let (status, body) = list_mapping_updates(
            &mgn,
            &definition_id,
            &execution_id,
            json!({"maxResults": page_size}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a maxResults on a published bound must be accepted, got {status} with {body:?}"
        );
        let page = body["items"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: no items array in {body:?}"))
            .clone();
        assert_eq!(
            page.len(),
            page_size.min(jobs.len()),
            "case {case:?}: the page must hold as many jobs as the smaller of the page size and the selection, got {page:?}"
        );
        assert_eq!(
            body["nextToken"].as_str().is_some(),
            page_size < jobs.len(),
            "case {case:?}: a token is issued exactly when jobs remain, got {:?}",
            body["nextToken"]
        );
    }

    // A value outside the modelled range is refused at the boundary, ahead of the handler.
    for page_size in [0usize, 1001] {
        let (status, body) = list_mapping_updates(
            &mgn,
            &definition_id,
            &execution_id,
            json!({"maxResults": page_size}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {page_size:?}: a maxResults outside the modelled range expected 400, got {status} with {body:?}"
        );
    }

    // A string this service never issued is not a cursor.
    for token in ["not-a-token", "mgn-network-migration-mappings-whatever"] {
        let (status, body) = list_mapping_updates(
            &mgn,
            &definition_id,
            &execution_id,
            json!({"nextToken": token}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {token:?}: an unissued token expected 400, got {status} with {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {token:?}: an unissued token expected ValidationException, got {body:?}"
        );
    }
}

/// A call naming a definition or an execution the account holds no record of is refused with
/// 404 `ResourceNotFoundException`, naming the kind and the id that was missing — by the
/// listing and by the start alike, and the start records nothing.
#[tokio::test]
async fn both_operations_refuse_a_definition_or_execution_no_record_is_held_of() {
    let mgn = Mgn::new();
    let (first, first_execution) = mapped_execution(&mgn, "first definition", "update-404-a").await;
    let (_second, second_execution) =
        mapped_execution(&mgn, "second definition", "update-404-b").await;

    let unknown_definition = "nmd-zzzzzzzzzzzzzzzzz";
    let unknown_execution = uuid_shaped(0xbeef);
    let cases = [
        (
            "a definition no account holds",
            unknown_definition.to_string(),
            first_execution.clone(),
            "NetworkMigrationDefinition",
            unknown_definition.to_string(),
        ),
        (
            "an execution no definition holds",
            first.clone(),
            unknown_execution.clone(),
            "NetworkMigrationExecution",
            unknown_execution.clone(),
        ),
        (
            "an execution of another definition of this account",
            first.clone(),
            second_execution.clone(),
            "NetworkMigrationExecution",
            second_execution.clone(),
        ),
    ];

    for (case, definition_id, execution_id, resource_type, resource_id) in cases {
        for (operation, (status, body)) in [
            (
                "ListNetworkMigrationMappingUpdates",
                list_mapping_updates(&mgn, &definition_id, &execution_id, json!({})).await,
            ),
            (
                "StartNetworkMigrationMappingUpdate",
                start_mapping_update(&mgn, &definition_id, &execution_id, &json!({})).await,
            ),
        ] {
            assert_eq!(
                status, 404,
                "case {case:?} on {operation}: expected 404, got {status} with {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {case:?} on {operation}: expected ResourceNotFoundException, got {body:?}"
            );
            assert_eq!(
                body["resourceType"].as_str(),
                Some(resource_type),
                "case {case:?} on {operation}: resourceType must name the missing kind, got {:?}",
                body["resourceType"]
            );
            assert_eq!(
                body["message"].as_str(),
                Some(format!("{resource_type} with Id: '{resource_id}' was not found").as_str()),
                "case {case:?} on {operation}: message must name the kind and the id, got {:?}",
                body["message"]
            );
        }
    }

    // The refused starts recorded nothing: the execution they named is listed no jobs.
    assert!(
        items(&mgn, "after the refusals", &first, &first_execution, json!({}))
            .await
            .is_empty(),
        "a refused start must record no mapping update job"
    );
}

/// A start that would run while other work of the same execution is in flight, that asks for
/// other updates than the job in flight applies, or that names an execution whose mapping has
/// not completed, is refused with 409 `ConflictException` and records nothing.
#[tokio::test]
async fn a_mapping_update_start_refuses_work_the_execution_cannot_take() {
    let mgn = Mgn::new();

    // An execution whose mapping run has not completed has no generated mappings to modify.
    let case = "no mapping has completed";
    let definition_id = create_definition(&mgn, case, "mapping-update-unmapped").await;
    let execution_id = execution_id_of(case, &staged_execution(&mgn, case, &definition_id).await);
    let (status, body) = start_mapping_update(&mgn, &definition_id, &execution_id, &json!({})).await;
    assert_eq!(
        status, 409,
        "case {case:?}: expected 409, got {status} with {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ConflictException",
        "case {case:?}: expected ConflictException, got {body:?}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(PREVIOUS_STAGE_INCOMPLETE_MESSAGE),
        "case {case:?}: message must word the stage that has not finished, got {:?}",
        body["message"]
    );

    // A mapping run still in flight is work in flight: one execution runs one job at a time.
    let case = "the mapping run is still in flight";
    let (status, started) = start_mapping(&mgn, &definition_id, &execution_id, None).await;
    assert_eq!(
        status, START_MAPPING_SUCCESS,
        "case {case:?}: StartNetworkMigrationMapping expected {START_MAPPING_SUCCESS}, got {status} with {started:?}"
    );
    let mapping_job = job_id_of(case, &started);
    let (status, body) = start_mapping_update(&mgn, &definition_id, &execution_id, &json!({})).await;
    assert_eq!(
        status, 409,
        "case {case:?}: expected 409, got {status} with {body:?}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(JOB_IN_PROGRESS_MESSAGE),
        "case {case:?}: message must word the job already in progress, got {:?}",
        body["message"]
    );
    assert_eq!(
        body["resourceId"].as_str(),
        Some(execution_id.as_str()),
        "case {case:?}: resourceId must name the execution, got {:?}",
        body["resourceId"]
    );

    // With the mapping done, a start is served — and a SECOND start asking for other updates
    // while that one is running conflicts with the execution's state.
    finish_mapping_job(&mgn, &mapping_job);
    let case = "another update while one is running";
    let first_updates = json!({"segments": [{
        "segmentID": uuid_shaped(0xa1),
        "operation": {"update": {"name": "first"}},
    }]});
    let (status, started) =
        start_mapping_update(&mgn, &definition_id, &execution_id, &first_updates).await;
    assert_eq!(
        status, START_MAPPING_UPDATE_SUCCESS,
        "case {case:?}: the first start expected {START_MAPPING_UPDATE_SUCCESS}, got {status} with {started:?}"
    );
    let running = job_id_of(case, &started);
    let (status, body) = start_mapping_update(
        &mgn,
        &definition_id,
        &execution_id,
        &json!({"segments": [{
            "segmentID": uuid_shaped(0xa2),
            "operation": {"update": {"name": "second"}},
        }]}),
    )
    .await;
    assert_eq!(
        status, 409,
        "case {case:?}: expected 409, got {status} with {body:?}"
    );
    assert_eq!(
        error_code(&body),
        "ConflictException",
        "case {case:?}: expected ConflictException, got {body:?}"
    );

    // Nothing but the one running job was recorded by any of the refusals.
    let listed = items(&mgn, case, &definition_id, &execution_id, json!({})).await;
    assert_eq!(
        listed.iter().map(|item| job_id_at(case, item)).collect::<Vec<_>>(),
        vec![running.clone()],
        "case {case:?}: only the served start may have recorded a job, got {listed:?}"
    );

    // Once that job's work is done the execution takes the next update: the refusal is the
    // execution's state, not a permanent one.
    finish_mapping_update_job(&mgn, &running);
    let case = "after the running job finished";
    let (status, body) = start_mapping_update(
        &mgn,
        &definition_id,
        &execution_id,
        &json!({"segments": [{
            "segmentID": uuid_shaped(0xa2),
            "operation": {"update": {"name": "second"}},
        }]}),
    )
    .await;
    assert_eq!(
        status, START_MAPPING_UPDATE_SUCCESS,
        "case {case:?}: expected {START_MAPPING_UPDATE_SUCCESS}, got {status} with {body:?}"
    );
    assert_eq!(
        items(&mgn, case, &definition_id, &execution_id, json!({}))
            .await
            .len(),
        2,
        "case {case:?}: the execution must now hold both mapping update jobs"
    );
}
