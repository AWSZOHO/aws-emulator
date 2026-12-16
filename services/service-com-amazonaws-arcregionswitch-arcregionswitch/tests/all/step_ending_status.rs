// SPDX-License-Identifier: CC0-1.0

//! What the `StepStatus` of the step an execution STOOD on records once that step is over.
//!
//! The rule under test: the status a finished step reports says where its ending came
//! from. A step that reached an outcome of its own reports that outcome — `completed` when
//! the approval it waited for was given, `failed` when it was declined — while `canceled`
//! is reserved for a step stopped from OUTSIDE itself and `skipped` for one an operator
//! took out of the execution's way. So a caller reading `stepStates` can tell the step
//! that ended its execution by a decline from the one an external cancel stopped, even
//! though both executions report `canceled`.
//!
//! One rule, applied by one shared transition, so this suite drives it through an
//! operation for each ending: `ApprovePlanExecutionStep` (both decisions),
//! `CancelPlanExecution` and `UpdatePlanExecutionStep`.
//!
//! The `StepStatus` values below are the model's own
//! (`smithy_query(query="shape", shape="StepStatus",
//! model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`:
//! `notStarted | running | failed | completed | canceled | skipped | pendingApproval`).
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket, so what these tests observe is what an SDK observes:
//! `awsJson1_0`, `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use serde_json::json;

use crate::switch_support::{
    approval_step, decide, get_execution, plan_with_steps, poll_until_state, start_execution,
    step_statuses, update_step, Emulator,
};

/// The Region the executions below are started in.
const TARGET_REGION: &str = "us-west-2";

/// How the step the execution stands on comes to an end.
#[derive(Clone, Copy, Debug)]
enum Ending {
    /// `ApprovePlanExecutionStep` with the `Approval` value that releases the step.
    Approved,
    /// `ApprovePlanExecutionStep` with the `Approval` value that refuses it.
    Declined,
    /// `CancelPlanExecution` stops the whole execution while the step stands there.
    CanceledFromOutside,
    /// `UpdatePlanExecutionStep`'s `skip` takes the step out of the way.
    Skipped,
}

/// One row: an ending, and what the execution reports afterwards.
struct Case {
    case: &'static str,
    ending: Ending,
    /// The `StepStatus` of each of the two gates, in workflow order.
    statuses: [&'static str; 2],
    /// The `ExecutionState` the execution settles on.
    execution_state: &'static str,
}

/// The status a finished step reports says where its ending came from: its own outcome
/// (`completed`, `failed`), a stop from outside it (`canceled`), or an operator passing it
/// over (`skipped`).
#[tokio::test]
async fn a_finished_step_records_where_its_ending_came_from() {
    // The rows differ along what the rule generalises over: every way the step an
    // execution stands on can end, each reached through the operation that ends it that
    // way.
    let cases = [
        Case {
            case: "the approval the step waited for was given",
            ending: Ending::Approved,
            statuses: ["completed", "pendingApproval"],
            execution_state: "pendingManualApproval",
        },
        Case {
            case: "the approval the step waited for was declined",
            ending: Ending::Declined,
            statuses: ["failed", "notStarted"],
            execution_state: "canceled",
        },
        Case {
            case: "the execution was stopped from outside the step",
            ending: Ending::CanceledFromOutside,
            statuses: ["canceled", "canceled"],
            execution_state: "canceled",
        },
        Case {
            case: "the operator took the step out of the execution's way",
            ending: Ending::Skipped,
            statuses: ["skipped", "pendingApproval"],
            execution_state: "pendingManualApproval",
        },
    ];

    for Case {
        case,
        ending,
        statuses,
        execution_state,
    } in cases
    {
        let emulator = Emulator::new();
        // Two gates, so an ending that lets the workflow carry on has somewhere to carry
        // on to and the execution does not simply run out of steps.
        let plan_arn = plan_with_steps(
            &emulator,
            case,
            "endings",
            vec![approval_step("FirstGate"), approval_step("SecondGate")],
        )
        .await;
        let execution_id = start_execution(&emulator, case, &plan_arn, TARGET_REGION).await;
        let waiting = poll_until_state(
            &emulator,
            case,
            &plan_arn,
            &execution_id,
            &["pendingManualApproval"],
        )
        .await;
        assert_eq!(
            step_statuses(&waiting).first().map(String::as_str),
            Some("pendingApproval"),
            "case {case:?}: expected the first gate waiting for a decision, got {}",
            waiting["stepStates"]
        );

        let (status, body) = match ending {
            Ending::Approved => {
                decide(&emulator, &plan_arn, &execution_id, "FirstGate", "approve").await
            }
            Ending::Declined => {
                decide(&emulator, &plan_arn, &execution_id, "FirstGate", "decline").await
            }
            Ending::CanceledFromOutside => {
                emulator
                    .call(
                        "CancelPlanExecution",
                        &json!({"planArn": plan_arn, "executionId": execution_id}),
                    )
                    .await
            }
            Ending::Skipped => {
                update_step(&emulator, &plan_arn, &execution_id, "FirstGate", "skip").await
            }
        };
        assert_eq!(
            status, 200,
            "case {case:?}: the call that ends the step expected 200, got {status} with {body}"
        );

        // Wait for the state the ending settles on rather than for a duration, so the
        // clock's own span is never raced.
        poll_until_state(
            &emulator,
            case,
            &plan_arn,
            &execution_id,
            &[execution_state],
        )
        .await;
        let after = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        let reported = step_statuses(&after);
        let expected: Vec<String> = statuses.iter().map(|s| (*s).to_string()).collect();
        assert_eq!(
            reported, expected,
            "case {case:?}: expected the step states {expected:?}, got {reported:?}"
        );
        assert_eq!(
            after["executionState"],
            json!(execution_state),
            "case {case:?}: expected executionState {execution_state:?}, got {}",
            after["executionState"]
        );
    }
}
