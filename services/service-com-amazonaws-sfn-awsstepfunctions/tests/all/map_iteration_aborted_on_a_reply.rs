// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what an INLINE `Map` state's history reports about the
//! iterations a sibling iteration's failure caught IN FLIGHT, driven over this service's
//! own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! ONE rule, asserted over a table: **every iteration of a `Map` state that was still open
//! when the state failed records one `MapIterationAborted`, carrying the parent `Map`
//! state's name and the index of the item that iteration was handed — whichever call
//! started it, so an iteration an earlier call left waiting at an activity task is reported
//! aborted exactly as one the failing walk itself started is. The iteration that FAILED
//! records its own failure instead, no iteration records a success, and the `Task` state
//! each open iteration was waiting at is aborted rather than exited.**
//!
//! The rows differ along what the rule generalises over: how many items the state fans out
//! over, and which of them is the one whose worker reports the failure (the first, a middle
//! one, the last) — so what is asserted is the set of indexes reported aborted rather than
//! one recorded case.
//!
//! Nothing here asserts on how fast the host runs: every wait is for a CONDITION (a token
//! being handed out, an execution leaving `RUNNING`) under a generous deadline.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`,
//! `string`) is the one `state_machine_lifecycle` builds and the activity helpers are
//! `activity_tasks`'; `tests/all/main.rs` picks this file up, so each is reached through
//! `crate::<module>`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::activity_tasks::{create_activity, poll};
use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator,
};

/// How often a condition is looked at again, and how long it is waited for at all.
const POLL: Duration = Duration::from_millis(25);
/// See [`POLL`]: generous, because what is waited for is the CONDITION.
const DEADLINE: Duration = Duration::from_secs(60);

/// The name the workers below poll under, which the service only logs.
const WORKER: &str = "iteration-worker";

/// The `Map` state's own name, which every one of its iterations' events reports.
const MAP_STATE: &str = "Fan";

/// The error the worker reports for the one task it fails.
const ERROR: &str = "WorkerBroke";

/// The `Task` state that schedules a task of `activity_arn`.
fn activity_task(activity_arn: &str) -> Value {
    json!({
        "Type": "Task",
        "Resource": activity_arn,
        "TimeoutSeconds": 600,
        "End": true,
    })
}

/// A state machine whose one state is an INLINE `Map` over the items its input carries,
/// every item admitted at once, each iteration routed by its own item to a task of the
/// activity that TRIPS the failure or of the one that HOLDS its task.
fn definition(hold: &str, trip: &str) -> String {
    json!({
        "StartAt": MAP_STATE,
        "States": {
            MAP_STATE: {
                "Type": "Map",
                "ItemsPath": "$.items",
                "MaxConcurrency": 0,
                "ItemProcessor": {
                    "StartAt": "Which",
                    "States": {
                        "Which": {
                            "Type": "Choice",
                            "Choices": [{
                                "Variable": "$.trip",
                                "BooleanEquals": true,
                                "Next": "Trip",
                            }],
                            "Default": "Hold",
                        },
                        "Hold": activity_task(hold),
                        "Trip": activity_task(trip),
                    },
                },
                // A catcher naming the worker's own error, which the iterations the
                // failure caught in flight are reported under all the same: what the
                // catcher decides is where the EXECUTION goes next, not whether the
                // iterations that were stopped are reported.
                "Catch": [{ "ErrorEquals": [ERROR], "Next": "Recovered" }],
                "Next": "Recovered",
            },
            "Recovered": { "Type": "Pass", "End": true },
        },
    })
    .to_string()
}

/// The execution input of a run over `items` items, the one at `trips` routed to the
/// activity whose worker reports the failure.
fn input(items: i64, trips: i64) -> String {
    let listed: Vec<Value> = (0..items)
        .map(|id| json!({ "id": id, "trip": id == trips }))
        .collect();
    json!({ "items": listed }).to_string()
}

/// The `taskToken` of one task of `activity_arn`, polled for again until a worker is
/// handed one or [`DEADLINE`] passes.
async fn handed_a_task(emulator: &Emulator, case: &str, activity_arn: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let answer = poll(emulator, activity_arn, Some(WORKER)).await;
        if let Some(token) = answer.get("taskToken").and_then(Value::as_str) {
            return token.to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected a task to be handed out, got {answer:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// The events `execution_arn`'s history holds, in order.
async fn events(emulator: &Emulator, execution_arn: &str) -> Vec<Value> {
    let read = emulator
        .ok(
            "GetExecutionHistory",
            &json!({ "executionArn": execution_arn }),
        )
        .await;
    read.get("events")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an events list in {read:?}"))
        .clone()
}

/// The event types of `events`, in order.
fn kinds(events: &[Value]) -> Vec<String> {
    events.iter().map(|event| string(event, "type")).collect()
}

/// The `(name, index)` pairs the events of type `event_type` report through their own
/// detail member `details`.
fn iterations(events: &[Value], event_type: &str, details: &str) -> Vec<(String, i64)> {
    events
        .iter()
        .filter(|event| string(event, "type") == event_type)
        .map(|event| {
            let detail = event
                .get(details)
                .unwrap_or_else(|| panic!("expected {details} in {event:?}"));
            (
                string(detail, "name"),
                detail
                    .get("index")
                    .and_then(Value::as_i64)
                    .unwrap_or_else(|| panic!("expected an index in {detail:?}")),
            )
        })
        .collect()
}

/// RULE: every iteration still open when the `Map` state failed is reported aborted, by
/// the state's name and its own item's index — the ones an earlier call left waiting at an
/// activity task included.
#[tokio::test]
async fn every_iteration_the_failure_caught_in_flight_is_reported_aborted() {
    let emulator = Emulator::new();

    // (case, items, which item's worker reports the failure)
    let rows: [(&str, i64, i64); 3] = [
        ("two items, the second failing", 2, 1),
        ("two items, the first failing", 2, 0),
        ("three items, the middle one failing", 3, 1),
    ];

    for (index, (case, items, trips)) in rows.into_iter().enumerate() {
        let hold = create_activity(&emulator, &format!("hold-{index}")).await;
        let trip = create_activity(&emulator, &format!("trip-{index}")).await;
        let machine = create_machine(
            &emulator,
            &format!("iteration-aborted-{index}"),
            &definition(&hold, &trip),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", &input(items, trips)).await;

        // Every iteration is in flight: each holds a task of its own, and a worker is
        // handed one per iteration.
        let mut held = Vec::new();
        for _ in 0..items - 1 {
            held.push(handed_a_task(&emulator, case, &hold).await);
        }
        let tripping = handed_a_task(&emulator, case, &trip).await;

        emulator
            .ok(
                "SendTaskFailure",
                &json!({
                    "taskToken": tripping,
                    "error": ERROR,
                    "cause": "the worker reported this iteration failed",
                }),
            )
            .await;

        // The failure is the `Map` state's, which its own catcher takes the execution on
        // from: what the iterations report is the same either way.
        let settled = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the catcher to take the execution on, got {settled:?}"
        );

        let recorded = events(&emulator, &execution).await;
        let types = kinds(&recorded);
        // One iteration per item was started; the one whose worker reported the failure
        // records its failure, and every OTHER one is reported aborted — none succeeded.
        let aborted = iterations(&recorded, "MapIterationAborted", "mapIterationAbortedEventDetails");
        let expected: Vec<(String, i64)> = (0..items)
            .filter(|id| *id != trips)
            .map(|id| (MAP_STATE.to_string(), id))
            .collect();
        let mut seen = aborted.clone();
        seen.sort_by_key(|(_, index)| *index);
        assert_eq!(
            seen, expected,
            "case {case:?}: expected one MapIterationAborted per open iteration, by index, got \
             {aborted:?} in {types:?}"
        );
        assert_eq!(
            iterations(&recorded, "MapIterationFailed", "mapIterationFailedEventDetails"),
            vec![(MAP_STATE.to_string(), trips)],
            "case {case:?}: expected the failing iteration's own failure, got {types:?}"
        );
        for event in ["MapIterationSucceeded", "TaskStateExited"] {
            assert!(
                !types.iter().any(|kind| kind == event),
                "case {case:?}: expected no {event} for iterations that were stopped, got \
                 {types:?}"
            );
        }
        // And the `Task` state each open iteration was waiting at is aborted, the failing
        // iteration's own included: its work was stopped rather than finished.
        let stopped = types.iter().filter(|kind| *kind == "TaskStateAborted").count();
        assert_eq!(
            i64::try_from(stopped).expect("a small count"),
            items,
            "case {case:?}: expected one TaskStateAborted per iteration, got {types:?}"
        );
        let failed_state = types.iter().filter(|kind| *kind == "MapStateFailed").count();
        assert_eq!(
            failed_state, 1,
            "case {case:?}: expected the Map state's own failure, got {types:?}"
        );

        // The tokens the other workers still hold name tasks that have been closed.
        for token in held {
            let (status, _) = emulator
                .call(
                    "SendTaskSuccess",
                    &json!({ "taskToken": token, "output": r#"{"late":true}"# }),
                )
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected the late reply to be refused"
            );
        }
    }
}
