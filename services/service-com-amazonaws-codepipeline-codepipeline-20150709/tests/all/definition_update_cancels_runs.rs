// SPDX-License-Identifier: CC0-1.0

//! What a change to a pipeline's DEFINITION does to the executions running under it —
//! end to end over the wire this service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test, asserted over a SET of inputs rather than one recorded case:
//! `PipelineExecution$status` documents `Cancelled` as "the pipeline's definition was
//! updated before the pipeline execution could be completed", so an `UpdatePipeline` that
//! REPLACES the stored structure ends every execution of that pipeline which had not
//! reached a terminal status — the stages they had not reached never run — while an
//! update that changes nothing (the structure the pipeline already has, submitted again)
//! overtakes nothing. A cancelled execution keeps reporting the pipeline VERSION it
//! started on, and the executions started after the update run the new one and reach
//! their own terminal status.
//!
//! The harness is the execution plane's own (`tests/all/execution_engine.rs`) plus the
//! approval helpers `tests/all/execution_turns_and_stops.rs` publishes, so a run can be
//! parked in flight across the update and every assertion goes through the router.

use serde_json::{json, Value};

use crate::execution_engine::{
    artifact_bucket, creation_run, declaration, deploy_stage, source_stage, status_of,
    wait_for_terminal, Emulator,
};
use crate::execution_turns_and_stops::{approval_action, published_token};

/// The bucket the source object of these pipelines lives in.
const SOURCE_BUCKET: &str = "update-cancel-source";

/// That object's key.
const SOURCE_KEY: &str = "source.zip";

/// The bytes it carries.
const PAYLOAD: &[u8] = b"the bytes of a run a definition change overtakes";

/// The artifact the source action produces.
const ARTIFACT: &str = "SourceArtifact";

/// The bucket the stage AFTER the gate delivers to, so whether that stage ran is
/// observable in the service that owns the object.
const DEPLOY_BUCKET: &str = "update-cancel-deploy";

/// The approval action every run parks at.
const APPROVAL: &str = "Approve";

/// The declaration of the pipeline these rows run: a source stage, a gate the run parks
/// at, and a deploy stage delivering `key` — so changing `key` changes the structure
/// without changing what the run has already done.
fn pipeline_declaration(pipeline: &str, key: &str, execution_mode: Option<&str>) -> Value {
    declaration(
        pipeline,
        json!([
            source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
            {"name": "Gate", "actions": [approval_action(APPROVAL, 1)]},
            deploy_stage("Deploy", ARTIFACT, DEPLOY_BUCKET, key, false),
        ]),
        execution_mode,
    )
}

/// What `GetPipelineExecution` reports for one execution.
async fn execution_of(emulator: &Emulator, pipeline: &str, execution: &str) -> Value {
    emulator
        .ok(
            "GetPipelineExecution",
            &json!({"pipelineName": pipeline, "pipelineExecutionId": execution}),
        )
        .await["pipelineExecution"]
        .clone()
}

/// The `status` `ListPipelineExecutions` reports for one execution.
async fn listed_status(emulator: &Emulator, pipeline: &str, execution: &str) -> Value {
    let listed = emulator
        .ok("ListPipelineExecutions", &json!({"pipelineName": pipeline}))
        .await;
    listed["pipelineExecutionSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|summary| summary["pipelineExecutionId"] == json!(execution))
        .map(|summary| summary["status"].clone())
        .unwrap_or_else(|| panic!("the listing holds {execution}, got {listed}"))
}

/// One row: the update sent while a run is parked at the gate.
struct Row {
    case: &'static str,
    /// The object key the deploy stage delivers to AFTER the update — equal to the one
    /// before it for the row whose update changes nothing.
    key_after: &'static str,
    /// Whether that update really replaces the structure, which is what overtakes a run.
    changes_the_definition: bool,
    /// `PipelineDeclaration$executionMode`, absent for the documented default.
    execution_mode: Option<&'static str>,
}

/// The key the deploy stage delivers to before any update.
const KEY_BEFORE: &str = "delivered.zip";

/// RULE: an update that replaces the structure cancels the executions running under the
/// one it replaced; an update that changes nothing leaves them running.
#[tokio::test]
async fn an_update_that_changes_the_definition_cancels_the_runs_under_it() {
    let rows = [
        Row {
            case: "an edited action configuration",
            key_after: "delivered-elsewhere.zip",
            changes_the_definition: true,
            execution_mode: None,
        },
        Row {
            case: "the same structure submitted again",
            key_after: KEY_BEFORE,
            changes_the_definition: false,
            execution_mode: None,
        },
        Row {
            case: "an edited configuration of a QUEUED pipeline",
            key_after: "delivered-queued.zip",
            changes_the_definition: true,
            execution_mode: Some("QUEUED"),
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let pipeline = format!("update-cancel-{index}");
        emulator.bucket(&artifact_bucket(&pipeline)).await;
        emulator.bucket(SOURCE_BUCKET).await;
        emulator.bucket(DEPLOY_BUCKET).await;
        emulator.put_object(SOURCE_BUCKET, SOURCE_KEY, PAYLOAD).await;
        emulator
            .ok(
                "CreatePipeline",
                &pipeline_declaration(&pipeline, KEY_BEFORE, row.execution_mode),
            )
            .await;

        // The run the creation started, parked at the gate: it is in flight, has not
        // reached the stage after the gate, and runs version 1 of the definition.
        let execution = creation_run(&emulator, &pipeline).await;
        let token = published_token(&emulator, &pipeline, APPROVAL, case).await;
        let before = execution_of(&emulator, &pipeline, &execution).await;
        assert_eq!(
            (before["status"].clone(), before["pipelineVersion"].clone()),
            (json!("InProgress"), json!(1)),
            "case {case:?}: the run under test is in flight on version 1, got {before}"
        );

        let updated = emulator
            .ok(
                "UpdatePipeline",
                &pipeline_declaration(&pipeline, row.key_after, row.execution_mode),
            )
            .await;
        assert_eq!(
            updated["pipeline"]["version"],
            json!(if row.changes_the_definition { 2 } else { 1 }),
            "case {case:?}: an update replaces the structure only where it differs, got \
             {updated}"
        );

        let after = execution_of(&emulator, &pipeline, &execution).await;
        if row.changes_the_definition {
            assert_eq!(
                after["status"],
                json!("Cancelled"),
                "case {case:?}: the definition changed under the run, so it ends Cancelled, \
                 got {after}"
            );
            // It keeps reporting the version it STARTED on: the structure it ran is the
            // one it was started for, whatever the pipeline carries now.
            assert_eq!(
                after["pipelineVersion"],
                json!(1),
                "case {case:?}: a cancelled run keeps the version it started on, got {after}"
            );
            assert_eq!(
                listed_status(&emulator, &pipeline, &execution).await,
                json!("Cancelled"),
                "case {case:?}: the listing reports the same status as the read"
            );
            // Nothing past the gate ran, under either definition: neither delivery is
            // there.
            for key in [KEY_BEFORE, row.key_after] {
                let (delivered, _) = emulator.get_object(DEPLOY_BUCKET, key).await;
                assert_eq!(
                    delivered, 404,
                    "case {case:?}: a cancelled run delivers nothing to {key}"
                );
            }
            // And answering the gate it was parked at does not revive it.
            let (status, _) = emulator
                .cp(
                    "PutApprovalResult",
                    &json!({
                        "pipelineName": pipeline,
                        "stageName": "Gate",
                        "actionName": APPROVAL,
                        "token": token,
                        "result": {"summary": "approved after the update", "status": "Approved"},
                    }),
                )
                .await;
            assert!(
                (200..500).contains(&status),
                "case {case:?}: the approval is answered or refused, not faulted, got {status}"
            );
            assert_eq!(
                status_of(&emulator, &pipeline, &execution).await,
                "Cancelled",
                "case {case:?}: a cancelled run stays cancelled"
            );
        } else {
            assert_eq!(
                after["status"],
                json!("InProgress"),
                "case {case:?}: an update that changed nothing overtakes no run, got {after}"
            );
            // The run carries on: answering its gate takes it to its own terminal status
            // and its delivery is made.
            emulator
                .ok(
                    "PutApprovalResult",
                    &json!({
                        "pipelineName": pipeline,
                        "stageName": "Gate",
                        "actionName": APPROVAL,
                        "token": token,
                        "result": {"summary": "approved", "status": "Approved"},
                    }),
                )
                .await;
            let settled = wait_for_terminal(&emulator, &pipeline, &execution).await;
            assert_eq!(
                settled["pipelineExecution"]["status"],
                json!("Succeeded"),
                "case {case:?}: the run nothing overtook finishes, got {settled}"
            );
            let (delivered, _) = emulator.get_object(DEPLOY_BUCKET, KEY_BEFORE).await;
            assert_eq!(
                delivered, 200,
                "case {case:?}: the run nothing overtook delivered"
            );
        }

        // Whatever the update did to the run before it, the pipeline still runs: an
        // execution started now reaches its own terminal status on the version it starts
        // on, and delivers what that version declares.
        let started = emulator
            .ok("StartPipelineExecution", &json!({"name": pipeline}))
            .await["pipelineExecutionId"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let token = published_token(&emulator, &pipeline, APPROVAL, case).await;
        emulator
            .ok(
                "PutApprovalResult",
                &json!({
                    "pipelineName": pipeline,
                    "stageName": "Gate",
                    "actionName": APPROVAL,
                    "token": token,
                    "result": {"summary": "approved", "status": "Approved"},
                }),
            )
            .await;
        let settled = wait_for_terminal(&emulator, &pipeline, &started).await;
        assert_eq!(
            (
                settled["pipelineExecution"]["status"].clone(),
                settled["pipelineExecution"]["pipelineVersion"].clone(),
            ),
            (
                json!("Succeeded"),
                json!(if row.changes_the_definition { 2 } else { 1 }),
            ),
            "case {case:?}: the run started after the update runs the version it started \
             on, got {settled}"
        );
        let (delivered, _) = emulator.get_object(DEPLOY_BUCKET, row.key_after).await;
        assert_eq!(
            delivered, 200,
            "case {case:?}: the run after the update delivered what its version declares"
        );
    }
}
