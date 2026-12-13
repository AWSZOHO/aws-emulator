// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what a MAP RUN whose items are not all finished reports, and for
//! the configuration it goes on working under, driven over this service's own wire
//! protocol (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`)
//! through the production `MultiServiceRouter`.
//!
//! Two rules, each asserted over a table.
//!
//! 1. **A Map Run reports the status its items produced only once every child workflow
//!    execution it started has reached one: while one of them is still working the run is
//!    `RUNNING` and its `Map` state has no result, so the parent's history holds none of
//!    the run's completion events — and a CONCURRENT unit beside that state failing stops
//!    the run, which the parent records as `MapStateAborted` and `MapRunAborted`, which
//!    leaves the run `ABORTED` with the items it was working on counted as aborted, and
//!    which ends every child workflow execution of it `ABORTED`.**
//! 2. **`UpdateMapRun` writes the configuration the Map Run goes on working under: the
//!    thresholds it writes are weighed each time a failure is COUNTED, so a run whose
//!    tolerance was raised keeps running over failures the thresholds it started with
//!    would have stopped it on and fails only once the raised ones are breached; and the
//!    `maxConcurrency` it writes bounds the items in flight from then on, so one it raises
//!    admits the items the run was holding back and the run reports the figure the caller
//!    named.**
//!
//! Nothing here asserts on how fast the host runs: every wait is for a CONDITION (an item
//! count the run reports, a status it leaves, a task being handed out) under a generous
//! deadline.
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
const DEADLINE: Duration = Duration::from_secs(90);

/// The name the worker below polls under, which the service only logs.
const WORKER: &str = "gate-worker";

/// How long the work of ONE item takes, in seconds: long enough that the run is still
/// working on its items while the assertions about a RUNNING run are made.
const ITEM_SECONDS: u64 = 3;

/// The error the worker reports for the task the sibling branch holds.
const SIBLING_ERROR: &str = "GateBroke";

/// The ARN of the one Map Run `execution_arn` started, looked for again until it is
/// reported or [`DEADLINE`] passes.
async fn map_run_of(emulator: &Emulator, case: &str, execution_arn: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = emulator
            .ok("ListMapRuns", &json!({ "executionArn": execution_arn }))
            .await;
        let runs = listed
            .get("mapRuns")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected a mapRuns list in {listed:?}"));
        if let Some(run) = runs.first() {
            return string(run, "mapRunArn");
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the Map Run the state started, got {listed:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

async fn describe_map_run(emulator: &Emulator, map_run_arn: &str) -> Value {
    emulator
        .ok("DescribeMapRun", &json!({ "mapRunArn": map_run_arn }))
        .await
}

/// One count of a described Map Run's `itemCounts`, or of its `executionCounts`.
fn count(case: &str, described: &Value, tally: &str, member: &str) -> i64 {
    described
        .pointer(&format!("/{tally}/{member}"))
        .and_then(Value::as_i64)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {tally}.{member} in {described:?}"))
}

/// Look at the Map Run again until `reached` holds of its record, or [`DEADLINE`] passes.
async fn map_run_until(
    emulator: &Emulator,
    case: &str,
    map_run_arn: &str,
    what: &str,
    reached: impl Fn(&Value) -> bool,
) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = describe_map_run(emulator, map_run_arn).await;
        if reached(&described) {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the Map Run to reach {what}, got {described:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// The event types `execution_arn`'s history holds, in order.
async fn history(emulator: &Emulator, execution_arn: &str) -> Vec<String> {
    let read = emulator
        .ok(
            "GetExecutionHistory",
            &json!({ "executionArn": execution_arn }),
        )
        .await;
    read.get("events")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an events list in {read:?}"))
        .iter()
        .map(|event| string(event, "type"))
        .collect()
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

/// A `Parallel` of two branches: a DISTRIBUTED `Map` over `items` items, each item's child
/// workflow execution waiting `ITEM_SECONDS`, beside a `Task` state on `activity_arn`
/// whose worker decides when the sibling fails.
fn parallel_definition(activity_arn: &str, items: i64) -> String {
    let listed: Vec<Value> = (0..items).map(|id| json!({ "id": id })).collect();
    json!({
        "StartAt": "Both",
        "States": {
            "Both": {
                "Type": "Parallel",
                "Branches": [
                    {
                        "StartAt": "Fan",
                        "States": {
                            "Fan": {
                                "Type": "Map",
                                "Items": listed,
                                "ItemProcessor": {
                                    "ProcessorConfig": {
                                        "Mode": "DISTRIBUTED",
                                        "ExecutionType": "STANDARD",
                                    },
                                    "StartAt": "Work",
                                    "States": {
                                        "Work": {
                                            "Type": "Wait",
                                            "Seconds": ITEM_SECONDS,
                                            "Next": "Done",
                                        },
                                        "Done": { "Type": "Pass", "End": true },
                                    },
                                },
                                "End": true,
                            },
                        },
                    },
                    {
                        "StartAt": "Gate",
                        "States": {
                            "Gate": {
                                "Type": "Task",
                                "Resource": activity_arn,
                                "TimeoutSeconds": 600,
                                "End": true,
                            },
                        },
                    },
                ],
                "End": true,
            },
        },
    })
    .to_string()
}

/// RULE 1: a Map Run whose children have not finished is still RUNNING — the parent's
/// history reports none of the run's completion events — and the failure of the branch
/// beside it stops the run: the parent records `MapStateAborted` and `MapRunAborted`, the
/// run ends `ABORTED` with the items it was working on counted as aborted, and every child
/// workflow execution of it ends `ABORTED`.
#[tokio::test]
async fn a_siblings_failure_aborts_a_map_run_still_working_on_its_items() {
    let emulator = Emulator::new();

    // (case, how many items the Map state fans out over)
    let rows: [(&str, i64); 2] = [
        ("one item in flight", 1),
        ("three items in flight at once", 3),
    ];

    for (index, (case, items)) in rows.into_iter().enumerate() {
        let activity = create_activity(&emulator, &format!("map-run-gate-{index}")).await;
        let machine = create_machine(
            &emulator,
            &format!("map-run-abort-{index}"),
            &parallel_definition(&activity, items),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;
        let map_run = map_run_of(&emulator, case, &execution).await;

        // While its children work, the run is RUNNING and the parent's history holds none
        // of the events the run's own completion would write.
        let described = describe_map_run(&emulator, &map_run).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("RUNNING"),
            "case {case:?}: expected the Map Run to be RUNNING while its children work, got \
             {described:?}"
        );
        let kinds = history(&emulator, &execution).await;
        for event in [
            "MapRunSucceeded",
            "MapRunFailed",
            "MapStateSucceeded",
            "MapStateFailed",
            "MapStateExited",
        ] {
            assert!(
                !kinds.iter().any(|kind| kind == event),
                "case {case:?}: expected no {event} while the run works on its items, got \
                 {kinds:?}"
            );
        }
        // And its children are executions of their own, each still running.
        let listed = emulator
            .ok("ListExecutions", &json!({ "mapRunArn": &map_run }))
            .await;
        let children = listed
            .get("executions")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected an executions list in {listed:?}"));
        assert_eq!(
            i64::try_from(children.len()).expect("a small count"),
            items,
            "case {case:?}: expected one child per item, got {listed:?}"
        );

        // The branch beside it fails, which stops the run.
        let token = handed_a_task(&emulator, case, &activity).await;
        emulator
            .ok(
                "SendTaskFailure",
                &json!({
                    "taskToken": token,
                    "error": SIBLING_ERROR,
                    "cause": "the worker reported this branch failed",
                }),
            )
            .await;

        let settled = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            (
                settled.get("status").and_then(Value::as_str),
                settled.get("error").and_then(Value::as_str),
            ),
            (Some("FAILED"), Some(SIBLING_ERROR)),
            "case {case:?}: expected the sibling's failure to end the execution, got {settled:?}"
        );

        // The parent reports the run as started and then ABORTED, with the `Map` state
        // aborted beside it and none of the events a run that reached a status of its own
        // would have written.
        let kinds = history(&emulator, &execution).await;
        for event in [
            "MapRunStarted",
            "MapStateAborted",
            "MapRunAborted",
            "ParallelStateFailed",
        ] {
            let seen = kinds.iter().filter(|kind| *kind == event).count();
            assert_eq!(
                seen, 1,
                "case {case:?}: expected exactly one {event}, got {kinds:?}"
            );
        }
        for event in [
            "MapRunSucceeded",
            "MapRunFailed",
            "MapStateSucceeded",
            "MapStateFailed",
            "MapStateExited",
        ] {
            assert!(
                !kinds.iter().any(|kind| kind == event),
                "case {case:?}: expected no {event} for a run that was aborted, got {kinds:?}"
            );
        }
        let started = kinds.iter().position(|kind| kind == "MapRunStarted");
        let aborted = kinds.iter().position(|kind| kind == "MapRunAborted");
        assert!(
            started < aborted,
            "case {case:?}: expected MapRunStarted before MapRunAborted, got {kinds:?}"
        );

        // The record itself: ABORTED, with the items it was working on counted as aborted
        // and none of them succeeded or failed.
        let described = map_run_until(&emulator, case, &map_run, "a terminal status", |run| {
            run.get("status").and_then(Value::as_str) != Some("RUNNING")
        })
        .await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("ABORTED"),
            "case {case:?}: expected the Map Run to be ABORTED, got {described:?}"
        );
        assert_eq!(
            (
                count(case, &described, "executionCounts", "total"),
                count(case, &described, "executionCounts", "succeeded"),
                count(case, &described, "executionCounts", "failed"),
            ),
            (items, 0, 0),
            "case {case:?}: expected every child counted and none finished, got {described:?}"
        );
        assert_eq!(
            count(case, &described, "executionCounts", "aborted"),
            items,
            "case {case:?}: expected the children it was working on counted as aborted, got \
             {described:?}"
        );

        // And every child workflow execution ended with it.
        let listed = emulator
            .ok("ListExecutions", &json!({ "mapRunArn": &map_run }))
            .await;
        let children = listed
            .get("executions")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected an executions list in {listed:?}"))
            .clone();
        for child in &children {
            assert_eq!(
                child.get("status").and_then(Value::as_str),
                Some("ABORTED"),
                "case {case:?}: expected every child to be ABORTED, got {child:?}"
            );
        }
        assert_eq!(
            i64::try_from(children.len()).expect("a small count"),
            items,
            "case {case:?}: expected one child per item, got {listed:?}"
        );
    }
}

/// A `Parallel` of two branches: a DISTRIBUTED `Map` over `items` items, each item's child
/// workflow execution waiting `ITEM_SECONDS`, beside a branch that finishes AT ONCE — so
/// the state is left with nothing in flight but the Map Run its first branch started.
fn parallel_with_a_quick_sibling(items: i64) -> String {
    let listed: Vec<Value> = (0..items).map(|id| json!({ "id": id })).collect();
    json!({
        "StartAt": "Both",
        "States": {
            "Both": {
                "Type": "Parallel",
                "Branches": [
                    {
                        "StartAt": "Fan",
                        "States": {
                            "Fan": {
                                "Type": "Map",
                                "Items": listed,
                                "ItemProcessor": {
                                    "ProcessorConfig": {
                                        "Mode": "DISTRIBUTED",
                                        "ExecutionType": "STANDARD",
                                    },
                                    "StartAt": "Work",
                                    "States": {
                                        "Work": {
                                            "Type": "Wait",
                                            "Seconds": ITEM_SECONDS,
                                            "Next": "Done",
                                        },
                                        "Done": { "Type": "Pass", "End": true },
                                    },
                                },
                                "End": true,
                            },
                        },
                    },
                    {
                        "StartAt": "Quick",
                        "States": {
                            "Quick": { "Type": "Pass", "Result": "done", "End": true },
                        },
                    },
                ],
                "Next": "After",
            },
            "After": {
                "Type": "Pass",
                "Parameters": { "branches.$": "$", "after": true },
                "End": true,
            },
        },
    })
    .to_string()
}

/// RULE 1, continued: the run is held rather than concluded, so the entry the CLOCK makes
/// once its children have finished is what carries the branch on — the `Map` state reaches
/// the status its items produced there, the states after the `Parallel` run, and the
/// execution ends with the branches' own results.
#[tokio::test]
async fn the_clock_carries_a_held_map_run_on_once_its_children_have_finished() {
    let emulator = Emulator::new();

    // (case, how many items the Map state fans out over)
    let rows: [(&str, i64); 2] = [("one item", 1), ("three items at once", 3)];

    for (index, (case, items)) in rows.into_iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("map-run-held-{index}"),
            &parallel_with_a_quick_sibling(items),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;
        let map_run = map_run_of(&emulator, case, &execution).await;

        // The sibling branch has nothing left to do, so what the state is waiting for is
        // the Map Run alone: it is RUNNING, and so is the execution around it.
        let described = describe_map_run(&emulator, &map_run).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("RUNNING"),
            "case {case:?}: expected the Map Run to be RUNNING while its children work, got \
             {described:?}"
        );

        // And the entry the clock makes once they have finished carries the branch on.
        let settled = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the held run to carry the execution on, got {settled:?}"
        );
        let output: Value = serde_json::from_str(&string(&settled, "output"))
            .unwrap_or_else(|_| panic!("case {case:?}: expected a JSON output in {settled:?}"));
        // The state after the `Parallel` ran — its own marker is in the output — over the
        // branches' own results: one array entry per item for the `Map` branch, and the
        // sibling's own value.
        assert_eq!(
            output.pointer("/after").and_then(Value::as_bool),
            Some(true),
            "case {case:?}: expected the state after the Parallel to have run, got {output:?}"
        );
        let branches = output
            .pointer("/branches")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected the branch results in {output:?}"));
        assert_eq!(
            branches.len(),
            2,
            "case {case:?}: expected one result per branch, got {output:?}"
        );
        assert_eq!(
            branches[0].as_array().map(Vec::len),
            Some(usize::try_from(items).expect("a small count")),
            "case {case:?}: expected one entry per item from the Map branch, got {output:?}"
        );
        assert_eq!(
            branches[1].as_str(),
            Some("done"),
            "case {case:?}: expected the sibling branch's own result, got {output:?}"
        );

        // The parent records the run reaching the status its items produced, once each,
        // and none of the events a run that was stopped would have written.
        let kinds = history(&emulator, &execution).await;
        for event in [
            "MapRunStarted",
            "MapRunSucceeded",
            "MapStateSucceeded",
            "MapStateExited",
            "ParallelStateExited",
        ] {
            let seen = kinds.iter().filter(|kind| *kind == event).count();
            assert_eq!(
                seen, 1,
                "case {case:?}: expected exactly one {event}, got {kinds:?}"
            );
        }
        for event in ["MapStateAborted", "MapRunAborted", "MapRunFailed"] {
            assert!(
                !kinds.iter().any(|kind| kind == event),
                "case {case:?}: expected no {event} for a run that finished, got {kinds:?}"
            );
        }
        // One `MapStateEntered` for the one entry into it: the clock's entry reports the
        // entry the preserved history already holds rather than recording it again.
        let entered = kinds.iter().filter(|kind| *kind == "MapStateEntered").count();
        assert_eq!(
            entered, 1,
            "case {case:?}: expected the Map state to be entered once, got {kinds:?}"
        );

        // And the record itself: every item counted under what it reached.
        let described = describe_map_run(&emulator, &map_run).await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the Map Run to succeed, got {described:?}"
        );
        assert_eq!(
            (
                count(case, &described, "itemCounts", "succeeded"),
                count(case, &described, "itemCounts", "failed"),
                count(case, &described, "itemCounts", "pending"),
            ),
            (items, 0, 0),
            "case {case:?}: expected every item succeeded, got {described:?}"
        );
    }
}

/// A state machine whose one state is a DISTRIBUTED `Map` over `items` items, one at a
/// time, with the tolerated-failure members `declared` names. An item whose `ok` is
/// `false` fails its own child workflow execution, after waiting `ITEM_SECONDS`.
fn threshold_definition(items: Value, declared: Value) -> String {
    let mut state = json!({
        "Type": "Map",
        "Items": items,
        "MaxConcurrency": 1,
        "ItemProcessor": {
            "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "STANDARD" },
            "StartAt": "Work",
            "States": {
                "Work": { "Type": "Wait", "Seconds": ITEM_SECONDS, "Next": "Which" },
                "Which": {
                    "Type": "Choice",
                    "Choices": [{ "Variable": "$.ok", "BooleanEquals": false, "Next": "Break" }],
                    "Default": "Keep",
                },
                "Keep": { "Type": "Pass", "End": true },
                "Break": { "Type": "Fail", "Error": "ItemBroke", "Cause": "this item failed" },
            },
        },
        "End": true,
    });
    if let (Some(members), Value::Object(declared)) = (state.as_object_mut(), declared) {
        for (member, value) in declared {
            members.insert(member, value);
        }
    }
    json!({ "StartAt": "Fan", "States": { "Fan": state } }).to_string()
}

/// RULE 2: the thresholds an `UpdateMapRun` writes are the failure budget the Map Run goes
/// on working under — weighed when each failure is counted — so a tolerance raised while
/// the run is working keeps it running over a failure the budget it started with would
/// have stopped it on, and the items it was holding back are worked through.
#[tokio::test]
async fn a_raised_tolerance_keeps_a_map_run_working_through_its_items() {
    let emulator = Emulator::new();

    // (case, the tolerance the update writes, the status the run reaches, how many of its
    //  items it ends up failing)
    let rows: [(&str, i64, &str, i64); 2] = [
        (
            "a tolerance of one, breached by the SECOND failing item",
            1,
            "FAILED",
            2,
        ),
        (
            "a tolerance of two, which both failing items fit",
            2,
            "SUCCEEDED",
            2,
        ),
    ];

    for (index, (case, tolerance, status, failed)) in rows.into_iter().enumerate() {
        // Two items, both failing: the state itself declares no tolerance at all, so the
        // FIRST failure would stop the run were the raised budget not consulted.
        let items = json!([{ "id": 0, "ok": false }, { "id": 1, "ok": false }]);
        let machine = create_machine(
            &emulator,
            &format!("tolerance-{index}"),
            &threshold_definition(items, json!({})),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;
        let map_run = map_run_of(&emulator, case, &execution).await;

        emulator
            .ok(
                "UpdateMapRun",
                &json!({
                    "mapRunArn": &map_run,
                    "toleratedFailureCount": tolerance,
                }),
            )
            .await;
        let described = describe_map_run(&emulator, &map_run).await;
        assert_eq!(
            described.get("toleratedFailureCount").and_then(Value::as_i64),
            Some(tolerance),
            "case {case:?}: expected the tolerance the request named, got {described:?}"
        );

        // The first item fails INSIDE the raised budget, so the run goes on working: it is
        // still RUNNING with that failure counted.
        let described = map_run_until(&emulator, case, &map_run, "its first failed item", |run| {
            run.pointer("/itemCounts/failed").and_then(Value::as_i64) >= Some(1)
        })
        .await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some("RUNNING"),
            "case {case:?}: expected the Map Run to tolerate the first failure, got {described:?}"
        );

        // And the item it was holding back is worked through, so the run ends on the
        // budget rather than on its first failure.
        let described = map_run_until(&emulator, case, &map_run, "a terminal status", |run| {
            run.get("status").and_then(Value::as_str) != Some("RUNNING")
        })
        .await;
        assert_eq!(
            described.get("status").and_then(Value::as_str),
            Some(status),
            "case {case:?}: expected the Map Run to be {status}, got {described:?}"
        );
        assert_eq!(
            (
                count(case, &described, "itemCounts", "failed"),
                count(case, &described, "itemCounts", "pending"),
            ),
            (failed, 0),
            "case {case:?}: expected every item run and {failed} of them failed, got \
             {described:?}"
        );
        let settled = settled_execution(&emulator, case, &execution).await;
        let expected = match status {
            "FAILED" => "FAILED",
            _ => "SUCCEEDED",
        };
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some(expected),
            "case {case:?}: expected the execution to be {expected}, got {settled:?}"
        );
    }
}

/// RULE 2, continued: the `maxConcurrency` an `UpdateMapRun` writes bounds the items in
/// flight from then on, so one it raises admits the items the run was holding back — the
/// run works on all of them at once, reports the figure the caller named, and ends with
/// every item succeeded.
#[tokio::test]
async fn a_raised_limit_releases_the_items_and_the_run_reports_it() {
    let emulator = Emulator::new();

    // (case, the limit the update names)
    let rows: [(&str, i64); 2] = [
        ("the documented no limit of zero", 0),
        ("a figure above the item count", 5),
    ];
    const ITEMS: i64 = 3;

    for (index, (case, raised)) in rows.into_iter().enumerate() {
        let items = Value::Array(
            (0..ITEMS)
                .map(|id| json!({ "id": id, "ok": true }))
                .collect(),
        );
        let machine = create_machine(
            &emulator,
            &format!("limit-{index}"),
            &threshold_definition(items, json!({ "Label": "Spread" })),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;
        let map_run = map_run_of(&emulator, case, &execution).await;

        // One item at a time under the limit the state declared: that is what the raise
        // has to release.
        let described = describe_map_run(&emulator, &map_run).await;
        assert_eq!(
            (
                count(case, &described, "itemCounts", "running"),
                count(case, &described, "itemCounts", "pending"),
            ),
            (1, ITEMS - 1),
            "case {case:?}: expected one item in flight under the declared limit, got \
             {described:?}"
        );

        emulator
            .ok(
                "UpdateMapRun",
                &json!({ "mapRunArn": &map_run, "maxConcurrency": raised }),
            )
            .await;
        let described = describe_map_run(&emulator, &map_run).await;
        assert_eq!(
            described.get("maxConcurrency").and_then(Value::as_i64),
            Some(raised),
            "case {case:?}: expected the limit the request named, got {described:?}"
        );

        // Every item the run was holding back is in flight now.
        map_run_until(&emulator, case, &map_run, "every item in flight", |run| {
            run.pointer("/itemCounts/running").and_then(Value::as_i64) == Some(ITEMS)
        })
        .await;

        // And each of them finishes over the work it still had to do, so the run reaches
        // the status its items produced — still reporting the limit the caller named.
        let described = map_run_until(&emulator, case, &map_run, "a terminal status", |run| {
            run.get("status").and_then(Value::as_str) != Some("RUNNING")
        })
        .await;
        assert_eq!(
            (
                described.get("status").and_then(Value::as_str),
                described.get("maxConcurrency").and_then(Value::as_i64),
            ),
            (Some("SUCCEEDED"), Some(raised)),
            "case {case:?}: expected the run to succeed under the limit it was given, got \
             {described:?}"
        );
        assert_eq!(
            (
                count(case, &described, "itemCounts", "succeeded"),
                count(case, &described, "itemCounts", "failed"),
                count(case, &described, "itemCounts", "pending"),
            ),
            (ITEMS, 0, 0),
            "case {case:?}: expected every item succeeded, got {described:?}"
        );
        let settled = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the execution to succeed, got {settled:?}"
        );
    }
}
