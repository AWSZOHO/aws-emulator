// SPDX-License-Identifier: CC0-1.0

//! How long a step RUNS for, end to end over the wire.
//!
//! THE RULE: a step is `RUNNING` for as long as the work it submitted takes. "Amazon EMR
//! executes each step in the order listed" (`AddJobFlowSteps` doc) and `DescribeStep` is how a
//! client watches that execution, so a command line that STATES a wait holds its step — and
//! the cluster running it — for the time it stated, bounded by the ceiling the session puts on
//! what one program may state, while a line that states no wait of its own keeps the one span
//! the runner gives every step. A cluster reports `RUNNING` while such a step runs, and "you
//! can cancel steps that are in a `PENDING` or `RUNNING` state" (`CancelSteps` doc) holds for
//! the whole of that time: the cancel is acknowledged, the step settles `CANCELLED` and the
//! cluster rests again.
//!
//! The rows span what the rule generalises over: how long the line states it takes (none at
//! all, one wait, two waits that add up, a wait past what the session allows) and where the
//! wait sits in the line (the whole line, and a wait followed by more of it).
//!
//! Nothing here sleeps for a span or asserts on a clock. The step that states NO wait is the
//! reference: once it has reached a state it never leaves, the span the runner gives every
//! step has passed for the clusters launched beside it too — so a step still `RUNNING` then is
//! one held by the time its own command stated.

use std::time::Instant;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::node_hadoop_filesystem::{
    emr_ok, emulator, launch, launch_request, shell, step_config, DEADLINE, POLL_INTERVAL,
    TERMINAL,
};

/// The state a cluster reports while a step of its queue is running, and the one it reports
/// with nothing left to run.
const RUNNING: &str = "RUNNING";
const WAITING: &str = "WAITING";

/// One row: the command line its step submits, and whether that line states a wait that must
/// hold the step open.
struct Row {
    case: &'static str,
    program: &'static str,
    /// Whether the line states a wait of its own, which is what holds the step `RUNNING`.
    states_a_wait: bool,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a line that states no wait at all",
            program: "true",
            states_a_wait: false,
        },
        Row {
            case: "a line that is one wait",
            program: "sleep 60",
            states_a_wait: true,
        },
        Row {
            case: "two waits that add up",
            program: "sleep 30; sleep 45",
            states_a_wait: true,
        },
        Row {
            case: "a wait past what the session allows",
            program: "sleep 1500",
            states_a_wait: true,
        },
        Row {
            case: "a wait before the rest of the line",
            program: "sleep 90; printf done",
            states_a_wait: true,
        },
    ]
}

/// The state the cluster `cluster_id` reports now.
async fn cluster_state(router: &MultiServiceRouter, cluster_id: &str) -> String {
    let described = emr_ok(router, "DescribeCluster", json!({ "ClusterId": cluster_id })).await;
    described["Cluster"]["Status"]["State"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The state the step `step_id` reports now.
async fn step_state(router: &MultiServiceRouter, cluster_id: &str, step_id: &str) -> String {
    let described = emr_ok(
        router,
        "DescribeStep",
        json!({ "ClusterId": cluster_id, "StepId": step_id }),
    )
    .await;
    described["Step"]["Status"]["State"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The one step of `cluster_id`, as `ListSteps` names it.
async fn only_step(case: &str, router: &MultiServiceRouter, cluster_id: &str) -> String {
    let listed = emr_ok(router, "ListSteps", json!({ "ClusterId": cluster_id })).await;
    let steps = listed["Steps"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        steps.len(),
        1,
        "case {case:?}: the launch's one step is the cluster's queue, got {listed}"
    );
    steps[0]["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a step is named under a minted id, got {listed}"))
        .to_string()
}

/// Look again until the step reports a state the predicate accepts, and answer it.
async fn step_until(
    case: &str,
    router: &MultiServiceRouter,
    cluster_id: &str,
    step_id: &str,
    wanted: &str,
    accepts: impl Fn(&str) -> bool,
) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let state = step_state(router, cluster_id, step_id).await;
        if accepts(&state) {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the step to report {wanted}, last read {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until the cluster reports `wanted`.
async fn cluster_until(case: &str, router: &MultiServiceRouter, cluster_id: &str, wanted: &str) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let state = cluster_state(router, cluster_id).await;
        if state == wanted {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the cluster to report {wanted}, last read {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// THE RULE over the whole table.
#[tokio::test]
async fn a_step_runs_for_as_long_as_the_work_it_submitted_takes() {
    let router = emulator();
    let rows = rows();

    // Every row's cluster is launched before any is polled, so the phases the clock owes them
    // run together and every queue starts at about the same instant.
    let mut launched: Vec<String> = Vec::new();
    for row in &rows {
        launched.push(
            launch(
                &router,
                row.case,
                launch_request(row.case, json!([step_config(row.case, shell(row.program))])),
            )
            .await,
        );
    }

    // Each row's step, read back under the id Amazon EMR minted for it, once its turn has come.
    let mut watched: Vec<String> = Vec::new();
    for (row, cluster_id) in rows.iter().zip(&launched) {
        let step_id = only_step(row.case, &router, cluster_id).await;
        step_until(row.case, &router, cluster_id, &step_id, "a started state", |state| {
            state != "PENDING"
        })
        .await;
        watched.push(step_id);
    }

    // THE REFERENCE: the step whose line states no wait ends on its own, so once it has
    // settled the span the runner gives every step has passed for all of them.
    let reference = rows
        .iter()
        .zip(&launched)
        .zip(&watched)
        .find(|((row, _), _)| !row.states_a_wait)
        .map(|((row, cluster_id), step_id)| (row.case, cluster_id.clone(), step_id.clone()))
        .expect("the table carries the row that states no wait");
    let settled = step_until(
        reference.0,
        &router,
        &reference.1,
        &reference.2,
        "a terminal state",
        |state| TERMINAL.contains(&state),
    )
    .await;
    assert_eq!(
        settled, "COMPLETED",
        "case {:?}: a line that ran through ends COMPLETED, got {settled:?}",
        reference.0
    );
    // And its cluster, with nothing left to run, goes back to resting.
    cluster_until(reference.0, &router, &reference.1, WAITING).await;

    // Every row whose line STATES a wait is still running then, and its cluster says so.
    for ((row, cluster_id), step_id) in rows
        .iter()
        .zip(&launched)
        .zip(&watched)
        .filter(|((row, _), _)| row.states_a_wait)
    {
        let case = row.case;
        let state = step_state(&router, cluster_id, step_id).await;
        assert_eq!(
            state, RUNNING,
            "case {case:?}: a step whose line states a wait is still running once a step that \
             states none has settled, got {state:?}"
        );
        let reported = cluster_state(&router, cluster_id).await;
        assert_eq!(
            reported, RUNNING,
            "case {case:?}: a cluster with a step still running reports {RUNNING}, got \
             {reported:?}"
        );

        // A cancel reaches that step for the whole of the time its line stated: it is
        // acknowledged, the step settles CANCELLED, and the cluster rests again.
        let answered = emr_ok(
            &router,
            "CancelSteps",
            json!({
                "ClusterId": cluster_id,
                "StepIds": [step_id],
                "StepCancellationOption": "TERMINATE_PROCESS",
            }),
        )
        .await;
        let info: Value = answered["CancelStepsInfoList"][0].clone();
        assert_eq!(
            info["StepId"].as_str(),
            Some(step_id.as_str()),
            "case {case:?}: the cancel answers for the step it was asked about, got {answered}"
        );
        assert_eq!(
            info["Status"].as_str(),
            Some("SUBMITTED"),
            "case {case:?}: the cancel of a running step is acknowledged, got {answered}"
        );
        let ended = step_until(case, &router, cluster_id, step_id, "CANCELLED", |state| {
            TERMINAL.contains(&state)
        })
        .await;
        assert_eq!(
            ended, "CANCELLED",
            "case {case:?}: a step whose cancel was acknowledged settles CANCELLED, got \
             {ended:?}"
        );
        cluster_until(case, &router, cluster_id, WAITING).await;
    }
}
