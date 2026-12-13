// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the history an UNCAUGHT `Parallel` branch failure leaves, driven
//! over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! RULE: a `Parallel` state has failed as soon as one of its branches fails, so every
//! state its branches had entered and not left is closed with the aborted event
//! `HistoryEventType` models for its kind (`TaskStateAborted` for a `Task`) and never with
//! its exited event, the state itself records `ParallelStateFailed`, and only then does the
//! error reach whatever handles it — the execution's own close where no `Catch` names it,
//! exactly as a caught failure records the same state-level event before the catcher takes
//! over. The activity tasks those aborted states had handed over are closed with them, so
//! a worker still holding one is refused `TaskTimedOut` naming the activity its token was
//! handed out by, and that refusal leaves the history as it stands.
//!
//! The rows differ along what the rule generalises over: HOW MANY sibling branches are
//! still holding a claimed task when the failure arrives (one, and two), WHERE the branch
//! whose worker reports the failure is listed (first, and last), and whether a lingering
//! `Task` state declares a bound of its own (`TimeoutSeconds`), which the teardown
//! overtakes.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `describe_execution`,
//! `settled_execution`) is the one `state_machine_lifecycle` builds, the history reader is
//! `execution_history`'s, the activity helpers are `activity_tasks`' and the refusal reader
//! is `task_timed_out_wording`'s; `tests/all/main.rs` picks every suite of this target up,
//! so each is reached through `crate::<suite>`.

use serde_json::{json, Value};

use crate::activity_tasks::{claimed, create_activity};
use crate::execution_history::history;
use crate::state_machine_lifecycle::{
    create_machine, describe_execution, settled_execution, start_execution, Emulator,
};
use crate::task_timed_out_wording::{refused, timed_out_message, REPLIES};

/// The error and the cause the worker of the failing branch reports, which no `Catch` of
/// the definition names.
const REPORTED_ERROR: &str = "WorkerSaysNo";
const REPORTED_CAUSE: &str = "the ledger did not balance";

/// A bound one lingering `Task` state declares, far longer than the teardown that
/// overtakes it: the row is about the teardown, so the bound must not be what ends the
/// state.
const DECLARED_TIMEOUT_SECONDS: u64 = 240;

/// The events this suite reads off a history, as `HistoryEventType` models them
/// (`smithy_query(query="shape",shape="HistoryEventType")`).
const ACTIVITY_FAILED: &str = "ActivityFailed";
const ACTIVITY_SUCCEEDED: &str = "ActivitySucceeded";
const EXECUTION_FAILED: &str = "ExecutionFailed";
const PARALLEL_STATE_EXITED: &str = "ParallelStateExited";
const PARALLEL_STATE_FAILED: &str = "ParallelStateFailed";
const TASK_STATE_ABORTED: &str = "TaskStateAborted";
const TASK_STATE_ENTERED: &str = "TaskStateEntered";
const TASK_STATE_EXITED: &str = "TaskStateExited";

/// One branch: the one `Task` state `state`, waiting for `activity`, with the
/// `TimeoutSeconds` the row declares for it.
fn task_branch(state: &str, activity: &str, timeout: Option<u64>) -> Value {
    let mut task = json!({ "Type": "Task", "Resource": activity, "End": true });
    if let Some(seconds) = timeout {
        task.as_object_mut()
            .expect("the state is an object")
            .insert("TimeoutSeconds".to_string(), json!(seconds));
    }
    json!({ "StartAt": state, "States": { state: task } })
}

/// The name the branch at `index` gives its `Task` state.
fn state_name(index: usize) -> String {
    format!("Work{index}")
}

/// The definition a row runs: one `Parallel` over a branch per activity, each handing its
/// work to a worker, and NO `Catch` anywhere — so the failure of a branch is the
/// execution's own.
fn definition(activities: &[String], timeouts: &[Option<u64>]) -> String {
    let branches: Vec<Value> = activities
        .iter()
        .zip(timeouts)
        .enumerate()
        .map(|(index, (activity, timeout))| task_branch(&state_name(index), activity, *timeout))
        .collect();
    json!({
        "StartAt": "Fan",
        "States": { "Fan": { "Type": "Parallel", "Branches": branches, "End": true } },
    })
    .to_string()
}

/// One row: how the branches are declared and which of them the worker's failure arrives
/// on.
struct Row {
    case: &'static str,
    /// The `TimeoutSeconds` each branch's `Task` state declares, one entry per branch.
    timeouts: Vec<Option<u64>>,
    /// Which branch the worker that reports the failure is holding the task of.
    failing: usize,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one sibling branch is still holding a claimed task",
            timeouts: vec![None, None],
            failing: 0,
        },
        Row {
            case: "two sibling branches are holding claimed tasks, one under a TimeoutSeconds",
            timeouts: vec![None, Some(DECLARED_TIMEOUT_SECONDS), None],
            failing: 0,
        },
        Row {
            case: "the failing branch is the last one listed",
            timeouts: vec![None, None],
            failing: 1,
        },
    ]
}

/// The types of the events an execution's history holds, in the order their ids run.
fn event_types(events: &[Value]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| event.get("type").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// How many of `types` are of the type `kind`.
fn count(types: &[String], kind: &str) -> usize {
    types.iter().filter(|seen| *seen == kind).count()
}

/// The `(id, type)` of each event, which is what says a later call left the history
/// exactly as it stood.
fn numbered(events: &[Value]) -> Vec<(i64, String)> {
    events
        .iter()
        .map(|event| {
            (
                event.get("id").and_then(Value::as_i64).unwrap_or_default(),
                event
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// The ids of the events of type `kind`, in order.
fn ids_of(events: &[Value], kind: &str) -> Vec<i64> {
    events
        .iter()
        .filter(|event| event.get("type").and_then(Value::as_str) == Some(kind))
        .filter_map(|event| event.get("id").and_then(Value::as_i64))
        .collect()
}

/// A worker's failure in one branch of a `Parallel` nobody catches closes every `Task`
/// state its siblings left in flight as ABORTED, records the state's own
/// `ParallelStateFailed`, and only then fails the execution — and the tokens of the tasks
/// it closed answer nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_uncaught_branch_failure_aborts_its_siblings_before_failing_the_parallel() {
    let emulator = Emulator::new();
    for (index, row) in rows().into_iter().enumerate() {
        let case = row.case;
        let branches = row.timeouts.len();
        let mut activities: Vec<String> = Vec::with_capacity(branches);
        for branch in 0..branches {
            activities.push(create_activity(&emulator, &format!("fan-{index}-{branch}")).await);
        }
        let machine = create_machine(
            &emulator,
            &format!("uncaught-fan-{index}"),
            &definition(&activities, &row.timeouts),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;

        // Every branch really hands its work over: each activity has a task for a worker.
        let mut tokens: Vec<String> = Vec::with_capacity(branches);
        for activity in &activities {
            let (token, input) = claimed(&emulator, case, activity, None).await;
            assert_eq!(
                input,
                json!({}),
                "case {case:?}: expected the state's effective input on the task of {activity}, \
                 got {input:?}"
            );
            tokens.push(token);
        }

        // A worker holding one of the tasks that is about to be stopped reports progress
        // while the state is still open, and that report is accepted.
        for (branch, token) in tokens.iter().enumerate() {
            if branch == row.failing {
                continue;
            }
            emulator
                .ok("SendTaskHeartbeat", &json!({ "taskToken": token }))
                .await;
        }

        emulator
            .ok(
                "SendTaskFailure",
                &json!({
                    "taskToken": &tokens[row.failing],
                    "error": REPORTED_ERROR,
                    "cause": REPORTED_CAUSE,
                }),
            )
            .await;

        // Nothing catches the branch's error, so it is the execution's own.
        let ended = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            (
                ended.get("status").and_then(Value::as_str),
                ended.get("error").and_then(Value::as_str),
                ended.get("cause").and_then(Value::as_str),
            ),
            (Some("FAILED"), Some(REPORTED_ERROR), Some(REPORTED_CAUSE)),
            "case {case:?}: expected the failing branch's own error on the execution, got \
             {ended:?}"
        );

        let events = history(&emulator, &execution, json!({})).await;
        let types = event_types(&events);
        for (kind, expected) in [
            (TASK_STATE_ENTERED, branches),
            (TASK_STATE_ABORTED, branches),
            (TASK_STATE_EXITED, 0),
            (ACTIVITY_SUCCEEDED, 0),
            (ACTIVITY_FAILED, 1),
            (PARALLEL_STATE_FAILED, 1),
            (PARALLEL_STATE_EXITED, 0),
            (EXECUTION_FAILED, 1),
        ] {
            assert_eq!(
                count(&types, kind),
                expected,
                "case {case:?}: expected exactly {expected} {kind} event(s), got {types:?}"
            );
        }
        // Every state the failure caught in flight is closed AFTER the failure that closed
        // it, the state's own failure follows those stops, and the execution's close is the
        // last event of all.
        let failed_at = *ids_of(&events, ACTIVITY_FAILED)
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: the counts above hold the {ACTIVITY_FAILED}"));
        let aborted = ids_of(&events, TASK_STATE_ABORTED);
        assert!(
            aborted.iter().all(|id| *id > failed_at),
            "case {case:?}: expected every stop to be recorded after event #{failed_at}, got \
             {aborted:?} in {types:?}"
        );
        let parallel_failed = *ids_of(&events, PARALLEL_STATE_FAILED)
            .first()
            .unwrap_or_else(|| {
                panic!("case {case:?}: the counts above hold the {PARALLEL_STATE_FAILED}")
            });
        assert!(
            aborted.iter().all(|id| *id < parallel_failed),
            "case {case:?}: expected the state's own failure after the stops it caused, got \
             {aborted:?} against #{parallel_failed} in {types:?}"
        );
        assert_eq!(
            types.last().map(String::as_str),
            Some(EXECUTION_FAILED),
            "case {case:?}: expected the execution's close to end the history, got {types:?}"
        );

        // And the tokens of the tasks the teardown closed answer nothing: every `SendTask*`
        // is refused with the condition and the activity each token was handed out by.
        for (branch, token) in tokens.iter().enumerate() {
            if branch == row.failing {
                continue;
            }
            let expected = timed_out_message(&activities[branch]);
            for reply in REPLIES {
                refused(
                    &emulator,
                    case,
                    *reply,
                    token,
                    &expected,
                    &[execution.as_str(), machine.as_str()],
                )
                .await;
            }
        }

        // Those refusals are inert: the history is exactly the one the teardown wrote.
        let after = history(&emulator, &execution, json!({})).await;
        assert_eq!(
            numbered(&after),
            numbered(&events),
            "case {case:?}: expected the refusals to leave the history as it stood"
        );
        let described = describe_execution(&emulator, &execution).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("FAILED"),
            "case {case:?}: expected the refusals to leave the execution as it settled, got \
             {described:?}"
        );
    }
}
