// SPDX-License-Identifier: CC0-1.0

//! What a plan execution reports as the recovery time it MEASURED, driven over the wire.
//!
//! THE RULE UNDER TEST: `actualRecoveryTime` is the span the execution occupied — from the
//! instant it started to the instant it ended — reported as the ISO 8601 duration the
//! modelled `Duration` spells, and reported by `GetPlanExecution` and by the
//! `AbbreviatedExecution` projection `ListPlanExecutions` serves alike. An execution that
//! has not ended has measured nothing yet, so it reports none.
//!
//! The rows span the ways an execution ends and the ways it stands still: a workflow that
//! ran to its end, one that failed on a block this emulator cannot perform, one an operator
//! canceled, and the states an execution is still able to leave — which carry no `endTime`
//! either, since the span is still open.
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket, so what these cases observe is what an SDK observes.

use serde_json::{json, Value};

use crate::switch_support::{
    approval_step, decide, get_execution, plan_with_steps, poll_until_state, start_execution,
    unperformable_step, Emulator,
};

/// The Region every execution here targets: one of the two Regions the plan covers.
const TARGET_REGION: &str = "us-west-2";

/// The states an execution never leaves, from the model's `ExecutionState` enum
/// (`smithy_query(query="shape", shape="ExecutionState", model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`),
/// which are the ones a case about a FINISHED execution waits for.
const ENDED: &[&str] = &[
    "canceled",
    "completed",
    "completedMonitoringApplicationHealth",
    "completedWithExceptions",
    "failed",
    "planExecutionTimedOut",
];

/// One row: how the execution gets where it gets, and whether it has ended there.
struct Measured {
    case: &'static str,
    /// The steps the plan's `activate` workflow runs.
    steps: fn() -> Vec<Value>,
    /// Whether the case approves the step the execution stops on.
    approve: Option<&'static str>,
    /// Whether the case cancels the execution where it stands.
    cancel: bool,
    /// The `executionState` the case drives the execution to.
    state: &'static str,
}

/// RULE: an execution that has ended reports the span it occupied; one that has not ended
/// reports no recovery time at all.
#[tokio::test]
async fn an_execution_reports_the_span_it_occupied_once_it_has_ended() {
    let cases = [
        Measured {
            case: "waiting on a manual approval: still running",
            steps: || vec![approval_step("Approve")],
            approve: None,
            cancel: false,
            state: "pendingManualApproval",
        },
        Measured {
            case: "a workflow that ran to its end",
            steps: || vec![approval_step("Approve")],
            approve: Some("Approve"),
            cancel: false,
            state: "completed",
        },
        Measured {
            case: "a workflow with nothing to perform at all",
            steps: Vec::new,
            approve: None,
            cancel: false,
            state: "completed",
        },
        Measured {
            case: "a step this emulator cannot perform",
            steps: || vec![unperformable_step("Flip")],
            approve: None,
            cancel: false,
            state: "failed",
        },
        Measured {
            case: "an approval the operator declined",
            steps: || vec![approval_step("Approve")],
            approve: Some("decline"),
            cancel: false,
            state: "canceled",
        },
        Measured {
            case: "an execution the operator canceled",
            steps: || vec![approval_step("Approve"), approval_step("Confirm")],
            approve: None,
            cancel: true,
            state: "canceled",
        },
    ];

    for (index, row) in cases.iter().enumerate() {
        let emulator = Emulator::new();
        let case = row.case;
        let plan_arn =
            plan_with_steps(&emulator, case, &format!("Measured{index}"), (row.steps)()).await;
        let execution_id = start_execution(&emulator, case, &plan_arn, TARGET_REGION).await;

        if let Some(decision) = row.approve {
            poll_until_state(
                &emulator,
                case,
                &plan_arn,
                &execution_id,
                &["pendingManualApproval"],
            )
            .await;
            let (approval, step) = match decision {
                "decline" => ("decline", "Approve"),
                step => ("approve", step),
            };
            let (status, body) = decide(&emulator, &plan_arn, &execution_id, step, approval).await;
            assert_eq!(
                status, 200,
                "case {case:?}: deciding {step} expected 200, got {status} with {body}"
            );
        }
        if row.cancel {
            poll_until_state(
                &emulator,
                case,
                &plan_arn,
                &execution_id,
                &["pendingManualApproval"],
            )
            .await;
            let (status, body) = emulator
                .call(
                    "CancelPlanExecution",
                    &json!({"planArn": plan_arn, "executionId": execution_id}),
                )
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: CancelPlanExecution expected 200, got {status} with {body}"
            );
        }

        let execution =
            poll_until_state(&emulator, case, &plan_arn, &execution_id, &[row.state]).await;
        let reported = execution["actualRecoveryTime"].as_str().map(str::to_string);
        let listed = listed_execution(&emulator, case, &plan_arn, &execution_id).await;

        if ENDED.contains(&row.state) {
            let expected = expected_recovery_time(case, &execution);
            assert_eq!(
                reported.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected the measured span {expected:?} from {}/{}, got \
                 {reported:?}",
                execution["startTime"],
                execution["endTime"]
            );
        } else {
            assert!(
                execution["endTime"].is_null(),
                "case {case:?}: an execution that has not ended carries no endTime, got {}",
                execution["endTime"]
            );
            assert_eq!(
                reported, None,
                "case {case:?}: an execution that has not ended has measured no recovery \
                 time, got {reported:?}"
            );
        }

        // The projection is of the SAME record, so it cannot disagree with the read.
        assert_eq!(
            listed["actualRecoveryTime"].as_str().map(str::to_string),
            reported,
            "case {case:?}: expected ListPlanExecutions to report {reported:?}, got {listed}"
        );
    }
}

/// RULE: the recovery time is the span between the two instants the execution reports, so a
/// read of it is stable — a second read of a finished execution measures the same span.
#[tokio::test]
async fn the_measured_span_does_not_move_once_the_execution_has_ended() {
    let case = "a finished execution read twice";
    let emulator = Emulator::new();
    let plan_arn = plan_with_steps(&emulator, case, "Stable", vec![approval_step("Approve")]).await;
    let execution_id = start_execution(&emulator, case, &plan_arn, TARGET_REGION).await;
    poll_until_state(
        &emulator,
        case,
        &plan_arn,
        &execution_id,
        &["pendingManualApproval"],
    )
    .await;
    let (status, body) = decide(&emulator, &plan_arn, &execution_id, "Approve", "approve").await;
    assert_eq!(
        status, 200,
        "case {case:?}: approving expected 200, got {status} with {body}"
    );
    let first = poll_until_state(&emulator, case, &plan_arn, &execution_id, &["completed"]).await;
    let again = get_execution(&emulator, case, &plan_arn, &execution_id).await;
    assert_eq!(
        again["actualRecoveryTime"], first["actualRecoveryTime"],
        "case {case:?}: expected the same measured span on a second read, got {} after {}",
        again["actualRecoveryTime"], first["actualRecoveryTime"]
    );
    assert!(
        first["actualRecoveryTime"].is_string(),
        "case {case:?}: expected a measured span on a completed execution, got {first}"
    );
}

/// What `actualRecoveryTime` has to be for an execution the response reports both ends of.
///
/// Derived from the response's OWN timestamps rather than from a literal: how long a run
/// takes is not fixed. No case here waits for anything but a condition, so the span is well
/// under a minute, and the modelled `Duration` of such a span is `PT<seconds>S`.
fn expected_recovery_time(case: &str, execution: &Value) -> String {
    let start = epoch_seconds(case, "startTime", &execution["startTime"]);
    let end = epoch_seconds(case, "endTime", &execution["endTime"]);
    let elapsed = (end - start).max(0.0);
    assert!(
        elapsed < 60.0,
        "case {case:?}: expected the run to take well under a minute, it took {elapsed} \
         seconds"
    );
    format!("PT{}S", elapsed.floor() as u64)
}

/// One timestamp of the response as the epoch seconds the protocol carries it as.
fn epoch_seconds(case: &str, member: &str, reported: &Value) -> f64 {
    reported
        .as_f64()
        .unwrap_or_else(|| panic!("case {case:?}: expected {member} to be reported, got {reported}"))
}

/// The `AbbreviatedExecution` `ListPlanExecutions` reports for one execution of one plan.
async fn listed_execution(
    emulator: &Emulator,
    case: &str,
    plan_arn: &str,
    execution_id: &str,
) -> Value {
    let (status, page) = emulator
        .call("ListPlanExecutions", &json!({"planArn": plan_arn}))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListPlanExecutions expected 200, got {status} with {page}"
    );
    page["items"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item["executionId"].as_str() == Some(execution_id))
        })
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: {execution_id} is not listed in {page}"))
}
