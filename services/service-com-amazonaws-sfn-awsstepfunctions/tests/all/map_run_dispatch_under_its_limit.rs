// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for how a DISTRIBUTED Map Run DISPATCHES its items under the limit it
//! is running with, driven over this service's own wire protocol (`awsJson1_0`, `POST /`
//! with `X-Amz-Target: AWSStepFunctions.<Operation>`) through the production
//! `MultiServiceRouter`.
//!
//! ONE rule, asserted over a table: **`maxConcurrency` is "the maximum number of child
//! workflow executions that can be specified to run in parallel for the Map Run at the same
//! time" — an upper bound on what the run works on at once and never a bound on what it
//! finishes: the run starts the next item it has not begun as a slot frees, and it reaches a
//! terminal status with every item counted under what its child workflow execution reached,
//! whether or not a caller writes a new limit while it is running.**
//!
//! The rows differ along what the rule generalises over: the limit the `Map` state declares
//! (one item at a time, two), how many items the run fans out over, and whether an
//! `UpdateMapRun` arrives while the run is working — the one that arrives once the run has
//! no item left to begin, which releases nothing and must leave the run finishing on its
//! own.
//!
//! The complement — an update that RAISES the limit while items are still held back, so
//! those items start at once, which is the shape the recorded flow carries — is
//! `map_run_raised_limit_releases_items`. Nothing here asserts on how fast the host runs:
//! every wait is for a CONDITION (the item counts the run reports, the execution leaving
//! `RUNNING`) under a generous deadline.
//!
//! The harness (`Emulator`, `create_machine`, `start_execution`, `settled_execution`,
//! `string`) is the one `state_machine_lifecycle` builds; `tests/all/main.rs` picks this
//! file up, so it is reached through `crate::state_machine_lifecycle`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::state_machine_lifecycle::{
    create_machine, settled_execution, start_execution, string, Emulator,
};

/// How often a condition is looked at again, and how long it is waited for at all.
const POLL: Duration = Duration::from_millis(25);
/// See [`POLL`]: generous, because what is waited for is the CONDITION.
const DEADLINE: Duration = Duration::from_secs(90);

/// How long the work of ONE item takes, in seconds: each child workflow execution waits
/// this long before it succeeds, so a run working on one item at a time takes one of these
/// per item.
const ITEM_SECONDS: u64 = 1;

/// The items every row fans out over, as the state's `ItemsPath` reads them out of the
/// execution's own input.
fn items(count: usize) -> Value {
    json!({
        "regions": (0..count)
            .map(|index| Value::String(format!("region-{index}")))
            .collect::<Vec<Value>>(),
    })
}

/// A state machine whose one state is a DISTRIBUTED `Map` over the items its input carries,
/// admitting `concurrency` of them at a time, each item's own child workflow execution
/// waiting [`ITEM_SECONDS`] before it succeeds.
fn definition(concurrency: i64) -> String {
    json!({
        "StartAt": "Spread",
        "States": {
            "Spread": {
                "Type": "Map",
                "Label": "Spread",
                "ItemsPath": "$.regions",
                "MaxConcurrency": concurrency,
                "ItemProcessor": {
                    "ProcessorConfig": { "Mode": "DISTRIBUTED", "ExecutionType": "STANDARD" },
                    "StartAt": "Linger",
                    "States": {
                        "Linger": { "Type": "Wait", "Seconds": ITEM_SECONDS, "End": true },
                    },
                },
                "End": true,
            },
        },
    })
    .to_string()
}

/// The ARN of the one Map Run `execution_arn` started.
async fn map_run_of(emulator: &Emulator, case: &str, execution_arn: &str) -> String {
    let listed = emulator
        .ok("ListMapRuns", &json!({ "executionArn": execution_arn }))
        .await;
    let runs = listed
        .get("mapRuns")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        runs.len(),
        1,
        "case {case:?}: expected the one Map Run the state started, got {runs:?}"
    );
    string(&runs[0], "mapRunArn")
}

async fn describe_map_run(emulator: &Emulator, map_run_arn: &str) -> Value {
    emulator
        .ok("DescribeMapRun", &json!({ "mapRunArn": map_run_arn }))
        .await
}

/// The `(pending, running, succeeded, total)` item counts a described Map Run reports.
fn counts(case: &str, described: &Value) -> (i64, i64, i64, i64) {
    let read = |member: &str| {
        described
            .pointer(&format!("/itemCounts/{member}"))
            .and_then(Value::as_i64)
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected an itemCounts.{member} in {described:?}")
            })
    };
    (
        read("pending"),
        read("running"),
        read("succeeded"),
        read("total"),
    )
}

/// Look at the Map Run again until `settled` holds for its item counts, and report what it
/// answered then.
async fn counted_until(
    emulator: &Emulator,
    case: &str,
    map_run_arn: &str,
    wanted: &str,
    settled: impl Fn((i64, i64, i64, i64)) -> bool,
) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = describe_map_run(emulator, map_run_arn).await;
        if settled(counts(case, &described)) {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted}, got {described:?}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// RULE: a Map Run works its items under the limit it is running with and reaches the status
/// those items produced, with every one of them counted — one item at a time, several at a
/// time, and with a new limit written once it has nothing left to begin.
#[tokio::test]
async fn a_map_run_works_every_item_under_the_limit_it_is_running_with() {
    let emulator = Emulator::new();

    // (case, the limit the state declares, how many items, whether a caller writes a new
    // limit once the run has no item left to begin)
    let rows: [(&str, i64, usize, bool); 3] = [
        ("one item at a time", 1, 3, false),
        ("two items at a time", 2, 3, false),
        // The LATE-update complement of `map_run_raised_limit_releases_items`:
        // `UpdateMapRun` arrives after the run has started its last item, so the new limit
        // releases nothing at all and the run must go on finishing what is in flight. The
        // raise that DOES release items still held back is pinned by that other suite.
        ("one at a time, lifted once nothing is pending", 1, 3, true),
    ];

    for (index, (case, declared, count, lift)) in rows.into_iter().enumerate() {
        let machine = create_machine(
            &emulator,
            &format!("dispatch-{index}"),
            &definition(declared),
        )
        .await;
        let execution =
            start_execution(&emulator, &machine, "only", &items(count).to_string()).await;
        let map_run = map_run_of(&emulator, case, &execution).await;

        // The limit bounds what the run works on at once: the items past it are PENDING,
        // which is what the run has still to begin.
        let in_flight = declared.min(i64::try_from(count).expect("the item count fits"));
        // Looked for while the run has finished NOTHING, so this is the state at the start
        // of the run and never a later one a limit of one passes through again.
        let described = counted_until(
            &emulator,
            case,
            &map_run,
            "the declared limit's worth of items in flight before any has finished",
            |(_, running, succeeded, _)| running == in_flight && succeeded == 0,
        )
        .await;
        let total = i64::try_from(count).expect("the item count fits");
        assert_eq!(
            counts(case, &described),
            (total - in_flight, in_flight, 0, total),
            "case {case:?}: expected the items past the declared limit to be pending, got \
             {described:?}"
        );

        if lift {
            // Once the run has begun its last item there is nothing left to release: the
            // update is still applied, and the run goes on finishing the items in flight.
            counted_until(
                &emulator,
                case,
                &map_run,
                "the run to have begun its last item",
                |(pending, running, _, _)| pending == 0 && running > 0,
            )
            .await;
            emulator
                .ok(
                    "UpdateMapRun",
                    &json!({ "mapRunArn": &map_run, "maxConcurrency": 0 }),
                )
                .await;
            let described = describe_map_run(&emulator, &map_run).await;
            assert_eq!(
                described.get("maxConcurrency").and_then(Value::as_i64),
                Some(0),
                "case {case:?}: expected the limit the request named, got {described:?}"
            );
        }

        // Every item is worked and counted, and the run reaches the status they produced.
        let described = counted_until(
            &emulator,
            case,
            &map_run,
            "every item counted as succeeded",
            |(_, _, succeeded, _)| succeeded == total,
        )
        .await;
        assert_eq!(
            counts(case, &described),
            (0, 0, total, total),
            "case {case:?}: expected every item succeeded and none left, got {described:?}"
        );
        // The status follows the items: a run whose last item has just been counted reports
        // it once the run itself has stopped running, so what is waited for is that status.
        let deadline = Instant::now() + DEADLINE;
        let settled_run = loop {
            let described = describe_map_run(&emulator, &map_run).await;
            if described.get("status").and_then(Value::as_str) != Some("RUNNING") {
                break described;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the Map Run to stop running, got {described:?}"
            );
            tokio::time::sleep(POLL).await;
        };
        assert_eq!(
            settled_run.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the Map Run to succeed, got {settled_run:?}"
        );

        // And the execution around it leaves RUNNING with the results its items produced.
        let settled = settled_execution(&emulator, case, &execution).await;
        assert_eq!(
            settled.get("status").and_then(Value::as_str),
            Some("SUCCEEDED"),
            "case {case:?}: expected the execution to succeed, got {settled:?}"
        );
        let produced: Value = settled
            .get("output")
            .and_then(Value::as_str)
            .map(|text| serde_json::from_str(text).expect("the output is JSON"))
            .unwrap_or_else(|| panic!("case {case:?}: expected an output in {settled:?}"));
        assert_eq!(
            produced,
            items(count)["regions"],
            "case {case:?}: expected one result per item, in item order, got {produced}"
        );
    }
}
