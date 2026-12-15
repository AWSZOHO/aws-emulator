// SPDX-License-Identifier: CC0-1.0

//! How an execution ENTERS a stage, and what a start that follows another one does to the
//! run already in it — end to end over the wire the service speaks (`awsJson1_1`,
//! `POST /` with `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test: CROSSING into a stage is a step the engine owes the clock like
//! every other one, so a run the pipeline has just admitted is AT its first stage's
//! inbound boundary before it is inside that stage. A start that catches it there takes
//! the stage instead — `PipelineExecution$status` documents `Superseded` as "while this
//! pipeline execution was waiting for the next stage to be completed, a newer pipeline
//! execution advanced and continued through the pipeline instead" — so in the modes that
//! run one execution at a time it is the NEWER run that goes on, while `QUEUED` supersedes
//! nothing and a `PARALLEL` run waits for no other one at all. A run that has already
//! CROSSED into the stage is not waiting for anything and keeps it, which the second test
//! here pins; `tests/all/execution_entry_turn_taking.rs` covers the same rule at the
//! boundaries further in.
//!
//! The rows span exactly what the rule generalises over: the three `ExecutionMode`
//! values, against the two runs every one of these pipelines has — the one its creation
//! started (`TriggerType` `CreatePipeline`) and the one the test starts right after it.
//!
//! The harness comes from `tests/all/execution_engine.rs`, so these pipelines run their
//! real actions through the emulated S3 service and every assertion goes through the
//! router.

use serde_json::json;

use crate::execution_engine::{
    artifact_bucket, creation_run, declaration, deploy_stage, source_stage, status_of,
    wait_for_terminal, Emulator,
};

/// The bucket the source object lives in.
const SOURCE_BUCKET: &str = "entry-source";

/// The source object's key.
const SOURCE_KEY: &str = "source.zip";

/// The bucket the deploy action delivers into.
const DEPLOY_BUCKET: &str = "entry-deploy";

/// The artifact the source action produces.
const ARTIFACT: &str = "SourceArtifact";

/// The bytes the source object carries.
const PAYLOAD: &[u8] = b"the entry bytes";

/// RULE: a start that catches the run before it still AT the pipeline's first stage
/// boundary — the crossing into that stage is a step the clock owes — takes the stage
/// instead of waiting behind it, so in the modes that run one execution at a time the
/// earlier run is `Superseded` and the newer one runs the stage to the end; `QUEUED`
/// supersedes nothing and `PARALLEL` runs both, so there both reach `Succeeded`.
#[tokio::test]
async fn a_following_start_takes_a_boundary_the_run_before_it_has_not_crossed() {
    // (case, the executionMode declared, the status the run the CREATION started
    //  reaches, the status the following start reaches)
    let rows: Vec<(&str, Option<&str>, &str, &str)> = vec![
        (
            // "The default mode is SUPERSEDED" (`PipelineDeclaration$executionMode`), so
            // a declaration stating none is the same row as the one that states it.
            "the default mode",
            None,
            "Superseded",
            "Succeeded",
        ),
        ("SUPERSEDED", Some("SUPERSEDED"), "Superseded", "Succeeded"),
        ("QUEUED", Some("QUEUED"), "Succeeded", "Succeeded"),
        ("PARALLEL", Some("PARALLEL"), "Succeeded", "Succeeded"),
    ];

    for (case, mode, created_run_status, started_run_status) in rows {
        let emulator = Emulator::new();
        let pipeline = format!("entry-{}", case.to_lowercase().replace(' ', "-"));
        emulator.bucket(&artifact_bucket(&pipeline)).await;
        emulator.bucket(SOURCE_BUCKET).await;
        emulator.bucket(DEPLOY_BUCKET).await;
        emulator.put_object(SOURCE_BUCKET, SOURCE_KEY, PAYLOAD).await;
        let delivered = format!("{pipeline}.zip");
        emulator
            .ok(
                "CreatePipeline",
                &declaration(
                    &pipeline,
                    json!([
                        source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
                        deploy_stage("Deploy", ARTIFACT, DEPLOY_BUCKET, &delivered, false),
                    ]),
                    mode,
                ),
            )
            .await;
        // Creating a pipeline runs it once, and that run is still at its first stage's
        // inbound boundary: this start catches it there.
        let created = creation_run(&emulator, &pipeline).await;
        let started = emulator
            .ok("StartPipelineExecution", &json!({"name": pipeline}))
            .await["pipelineExecutionId"]
            .as_str()
            .expect("the start reports an execution id")
            .to_string();

        let answer = wait_for_terminal(&emulator, &pipeline, &started).await;
        assert_eq!(
            answer["pipelineExecution"]["status"],
            json!(started_run_status),
            "case {case:?}: expected the started run to reach {started_run_status}, got \
             {answer}"
        );
        let answer = wait_for_terminal(&emulator, &pipeline, &created).await;
        assert_eq!(
            answer["pipelineExecution"]["status"],
            json!(created_run_status),
            "case {case:?}: expected the run the creation started to reach \
             {created_run_status}, got {answer}"
        );
        // Whatever took the stage ran it to the end: the artifact is delivered.
        let (status, bytes) = emulator.get_object(DEPLOY_BUCKET, &delivered).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the run that took the stage delivers, got {status}"
        );
        assert_eq!(
            bytes, PAYLOAD,
            "case {case:?}: the delivered bytes must be the source bytes"
        );
    }
}

/// RULE, the other half: a run that has CROSSED into a stage is not superseded — a start
/// that arrives after it has entered waits at that boundary and runs afterwards, so both
/// reach `Succeeded`.
#[tokio::test]
async fn a_run_that_has_entered_the_stage_is_not_superseded() {
    let emulator = Emulator::new();
    let pipeline = "entry-entered";
    emulator.bucket(&artifact_bucket(pipeline)).await;
    emulator.bucket(SOURCE_BUCKET).await;
    emulator.bucket(DEPLOY_BUCKET).await;
    emulator.put_object(SOURCE_BUCKET, SOURCE_KEY, PAYLOAD).await;
    emulator
        .ok(
            "CreatePipeline",
            &declaration(
                pipeline,
                json!([
                    source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
                    deploy_stage("Deploy", ARTIFACT, DEPLOY_BUCKET, "entered.zip", false),
                ]),
                Some("SUPERSEDED"),
            ),
        )
        .await;
    // The run the creation started is let past the boundary and carried to its own
    // terminal status BEFORE anything else starts, so no start ever catches it waiting.
    let created = creation_run(&emulator, pipeline).await;
    wait_for_terminal(&emulator, pipeline, &created).await;
    assert_eq!(
        status_of(&emulator, pipeline, &created).await,
        "Succeeded",
        "the run the creation started runs when nothing catches it at the boundary"
    );

    let started = emulator
        .ok("StartPipelineExecution", &json!({"name": pipeline}))
        .await["pipelineExecutionId"]
        .as_str()
        .expect("the start reports an execution id")
        .to_string();
    let answer = wait_for_terminal(&emulator, pipeline, &started).await;
    assert_eq!(
        answer["pipelineExecution"]["status"],
        json!("Succeeded"),
        "a start that follows a finished run runs on its own, got {answer}"
    );
    assert_eq!(
        status_of(&emulator, pipeline, &created).await,
        "Succeeded",
        "the earlier run keeps the status it reached"
    );
}
