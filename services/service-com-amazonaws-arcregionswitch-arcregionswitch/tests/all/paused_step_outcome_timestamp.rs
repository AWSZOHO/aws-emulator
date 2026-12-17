// SPDX-License-Identifier: CC0-1.0

//! What an execution reports it was LAST UPDATED at once a step's outcome is recorded on it
//! while an operator pause holds it.
//!
//! THE RULE UNDER TEST: a transition that records a step's outcome onto an execution stamps
//! the execution's last-updated timestamp with the instant of that write — the same instant
//! it stamps on the step it records — whether or not an operator pause is holding the
//! execution. So no read of the record (`GetPlanExecution`, and `AbbreviatedExecution$updatedAt`
//! through `ListPlanExecutions`) ever reports an execution as last updated BEFORE a step
//! outcome it already carries.
//!
//! The rows differ along what the rule generalises over: which transition records the
//! outcome and what the step came to — an invocation that performed the step, an invocation
//! that failed it, an operator's approval of the gate the pause stands on, and an operator's
//! skip of the step the pause interrupted.
//!
//! Every read is driven through the same `MultiServiceRouter::dispatch` the router serves on
//! a socket, so what this suite observes is what an SDK observes: `awsJson1_0`, `POST /`,
//! `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state::{
    self as arc, EXECUTION_START_SPAN,
};

use crate::switch_support::{
    approval_step_with_window, decide, get_execution, plan_with_steps, start_execution,
    step_statuses, update_step, Emulator, ACCOUNT,
};

/// The Region an `activate` execution of the plans here targets — the one it ACTIVATES, so
/// the Region `activatingRegion` resolves to.
const TARGET_REGION: &str = "us-west-2";

/// How far after the pause the instant is that an outstanding invocation's outcome is
/// applied at: a CHOSEN instant handed to the transition, so the write the rule is about is
/// provably later than the pause rather than landing in the same millisecond a reported
/// timestamp has resolution for. Nothing waits for it — the transition takes the instant it
/// records as an argument.
const OUTCOME_LATER: Duration = Duration::from_secs(5);

/// Which transition records the step's outcome onto the paused execution.
#[derive(Clone, Copy)]
enum Recorded {
    /// The outstanding invocation of a `CustomActionLambda` step came back having performed
    /// it.
    InvocationPerformed,
    /// The outstanding invocation came back with a failure.
    InvocationFailed,
    /// An operator approved the manual-approval gate the pause stands on.
    ApprovalGranted,
    /// An operator skipped the step the pause interrupted.
    OperatorSkip,
}

/// One row of the table: the transition that records the outcome, what the recorded step
/// reports afterwards, and the state the execution reports afterwards.
struct Row {
    case: &'static str,
    recorded: Recorded,
    step_status: &'static str,
    execution_state: &'static str,
    /// Whether the test hands the transition an instant strictly later than the pause, so
    /// the reported timestamps can be ordered strictly rather than only not-earlier.
    applied_later: bool,
}

/// The rows the rule is asserted on: every way a step's outcome is recorded onto an
/// execution an operator paused.
const ROWS: &[Row] = &[
    Row {
        case: "an invocation that came back having performed the step the pause interrupted",
        recorded: Recorded::InvocationPerformed,
        step_status: "completed",
        execution_state: "pausedByOperator",
        applied_later: true,
    },
    Row {
        case: "an invocation that came back failed",
        recorded: Recorded::InvocationFailed,
        step_status: "failed",
        execution_state: "failed",
        applied_later: true,
    },
    Row {
        case: "an operator approving the gate the pause stands on",
        recorded: Recorded::ApprovalGranted,
        step_status: "completed",
        execution_state: "pausedByOperator",
        applied_later: false,
    },
    Row {
        case: "an operator skipping the step the pause interrupted",
        recorded: Recorded::OperatorSkip,
        step_status: "skipped",
        execution_state: "pausedByOperator",
        applied_later: false,
    },
];

/// One step whose `CustomActionLambda` block names one function and has `timeout_minutes`
/// for its invocations to answer in.
///
/// Members from `smithy_query(query="shape", shape="CustomActionLambdaConfiguration",
/// model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`:
/// `lambdas` (`@length(1, 2)`), `retryIntervalMinutes` and `regionToRun` are required, and
/// `timeoutMinutes` is `@range(min: 1)` with `@default: 60`.
fn lambda_step(name: &str, timeout_minutes: u32) -> Value {
    json!({
        "name": name,
        "executionBlockType": "CustomActionLambda",
        "executionBlockConfiguration": {
            "customActionLambdaConfig": {
                "timeoutMinutes": timeout_minutes,
                "retryIntervalMinutes": 1.0,
                "regionToRun": "activatingRegion",
                "lambdas": [{
                    "arn": format!("arn:aws:lambda:{TARGET_REGION}:{ACCOUNT}:function:{name}"),
                }],
            }
        }
    })
}

/// Ask `UpdatePlanExecution` to pause one execution, and assert it was admitted.
async fn pause(emulator: &Emulator, case: &str, plan_arn: &str, execution_id: &str) {
    let (status, body) = emulator
        .call(
            "UpdatePlanExecution",
            &json!({
                "planArn": plan_arn,
                "executionId": execution_id,
                "action": "pause",
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: pause expected 200, got {status} with {body}"
    );
}

/// Drive a fresh plan — a `CustomActionLambda` step followed by a manual-approval gate — to
/// the instant its first step is being performed with the invocation OUTSTANDING and an
/// operator pause holding the execution, and answer the plan ARN, the execution id and the
/// outstanding invocation.
///
/// Taking the queued invocation out of the store is the position the real path is in:
/// `settle_due` drains the queue and invokes each function with the store lock RELEASED, so
/// between the drain and the outcome every handler a caller reaches runs on a store that is
/// holding the step open.
async fn paused_mid_performance(
    emulator: &Emulator,
    case: &str,
    plan_name: &str,
) -> (String, String, arc::PendingLambdaStep) {
    let plan_arn = plan_with_steps(
        emulator,
        case,
        plan_name,
        vec![lambda_step("Invoke", 60), approval_step_with_window("Gate", 60)],
    )
    .await;
    let execution_id = start_execution(emulator, case, &plan_arn, TARGET_REGION).await;

    emulator.settle_ahead(EXECUTION_START_SPAN);
    let mut queued = arc::service_state(&*emulator.engine)
        .expect("the shared engine holds this service's store")
        .lock()
        .take_pending_lambda_steps();
    assert_eq!(
        queued.len(),
        1,
        "case {case:?}: expected the clock to have queued the one invocation, it queued {}",
        queued.len()
    );
    let pending = queued.pop().expect("the one queued invocation");

    pause(emulator, case, &plan_arn, &execution_id).await;
    (plan_arn, execution_id, pending)
}

/// Drive a fresh plan whose `activate` workflow runs two manual-approval gates to the
/// instant an operator pause holds it ON the first gate, and answer the plan ARN and the
/// execution id.
async fn paused_on_a_pending_gate(
    emulator: &Emulator,
    case: &str,
    plan_name: &str,
) -> (String, String) {
    let plan_arn = plan_with_steps(
        emulator,
        case,
        plan_name,
        vec![
            approval_step_with_window("Gate", 60),
            approval_step_with_window("Second", 60),
        ],
    )
    .await;
    let execution_id = start_execution(emulator, case, &plan_arn, TARGET_REGION).await;

    emulator.settle_ahead(EXECUTION_START_SPAN);
    let standing = get_execution(emulator, case, &plan_arn, &execution_id).await;
    assert_eq!(
        standing["executionState"],
        json!("pendingManualApproval"),
        "case {case:?}: expected the execution standing on its gate, got {standing}"
    );

    pause(emulator, case, &plan_arn, &execution_id).await;
    (plan_arn, execution_id)
}

/// The one item `ListPlanExecutions` reports for `execution_id`.
async fn listed_execution(
    emulator: &Emulator,
    case: &str,
    plan_arn: &str,
    execution_id: &str,
) -> Value {
    let (status, page) = emulator
        .call("ListPlanExecutions", &json!({ "planArn": plan_arn }))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ListPlanExecutions expected 200, got {status} with {page}"
    );
    page["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|item| item["executionId"] == json!(execution_id))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {execution_id} among the listed executions, got {page}")
        })
}

/// A reported timestamp as the epoch seconds it travels as, for ordering two of them.
fn epoch_seconds(case: &str, label: &str, value: &Value) -> f64 {
    value.as_f64().unwrap_or_else(|| {
        panic!("case {case:?}: expected {label} to report a timestamp, got {value}")
    })
}

/// RULE: recording a step's outcome stamps the execution's `updatedAt` with the instant of
/// that write, pause or no pause, and both reads of the record report it.
#[tokio::test]
async fn recording_a_step_outcome_while_paused_updates_the_execution_timestamp() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let plan_name = format!("paused-outcome-{index}");

        let (plan_arn, execution_id, pending) = match row.recorded {
            Recorded::ApprovalGranted => {
                let (plan_arn, execution_id) =
                    paused_on_a_pending_gate(&emulator, case, &plan_name).await;
                (plan_arn, execution_id, None)
            }
            _ => {
                let (plan_arn, execution_id, pending) =
                    paused_mid_performance(&emulator, case, &plan_name).await;
                (plan_arn, execution_id, Some(pending))
            }
        };

        // The instant the pause recorded, which is what a read reported before the step's
        // outcome was written.
        let paused = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            paused["executionState"],
            json!("pausedByOperator"),
            "case {case:?}: expected the pause to hold the execution, got {paused}"
        );
        let paused_at = epoch_seconds(case, "the paused execution's updatedAt", &paused["updatedAt"]);

        // The step's outcome is recorded while the pause holds.
        match row.recorded {
            Recorded::InvocationPerformed | Recorded::InvocationFailed => {
                let outcome = if matches!(row.recorded, Recorded::InvocationPerformed) {
                    Ok(())
                } else {
                    Err("the function raised".to_string())
                };
                let pending = pending.as_ref().expect("the outstanding invocation");
                arc::service_state(&*emulator.engine)
                    .expect("the shared engine holds this service's store")
                    .lock()
                    .complete_lambda_step(pending, outcome, SystemTime::now() + OUTCOME_LATER);
            }
            Recorded::ApprovalGranted => {
                let (status, body) = decide(&emulator, &plan_arn, &execution_id, "Gate", "approve").await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: approving the gate expected 200, got {status} with {body}"
                );
            }
            Recorded::OperatorSkip => {
                let (status, body) =
                    update_step(&emulator, &plan_arn, &execution_id, "Invoke", "skip").await;
                assert_eq!(
                    status, 200,
                    "case {case:?}: skipping the step expected 200, got {status} with {body}"
                );
            }
        }

        // The premise: the outcome really is on the record now.
        let recorded = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            (
                recorded["executionState"].clone(),
                json!(step_statuses(&recorded)),
            ),
            (
                json!(row.execution_state),
                json!([row.step_status, "notStarted"]),
            ),
            "case {case:?}: expected the outcome recorded on the step, got {recorded}"
        );

        // THE RULE: the execution reports it was last updated at the instant that write
        // stamped on the step it recorded.
        let step_end = recorded["stepStates"][0]["endTime"].clone();
        let updated_at = recorded["updatedAt"].clone();
        assert_eq!(
            updated_at, step_end,
            "case {case:?}: expected updatedAt to be the instant the step's outcome was \
             written ({step_end}), got {updated_at}"
        );

        // ...and the ordering it implies: never earlier than the pause the write followed.
        let updated = epoch_seconds(case, "updatedAt", &updated_at);
        if row.applied_later {
            assert!(
                updated > paused_at,
                "case {case:?}: expected updatedAt after the pause at {paused_at}, got {updated}"
            );
        } else {
            assert!(
                updated >= paused_at,
                "case {case:?}: expected updatedAt not before the pause at {paused_at}, got \
                 {updated}"
            );
        }

        // Both reads of the record project the same member off it.
        let listed = listed_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            listed["updatedAt"], updated_at,
            "case {case:?}: ListPlanExecutions should report the same updatedAt as \
             GetPlanExecution ({updated_at}), got {listed}"
        );
    }
}
