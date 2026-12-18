// SPDX-License-Identifier: CC0-1.0

//! What a start made while the run before it is still CROSSING into a stage does to that
//! run — end to end over the wire this service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`).
//!
//! The rule under test: **a run is superseded only where something was keeping it OUT of
//! the stage beyond the boundary** — the turn of that stage belonging to another run, or a
//! disabled crossing into it. `PipelineExecution$status` documents `Superseded` as "while
//! this pipeline execution was waiting for the next stage to be completed, a newer pipeline
//! execution advanced and continued through the pipeline instead", and a run crossing a
//! boundary nothing closes is not waiting for a stage to be completed: it is entering one,
//! so a start made inside that span queues BEHIND it and both runs run that stage. Which is
//! what lets a worker-driven run be observed at all: the run that gets the turn at the
//! custom action's stage is the one whose job a worker is handed, and its
//! `PutJobSuccessResult` carries that run to the terminal `Succeeded`, where a stop is
//! refused HTTP 400 `PipelineExecutionNotStoppableException` and changes nothing.
//!
//! The rows span what the rule generalises over: what closes the boundary the two runs meet
//! at (a disabled inbound transition, against nothing at all) and therefore which of them
//! gets the turn there. Neither row waits for the first run to cross before starting the
//! second — that is the only thing distinguishing this suite from
//! `tests/all/worker_driven_runs_and_stops.rs`, whose pipeline, custom action type and
//! waits it drives.

use serde_json::json;

use crate::execution_engine::{creation_run, status_of, Emulator};
use crate::worker_driven_runs_and_stops::{
    action_statuses, create_pipeline, not_stoppable_message, poll_for_job, stage_succeeded, start,
    stop, transition, wait_for_status, wait_until_every_run_has_run_its_source_stage, BUILD_STAGE,
};

/// RULE: a start made while the run before it is still crossing into a stage nothing holds
/// it out of does not displace that run — both runs run that stage — and the turn at the
/// boundary beyond goes to the newest run only where something closed it, the run it
/// overtook reaching `Superseded`. The run that gets the turn is the one the worker drives
/// to `Succeeded`, and a stop addressed at it afterwards is refused with AWS's statement
/// and leaves its status alone.
#[tokio::test]
async fn a_start_made_during_a_crossing_does_not_displace_the_run_that_is_crossing() {
    // (case, whether the custom action's stage is held closed while the runs catch up,
    //  which run gets the turn there, the status the other one holds)
    let rows: Vec<(&str, bool, usize, &str)> = vec![
        (
            "the build stage held closed while the runs catch up",
            true,
            1,
            "Superseded",
        ),
        (
            "nothing closing the boundary the runs meet at",
            false,
            0,
            "InProgress",
        ),
    ];

    for (row, (case, hold, driver_index, other_status)) in rows.into_iter().enumerate() {
        let emulator = Emulator::new();
        let pipeline = format!("crossing-{row}");
        let provider = format!("CrossingBuilder{row}");
        create_pipeline(&emulator, &pipeline, &provider).await;
        if hold {
            // Held before any run can reach it, so what this row asserts never depends on
            // how fast the host runs.
            transition(&emulator, &pipeline, false).await;
        }

        // The run the creation started, and the one started right behind it: NO wait, so
        // the start arrives while the run before it is still at the first stage's inbound
        // boundary with its crossing not yet due.
        let created = creation_run(&emulator, &pipeline).await;
        let started = start(&emulator, &pipeline).await;
        let runs = [created, started];

        // Neither is dropped at that open boundary: both runs run the source stage.
        wait_until_every_run_has_run_its_source_stage(&emulator, &pipeline, &runs, case).await;

        // The turn at the stage beyond goes to one of them, and what the other reports is
        // what the boundary was closed by.
        let driver = runs[driver_index].clone();
        let other = runs[1 - driver_index].clone();
        wait_for_status(&emulator, &pipeline, &other, other_status, case).await;
        assert!(
            stage_succeeded(&emulator, &pipeline, &other, "Source").await,
            "case {case:?}: the run that did not get the turn keeps the stage it ran, got {:?}",
            action_statuses(&emulator, &pipeline, &other, "Source").await
        );

        // Releasing a held boundary lets the run that kept the turn in, so the job a worker
        // is handed belongs to it either way.
        if hold {
            transition(&emulator, &pipeline, true).await;
        }
        let job = poll_for_job(&emulator, &provider, case).await;
        assert_eq!(
            job["data"]["pipelineContext"]["pipelineExecutionId"],
            json!(driver),
            "case {case:?}: the job belongs to the run that got the turn, got {job}"
        );
        let job_id = job["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a job carries an id: {job}"))
            .to_string();
        let nonce = job["nonce"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a dispatched job carries a nonce: {job}"))
            .to_string();
        emulator
            .ok("AcknowledgeJob", &json!({"jobId": job_id, "nonce": nonce}))
            .await;
        emulator
            .ok("PutJobSuccessResult", &json!({"jobId": job_id}))
            .await;

        // The worker's success retires the action, the stage and the run.
        wait_for_status(&emulator, &pipeline, &driver, "Succeeded", case).await;
        assert!(
            stage_succeeded(&emulator, &pipeline, &driver, BUILD_STAGE).await,
            "case {case:?}: the worker's result is the build stage's outcome, got {:?}",
            action_statuses(&emulator, &pipeline, &driver, BUILD_STAGE).await
        );

        // And a stop addressed at a run that is no longer in progress cannot be served,
        // whichever way it was asked for, while the run keeps the status it reached.
        for abandon in [true, false] {
            let (status, code, message, body) =
                stop(&emulator, &pipeline, &driver, abandon, "rejected").await;
            assert_eq!(
                (status, code.as_str()),
                (400, "PipelineExecutionNotStoppableException"),
                "case {case:?}: abandon={abandon}: a settled run is not stoppable, got {body}"
            );
            assert_eq!(
                message,
                not_stoppable_message(&driver, &pipeline),
                "case {case:?}: abandon={abandon}: the refusal carries AWS's statement"
            );
            assert_eq!(
                status_of(&emulator, &pipeline, &driver).await,
                "Succeeded",
                "case {case:?}: abandon={abandon}: the refused stop changed nothing"
            );
        }
    }
}
