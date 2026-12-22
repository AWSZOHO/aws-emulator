// SPDX-License-Identifier: CC0-1.0

//! What an action whose work the pipeline HANDS OVER publishes once that work reports
//! success — over the wire each service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test: when the pipeline hands an action's work to the party that
//! performs it, it allocates one artifact-store object per artifact the action's
//! declaration says it produces and states those locations in the job's
//! `data.outputArtifacts`; a result that FINISHES that action publishes exactly those
//! objects as the execution's artifacts of those names, so the action execution's
//! `output.outputArtifacts` carries one `ArtifactDetail` per declared output artifact —
//! named from the declaration, with `s3location` the object in the pipeline's
//! `artifactStore` the work was told to write — and the execution's LATER actions resolve
//! their input artifacts from them.
//!
//! `ActionExecutionOutput$outputArtifacts` is "details of output artifacts of the action
//! that correspond to the action execution" and `ArtifactDetail$name` is "the artifact
//! object name for the action execution"
//! (`smithy_query query="shape" shape="ActionExecutionOutput,ArtifactDetail"`).
//!
//! The rows differ along what the rule generalises over: how many output artifacts the
//! action declares (none, one, several) and the characters their names carry — never the
//! provider that performs the work, because the party reporting the result is what the
//! rule is about. The second test closes the loop the first one opens: a LATER stage
//! consumes what the published entry names, and the bytes the work wrote are delivered.
//!
//! The harness is `tests/all/execution_engine.rs`'s, so the artifact store is the real
//! emulated Amazon S3 service and every assertion goes through the router.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::execution_engine::{
    action_detail, artifact_bucket, creation_run, declaration, deploy_stage, wait_for_terminal,
    Emulator, WAIT,
};

/// How often a wait looks again.
const LOOK: Duration = Duration::from_millis(25);

/// The identity of the custom action type these pipelines run. Its category is `Source`
/// because the first stage of a pipeline must contain a source action, and its owner is
/// `Custom` because "PollForJobs is valid only for action types with Custom in the owner
/// field" — the plane on which a party outside this service reports an action's outcome.
const CATEGORY: &str = "Source";
/// See [`CATEGORY`].
const PROVIDER: &str = "ArtifactWorker";

/// The name every fixture gives its worker-performed action.
const WORK_ACTION: &str = "Work";

/// The stage that holds it.
const WORK_STAGE: &str = "Source";

/// The bytes the worker writes as the artifact it produces, one per artifact name so a
/// row carrying several proves each entry locates its OWN object.
fn produced_bytes(name: &str) -> Vec<u8> {
    format!("the bytes the worker wrote for {name}").into_bytes()
}

/// Register the custom action type a worker polls for: a poll is served only for an
/// action type this account registered.
///
/// The artifact counts are the ones `ArtifactDetails` is modelled for
/// (`@range(min: 0, max: 5)`, `smithy_query query="shape" shape="ArtifactDetails"`), so
/// every row's declaration fits the bound the type publishes.
async fn register(emulator: &Emulator) {
    emulator
        .ok(
            "CreateCustomActionType",
            &json!({
                "category": CATEGORY,
                "provider": PROVIDER,
                "version": "1",
                "inputArtifactDetails": {"minimumCount": 0, "maximumCount": 5},
                "outputArtifactDetails": {"minimumCount": 0, "maximumCount": 5},
            }),
        )
        .await;
}

/// The action type of [`register`].
fn action_type() -> Value {
    json!({
        "category": CATEGORY,
        "owner": "Custom",
        "provider": PROVIDER,
        "version": "1",
    })
}

/// The stage holding the worker-performed action, declaring `outputs` as the artifacts
/// it produces.
fn work_stage(outputs: &[&str]) -> Value {
    json!({
        "name": WORK_STAGE,
        "actions": [{
            "name": WORK_ACTION,
            "actionTypeId": action_type(),
            "configuration": {"ProjectName": "demo"},
            "outputArtifacts": outputs
                .iter()
                .map(|name| json!({"name": name}))
                .collect::<Vec<Value>>(),
        }],
    })
}

/// The approval stage a fixture that has nothing downstream carries, so the declaration
/// holds the non-`Source` stage it must have while nothing but the worker's own result
/// settles the action under test.
fn gate_stage() -> Value {
    json!({
        "name": "Gate",
        "actions": [{
            "name": "Approve",
            "actionTypeId": {
                "category": "Approval",
                "owner": "AWS",
                "provider": "Manual",
                "version": "1",
            },
        }],
    })
}

/// Poll until a job is served, answering its `(id, nonce)`.
async fn polled_job(emulator: &Emulator, case: &str) -> (String, String) {
    let deadline = Instant::now() + WAIT;
    loop {
        let polled = emulator
            .ok(
                "PollForJobs",
                &json!({"actionTypeId": action_type(), "maxBatchSize": 10}),
            )
            .await;
        if let Some(job) = polled["jobs"].as_array().and_then(|jobs| jobs.first()) {
            return (
                job["id"]
                    .as_str()
                    .unwrap_or_else(|| panic!("case {case:?}: a job carries its id, got {polled}"))
                    .to_string(),
                job["nonce"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a polled job carries its nonce, got {polled}")
                    })
                    .to_string(),
            );
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: no job was served within {WAIT:?}, last {polled}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Claim the job the execution queued and answer the `(name, bucket, key)` of each
/// artifact the job tells the worker to WRITE, in the order the job states them.
///
/// `JobData$outputArtifacts` is "the output of the job", which is where a worker learns
/// the bucket and key of every artifact it is to produce.
async fn claim_and_read_handed_locations(
    emulator: &Emulator,
    case: &str,
) -> (String, Vec<(String, String, String)>) {
    let (job_id, nonce) = polled_job(emulator, case).await;
    let details = emulator
        .ok("GetJobDetails", &json!({"jobId": job_id}))
        .await;
    let data = &details["jobDetails"]["data"];
    assert_eq!(
        data["pipelineContext"]["action"]["name"],
        json!(WORK_ACTION),
        "case {case:?}: the job served is the one queued for {WORK_ACTION}, got {details}"
    );
    let handed: Vec<(String, String, String)> = data["outputArtifacts"]
        .as_array()
        .unwrap_or_else(|| {
            panic!("case {case:?}: a job states the artifacts it is to produce, got {details}")
        })
        .iter()
        .map(|artifact| {
            let located = &artifact["location"]["s3Location"];
            (
                artifact["name"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a job artifact is named, got {artifact}")
                    })
                    .to_string(),
                located["bucketName"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a job artifact names its bucket, got {artifact}")
                    })
                    .to_string(),
                located["objectKey"]
                    .as_str()
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a job artifact names its key, got {artifact}")
                    })
                    .to_string(),
            )
        })
        .collect();
    emulator
        .ok("AcknowledgeJob", &json!({"jobId": job_id, "nonce": nonce}))
        .await;
    (job_id, handed)
}

/// The run of the worker-performed action, waited for until it reports `Succeeded`.
async fn succeeded_work(emulator: &Emulator, case: &str, pipeline: &str, execution: &str) -> Value {
    let deadline = Instant::now() + WAIT;
    loop {
        let detail = action_detail(emulator, pipeline, execution, WORK_ACTION).await;
        if detail["status"] == json!("Succeeded") {
            return detail;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the run of {WORK_ACTION} never reported Succeeded within {WAIT:?}, \
             last {detail}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// RULE: a succeeded action publishes one artifact detail per DECLARED output artifact,
/// named from the declaration and located at the object in the pipeline's artifact store
/// the work that produced it was handed.
#[tokio::test]
async fn a_succeeded_actions_output_artifacts_are_the_objects_its_work_was_handed() {
    // (case, the output artifacts the action declares) — the rows differ in how many
    // artifacts the declaration names and in the characters those names carry (an
    // `ArtifactName` is `^[a-zA-Z0-9_\-]+$`).
    let rows: Vec<(&str, Vec<&str>)> = vec![
        ("an action declaring no output artifact", vec![]),
        ("an action declaring one output artifact", vec!["Hashed"]),
        (
            "an action declaring several, one of them punctuated",
            vec!["Site_Content-2", "Report3"],
        ),
    ];

    for (index, (case, declared)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        register(&emulator).await;
        let pipeline = format!("worker-artifacts-{index}");
        emulator.unversioned_bucket(&artifact_bucket(&pipeline)).await;
        emulator
            .ok(
                "CreatePipeline",
                &declaration(
                    &pipeline,
                    json!([work_stage(&declared), gate_stage()]),
                    None,
                ),
            )
            .await;
        let execution = creation_run(&emulator, &pipeline).await;

        // The worker performs the job it was handed: it writes each artifact it was told
        // to produce, at the location the job states, and then reports the job done.
        let (job_id, handed) = claim_and_read_handed_locations(&emulator, case).await;
        assert_eq!(
            handed.len(),
            declared.len(),
            "case {case:?}: the job states one location per declared output artifact, got \
             {handed:?}"
        );
        for (name, bucket, key) in &handed {
            emulator
                .put_object(bucket, key, &produced_bytes(name))
                .await;
        }
        emulator
            .ok(
                "PutJobSuccessResult",
                &json!({
                    "jobId": job_id,
                    "executionDetails": {"summary": "the worker produced its artifacts"},
                }),
            )
            .await;

        let detail = succeeded_work(&emulator, case, &pipeline, &execution).await;
        let published = detail["output"]["outputArtifacts"]
            .as_array()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a settled run reports its output artifacts as a list, got \
                     {detail}"
                )
            })
            .clone();
        let names: Vec<&str> = published
            .iter()
            .map(|artifact| artifact["name"].as_str().unwrap_or_default())
            .collect();
        assert_eq!(
            names, declared,
            "case {case:?}: one entry per declared output artifact, named from the \
             declaration, got {detail}"
        );
        for (artifact, (name, bucket, key)) in published.iter().zip(handed.iter()) {
            assert_eq!(
                artifact["s3location"],
                json!({"bucket": bucket, "key": key}),
                "case {case:?}: the entry for {name:?} locates the object the work was \
                 handed, got {artifact}"
            );
            // ... and that object really holds the bytes the work wrote, so the entry is
            // a handle on what the action produced rather than a location nothing filled.
            let (status, body) = emulator.get_object(bucket, key).await;
            assert_eq!(
                (status, body),
                (200, produced_bytes(name)),
                "case {case:?}: the published location holds the artifact's bytes"
            );
        }

        // Reporting is not minting: a second read of the same run reports the same
        // entries rather than fresh locations.
        let again = action_detail(&emulator, &pipeline, &execution, WORK_ACTION).await;
        assert_eq!(
            again["output"]["outputArtifacts"], detail["output"]["outputArtifacts"],
            "case {case:?}: every read of one run reports the artifacts it published"
        );
    }
}

/// RULE (the other half): the published entries are what the execution's LATER actions
/// resolve their input artifacts from, so a stage downstream of a worker-performed action
/// consumes the object that worker wrote.
#[tokio::test]
async fn a_later_stage_consumes_what_the_worker_produced() {
    let emulator = Emulator::new();
    register(&emulator).await;
    let pipeline = "worker-artifacts-chained";
    let delivery = "worker-artifacts-delivery";
    let artifact = "Bundle";
    emulator.unversioned_bucket(&artifact_bucket(pipeline)).await;
    emulator.unversioned_bucket(delivery).await;
    emulator
        .ok(
            "CreatePipeline",
            &declaration(
                pipeline,
                json!([
                    work_stage(&[artifact]),
                    deploy_stage("Deploy", artifact, delivery, "delivered.bin", false),
                ]),
                None,
            ),
        )
        .await;
    let execution = creation_run(&emulator, pipeline).await;

    let case = "a stage downstream of a worker-performed action";
    let (job_id, handed) = claim_and_read_handed_locations(&emulator, case).await;
    let (name, bucket, key) = handed
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the job states where to write {artifact}"));
    emulator.put_object(&bucket, &key, &produced_bytes(&name)).await;
    emulator
        .ok("PutJobSuccessResult", &json!({"jobId": job_id}))
        .await;

    let settled = wait_for_terminal(&emulator, pipeline, &execution).await;
    assert_eq!(
        settled["pipelineExecution"]["status"],
        json!("Succeeded"),
        "case {case:?}: the downstream action resolves its input artifact from what the \
         worker produced, got {settled}"
    );
    let (status, delivered) = emulator.get_object(delivery, "delivered.bin").await;
    assert_eq!(
        (status, delivered),
        (200, produced_bytes(&name)),
        "case {case:?}: the delivered object is the one the worker wrote"
    );
    let detail = action_detail(&emulator, pipeline, &execution, "Dep").await;
    assert_eq!(
        detail["input"]["inputArtifacts"],
        json!([{"name": artifact, "s3location": {"bucket": bucket, "key": key}}]),
        "case {case:?}: the consuming run names the object it read, got {detail}"
    );
}
