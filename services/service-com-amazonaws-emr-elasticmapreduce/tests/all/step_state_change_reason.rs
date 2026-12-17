// SPDX-License-Identifier: CC0-1.0

//! Why a step changed state, and why a cancel it is past could not act on it.
//!
//! THE RULE: a step's `Status.StateChangeReason` is "the reason for the step execution status
//! change" (`StepStatus$StateChangeReason` doc) and its `Message` "the descriptive message for
//! the state change reason" (`StepStateChangeReason$Message` doc), so a step moved for a reason
//! the service attributes carries that reason in EVERY read of its status — `DescribeStep`'s
//! `Step.Status` and the `Steps[*].Status` of `ListSteps` project one record — and a step whose
//! moves carry no reason reports none. A cancel the CALLER asked for is such a move, and its
//! message is Amazon EMR's own fixed sentence for it. Where a cancel cannot act on a step at
//! all, the per-step entry's `Reason` — "the reason for the failure if the CancelSteps request
//! fails" (`CancelStepsInfo$Reason` doc) — is the service's own fixed sentence for that refusal,
//! whose single variable part is the state the step is in now.
//!
//! The rows span what the rule generalises over: the state the cancel acted FROM (a queued step
//! and one whose execution is under way), the state the cancelled step is READ in (the state the
//! cancel put it in, and the one the clock then owes it), the read it is reported through (both
//! projections), how many steps one request cancels (one, two, and a repeat of one already
//! cancelled), the state a refused cancel's sentence names (every terminal `StepState` this
//! service's own lifecycle reaches), and the controls a cancel never touched (a step that
//! completed, which carries no reason, and one that failed, which carries its failure's).
//!
//! Every case drives the real HTTP path through the `Emr` harness
//! `tests/all/job_flow_lifecycle.rs` owns, and reads a step back only through `DescribeStep` and
//! `ListSteps`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::job_flow_lifecycle::{at, Emr, INSTANCE_PROFILE, SERVICE_ROLE};

/// `StepStateChangeReason$Message` of a step the caller cancelled.
///
/// Recorded behavior for the text: Amazon EMR's own fixed sentence for that transition, with
/// nothing of the request, the step or the cluster in it. Spelled out here rather than imported
/// from the crate, so the case asserts the wording a client reads rather than agreeing with
/// whatever the service happens to hold.
const CANCELLED_BY_USER: &str = "Cancelled by user";

/// How long a wait for a state the clock owes a cluster or one of its steps may take before a
/// case gives up: far above every span this service owes either, so a slow or loaded host delays
/// a wait rather than failing it.
const WAIT_DEADLINE: Duration = Duration::from_secs(90);

/// One look at the resource inside [`WAIT_DEADLINE`].
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The states a step never leaves, which is where a cancel is past acting on it
/// (`smithy_query(query="shape", shape="com.amazonaws.emr#StepState")` — `COMPLETED`,
/// `CANCELLED`, `FAILED` and `INTERRUPTED`; the last is reached only by the shutdown of a
/// step's cluster, which no case here performs).
pub(crate) const SETTLED_STATES: &[&str] =
    &["COMPLETED", "CANCELLED", "FAILED", "INTERRUPTED"];

/// A `StepConfig` whose command line is `program`, with the failure action that leaves the rest
/// of the queue alone so one row's failing step does not stop another's.
pub(crate) fn step(name: &str, program: &str) -> Value {
    json!({
        "Name": name,
        "ActionOnFailure": "CONTINUE",
        "HadoopJarStep": {
            "Jar": "command-runner.jar",
            "Args": ["bash", "-c", program],
        },
    })
}

/// A cluster that stays up, launched with `steps` already submitted.
pub(crate) fn launch_request(name: &str, steps: Vec<Value>) -> Value {
    json!({
        "Name": name,
        "JobFlowRole": INSTANCE_PROFILE,
        "ServiceRole": SERVICE_ROLE,
        "Instances": {
            "InstanceCount": 1,
            "MasterInstanceType": "m5.xlarge",
            "KeepJobFlowAliveWhenNoSteps": true,
        },
        "Steps": steps,
    })
}

/// The ids of a cluster's steps in SUBMISSION order (`ListSteps` reports newest first).
pub(crate) async fn submitted_step_ids(
    emr: &Emr,
    cluster_id: &str,
    expected: usize,
) -> Vec<String> {
    let listed = emr.list_steps(json!({ "ClusterId": cluster_id })).await;
    let mut ids: Vec<String> = listed["Steps"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|step| step["Id"].as_str().unwrap_or_default().to_string())
        .collect();
    ids.reverse();
    assert_eq!(
        ids.len(),
        expected,
        "the fixture must persist {expected} steps, got {listed}"
    );
    ids
}

/// One step's `StepStatus` as each read projects it, both fetched over the wire.
async fn status_projections(
    emr: &Emr,
    cluster_id: &str,
    step_id: &str,
) -> Vec<(&'static str, Value)> {
    let described = emr
        .ok(
            "DescribeStep",
            json!({ "ClusterId": cluster_id, "StepId": step_id }),
        )
        .await;
    let listed = emr
        .list_steps(json!({ "ClusterId": cluster_id, "StepIds": [step_id] }))
        .await;
    vec![
        (
            "DescribeStep",
            at(&described, &["Step", "Status"]).clone(),
        ),
        (
            "ListSteps",
            at(&listed["Steps"][0], &["Status"]).clone(),
        ),
    ]
}

/// Poll `DescribeStep` until the step reports one of `states`.
pub(crate) async fn await_step_state(
    case: &str,
    emr: &Emr,
    cluster_id: &str,
    step_id: &str,
    states: &[&str],
) -> String {
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let out = emr
            .ok(
                "DescribeStep",
                json!({ "ClusterId": cluster_id, "StepId": step_id }),
            )
            .await;
        let state = at(&out, &["Step", "Status", "State"])
            .as_str()
            .unwrap_or_default()
            .to_string();
        if states.contains(&state.as_str()) {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the step to reach one of {states:?}, got {state:?} in {out}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Poll `DescribeStep` until the step is RUNNING, giving up as soon as it has gone past running
/// — a step that settled before any read saw it was never observable as a running one, which is
/// what the message says.
async fn await_running_step(case: &str, emr: &Emr, cluster_id: &str, step_id: &str) {
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let out = emr
            .ok(
                "DescribeStep",
                json!({ "ClusterId": cluster_id, "StepId": step_id }),
            )
            .await;
        let state = at(&out, &["Step", "Status", "State"])
            .as_str()
            .unwrap_or_default()
            .to_string();
        if state == "RUNNING" {
            return;
        }
        assert!(
            Instant::now() < deadline && state == "PENDING",
            "case {case:?}: expected the step to be observable as RUNNING, got {state:?} in \
             {out}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Poll `DescribeCluster` until the cluster is waiting for work, so a step added to it starts.
pub(crate) async fn await_waiting_cluster(case: &str, emr: &Emr, cluster_id: &str) {
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let cluster = emr.describe_cluster(cluster_id).await;
        let state = at(&cluster, &["Status", "State"])
            .as_str()
            .unwrap_or_default()
            .to_string();
        if state == "WAITING" {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the cluster to wait for work, got {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Assert both projections of `step_id`'s status report `expected` as the reason for its state
/// change, and no code beside it ("currently, the service provides no code for the state
/// change", `StepStateChangeReason$Code` doc).
async fn assert_reported_reason(
    case: &str,
    emr: &Emr,
    cluster_id: &str,
    step_id: &str,
    expected: Option<&str>,
) {
    for (read, status) in status_projections(emr, cluster_id, step_id).await {
        let message = at(&status, &["StateChangeReason", "Message"])
            .as_str()
            .map(str::to_string);
        assert_eq!(
            message.as_deref(),
            expected,
            "case {case:?}: {read} must report {expected:?} as the state change reason, got \
             {status}"
        );
        assert!(
            at(&status, &["StateChangeReason", "Code"]).is_null(),
            "case {case:?}: {read} reports no state change code, got {status}"
        );
    }
}

/// THE RULE for a cancel the caller asked for: the step records WHY it moved, and both reads
/// report that reason — in the state the cancel put the step in and in the one the clock then
/// owes it — however many steps the request named. A step no cancel touched reports no reason of
/// a cancellation: one that completed reports none at all, and one that failed reports its
/// failure's.
#[tokio::test]
async fn a_cancelled_step_reports_why_it_changed_state_in_both_reads() {
    let emr = Emr::new();
    let cluster_id = emr
        .run_job_flow(launch_request(
            "cancelled steps carry their reason",
            vec![
                step("cancelled on its own", "true"),
                step("cancelled in a batch", "true"),
                step("cancelled beside it", "true"),
                step("left to complete", "true"),
                step("left to fail", "false"),
            ],
        ))
        .await;
    let ids = submitted_step_ids(&emr, &cluster_id, 5).await;

    // The cluster is still coming up, so every step is queued behind it: these cancels reach
    // their steps while they are PENDING.
    for (case, requested) in [
        ("one step", vec![ids[0].clone()]),
        ("two steps at once", vec![ids[1].clone(), ids[2].clone()]),
        // "CancelSteps is idempotent" (`CancelSteps` doc): cancelling one already cancelled is
        // accepted again, and must not lose the reason recorded the first time.
        ("a step already cancelled", vec![ids[0].clone()]),
    ] {
        let answered = emr
            .ok(
                "CancelSteps",
                json!({ "ClusterId": &cluster_id, "StepIds": requested }),
            )
            .await;
        for entry in at(&answered, &["CancelStepsInfoList"])
            .as_array()
            .cloned()
            .unwrap_or_default()
        {
            assert_eq!(
                entry["Status"].as_str(),
                Some("SUBMITTED"),
                "case {case:?}: a queued step's cancel is accepted, got {entry}"
            );
            assert!(
                entry["Reason"].is_null(),
                "case {case:?}: an accepted cancel explains nothing, got {entry}"
            );
        }
    }

    // Read straight after the cancel: the step is in the state the cancel put it in, or in the
    // one the clock owes it next — either way it says why it got there.
    for (ordinal, step_id) in ids[..3].iter().enumerate() {
        let case = format!("cancelled step {ordinal}, read as the cancel left it");
        let projections = status_projections(&emr, &cluster_id, step_id).await;
        for (read, status) in &projections {
            let state = at(status, &["State"]).as_str().unwrap_or_default();
            assert!(
                ["CANCEL_PENDING", "CANCELLED"].contains(&state),
                "case {case:?}: {read} must report a cancelled step as stopping or stopped, \
                 got {status}"
            );
        }
        assert_reported_reason(&case, &emr, &cluster_id, step_id, Some(CANCELLED_BY_USER)).await;
    }

    // … and once the clock has moved it, the same reason stands in both reads.
    for (ordinal, step_id) in ids[..3].iter().enumerate() {
        let case = format!("cancelled step {ordinal}, read once the move landed");
        let reached = await_step_state(&case, &emr, &cluster_id, step_id, &["CANCELLED"]).await;
        assert_eq!(
            reached, "CANCELLED",
            "case {case:?}: the clock owes a cancelled step CANCELLED"
        );
        assert_reported_reason(&case, &emr, &cluster_id, step_id, Some(CANCELLED_BY_USER)).await;
    }

    // The controls: the steps nothing cancelled run to their own end.
    let completed = await_step_state(
        "left to complete",
        &emr,
        &cluster_id,
        &ids[3],
        SETTLED_STATES,
    )
    .await;
    assert_eq!(
        completed, "COMPLETED",
        "case \"left to complete\": a command that exited zero completes its step"
    );
    assert_reported_reason("left to complete", &emr, &cluster_id, &ids[3], None).await;

    let failed =
        await_step_state("left to fail", &emr, &cluster_id, &ids[4], SETTLED_STATES).await;
    assert_eq!(
        failed, "FAILED",
        "case \"left to fail\": a command that exited non-zero fails its step"
    );
    for (read, status) in status_projections(&emr, &cluster_id, &ids[4]).await {
        let message = at(&status, &["StateChangeReason", "Message"])
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert_eq!(
            Some(message.as_str()),
            at(&status, &["FailureDetails", "Reason"]).as_str(),
            "case \"left to fail\": {read} must report the failure as the reason, got {status}"
        );
        assert!(
            !message.is_empty() && message != CANCELLED_BY_USER,
            "case \"left to fail\": a step nobody cancelled says why it really failed, got \
             {status}"
        );
    }
}

/// THE SAME RULE for a cancel that reaches a step whose execution is UNDER WAY: "you can cancel
/// steps that are in a `PENDING` or `RUNNING` state" (`CancelSteps` doc), and the reason the
/// cancelled step reports does not depend on which of the two it was cancelled from.
#[tokio::test]
async fn a_running_step_cancelled_reports_the_same_reason() {
    let case = "cancelled while running";
    let emr = Emr::new();
    let cluster_id = emr
        .run_job_flow(launch_request("a running step is cancelled", Vec::new()))
        .await;
    // The step is added to a cluster that is already waiting for work, so it is running from
    // the moment it is accepted.
    await_waiting_cluster(case, &emr, &cluster_id).await;
    let added = emr
        .ok(
            "AddJobFlowSteps",
            json!({
                "JobFlowId": &cluster_id,
                "Steps": [step("runs until it is cancelled", "sleep 30; true")],
            }),
        )
        .await;
    let step_id = added["StepIds"][0]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: AddJobFlowSteps answers a StepId"))
        .to_string();
    await_running_step(case, &emr, &cluster_id, &step_id).await;

    let answered = emr
        .ok(
            "CancelSteps",
            json!({ "ClusterId": &cluster_id, "StepIds": [&step_id] }),
        )
        .await;
    let entry = at(&answered, &["CancelStepsInfoList"])[0].clone();
    assert_eq!(
        entry["Status"].as_str(),
        Some("SUBMITTED"),
        "case {case:?}: a running step's cancel is accepted, got {entry}"
    );
    assert_reported_reason(case, &emr, &cluster_id, &step_id, Some(CANCELLED_BY_USER)).await;

    let reached = await_step_state(case, &emr, &cluster_id, &step_id, SETTLED_STATES).await;
    assert_eq!(
        reached, "CANCELLED",
        "case {case:?}: a cancelled step settles CANCELLED"
    );
    assert_reported_reason(case, &emr, &cluster_id, &step_id, Some(CANCELLED_BY_USER)).await;
}

/// THE RULE for a cancel a step is PAST: the entry fails carrying the service's own sentence for
/// that refusal, whose single variable part is the state the step is in now — read back from the
/// step itself — and nothing of the request, so the step id never appears in it. A step the
/// cancel CAN still act on is submitted and explains nothing.
#[tokio::test]
async fn a_cancel_a_step_is_past_explains_itself_with_the_state_it_is_in() {
    let emr = Emr::new();
    let cluster_id = emr
        .run_job_flow(launch_request(
            "a cancel past its step",
            vec![
                step("completes", "true"),
                step("fails", "false"),
                step("is cancelled first", "true"),
                step("is cancelled while queued", "true"),
            ],
        ))
        .await;
    let ids = submitted_step_ids(&emr, &cluster_id, 4).await;

    // The COMPLEMENT row runs first, while the cluster is still coming up and every step of it
    // is therefore queued: a cancel this step is not past is accepted and explains nothing.
    let queued = emr
        .ok(
            "DescribeStep",
            json!({ "ClusterId": &cluster_id, "StepId": &ids[3] }),
        )
        .await;
    assert_eq!(
        at(&queued, &["Step", "Status", "State"]).as_str(),
        Some("PENDING"),
        "case \"still queued\": a step of a cluster that is coming up is queued, got {queued}"
    );
    let answered = emr
        .ok(
            "CancelSteps",
            json!({ "ClusterId": &cluster_id, "StepIds": [&ids[3]] }),
        )
        .await;
    let entry = at(&answered, &["CancelStepsInfoList"])[0].clone();
    assert_eq!(
        entry["Status"].as_str(),
        Some("SUBMITTED"),
        "case \"still queued\": a step a cancel may act on is submitted, got {entry}"
    );
    assert!(
        entry["Reason"].is_null(),
        "case \"still queued\": an accepted cancel explains nothing, got {entry}"
    );

    // The step that must already be CANCELLED is cancelled while the cluster is still coming up
    // too; the other two run to their own ends.
    let answered = emr
        .ok(
            "CancelSteps",
            json!({ "ClusterId": &cluster_id, "StepIds": [&ids[2]] }),
        )
        .await;
    assert_eq!(
        at(&answered, &["CancelStepsInfoList"])[0]["Status"].as_str(),
        Some("SUBMITTED"),
        "case \"is cancelled first\": a queued step's cancel is accepted, got {answered}"
    );

    // One row per state a cancel is PAST: every terminal state this service's own step
    // lifecycle reaches.
    for (case, step_id, expected_state) in [
        ("already completed", &ids[0], "COMPLETED"),
        ("already failed", &ids[1], "FAILED"),
        ("already cancelled", &ids[2], "CANCELLED"),
    ] {
        let settled = await_step_state(case, &emr, &cluster_id, step_id, SETTLED_STATES).await;
        assert_eq!(
            settled, expected_state,
            "case {case:?}: the fixture's step must settle {expected_state}"
        );
        let answered = emr
            .ok(
                "CancelSteps",
                json!({ "ClusterId": &cluster_id, "StepIds": [step_id] }),
            )
            .await;
        let entry = at(&answered, &["CancelStepsInfoList"])[0].clone();
        assert_eq!(
            entry["StepId"].as_str(),
            Some(step_id.as_str()),
            "case {case:?}: the entry answers for the step it was asked about, got {entry}"
        );
        assert_eq!(
            entry["Status"].as_str(),
            Some("FAILED"),
            "case {case:?}: a step past cancelling fails its entry, got {entry}"
        );
        let reason = entry["Reason"].as_str().unwrap_or_default();
        assert_eq!(
            reason,
            format!("Cannot cancel the step. It is already {expected_state}."),
            "case {case:?}: wrong refusal sentence, got {entry}"
        );
        assert!(
            !reason.contains(step_id.as_str()),
            "case {case:?}: the sentence names no step id, got {entry}"
        );
    }
}

