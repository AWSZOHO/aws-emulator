// SPDX-License-Identifier: CC0-1.0

//! Which step a call that addresses ONE step of an execution by name is about, when that
//! name stands for more than one position.
//!
//! A step name stands for a position, not for one step: `Step$name` is a plain string,
//! `Steps` is a plain list with no uniqueness over it, and an execution's step list is the
//! concatenation of the steps of every workflow its action selects
//! (`smithy_query(query="shape", shape="Steps,Step,StepName",
//! model_path="services/service-com-amazonaws-arcregionswitch-arcregionswitch/smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json")`),
//! so one name can name several positions of one execution.
//!
//! The rules under test, each asserted over a SET of arrangements rather than one recorded
//! case:
//!
//! 1. **An operator call that names a repeated step is about the occurrence the execution
//!    can still act on.** `ApprovePlanExecutionStep` decides the step the execution is
//!    STANDING on, whichever occurrence of the name that is, and `UpdatePlanExecutionStep`'s
//!    `skip` takes the occurrence a failed outcome paused the execution on out of its way —
//!    not the first namesake, which may be long finished.
//! 2. **An occurrence the execution is done with is not re-decided.** A namesake that
//!    already completed keeps what it reached, and once every occurrence of a name is
//!    settled a call about that name is the state refusal, reporting the status of the
//!    occurrence the execution most recently stood on.
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket, so what these tests observe is what an SDK observes:
//! `awsJson1_0`, `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use std::time::Duration;

use serde_json::{json, Value};

use crate::switch_support::{
    approval_step_with_window, create_plan, decide, error_code, error_message, event_types,
    get_execution, plan_request, poll_until_state, role_arn, start_execution, step_statuses,
    update_step, workflow_of, Emulator, PAST_THE_WINDOW,
};

/// The Region every plan below covers beside the one it is executed in.
const TARGET_REGION: &str = "us-west-2";

/// The approval window every gate below is given, in minutes: the member's own default
/// (`ExecutionApprovalConfiguration$timeoutMinutes`, `@default: 60`).
const WINDOW_MINUTES: u32 = 60;

/// One arrangement of steps that makes a name stand for several positions of one execution.
struct Row {
    case: &'static str,
    /// The steps of each `activate` workflow the plan carries, in order — one inner slice
    /// per workflow, so a row can spread one name over two workflows of the same action,
    /// which the model's `WorkflowList` admits.
    workflows: &'static [&'static [&'static str]],
    /// The name that stands for more than one of those positions.
    repeated: &'static str,
    /// The positions that name occupies in the execution's flattened step list.
    occurrences: &'static [usize],
}

impl Row {
    /// How many steps the execution this row describes runs.
    fn total(&self) -> usize {
        self.workflows.iter().map(|steps| steps.len()).sum()
    }

    /// The last position the repeated name occupies.
    fn last_occurrence(&self) -> usize {
        *self
            .occurrences
            .last()
            .expect("every row repeats its name at least twice")
    }
}

/// The rows differ along what the rule generalises over: how many positions one name
/// occupies, whether those positions are adjacent or separated by a differently named step,
/// whether a step follows the last of them, and whether the namesakes come from one
/// workflow or from two workflows of the same action.
const ROWS: &[Row] = &[
    Row {
        case: "two adjacent namesakes and nothing behind them",
        workflows: &[&["Approve", "Approve"]],
        repeated: "Approve",
        occurrences: &[0, 1],
    },
    Row {
        case: "two namesakes separated by a differently named step",
        workflows: &[&["Approve", "Checkpoint", "Approve"]],
        repeated: "Approve",
        occurrences: &[0, 2],
    },
    Row {
        case: "three namesakes in a row",
        workflows: &[&["Gate", "Gate", "Gate"]],
        repeated: "Gate",
        occurrences: &[0, 1, 2],
    },
    Row {
        case: "two namesakes with a differently named step behind them",
        workflows: &[&["Approve", "Approve", "Tail"]],
        repeated: "Approve",
        occurrences: &[0, 1],
    },
    Row {
        case: "one name across two workflows of the same action",
        workflows: &[&["Approve"], &["Approve"]],
        repeated: "Approve",
        occurrences: &[0, 1],
    },
];

/// Create the plan a row describes and return its ARN.
async fn plan_of(emulator: &Emulator, row: &Row, plan_name: &str) -> String {
    let workflows: Vec<Value> = row
        .workflows
        .iter()
        .map(|steps| {
            workflow_of(
                "activate",
                steps
                    .iter()
                    .map(|name| approval_step_with_window(name, WINDOW_MINUTES))
                    .collect(),
            )
        })
        .collect();
    create_plan(
        emulator,
        row.case,
        &plan_request(
            plan_name,
            ["us-east-1", TARGET_REGION],
            &role_arn("ArcRegionSwitchRole"),
            json!(workflows),
        ),
    )
    .await
}

/// The name the execution reports for the step at `position`.
fn step_name_at(execution: &Value, position: usize) -> String {
    execution["stepStates"][position]["name"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// How many steps of the execution report `status`.
fn count_of(execution: &Value, status: &str) -> usize {
    step_statuses(execution)
        .iter()
        .filter(|reported| *reported == status)
        .count()
}

/// Approve the gate the execution is standing on, asserting it IS the one at `position`,
/// and that nothing behind it was decided with it.
async fn approve_the_standing_gate(
    emulator: &Emulator,
    row: &Row,
    plan_arn: &str,
    execution_id: &str,
    position: usize,
) {
    let case = row.case;
    let waiting = poll_until_state(
        emulator,
        case,
        plan_arn,
        execution_id,
        &["pendingManualApproval"],
    )
    .await;
    let statuses = step_statuses(&waiting);
    assert_eq!(
        statuses.iter().position(|status| status == "pendingApproval"),
        Some(position),
        "case {case:?}: expected the execution standing on step {position}, got {statuses:?}"
    );
    let name = step_name_at(&waiting, position);
    let (status, body) = decide(emulator, plan_arn, execution_id, &name, "approve").await;
    assert_eq!(
        status, 200,
        "case {case:?}: approving {name:?} at position {position} expected 200, got {status} with \
         {body}"
    );
    // The decision landed on the step the execution stood on and on no other: exactly the
    // steps up to and including it have completed, so an earlier namesake was neither
    // re-decided nor passed over.
    let decided = get_execution(emulator, case, plan_arn, execution_id).await;
    let statuses = step_statuses(&decided);
    assert_eq!(
        statuses.get(position).map(String::as_str),
        Some("completed"),
        "case {case:?}: expected step {position} completed by the decision, got {statuses:?}"
    );
    assert_eq!(
        count_of(&decided, "completed"),
        position + 1,
        "case {case:?}: expected {} completed steps after deciding position {position}, got \
         {statuses:?}",
        position + 1
    );
}

/// RULE 1 (approval): every decision lands on the step the execution is standing on, even
/// when an earlier, finished step carries the same name.
#[tokio::test]
async fn an_approval_by_a_repeated_name_decides_the_step_the_execution_stands_on() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let plan_arn = plan_of(&emulator, row, &format!("dupapprove{index}")).await;
        let execution_id = start_execution(&emulator, case, &plan_arn, TARGET_REGION).await;

        for position in 0..row.total() {
            approve_the_standing_gate(&emulator, row, &plan_arn, &execution_id, position).await;
        }

        let ended = poll_until_state(
            &emulator,
            case,
            &plan_arn,
            &execution_id,
            &["completed", "completedWithExceptions", "canceled", "failed"],
        )
        .await;
        assert_eq!(
            ended["executionState"],
            json!("completed"),
            "case {case:?}: every step was approved, so the execution completes, got {}",
            ended["executionState"]
        );
        let statuses = step_statuses(&ended);
        assert!(
            statuses.iter().all(|status| status == "completed"),
            "case {case:?}: expected every step completed, got {statuses:?}"
        );
    }
}

/// RULE 1 (skip): the skip takes the occurrence the execution is PAUSED on out of the way,
/// leaving a finished namesake before it exactly as it was.
#[tokio::test]
async fn a_skip_by_a_repeated_name_moves_the_step_the_execution_is_paused_on() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let emulator = Emulator::new();
        let plan_arn = plan_of(&emulator, row, &format!("dupskip{index}")).await;
        let execution_id = start_execution(&emulator, case, &plan_arn, TARGET_REGION).await;
        let paused_on = row.last_occurrence();

        // Every gate before the last namesake is decided, so the execution ends up standing
        // on that last one.
        for position in 0..paused_on {
            approve_the_standing_gate(&emulator, row, &plan_arn, &execution_id, position).await;
        }
        let waiting = poll_until_state(
            &emulator,
            case,
            &plan_arn,
            &execution_id,
            &["pendingManualApproval"],
        )
        .await;
        assert_eq!(
            step_statuses(&waiting)
                .iter()
                .position(|status| status == "pendingApproval"),
            Some(paused_on),
            "case {case:?}: expected the execution standing on the last namesake at \
             {paused_on}, got {}",
            waiting["stepStates"]
        );

        // Nobody decides it, and its window closes: the step failed and the execution is
        // paused ON it, which is the position the operator's skip has to reach.
        emulator.settle_ahead(Duration::from_secs(u64::from(WINDOW_MINUTES) * 60) + PAST_THE_WINDOW);
        let paused = poll_until_state(
            &emulator,
            case,
            &plan_arn,
            &execution_id,
            &["pausedByFailedStep"],
        )
        .await;
        assert_eq!(
            step_statuses(&paused).get(paused_on).map(String::as_str),
            Some("failed"),
            "case {case:?}: expected the undecided namesake at {paused_on} to report failed, got {}",
            paused["stepStates"]
        );

        let (status, body) = update_step(
            &emulator,
            &plan_arn,
            &execution_id,
            row.repeated,
            "skip",
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: skipping the paused-on {} expected 200, got {status} with {body}",
            row.repeated
        );

        let behind = row.total() - paused_on - 1;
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
            statuses.get(paused_on).map(String::as_str),
            Some("skipped"),
            "case {case:?}: expected the paused-on step at {paused_on} to report skipped, got \
             {statuses:?}"
        );
        // The namesakes before it kept what they reached: the skip moved one step, not a
        // name.
        for earlier in row.occurrences.iter().filter(|occurrence| **occurrence < paused_on) {
            assert_eq!(
                statuses.get(*earlier).map(String::as_str),
                Some("completed"),
                "case {case:?}: expected the finished namesake at {earlier} untouched, got \
                 {statuses:?}"
            );
        }
        let types = event_types(&emulator, case, &plan_arn, &execution_id).await;
        assert!(
            types.contains(&"stepSkipped".to_string()),
            "case {case:?}: expected the skip on the timeline, got {types:?}"
        );

        if behind == 0 {
            assert_eq!(
                carried_on["executionState"],
                json!("completedWithExceptions"),
                "case {case:?}: a workflow that ran out of steps with one skipped completes with \
                 exceptions, got {}",
                carried_on["executionState"]
            );
        } else {
            assert_eq!(
                statuses.get(paused_on + 1).map(String::as_str),
                Some("pendingApproval"),
                "case {case:?}: expected the switch to carry on to the step behind the skipped \
                 one, got {statuses:?}"
            );
        }
    }
}

/// RULE 2: once every occurrence of a name is settled, a call about that name is the state
/// refusal — and it reports the status of the occurrence the execution most recently stood
/// on, not a step it never reached.
#[tokio::test]
async fn a_name_whose_every_occurrence_is_settled_is_the_state_refusal() {
    let row = &ROWS[3];
    let case = row.case;
    let emulator = Emulator::new();
    let plan_arn = plan_of(&emulator, row, "dupsettled").await;
    let execution_id = start_execution(&emulator, case, &plan_arn, TARGET_REGION).await;

    // Both namesakes are approved; the execution now stands on the differently named step
    // behind them, so it is still running and the name is still a name it runs.
    for position in 0..=row.last_occurrence() {
        approve_the_standing_gate(&emulator, row, &plan_arn, &execution_id, position).await;
    }
    let waiting = poll_until_state(
        &emulator,
        case,
        &plan_arn,
        &execution_id,
        &["pendingManualApproval"],
    )
    .await;
    assert_eq!(
        step_statuses(&waiting)
            .iter()
            .position(|status| status == "pendingApproval"),
        Some(row.last_occurrence() + 1),
        "case {case:?}: expected the execution standing on the step behind the namesakes, got {}",
        waiting["stepStates"]
    );

    let (status, body) = update_step(
        &emulator,
        &plan_arn,
        &execution_id,
        row.repeated,
        "skip",
    )
    .await;
    assert_eq!(
        status, 400,
        "case {case:?}: skipping a settled name expected 400, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "IllegalStateException",
        "case {case:?}: skipping a settled name expected IllegalStateException, got {body}"
    );
    assert_eq!(
        error_message(&body),
        format!(
            "The step {} of execution {execution_id} is completed and can no longer be skipped",
            row.repeated
        ),
        "case {case:?}: expected the refusal to report the completed occurrence, got {body}"
    );

    let (status, body) = decide(&emulator, &plan_arn, &execution_id, row.repeated, "approve").await;
    assert_eq!(
        status, 400,
        "case {case:?}: deciding a settled name expected 400, got {status} with {body}"
    );
    assert_eq!(
        error_message(&body),
        format!(
            "The step {} of execution {execution_id} is completed and is not waiting for an \
             approval decision",
            row.repeated
        ),
        "case {case:?}: expected the refusal to report the completed occurrence, got {body}"
    );

    // A name no step of the execution carries stays the not-found refusal: the lookup picks
    // among the occurrences of a name, it does not invent one.
    for absent in ["approve", "Approved", "", "Tail "] {
        let (status, body) = update_step(&emulator, &plan_arn, &execution_id, absent, "skip").await;
        assert_eq!(
            status, 404,
            "case {absent:?}: skipping a step the execution does not run expected 404, got \
             {status} with {body}"
        );
        assert_eq!(
            error_message(&body),
            format!("No step {absent} found for execution {execution_id}"),
            "case {absent:?}: expected the step-not-found refusal, got {body}"
        );
    }

    // And nothing those refusals touched moved: the execution is still waiting on the same
    // step, with both namesakes completed.
    let unchanged = get_execution(&emulator, case, &plan_arn, &execution_id).await;
    assert_eq!(
        step_statuses(&unchanged),
        step_statuses(&waiting),
        "case {case:?}: the refusals changed the steps: expected {}, got {}",
        waiting["stepStates"],
        unchanged["stepStates"]
    );
}
