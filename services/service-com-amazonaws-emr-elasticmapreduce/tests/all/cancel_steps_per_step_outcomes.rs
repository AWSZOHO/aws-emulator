// SPDX-License-Identifier: CC0-1.0

//! What one `CancelSteps` call answers for EACH step id it names.
//!
//! THE RULE: `CancelSteps` succeeds at 200 and reports its outcome per step, one
//! `CancelStepsInfo` per requested id — "a list of CancelStepsInfo, which shows the status of
//! specified cancel requests for each StepID specified"
//! (`CancelStepsOutput$CancelStepsInfoList` doc). `CancelStepsInfo$Status` is a
//! `CancelStepsRequestStatus`, whose values are exactly `SUBMITTED` and `FAILED`
//! (`smithy_query(query="shape", shape="com.amazonaws.emr#CancelStepsRequestStatus")`), and
//! `CancelStepsInfo$Reason` is "the reason for the failure if the CancelSteps request fails"
//! (`CancelStepsInfo$Reason` doc). So each id is decided on ITS OWN state: a step the cancel may
//! still act on — "you can cancel steps that are in a `PENDING` or `RUNNING` state"
//! (`CancelSteps` doc) — gets `SUBMITTED` and explains nothing, while a step that has reached a
//! state it never leaves gets `FAILED` carrying the service's own sentence for that refusal,
//! whose single variable part is the state that step is in now. One batch therefore answers a
//! different outcome per entry, in request order, while the enclosing call still succeeds.
//!
//! The rows span what the rule generalises over: the state each named step is in (`PENDING`,
//! `RUNNING`, and each terminal `StepState` — `COMPLETED`, `FAILED`, `CANCELLED` and the
//! `INTERRUPTED` only a cluster's shutdown reaches), an id the cluster carries no step for, how
//! many ids one request names, and where in the request order each sits — the same cluster and
//! the same call for all of them, so what differs in the answer is only the step.
//!
//! The suite `tests/all/step_state_change_reason.rs` owns the complementary single-step rows and
//! the fixture helpers both reuse; every case here drives the real HTTP path through the `Emr`
//! harness `tests/all/job_flow_lifecycle.rs` owns.

use serde_json::json;

use crate::job_flow_lifecycle::{at, Emr};
use crate::step_state_change_reason::{
    await_step_state, await_waiting_cluster, launch_request, step, submitted_step_ids,
    SETTLED_STATES,
};

/// A well-shaped step id the service has minted for no step: the `s-` prefix and the body width
/// every minted id carries, with a body past any sequence this fixture reaches.
const UNMINTED_STEP_ID: &str = "s-ZZZZZZZZZZZZZ";

/// The refusal sentence a per-step `FAILED` entry carries for a step that is past cancelling.
///
/// Spelled out here rather than imported from the crate, so the case asserts the wording a
/// client reads rather than agreeing with whatever the service happens to hold.
fn past_cancelling(state: &str) -> String {
    format!("Cannot cancel the step. It is already {state}.")
}

/// What one entry of the answer must say.
enum Outcome {
    /// The cancel may act on this step: accepted, explaining nothing.
    Submitted,
    /// The step is past cancelling: refused, naming the state it is in now.
    PastCancelling(&'static str),
    /// The cluster carries no such step: refused with an explanation of its own.
    NoSuchStep,
}

/// THE RULE over a whole batch: one `CancelSteps` naming steps in every state at once answers
/// each entry from that step's own state, in request order, and still succeeds.
#[tokio::test]
async fn one_cancel_request_answers_each_named_step_from_its_own_state() {
    let case = "a mixed cancel batch";
    let emr = Emr::new();
    let cluster_id = emr
        .run_job_flow(launch_request(
            case,
            vec![
                step("completes", "true"),
                step("fails", "false"),
                step("is cancelled while queued", "true"),
            ],
        ))
        .await;
    let launched = submitted_step_ids(&emr, &cluster_id, 3).await;

    // The third step is cancelled while the cluster is still coming up and every step of it is
    // therefore queued, which is what leaves it CANCELLED by the time the batch below runs.
    let accepted = emr
        .ok(
            "CancelSteps",
            json!({ "ClusterId": &cluster_id, "StepIds": [&launched[2]] }),
        )
        .await;
    assert_eq!(
        at(&accepted, &["CancelStepsInfoList"])[0]["Status"].as_str(),
        Some("SUBMITTED"),
        "case {case:?}: a queued step's cancel is accepted, got {accepted}"
    );

    for (row, step_id, expected) in [
        ("already completed", &launched[0], "COMPLETED"),
        ("already failed", &launched[1], "FAILED"),
        ("already cancelled", &launched[2], "CANCELLED"),
    ] {
        let reached = await_step_state(row, &emr, &cluster_id, step_id, SETTLED_STATES).await;
        assert_eq!(
            reached, expected,
            "case {row:?}: the fixture's step must settle {expected}"
        );
    }

    // A cluster that runs one step at a time (`StepConcurrencyLevel` defaults to 1) starts the
    // first of the two steps added together and queues the second behind it, so the batch below
    // names one RUNNING step and one PENDING step as well.
    await_waiting_cluster(case, &emr, &cluster_id).await;
    let added = emr
        .ok(
            "AddJobFlowSteps",
            json!({
                "JobFlowId": &cluster_id,
                "Steps": [
                    step("runs while the batch is cancelled", "sleep 30; true"),
                    step("waits behind it", "true"),
                ],
            }),
        )
        .await;
    let running_id = added["StepIds"][0]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: AddJobFlowSteps answers a StepId, got {added}"))
        .to_string();
    let queued_id = added["StepIds"][1]
        .as_str()
        .unwrap_or_else(|| {
            panic!("case {case:?}: AddJobFlowSteps answers both StepIds, got {added}")
        })
        .to_string();
    let under_way = await_step_state(case, &emr, &cluster_id, &running_id, &["RUNNING"]).await;
    assert_eq!(
        under_way, "RUNNING",
        "case {case:?}: the first step added must be observable as running"
    );
    let behind_it = emr
        .ok(
            "DescribeStep",
            json!({ "ClusterId": &cluster_id, "StepId": &queued_id }),
        )
        .await;
    assert_eq!(
        at(&behind_it, &["Step", "Status", "State"]).as_str(),
        Some("PENDING"),
        "case {case:?}: the step behind the running one waits its turn, got {behind_it}"
    );

    // ONE request naming every one of them, deliberately interleaving the outcomes so an entry
    // that was merely copied from its neighbour cannot pass.
    let requested = [
        (
            "already completed",
            launched[0].clone(),
            Outcome::PastCancelling("COMPLETED"),
        ),
        ("running", running_id.clone(), Outcome::Submitted),
        (
            "already failed",
            launched[1].clone(),
            Outcome::PastCancelling("FAILED"),
        ),
        ("no such step", UNMINTED_STEP_ID.to_string(), Outcome::NoSuchStep),
        (
            "already cancelled",
            launched[2].clone(),
            Outcome::PastCancelling("CANCELLED"),
        ),
        ("queued", queued_id.clone(), Outcome::Submitted),
    ];
    let answered = emr
        .ok(
            "CancelSteps",
            json!({
                "ClusterId": &cluster_id,
                "StepIds": requested.iter().map(|(_, id, _)| id.clone()).collect::<Vec<String>>(),
            }),
        )
        .await;
    let entries = at(&answered, &["CancelStepsInfoList"])
        .as_array()
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        entries.len(),
        requested.len(),
        "case {case:?}: one entry per requested id, got {answered}"
    );

    for ((row, step_id, outcome), entry) in requested.iter().zip(&entries) {
        assert_eq!(
            entry["StepId"].as_str(),
            Some(step_id.as_str()),
            "case {row:?}: the entry answers for the step it was asked about, got {entry}"
        );
        match outcome {
            Outcome::Submitted => {
                assert_eq!(
                    entry["Status"].as_str(),
                    Some("SUBMITTED"),
                    "case {row:?}: a step the cancel may act on is submitted, got {entry}"
                );
                assert!(
                    entry["Reason"].is_null(),
                    "case {row:?}: an accepted cancel explains nothing, got {entry}"
                );
            }
            Outcome::PastCancelling(state) => {
                assert_eq!(
                    entry["Status"].as_str(),
                    Some("FAILED"),
                    "case {row:?}: a step past cancelling fails its entry, got {entry}"
                );
                assert_eq!(
                    entry["Reason"].as_str().unwrap_or_default(),
                    past_cancelling(state),
                    "case {row:?}: wrong refusal sentence, got {entry}"
                );
            }
            Outcome::NoSuchStep => {
                assert_eq!(
                    entry["Status"].as_str(),
                    Some("FAILED"),
                    "case {row:?}: an id the cluster carries no step for fails its entry, got \
                     {entry}"
                );
                let reason = entry["Reason"].as_str().unwrap_or_default();
                assert!(
                    !reason.is_empty() && !reason.starts_with("Cannot cancel the step."),
                    "case {row:?}: the entry must explain that no such step exists, got {entry}"
                );
            }
        }
    }

    // The batch moved exactly the steps it accepted and left the rest where they were: the
    // terminal states it refused for are unchanged by having been asked about.
    for (row, step_id, expected) in [
        ("already completed", &launched[0], "COMPLETED"),
        ("already failed", &launched[1], "FAILED"),
        ("already cancelled", &launched[2], "CANCELLED"),
    ] {
        let read_back = emr
            .ok(
                "DescribeStep",
                json!({ "ClusterId": &cluster_id, "StepId": step_id }),
            )
            .await;
        assert_eq!(
            at(&read_back, &["Step", "Status", "State"]).as_str(),
            Some(expected),
            "case {row:?}: a refused cancel changes nothing about the step, got {read_back}"
        );
    }
    for (row, step_id) in [("running", &running_id), ("queued", &queued_id)] {
        let reached =
            await_step_state(row, &emr, &cluster_id, step_id, &["CANCELLED", "CANCEL_PENDING"])
                .await;
        assert!(
            ["CANCELLED", "CANCEL_PENDING"].contains(&reached.as_str()),
            "case {row:?}: an accepted cancel moves the step, got {reached:?}"
        );
    }
}

/// THE SAME RULE at the one terminal state only a cluster's shutdown reaches: a step cut short
/// when its cluster went away is past cancelling too, and its entry names `INTERRUPTED` — the
/// state read back from the step itself, not one the request mentioned.
#[tokio::test]
async fn a_cancel_of_a_step_its_cluster_cut_short_names_the_interrupted_state() {
    let case = "already interrupted";
    let emr = Emr::new();
    let cluster_id = emr
        .run_job_flow(launch_request("a step cut short by its cluster", Vec::new()))
        .await;
    // The step is added to a cluster that is already waiting for work, so it is running from the
    // moment it is accepted — which is the state a cluster shutdown interrupts.
    await_waiting_cluster(case, &emr, &cluster_id).await;
    let added = emr
        .ok(
            "AddJobFlowSteps",
            json!({
                "JobFlowId": &cluster_id,
                "Steps": [step("runs until the cluster goes away", "sleep 30; true")],
            }),
        )
        .await;
    let step_id = added["StepIds"][0]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: AddJobFlowSteps answers a StepId, got {added}"))
        .to_string();
    let under_way = await_step_state(case, &emr, &cluster_id, &step_id, &["RUNNING"]).await;
    assert_eq!(
        under_way, "RUNNING",
        "case {case:?}: the step must be observable as running before the shutdown"
    );

    emr.ok("TerminateJobFlows", json!({ "JobFlowIds": [&cluster_id] }))
        .await;
    let reached = await_step_state(case, &emr, &cluster_id, &step_id, SETTLED_STATES).await;
    assert_eq!(
        reached, "INTERRUPTED",
        "case {case:?}: a running step its cluster took with it is interrupted"
    );

    let answered = emr
        .ok(
            "CancelSteps",
            json!({ "ClusterId": &cluster_id, "StepIds": [&step_id] }),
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
    assert_eq!(
        entry["Reason"].as_str().unwrap_or_default(),
        past_cancelling("INTERRUPTED"),
        "case {case:?}: wrong refusal sentence, got {entry}"
    );
    let read_back = emr
        .ok(
            "DescribeStep",
            json!({ "ClusterId": &cluster_id, "StepId": &step_id }),
        )
        .await;
    assert_eq!(
        at(&read_back, &["Step", "Status", "State"]).as_str(),
        Some("INTERRUPTED"),
        "case {case:?}: a refused cancel changes nothing about the step, got {read_back}"
    );
}
