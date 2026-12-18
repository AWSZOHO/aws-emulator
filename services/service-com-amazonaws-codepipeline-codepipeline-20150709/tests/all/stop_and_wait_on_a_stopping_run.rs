// SPDX-License-Identifier: CC0-1.0

//! What a SECOND stop does to a run that is already `Stopping` — end to end over the
//! wire this service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test, asserted over a SET of inputs rather than one recorded case: a
//! stop-and-wait COMPLETES the actions already in progress, so a run with one still in
//! flight stays `Stopping` until that action is answered, and a further stop of the mode
//! the run is already settling under is the DUPLICATED request the model declares its own
//! error for — HTTP 400 `DuplicatedStopRequestException`, whose sentence states that the
//! execution is already stopping, that the same request cannot be made again and that a
//! stop-and-abandon still can, with the `pipelineExecutionId` and the `pipelineName` taken
//! from the request. The refused call changes nothing: the run is still `Stopping` and its
//! action still `InProgress`. The remediation the sentence offers is real — an abandoning
//! stop of the same run is accepted and carries it to `Stopped`, abandoning the action it
//! was waiting for.
//!
//! The harness is the execution plane's own (`tests/all/execution_engine.rs`) plus the
//! approval helpers `tests/all/execution_turns_and_stops.rs` publishes, so the run parks
//! at an action that waits for a party outside this service and every assertion goes
//! through the router.

use serde_json::json;

use crate::execution_engine::{
    artifact_bucket, creation_run, declaration, deploy_stage, latest_execution, source_stage,
    status_of, wait_for_terminal, Emulator,
};
use crate::execution_turns_and_stops::{approval_action, published_token};

/// The bucket the source object of these pipelines lives in.
const SOURCE_BUCKET: &str = "stop-wait-source";

/// That object's key.
const SOURCE_KEY: &str = "source.zip";

/// The bytes it carries.
const PAYLOAD: &[u8] = b"the bytes of a run that is stopped twice";

/// The artifact the source action produces.
const ARTIFACT: &str = "SourceArtifact";

/// The bucket the last stage of these pipelines would deliver to.
const DEPLOY_BUCKET: &str = "stop-wait-deploy";

/// The approval action every row parks its run at.
const APPROVAL: &str = "Approve";

/// The message `DuplicatedStopRequestException` carries: fixed text with the two values
/// the REQUEST gave, spelled here as the independent expectation rather than read back
/// from the crate.
fn duplicated_stop_message(execution: &str, pipeline: &str) -> String {
    format!(
        "The execution with ID {execution} in {pipeline} is already in a stopping state. If \
         you already chose to stop and wait, you cannot make that request again. You can \
         choose to stop and abandon now, but be aware that this option can lead to failed \
         actions. If you already chose to stop and abandon, you cannot make that request \
         again."
    )
}

/// Stop `execution`, answering the HTTP status, the error code and the message (the code
/// and the message empty for an accepted stop).
async fn stop(
    emulator: &Emulator,
    pipeline: &str,
    execution: &str,
    abandon: bool,
) -> (u16, String, String) {
    let (status, body) = emulator
        .cp(
            "StopPipelineExecution",
            &json!({
                "pipelineName": pipeline,
                "pipelineExecutionId": execution,
                "abandon": abandon,
                "reason": "stopping the run under test",
            }),
        )
        .await;
    let code = body["__type"]
        .as_str()
        .unwrap_or_default()
        .rsplit(['#', ':'])
        .next()
        .unwrap_or_default()
        .to_string();
    let message = body["message"].as_str().unwrap_or_default().to_string();
    (status, code, message)
}

/// One row: what the pipeline whose run is stopped twice looks like.
struct Row {
    case: &'static str,
    /// Whether a stage follows the one holding the approval, so the row differs in
    /// whether the run had anything left to do when the stop arrived.
    stage_after_the_gate: bool,
    /// How many times the duplicated stop-and-wait is repeated, so the row differs in
    /// whether the refusal is stated once or again.
    repeats: usize,
}

/// RULE: while a stop-and-wait is completing an action that is still in progress, the run
/// is `Stopping`; a further stop-and-wait is refused `DuplicatedStopRequestException` and
/// changes nothing, while a stop-and-abandon is accepted and settles the run.
#[tokio::test]
async fn a_repeated_stop_and_wait_is_the_duplicated_request_and_an_abandon_is_not() {
    let rows = [
        Row {
            case: "a stage still ahead of the parked run",
            stage_after_the_gate: true,
            repeats: 1,
        },
        Row {
            case: "the gate as the run's last stage",
            stage_after_the_gate: false,
            repeats: 1,
        },
        Row {
            case: "the same stop-and-wait sent again and again",
            stage_after_the_gate: true,
            repeats: 3,
        },
    ];

    for (index, row) in rows.into_iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let pipeline = format!("stop-wait-{index}");
        emulator.bucket(&artifact_bucket(&pipeline)).await;
        emulator.bucket(SOURCE_BUCKET).await;
        emulator.bucket(DEPLOY_BUCKET).await;
        emulator.put_object(SOURCE_BUCKET, SOURCE_KEY, PAYLOAD).await;

        // The source stage every declaration begins with, then the stage holding the
        // approval, and — where the row asks for one — a stage the run would carry on to.
        let mut stages = vec![
            source_stage(SOURCE_BUCKET, SOURCE_KEY, ARTIFACT),
            json!({"name": "Gate", "actions": [approval_action(APPROVAL, 1)]}),
        ];
        if row.stage_after_the_gate {
            stages.push(deploy_stage(
                "Deploy",
                ARTIFACT,
                DEPLOY_BUCKET,
                &format!("{pipeline}.zip"),
                false,
            ));
        }
        emulator
            .ok("CreatePipeline", &declaration(&pipeline, json!(stages), None))
            .await;

        // The run the creation started, parked at the approval: its action is in progress
        // and waiting for a party outside this service, which is what the stop-and-wait
        // below has to complete.
        let execution = creation_run(&emulator, &pipeline).await;
        published_token(&emulator, &pipeline, APPROVAL, case).await;

        let (status, code, message) = stop(&emulator, &pipeline, &execution, false).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (200, "", ""),
            "case {case:?}: the first stop-and-wait is accepted"
        );
        assert_eq!(
            status_of(&emulator, &pipeline, &execution).await,
            "Stopping",
            "case {case:?}: a run with an action still in progress stays Stopping"
        );

        // Every repeat of the SAME stop is the duplicated request, and each one leaves the
        // run exactly as it was.
        for repeat in 0..row.repeats {
            let (status, code, message) = stop(&emulator, &pipeline, &execution, false).await;
            assert_eq!(
                (status, code.as_str()),
                (400, "DuplicatedStopRequestException"),
                "case {case:?} repeat {repeat}: a repeated stop-and-wait is the duplicated \
                 request, got {message:?}"
            );
            assert_eq!(
                message,
                duplicated_stop_message(&execution, &pipeline),
                "case {case:?} repeat {repeat}: the refusal carries AWS's statement"
            );
            assert_eq!(
                status_of(&emulator, &pipeline, &execution).await,
                "Stopping",
                "case {case:?} repeat {repeat}: the refused stop changed nothing"
            );
            assert_eq!(
                latest_execution(&emulator, &pipeline, APPROVAL).await["status"],
                json!("InProgress"),
                "case {case:?} repeat {repeat}: the action the stop waits for is untouched"
            );
        }

        // The remediation the refusal names is served: abandoning now is accepted, and the
        // run reaches the terminal `Stopped` with the action it was waiting for abandoned.
        let (status, code, message) = stop(&emulator, &pipeline, &execution, true).await;
        assert_eq!(
            (status, code.as_str(), message.as_str()),
            (200, "", ""),
            "case {case:?}: a stop-and-abandon of a stopping run is accepted"
        );
        let settled = wait_for_terminal(&emulator, &pipeline, &execution).await;
        assert_eq!(
            settled["pipelineExecution"]["status"],
            json!("Stopped"),
            "case {case:?}: the abandoning stop settles the run, got {settled}"
        );
        assert_eq!(
            latest_execution(&emulator, &pipeline, APPROVAL).await["status"],
            json!("Abandoned"),
            "case {case:?}: the abandoned action is left running nowhere"
        );

        // And a stop addressed at the run once it HAS stopped is the other refusal: there
        // is nothing in progress to stop any more.
        let (status, code, _) = stop(&emulator, &pipeline, &execution, false).await;
        assert_eq!(
            (status, code.as_str()),
            (400, "PipelineExecutionNotStoppableException"),
            "case {case:?}: a run that has stopped is not stoppable"
        );

        // Nothing past the gate ran: the delivery the stage after it would have made is
        // not there.
        if row.stage_after_the_gate {
            let (delivered, _) = emulator
                .get_object(DEPLOY_BUCKET, &format!("{pipeline}.zip"))
                .await;
            assert_eq!(
                delivered, 404,
                "case {case:?}: a stopped run delivers nothing"
            );
        }
    }
}
