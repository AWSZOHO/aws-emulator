// SPDX-License-Identifier: CC0-1.0

//! What a `resume` owes an execution whose performed step FINISHED while the pause held.
//!
//! THE RULE UNDER TEST: what a paused execution's `resume` is owed describes the wait it
//! will actually resume into. A `pause` records the remainder of the wait it interrupted,
//! so when that wait is settled before the resume — the step it belonged to reaches a
//! finished status — the record is rewritten: the resume puts the execution between steps
//! and the clock owes it the next one a step-span later, never the remainder of a window
//! the finished step was being given. A wait the pause interrupted that ENDS the execution
//! instead leaves nothing to resume at all.
//!
//! The rows differ along what the rule generalises over: the length of the window the
//! settled wait had (`CustomActionLambdaConfiguration$timeoutMinutes`, from the low bound
//! of its published range to a window of a working day), which is exactly the duration a
//! stale remainder would make the workflow stand still for.
//!
//! Every call is driven through the same `MultiServiceRouter::dispatch` the router serves
//! on a socket, so what this suite observes is what an SDK observes: `awsJson1_0`,
//! `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state::{
    self as arc, EXECUTION_START_SPAN,
};

use crate::switch_support::{
    approval_step_with_window, error_code, error_message, event_types, events_of, get_execution,
    plan_with_steps, start_execution, step_statuses, Emulator, ACCOUNT,
};

/// The Region an `activate` execution of the plans here targets — the one it ACTIVATES, so
/// the Region `activatingRegion` resolves to.
const TARGET_REGION: &str = "us-west-2";

/// How far past the span between steps a case runs the clock after a resume: enough that
/// the one transition the resume owes is due, and far short of the shortest performance
/// window any row configures, so a resume still owing a settled step's window reaches
/// nothing. Nothing sleeps for it — [`Emulator::settle_ahead`] applies what the clock
/// WOULD owe at a later instant.
const PAST_THE_SPAN: Duration = Duration::from_secs(2);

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
                    "arn": format!(
                        "arn:aws:lambda:{TARGET_REGION}:{ACCOUNT}:function:{name}"
                    ),
                }],
            }
        }
    })
}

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

/// Take the execution block the clock has reached OUT of the store, so the step is being
/// performed with its invocation OUTSTANDING.
///
/// That is the position the real path is in: `settle_due` drains the queue and invokes each
/// function with the store lock RELEASED, so between the drain and the outcome every
/// handler a caller reaches runs on a store that is holding the step open.
fn outstanding_invocation(emulator: &Emulator, case: &str) -> arc::PendingLambdaStep {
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
    queued.pop().expect("the one queued invocation")
}

/// Apply what one outstanding invocation answered, exactly as `settle_due` applies it once
/// the function has returned.
fn invocation_answered(
    emulator: &Emulator,
    pending: &arc::PendingLambdaStep,
    outcome: Result<(), String>,
) {
    arc::service_state(&*emulator.engine)
        .expect("the shared engine holds this service's store")
        .lock()
        .complete_lambda_step(pending, outcome, SystemTime::now());
}

/// Drive a fresh plan — a `CustomActionLambda` step with a `timeout_minutes` window,
/// followed by a manual-approval gate — to the instant its first step is being performed
/// with the invocation outstanding and an operator pause holding the execution, and answer
/// the plan ARN, the execution id and the outstanding invocation.
async fn paused_mid_performance(
    emulator: &Emulator,
    case: &str,
    plan_name: &str,
    timeout_minutes: u32,
) -> (String, String, arc::PendingLambdaStep) {
    let plan_arn = plan_with_steps(
        emulator,
        case,
        plan_name,
        vec![
            lambda_step("Invoke", timeout_minutes),
            approval_step_with_window("Gate", 60),
        ],
    )
    .await;
    let execution_id = start_execution(emulator, case, &plan_arn, TARGET_REGION).await;

    // The clock's own half: it reaches the first step and starts performing it. Taking the
    // queued invocation leaves it outstanding, so no handler below performs it.
    emulator.settle_ahead(EXECUTION_START_SPAN);
    let pending = outstanding_invocation(emulator, case);
    let performing = get_execution(emulator, case, &plan_arn, &execution_id).await;
    assert_eq!(
        (
            performing["executionState"].clone(),
            json!(step_statuses(&performing))
        ),
        (json!("inProgress"), json!(["running", "notStarted"])),
        "case {case:?}: expected the first step being performed, got {performing}"
    );

    // The pause lands while the invocation is outstanding: what the clock owed the
    // execution was the END of that step's performance window.
    let (status, body) = update(emulator, &plan_arn, &execution_id, "pause").await;
    assert_eq!(
        status, 200,
        "case {case:?}: pause expected 200, got {status} with {body}"
    );
    let paused = get_execution(emulator, case, &plan_arn, &execution_id).await;
    assert_eq!(
        paused["executionState"],
        json!("pausedByOperator"),
        "case {case:?}: expected pausedByOperator, got {}",
        paused["executionState"]
    );
    (plan_arn, execution_id, pending)
}

/// RULE: a step that finished while the pause held leaves the resume owing the span between
/// steps, not the remainder of that step's performance window.
#[tokio::test]
async fn a_step_that_finished_during_the_pause_leaves_the_resume_owing_only_the_span() {
    for (index, (case, timeout_minutes)) in [
        ("the low bound of the window's published range", 1u32),
        ("the window's documented default", 60),
        ("a window of a working day", 480),
    ]
    .into_iter()
    .enumerate()
    {
        let emulator = Emulator::new();
        let (plan_arn, execution_id, pending) = paused_mid_performance(
            &emulator,
            case,
            &format!("paused-performance-{index}"),
            timeout_minutes,
        )
        .await;

        // The invocation comes back having performed the step: the step is recorded as what
        // it came to, and the pause is kept.
        invocation_answered(&emulator, &pending, Ok(()));
        let completed = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            (
                completed["executionState"].clone(),
                json!(step_statuses(&completed))
            ),
            (json!("pausedByOperator"), json!(["completed", "notStarted"])),
            "case {case:?}: the step that came back should be recorded while the pause holds, \
             got {completed}"
        );

        // The pause really holds: the clock run far past the window that step was being
        // given reaches the execution with nothing.
        let window = Duration::from_secs(u64::from(timeout_minutes) * 60);
        emulator.settle_ahead(window * 2);
        let held = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            (held["executionState"].clone(), json!(step_statuses(&held))),
            (json!("pausedByOperator"), json!(["completed", "notStarted"])),
            "case {case:?}: a paused execution should be reached by nothing, got {held}"
        );

        // The resume puts it between steps...
        let (status, body) = update(&emulator, &plan_arn, &execution_id, "resume").await;
        assert_eq!(
            status, 200,
            "case {case:?}: resume expected 200, got {status} with {body}"
        );
        let resumed = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            resumed["executionState"],
            json!("inProgress"),
            "case {case:?}: the resume should put the execution between steps, got {}",
            resumed["executionState"]
        );

        // ...and the clock owes it the NEXT step a span later, whatever window the step the
        // pause interrupted had.
        emulator.settle_ahead(EXECUTION_START_SPAN + PAST_THE_SPAN);
        let reached = get_execution(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            (
                reached["executionState"].clone(),
                json!(step_statuses(&reached))
            ),
            (
                json!("pendingManualApproval"),
                json!(["completed", "pendingApproval"])
            ),
            "case {case:?}: a span after the resume the clock should have reached the next \
             step, got {reached}"
        );

        let events = event_types(&emulator, case, &plan_arn, &execution_id).await;
        assert_eq!(
            events,
            vec![
                "executionPending",
                "executionStarted",
                "stepStarted",
                "executionPaused",
                "stepSucceeded",
                "executionStarted",
                "stepPendingApproval",
            ],
            "case {case:?}: expected the pause, the step's outcome and the resume on the \
             timeline, got {events:?}"
        );
    }
}

/// RULE: a wait the pause interrupted that came back FAILED ends the execution, so there is
/// nothing left to resume — the recorded remainder goes with it.
#[tokio::test]
async fn an_invocation_that_failed_during_the_pause_leaves_nothing_to_resume() {
    let case = "a paused execution whose outstanding invocation came back failed";
    let emulator = Emulator::new();
    let (plan_arn, execution_id, pending) =
        paused_mid_performance(&emulator, case, "paused-performance-failed", 60).await;

    let reason = "the function raised";
    invocation_answered(&emulator, &pending, Err(reason.to_string()));
    let failed = get_execution(&emulator, case, &plan_arn, &execution_id).await;
    assert_eq!(
        (
            failed["executionState"].clone(),
            json!(step_statuses(&failed))
        ),
        (json!("failed"), json!(["failed", "notStarted"])),
        "case {case:?}: an invocation that failed should fail the step and the execution, got \
         {failed}"
    );
    let told = events_of(&emulator, case, &plan_arn, &execution_id)
        .await
        .iter()
        .find(|event| event["type"] == json!("executionFailed"))
        .map(|event| event["error"].clone())
        .unwrap_or(Value::Null);
    assert_eq!(
        told,
        json!(reason),
        "case {case:?}: the failure should be reported with what the invocation failed with, \
         got {told}"
    );

    // The execution has reached a state it never leaves, so there is no in-progress
    // execution for a resume to put anywhere.
    let (status, body) = update(&emulator, &plan_arn, &execution_id, "resume").await;
    assert_eq!(
        status, 400,
        "case {case:?}: a resume of an ended execution expected HTTP 400, got {status} with \
         {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, "IllegalStateException",
        "case {case:?}: expected IllegalStateException, got {code:?} with {body}"
    );
    let message = error_message(&body);
    assert!(
        message.contains(&execution_id) && message.contains("failed"),
        "case {case:?}: the refusal should name the execution and the state it was refused \
         from, got {message:?}"
    );
    // Failing released the plan, which a second start proves.
    let (status, restarted) = emulator
        .call(
            "StartPlanExecution",
            &json!({"planArn": plan_arn, "targetRegion": TARGET_REGION, "action": "activate"}),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a second execution after the first failed expected 200, got {status} \
         with {restarted}"
    );
}
