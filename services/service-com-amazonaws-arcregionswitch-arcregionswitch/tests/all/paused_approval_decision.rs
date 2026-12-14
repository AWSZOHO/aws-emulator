// SPDX-License-Identifier: CC0-1.0

//! What deciding a manual-approval step does to an execution an OPERATOR paused.
//!
//! THE RULE UNDER TEST: recording the outcome of one step never lifts a pause the operator
//! put on the execution — the decision is recorded on the step, and the `resume` is what
//! drives the workflow on from it, with what that resume is owed rewritten to the span
//! between steps because the wait it had interrupted belonged to the step just decided. A
//! decision that ENDS the execution instead (a decline) leaves nothing to resume at all.
//!
//! The rows differ along what the rule generalises over: how many approval gates the
//! workflow runs, where in that list the gate the pause stands on sits (so how many
//! finished steps and how many unreached ones the decision has to account for), and the
//! length of the window that gate configures, across
//! `ExecutionApprovalConfiguration$timeoutMinutes`' published range.
//!
//! Every call is driven through the same `MultiServiceRouter::dispatch` the router serves
//! on a socket, so what this suite observes is what an SDK observes: `awsJson1_0`,
//! `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state::EXECUTION_START_SPAN;

use crate::switch_support::{
    approval_step_with_window, decide, error_code, error_message, event_types, get_execution,
    listed_in_state, plan_with_steps, start_execution, step_statuses, Emulator,
};

/// The Region an `activate` execution of the plans here targets.
const TARGET_REGION: &str = "us-west-2";

/// How far past the span between steps a case runs the clock after a resume: enough that
/// the one transition the resume owes is due, and far short of the shortest approval window
/// any row configures. Nothing sleeps for it — `Emulator::settle_ahead` applies what the
/// clock WOULD owe at a later instant.
const PAST_THE_SPAN: Duration = Duration::from_secs(2);

/// One row of the paused-decision table: the gates the workflow runs, in order, with the
/// window each one's execution block configures, and which of them the pause stands on
/// (every gate before it is approved while the execution runs normally).
struct Row {
    case: &'static str,
    /// `(step name, timeoutMinutes)`, from `ExecutionApprovalConfiguration$timeoutMinutes`
    /// (`@range(min: 1)`, `@default: 60`).
    gates: &'static [(&'static str, u32)],
    /// The position of the gate the operator's pause stands on.
    decided: usize,
}

/// The rows the rule is asserted on: the decided gate as the only step, as the first of two
/// with one behind it the clock never reached, and as the last of three behind two approved
/// ones — at the low bound of the window's published range, at its documented default and
/// at a day-long window.
const ROWS: &[Row] = &[
    Row {
        case: "the only gate, at the low bound of the window's published range",
        gates: &[("OnlyGate", 1)],
        decided: 0,
    },
    Row {
        case: "the first of two gates, with one behind it the clock never reached",
        gates: &[("FirstGate", 60), ("SecondGate", 60)],
        decided: 0,
    },
    Row {
        case: "the last of three gates, at a day-long window",
        gates: &[("First", 60), ("Second", 1), ("Decided", 1_440)],
        decided: 2,
    },
];

/// Ask `UpdatePlanExecution` for one action on one execution.
async fn update(
    emulator: &Emulator,
    plan_arn: &str,
    execution_id: &str,
    action: &str,
) -> (u16, Value) {
    emulator
        .call(
            "UpdatePlanExecution",
            &json!({
                "planArn": plan_arn,
                "executionId": execution_id,
                "action": action,
            }),
        )
        .await
}

/// The window the gate at `position` configures, as a duration.
fn window_of(row: &Row) -> Duration {
    Duration::from_secs(u64::from(row.gates[row.decided].1) * 60)
}

/// Drive a fresh plan whose `activate` workflow runs `row.gates` to the instant the
/// operator's pause holds it ON the gate at `row.decided`, every gate before that one having
/// been approved, and answer the plan ARN and the execution id.
async fn paused_on_a_pending_gate(
    emulator: &Emulator,
    row: &Row,
    plan_name: &str,
) -> (String, String) {
    let case = row.case;
    let steps = row
        .gates
        .iter()
        .map(|(name, minutes)| approval_step_with_window(name, *minutes))
        .collect();
    let plan_arn = plan_with_steps(emulator, case, plan_name, steps).await;
    let execution_id = start_execution(emulator, case, &plan_arn, TARGET_REGION).await;

    // The clock reaches the first gate, and each gate before the one the pause will stand
    // on is approved while the execution is running normally.
    emulator.settle_ahead(EXECUTION_START_SPAN);
    for (name, _) in &row.gates[..row.decided] {
        let (status, body) = decide(emulator, &plan_arn, &execution_id, name, "approve").await;
        assert_eq!(
            status, 200,
            "case {case:?}: approving {name} expected 200, got {status} with {body}"
        );
        emulator.settle_ahead(EXECUTION_START_SPAN);
    }

    let standing = get_execution(emulator, case, &plan_arn, &execution_id).await;
    assert_eq!(
        standing["executionState"],
        json!("pendingManualApproval"),
        "case {case:?}: expected the execution standing on its gate, got {standing}"
    );

    let (status, body) = update(emulator, &plan_arn, &execution_id, "pause").await;
    assert_eq!(
        status, 200,
        "case {case:?}: pause expected 200, got {status} with {body}"
    );
    // The premise of the rule: the pause changes only the execution's own state, so the
    // gate it stands on is still waiting for a decision.
    let paused = get_execution(emulator, case, &plan_arn, &execution_id).await;
    assert_eq!(
        (
            paused["executionState"].clone(),
            json!(step_statuses(&paused)[row.decided])
        ),
        (json!("pausedByOperator"), json!("pendingApproval")),
        "case {case:?}: expected the pause standing on a gate still awaiting a decision, got \
         {paused}"
    );
    (plan_arn, execution_id)
}

/// The step statuses expected once the gate at `row.decided` has reached `reached`: every
/// gate before it completed, and every gate behind it not started.
fn statuses_through(row: &Row, reached: &str) -> Vec<String> {
    row.gates
        .iter()
        .enumerate()
        .map(|(position, _)| {
            match position.cmp(&row.decided) {
                std::cmp::Ordering::Less => "completed",
                std::cmp::Ordering::Equal => reached,
                std::cmp::Ordering::Greater => "notStarted",
            }
            .to_string()
        })
        .collect()
}

/// RULE: approving the gate an operator's pause stands on records the step and KEEPS the
/// pause — only the `resume` drives the workflow on, a step-span later.
#[tokio::test]
async fn approving_a_step_while_paused_keeps_the_pause() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let (plan_arn, execution_id) =
            paused_on_a_pending_gate(&emulator, row, &format!("paused-approve-{index}")).await;

        let decided_step = row.gates[row.decided].0;
        let (status, body) = decide(
            &emulator,
            &plan_arn,
            &execution_id,
            decided_step,
            "approve",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: approving {decided_step} expected 200, got {status} with {body}"
        );

        // The decision is recorded on the step, and the execution is still the operator's
        // to resume.
        let approved = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        let expected = statuses_through(row, "completed");
        assert_eq!(
            (
                approved["executionState"].clone(),
                json!(step_statuses(&approved))
            ),
            (json!("pausedByOperator"), json!(expected)),
            "case {case:?}: expected the approval recorded while the pause holds, got {approved}"
        );
        let listed = listed_in_state(&emulator, case, &plan_arn, "pausedByOperator").await;
        assert_eq!(
            listed,
            vec![execution_id.clone()],
            "case {case:?}: expected the execution still listed as paused, got {listed:?}"
        );

        // The pause really holds: the clock run far past the window the decided gate was
        // given reaches the execution with nothing.
        emulator.settle_ahead(window_of(row) * 2);
        let held = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            (held["executionState"].clone(), json!(step_statuses(&held))),
            (json!("pausedByOperator"), json!(expected)),
            "case {case:?}: a paused execution should be reached by nothing, got {held}"
        );

        // The resume is what drives the workflow on, and it puts the execution between
        // steps rather than back into the wait for a decision that has been made.
        let (status, body) = update(&emulator, &plan_arn, &execution_id, "resume").await;
        assert_eq!(
            status, 200,
            "case {case:?}: resume expected 200, got {status} with {body}"
        );
        let resumed = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            resumed["executionState"],
            json!("inProgress"),
            "case {case:?}: the resume should put the execution between steps, got {resumed}"
        );

        // A span after the resume the clock has reached what follows the decided gate: the
        // next gate, or the end of a workflow that has run out of steps.
        emulator.settle_ahead(EXECUTION_START_SPAN + PAST_THE_SPAN);
        let reached = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        let last_gate = row.decided + 1 == row.gates.len();
        let expected_state = if last_gate {
            "completed"
        } else {
            "pendingManualApproval"
        };
        let expected_steps = if last_gate {
            statuses_through(row, "completed")
        } else {
            let mut statuses = statuses_through(row, "completed");
            statuses[row.decided + 1] = "pendingApproval".to_string();
            statuses
        };
        assert_eq!(
            (
                reached["executionState"].clone(),
                json!(step_statuses(&reached))
            ),
            (json!(expected_state), json!(expected_steps)),
            "case {case:?}: expected {expected_state} a span after the resume, got {reached}"
        );

        // The timeline records the decision between the pause and the resume: nothing
        // started the execution again before the operator did.
        let events = event_types(&emulator, case, &plan_arn, &execution_id).await;
        let last_position = |wanted: &str| -> Option<usize> {
            events
                .iter()
                .enumerate()
                .filter(|(_, event)| event.as_str() == wanted)
                .map(|(position, _)| position)
                .next_back()
        };
        let paused_at = last_position("executionPaused");
        let succeeded_at = last_position("stepSucceeded");
        let resumed_at = last_position("executionStarted");
        let ordered = match (paused_at, succeeded_at, resumed_at) {
            (Some(paused), Some(succeeded), Some(resumed)) => {
                paused < succeeded && succeeded < resumed
            }
            _ => false,
        };
        assert!(
            ordered,
            "case {case:?}: expected the pause, then the decision, then the resume, got \
             {events:?} with positions {paused_at:?}, {succeeded_at:?}, {resumed_at:?}"
        );
    }
}

/// RULE: a decision that ENDS the execution ends it whether or not the operator's pause was
/// holding it, so there is nothing left to resume.
#[tokio::test]
async fn declining_a_step_while_paused_ends_the_execution() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let (plan_arn, execution_id) =
            paused_on_a_pending_gate(&emulator, row, &format!("paused-decline-{index}")).await;

        let decided_step = row.gates[row.decided].0;
        let (status, body) = decide(
            &emulator,
            &plan_arn,
            &execution_id,
            decided_step,
            "decline",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: declining {decided_step} expected 200, got {status} with {body}"
        );

        let canceled = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            (
                canceled["executionState"].clone(),
                json!(step_statuses(&canceled))
            ),
            (json!("canceled"), json!(statuses_through(row, "failed"))),
            "case {case:?}: expected the decline to end the execution, got {canceled}"
        );
        assert!(
            canceled.get("endTime").is_some_and(|end| !end.is_null()),
            "case {case:?}: an execution that has ended reports an endTime, got {canceled}"
        );

        // Nothing is left to resume: the execution has reached a state it never leaves.
        let (status, refused) = update(&emulator, &plan_arn, &execution_id, "resume").await;
        assert_eq!(
            status, 400,
            "case {case:?}: a resume of an ended execution expected HTTP 400, got {status} with \
             {refused}"
        );
        let code = error_code(&refused);
        assert_eq!(
            code, "IllegalStateException",
            "case {case:?}: expected IllegalStateException, got {code:?} with {refused}"
        );
        let message = error_message(&refused);
        assert!(
            message.contains(&execution_id) && message.contains("canceled"),
            "case {case:?}: the refusal should name the execution and the state it was refused \
             from, got {message:?}"
        );
        let still_paused = listed_in_state(&emulator, case, &plan_arn, "pausedByOperator").await;
        assert!(
            still_paused.is_empty(),
            "case {case:?}: the ended execution should no longer be listed as paused, got \
             {still_paused:?}"
        );
    }
}
