// SPDX-License-Identifier: CC0-1.0

//! What a DISTRIBUTED `Map` state's child workflow executions report about WHEN they ran,
//! driven over this service's own wire protocol (`awsJson1_0`, `POST /` with
//! `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! RULE: **a Map Run's item runs as a child workflow execution whose window is the work
//! that iteration did — so a child whose `ItemProcessor` waits the seconds its definition
//! asked for reports a `stopDate` exactly those seconds after its `startDate`, and the
//! items a limited run has not reached are started one window apart rather than one window
//! plus a delay of this emulator's.** `Wait`'s `Seconds` is "the number of seconds to
//! wait" the definition asked for, and `DescribeExecution` models `startDate` and
//! `stopDate` (both required) as the instants an execution began and ended at.
//!
//! The rows differ along what the rule generalises over: how long one item's work takes,
//! how many items the state fans out over, and how many of them the run works on at a
//! time (every item at once, and one at a time, which is what makes the windows follow
//! each other instead of overlapping).
//!
//! Nothing here asserts on how fast the host runs: every wait is for a CONDITION under a
//! generous deadline, and every assertion is about the INSTANTS the service reports.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `string`) is the one
//! `state_machine_lifecycle` builds; `tests/all/main.rs` picks this file up, so it is
//! reached through `crate::state_machine_lifecycle`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{create_machine, start_execution, string, Emulator};

/// How often a condition is looked at again, and how long it is waited for at all:
/// generous, because what is waited for is the CONDITION.
const POLL: Duration = Duration::from_millis(25);
/// See [`POLL`].
const DEADLINE: Duration = Duration::from_secs(120);

/// A state machine whose one DISTRIBUTED `Map` state fans out over `items` items,
/// working on `concurrency` of them at a time, each item's own child workflow execution
/// waiting `seconds` before it succeeds.
fn definition(items: usize, concurrency: i64, seconds: u64) -> String {
    let listed: Vec<Value> = (0..items).map(|id| json!({ "id": id })).collect();
    json!({
        "StartAt": "Fan",
        "States": {
            "Fan": {
                "Type": "Map",
                "Items": listed,
                "MaxConcurrency": concurrency,
                "ItemProcessor": {
                    "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "STANDARD" },
                    "StartAt": "Linger",
                    "States": { "Linger": { "Type": "Wait", "Seconds": seconds, "End": true } },
                },
                "End": true,
            },
        },
    })
    .to_string()
}

/// The instant `member` of `described` names, in whole milliseconds since the epoch.
///
/// This protocol carries a timestamp as `epoch-seconds` — a number, with its fraction —
/// which is the form every date in these answers takes.
fn instant(case: &str, described: &Value, member: &str) -> i64 {
    let seconds = described
        .get(member)
        .and_then(Value::as_f64)
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member} in {described:?}"));
    (seconds * 1_000.0).round() as i64
}

/// Every child workflow execution of the Map Run `map_run_arn`, oldest first, once every
/// one of them has reached a terminal status.
async fn settled_children(emulator: &Emulator, case: &str, map_run_arn: &str) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = emulator
            .ok("ListExecutions", &json!({ "mapRunArn": map_run_arn }))
            .await;
        let children = listed
            .get("executions")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let settled: Vec<Value> = children
            .iter()
            .filter(|child| child.get("status").and_then(Value::as_str) != Some("RUNNING"))
            .cloned()
            .collect();
        if !settled.is_empty() && settled.len() == children.len() {
            let mut described = Vec::with_capacity(settled.len());
            for child in &settled {
                described.push(
                    emulator
                        .ok(
                            "DescribeExecution",
                            &json!({ "executionArn": string(child, "executionArn") }),
                        )
                        .await,
                );
            }
            described.sort_by_key(|child| instant(case, child, "startDate"));
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected every child of the Map Run to settle, got {listed:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// RULE: a child workflow execution's reported window is the work its item's iteration
/// did — the seconds the processor's `Wait` asked for — and the children of a run that
/// works on one item at a time follow each other by that same window.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_child_workflow_execution_reports_the_window_its_item_asked_for() {
    let emulator = Emulator::new();

    // (case, items, the limit the state declares, the seconds one item's work takes)
    let rows: [(&str, usize, i64, u64); 4] = [
        ("one item, a one-second wait", 1, 0, 1),
        ("three items at once, a two-second wait", 3, 0, 2),
        ("two items one at a time, a two-second wait", 2, 1, 2),
        ("three items one at a time, a one-second wait", 3, 1, 1),
    ];

    for (index, (case, items, concurrency, seconds)) in rows.into_iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("item-window-{index}"),
            &definition(items, concurrency, seconds),
        )
        .await;
        let execution = start_execution(&emulator, &machine, "only", "{}").await;
        let listed = emulator
            .ok("ListMapRuns", &json!({ "executionArn": &execution }))
            .await;
        let runs = listed
            .get("mapRuns")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected a mapRuns list in {listed:?}"));
        assert_eq!(
            runs.len(),
            1,
            "case {case:?}: expected the one Map Run the state started, got {runs:?}"
        );
        let map_run = string(&runs[0], "mapRunArn");

        let children = settled_children(&emulator, case, &map_run).await;
        assert_eq!(
            children.len(),
            items,
            "case {case:?}: expected one child workflow execution per item, got {children:?}"
        );
        let asked = i64::try_from(seconds).expect("the wait fits") * 1_000;
        let mut windows = Vec::with_capacity(children.len());
        for child in &children {
            let began = instant(case, child, "startDate");
            let ended = instant(case, child, "stopDate");
            assert_eq!(
                ended - began,
                asked,
                "case {case:?}: expected a child to report the {seconds}s its processor waited, \
                 got {} ms in {child:?}",
                ended - began
            );
            windows.push((began, ended));
        }

        // A run that works on ONE item at a time starts the next one where the one before
        // it finished its work: the windows follow each other by exactly that work, so the
        // run takes one window per item and never one window plus a delay.
        if concurrency == 1 {
            for pair in windows.windows(2) {
                let [(_, first_ended), (next_began, _)] = pair else {
                    continue;
                };
                assert_eq!(
                    next_began - first_ended,
                    0,
                    "case {case:?}: expected the next item to begin where the one before it \
                     ended, got a gap of {} ms over {windows:?}",
                    next_began - first_ended
                );
            }
        }
    }
}
