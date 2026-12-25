// SPDX-License-Identifier: CC0-1.0

//! Which step `UpdatePlanExecutionStep`'s `skip` is about once the execution has been
//! carried PAST the step a failure stopped it on.
//!
//! THE RULE UNDER TEST: the skip takes out of the execution's way the one step the
//! execution is stopped on — the step it is waiting for an outcome on, or the step whose
//! negative outcome stopped it. A step the execution has already been carried past (a
//! failure a `resume` moved it on from) is behind it, so there is nothing left to take out
//! of its way: the call is the modelled state refusal, the record is left exactly as it
//! stood, and the step the execution really is standing on keeps its status, its full
//! approval window and the decision it is waiting for.
//!
//! The rows differ along what the rule generalises over: how many gates the workflow runs,
//! where the gate that failed sits in that list, how long a window the gate the execution
//! was carried on to configures (across `ExecutionApprovalConfiguration$timeoutMinutes`'
//! published range — its minimum, its documented default and a day), whether a step follows
//! the one the execution now stands on, and whether the name the call carries stands for one
//! position of the execution or for several.
//!
//! Every call is driven through the same `MultiServiceRouter::dispatch` the router serves on
//! a socket, so what this suite observes is what an SDK observes: `awsJson1_0`, `POST /`,
//! `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state::EXECUTION_START_SPAN;

use crate::switch_support::{
    approval_step_with_window, decide, error_code, error_message, event_types, get_execution,
    paused_on_an_undecided_gate, plan_with_steps, poll_until_state, start_execution, step_statuses,
    update_step, Emulator, PAST_THE_WINDOW,
};

/// The Region every plan below covers beside the one it is executed in.
const TARGET_REGION: &str = "us-west-2";

/// How far the clock is run after the refused call: well past the span the clock owes an
/// execution between steps ([`EXECUTION_START_SPAN`]), and far short of the shortest
/// approval window any row configures (one minute, the low bound of the member's published
/// range). A skip that had replaced the standing step's window with that span would have
/// come due inside it. Nothing sleeps for it — `Emulator::settle_ahead` applies what the
/// clock WOULD owe at a later instant.
const PROBE: Duration = Duration::from_secs(5);

/// One row of the carried-past table: the gates the workflow runs, in order, with the window
/// each one's execution block configures, and which of them nobody decides (every gate
/// before it is approved).
struct Row {
    case: &'static str,
    /// `(step name, timeoutMinutes)`, from `ExecutionApprovalConfiguration$timeoutMinutes`
    /// (`@range(min: 1)`, `@default: 60`).
    gates: &'static [(&'static str, u32)],
    /// The position of the gate nobody decides, which the execution is then resumed past.
    failed: usize,
}

impl Row {
    /// The name of the gate that failed — the step every case below aims its skip at.
    fn failed_name(&self) -> &'static str {
        self.gates[self.failed].0
    }

    /// The position the execution stands on once a `resume` has carried it past the gate
    /// that failed: the gate behind it, which the clock reaches next.
    fn standing(&self) -> usize {
        self.failed + 1
    }

    /// The statuses the execution reports once it has been carried past the failed gate:
    /// the gates before it did what they were there for, that one failed, the one behind it
    /// is waiting for a decision, and the rest are steps the clock has not reached.
    fn carried_past_statuses(&self) -> Vec<String> {
        self.gates
            .iter()
            .enumerate()
            .map(|(position, _)| {
                if position < self.failed {
                    "completed"
                } else if position == self.failed {
                    "failed"
                } else if position == self.standing() {
                    "pendingApproval"
                } else {
                    "notStarted"
                }
                .to_string()
            })
            .collect()
    }
}

/// The rows the refusal is asserted on, each with a gate behind the failed one for the
/// execution to be carried on to.
const ROWS: &[Row] = &[
    Row {
        case: "the first of two gates, the second at the member's default window",
        gates: &[("First", 1), ("Second", 60)],
        failed: 0,
    },
    Row {
        case: "the middle of three gates, behind an approved one, carried on to the low bound \
               of the window's range",
        gates: &[("Approved", 60), ("Undecided", 1), ("Trailing", 1)],
        failed: 1,
    },
    Row {
        case: "the first of three gates, carried on to a day-long window with a step behind it",
        gates: &[("First", 1), ("Second", 1_440), ("Third", 60)],
        failed: 0,
    },
];

/// Ask `UpdatePlanExecution` for one action on one execution.
async fn update_execution(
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
                "comment": "the operator resumed the switch",
            }),
        )
        .await
}

/// How many events of `kind` the execution's timeline carries.
async fn count_of_event(
    emulator: &Emulator,
    case: &str,
    plan_arn: &str,
    execution_id: &str,
    kind: &str,
) -> usize {
    event_types(emulator, case, plan_arn, execution_id)
        .await
        .iter()
        .filter(|event| *event == kind)
        .count()
}

/// Drive a fresh plan whose `activate` workflow runs `gates` to the instant AFTER a resume
/// has carried the execution past the gate at `failed` — which failed with nobody deciding
/// it — on to the gate behind it, and answer the plan ARN and the execution id.
async fn carried_past_the_failed_gate(
    emulator: &Emulator,
    row: &Row,
    plan_name: &str,
) -> (String, String) {
    let case = row.case;
    let (plan_arn, execution_id, _) = paused_on_an_undecided_gate(
        emulator,
        case,
        plan_name,
        row.gates,
        row.failed,
        TARGET_REGION,
    )
    .await;

    // The operator resumes: the execution is between steps again, and the clock owes it the
    // gate behind the one that failed.
    let (status, body) = update_execution(emulator, &plan_arn, &execution_id, "resume").await;
    assert_eq!(
        status, 200,
        "case {case:?}: resuming the paused execution expected 200, got {status} with {body}"
    );
    emulator.settle_ahead(EXECUTION_START_SPAN + PROBE);
    let carried = poll_until_state(
        emulator,
        case,
        &plan_arn,
        &execution_id,
        &["pendingManualApproval"],
    )
    .await;
    assert_eq!(
        step_statuses(&carried),
        row.carried_past_statuses(),
        "case {case:?}: expected the execution carried on to the gate behind the failed one, got \
         {}",
        carried["stepStates"]
    );
    (plan_arn, execution_id)
}

/// A skip aimed at the step a resume already carried the execution past is the modelled
/// state refusal, and it leaves the step the execution really stands on — its status, its
/// window and the decision it waits for — exactly where it was.
#[tokio::test]
async fn skipping_a_step_the_execution_was_carried_past_is_refused_and_changes_nothing() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let (plan_arn, execution_id) =
            carried_past_the_failed_gate(&emulator, row, &format!("carried-{index}")).await;
        let before = get_execution(&emulator, case, &plan_arn, &execution_id).await;

        let (status, body) = update_step(
            &emulator,
            &plan_arn,
            &execution_id,
            row.failed_name(),
            "skip",
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: skipping the carried-past {} expected 400, got {status} with {body}",
            row.failed_name()
        );
        assert_eq!(
            error_code(&body),
            "IllegalStateException",
            "case {case:?}: skipping the carried-past {} expected IllegalStateException, got \
             {body}",
            row.failed_name()
        );
        assert_eq!(
            error_message(&body),
            format!(
                "The step {} of execution {execution_id} is failed and can no longer be skipped",
                row.failed_name()
            ),
            "case {case:?}: expected the refusal to report the carried-past outcome, got {body}"
        );

        // Nothing moved, and nothing contradicts itself: the execution is still standing on
        // the gate it was standing on, which is still waiting for a decision.
        let after = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            (
                after["executionState"].clone(),
                json!(step_statuses(&after))
            ),
            (
                before["executionState"].clone(),
                json!(step_statuses(&before))
            ),
            "case {case:?}: the refused skip changed the execution: expected {} with {}, got {} \
             with {}",
            before["executionState"],
            before["stepStates"],
            after["executionState"],
            after["stepStates"]
        );

        // The window the standing gate was given is still the deadline the clock holds: run
        // the clock well past the span a skip would have left it and the gate is still
        // waiting, with nothing on the timeline claiming otherwise.
        emulator.settle_ahead(PROBE);
        let later = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            (
                later["executionState"].clone(),
                json!(step_statuses(&later))
            ),
            (
                json!("pendingManualApproval"),
                json!(row.carried_past_statuses())
            ),
            "case {case:?}: expected the standing gate's window intact, got {} with {}",
            later["executionState"],
            later["stepStates"]
        );
        let skipped = count_of_event(&emulator, case, &plan_arn, &execution_id, "stepSkipped").await;
        assert_eq!(
            skipped, 0,
            "case {case:?}: the refused skip recorded nothing, so no stepSkipped event, got \
             {skipped}"
        );
        let failures = count_of_event(&emulator, case, &plan_arn, &execution_id, "stepFailed").await;
        assert_eq!(
            failures, 1,
            "case {case:?}: only the undecided gate failed, so one stepFailed event, got \
             {failures}"
        );

        // And the decision the execution was waiting for is still there to make.
        let standing_name = row.gates[row.standing()].0;
        let (status, body) = decide(
            &emulator,
            &plan_arn,
            &execution_id,
            standing_name,
            "approve",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: approving the standing {standing_name} expected 200, got {status} \
             with {body}"
        );
        let decided = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            step_statuses(&decided)
                .get(row.standing())
                .map(String::as_str),
            Some("completed"),
            "case {case:?}: expected the approved gate completed, got {}",
            decided["stepStates"]
        );
    }
}

/// One arrangement in which the name the skip carries stands for several positions, one of
/// them a failure the execution has been carried past: `(step name, timeoutMinutes)` gates,
/// the position nobody decides, the repeated name, and the position the execution stands on
/// after the resume.
struct Repeated {
    case: &'static str,
    gates: &'static [(&'static str, u32)],
    failed: usize,
    repeated: &'static str,
    standing: usize,
}

/// The arrangements in which the OTHER occurrence of the name is the step the execution
/// stands on: adjacent to the failure, and with a differently named step behind it.
const STANDING_NAMESAKES: &[Repeated] = &[
    Repeated {
        case: "two namesakes, the second the gate the resume carried the execution on to",
        gates: &[("Gate", 1), ("Gate", 60)],
        failed: 0,
        repeated: "Gate",
        standing: 1,
    },
    Repeated {
        case: "two namesakes at a day-long window with a differently named step behind them",
        gates: &[("Gate", 1), ("Gate", 1_440), ("Tail", 60)],
        failed: 0,
        repeated: "Gate",
        standing: 1,
    },
];

/// The arrangements in which the other occurrence is a step the clock has NOT reached, the
/// execution standing on a differently named gate between them.
const UNREACHED_NAMESAKES: &[Repeated] = &[
    Repeated {
        case: "a namesake the clock has not reached, behind the gate the execution stands on",
        gates: &[("Gate", 1), ("Other", 60), ("Gate", 60)],
        failed: 0,
        repeated: "Gate",
        standing: 1,
    },
    Repeated {
        case: "a namesake two steps behind the gate the execution stands on, at a day-long window",
        gates: &[("Gate", 1), ("Other", 1), ("Mid", 60), ("Gate", 1_440)],
        failed: 0,
        repeated: "Gate",
        standing: 1,
    },
];

/// Drive the arrangement `row` describes to the instant after a resume has carried the
/// execution past the failed occurrence, on to the gate at `row.standing`.
async fn carried_past_a_namesake(
    emulator: &Emulator,
    row: &Repeated,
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

    // The clock reaches the first gate, nobody decides it, and its window closes: the step
    // failed and the execution stands ON it.
    emulator.settle_ahead(EXECUTION_START_SPAN + PROBE);
    poll_until_state(
        emulator,
        case,
        &plan_arn,
        &execution_id,
        &["pendingManualApproval"],
    )
    .await;
    let window = Duration::from_secs(u64::from(row.gates[row.failed].1) * 60);
    emulator.settle_ahead(window + PAST_THE_WINDOW);
    poll_until_state(
        emulator,
        case,
        &plan_arn,
        &execution_id,
        &["pausedByFailedStep"],
    )
    .await;

    // The operator resumes, and the clock carries the execution on to the gate behind it.
    let (status, body) = update_execution(emulator, &plan_arn, &execution_id, "resume").await;
    assert_eq!(
        status, 200,
        "case {case:?}: resuming the paused execution expected 200, got {status} with {body}"
    );
    emulator.settle_ahead(EXECUTION_START_SPAN + PROBE);
    let carried = poll_until_state(
        emulator,
        case,
        &plan_arn,
        &execution_id,
        &["pendingManualApproval"],
    )
    .await;
    assert_eq!(
        step_statuses(&carried)
            .iter()
            .position(|status| status == "pendingApproval"),
        Some(row.standing),
        "case {case:?}: expected the execution standing on the gate at {}, got {}",
        row.standing,
        carried["stepStates"]
    );
    (plan_arn, execution_id)
}

/// A skip that names a repeated step is about the occurrence the execution is STANDING on,
/// not the namesake it was carried past: that one keeps the outcome it reached.
#[tokio::test]
async fn a_skip_by_a_repeated_name_is_about_the_occurrence_the_execution_stands_on() {
    for (index, row) in STANDING_NAMESAKES.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let (plan_arn, execution_id) =
            carried_past_a_namesake(&emulator, row, &format!("namesake-{index}")).await;

        let (status, body) =
            update_step(&emulator, &plan_arn, &execution_id, row.repeated, "skip").await;
        assert_eq!(
            status, 200,
            "case {case:?}: skipping the standing {} expected 200, got {status} with {body}",
            row.repeated
        );

        let behind = row.gates.len() - row.standing - 1;
        let carried_on = poll_until_state(
            &emulator,
            case,
            &plan_arn,
            &execution_id,
            if behind == 0 {
                &["completedWithExceptions", "completed", "failed"]
            } else {
                &["pendingManualApproval", "completedWithExceptions", "failed"]
            },
        )
        .await;
        let statuses = step_statuses(&carried_on);
        assert_eq!(
            statuses.get(row.standing).map(String::as_str),
            Some("skipped"),
            "case {case:?}: expected the standing occurrence at {} skipped, got {statuses:?}",
            row.standing
        );
        assert_eq!(
            statuses.get(row.failed).map(String::as_str),
            Some("failed"),
            "case {case:?}: expected the carried-past occurrence at {} to keep its outcome, got \
             {statuses:?}",
            row.failed
        );
    }
}

/// A skip that names a repeated step whose only other occurrence is one the clock has NOT
/// reached is the wait-for-the-step refusal: the occurrence the execution was carried past
/// is behind it, so the call is about the one in front of it, which there is nothing to take
/// out of the way yet.
#[tokio::test]
async fn a_skip_by_a_name_whose_other_occurrence_is_unreached_is_the_wait_refusal() {
    for (index, row) in UNREACHED_NAMESAKES.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let (plan_arn, execution_id) =
            carried_past_a_namesake(&emulator, row, &format!("unreached-{index}")).await;
        let before = get_execution(&emulator, case, &plan_arn, &execution_id).await;

        let (status, body) =
            update_step(&emulator, &plan_arn, &execution_id, row.repeated, "skip").await;
        assert_eq!(
            status, 400,
            "case {case:?}: skipping the unreached {} expected 400, got {status} with {body}",
            row.repeated
        );
        assert_eq!(
            error_message(&body),
            "Wait for the step to start before skipping",
            "case {case:?}: expected the wait-for-the-step refusal, got {body}"
        );

        // The refusal moved nothing, and the gate the execution stands on keeps its window:
        // the clock run well past the span a skip would have left it finds it still waiting.
        emulator.settle_ahead(PROBE);
        let after = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            (
                after["executionState"].clone(),
                json!(step_statuses(&after))
            ),
            (
                before["executionState"].clone(),
                json!(step_statuses(&before))
            ),
            "case {case:?}: the refused skip changed the execution: expected {} with {}, got {} \
             with {}",
            before["executionState"],
            before["stepStates"],
            after["executionState"],
            after["stepStates"]
        );
        let standing_name = row.gates[row.standing].0;
        let (status, body) = decide(
            &emulator,
            &plan_arn,
            &execution_id,
            standing_name,
            "approve",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: approving the standing {standing_name} expected 200, got {status} \
             with {body}"
        );
    }
}
