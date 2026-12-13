// SPDX-License-Identifier: CC0-1.0

//! What a step's own window and a rate-controlled start's fan-out look like through EVERY
//! report of one execution, with the wait the START supplied and nothing but the service's
//! clock carrying the execution on.
//!
//! RULE under test: **an admitted automation execution reaches the terminal
//! `AutomationExecutionStatus` its runbook's own waits and windows lead to, computed from the
//! values the START resolved — a step that finishes inside the window its `timeoutSeconds`
//! gave it ends `Success`, one still running when that window closes ends `TimedOut` and, under
//! the default `onTimeout` of `Abort`, ends the execution `TimedOut` — and a rate-controlled
//! start runs ONE child execution per resolved target value, each child carrying the parent's
//! id and the value its own target bound, with the parent at their aggregate. Every report of
//! one execution agrees about it: `GetAutomationExecution`, its step report
//! `DescribeAutomationStepExecutions`, and the listing `DescribeAutomationExecutions`.**
//!
//! What this suite adds to its siblings, rather than repeating: `all/automation_step_timeouts.rs`
//! and `all/rate_control_child_parameters.rs` pin the step-level and fan-out detail with the
//! service's stored due instants MOVED through the store, and
//! `all/automation_settles_on_the_services_own_clock.rs` pins the EXECUTION statuses an unaided
//! service reaches for a wait the runbook defaults. The cases below leave the service entirely to
//! its own clock AND read the step REPORT and the child rows back — which is what a client that
//! starts a runbook and polls the three reports sees — with the wait supplied through
//! `Parameters` against a runbook whose parameter carries no default, so the span the step waits
//! out can only be the one the start resolved.
//!
//! The rows differ along what the rule generalises over: whether the supplied wait fits inside
//! the step's own window. Nothing here sleeps for a span, asserts on elapsed time or reaches into
//! the service's state: every wait is the shared poll loop that looks AGAIN until the execution
//! has come to rest or a generous deadline passes, and every declared span is small so the suite
//! is quick on any host.
//!
//! Every case goes through the front door a client uses — `POST /` with
//! `X-Amz-Target: AmazonSSM.<Operation>` and an `awsJson1_1` body — through this crate's shared
//! automation helpers (`all/automation_step_actions.rs`), which own the harness, the clock-based
//! wait and the two reports read here.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::automation_step_actions::{
    listed_executions, runbook, settled_on_the_clock, started, step, step_report, text,
};
use crate::parameter_store::router;

/// The one step every runbook below declares.
const STEP: &str = "hold";

/// A runbook whose single step waits out the span the execution's `Pause` parameter carries,
/// inside a window of `window` seconds.
///
/// The parameter carries NO default, so the span the step waits out is the one the start
/// supplied — through its own `Parameters`, or through the target parameter of a rate-controlled
/// start.
fn waiting_runbook(window: i64) -> Value {
    json!({
        "schemaVersion": "0.3",
        "description": "one supplied wait, held to the window its own step declares",
        "parameters": {"Pause": {"type": "String"}},
        "mainSteps": [{
            "name": STEP,
            "action": "aws:sleep",
            "timeoutSeconds": window,
            "inputs": {"Duration": "{{ Pause }}"},
        }],
    })
}

/// The `AutomationExecutionStatus` values the listing reports for one execution id.
async fn listed_status(router: &MultiServiceRouter, case: &str, execution_id: &str) -> Vec<String> {
    listed_executions(router, case, "ExecutionId", execution_id)
        .await
        .iter()
        .map(|row| text(row, "AutomationExecutionStatus"))
        .collect()
}

/// RULE: the window a step's own `timeoutSeconds` gives it decides the step's status and, under
/// the default `onTimeout`, the execution's — for the wait the START supplied — and the
/// execution read, the step report and the listing all agree about both.
#[tokio::test]
async fn a_supplied_wait_is_held_to_the_window_every_report_agrees_about() {
    let router = router();

    // (case, the runbook's name, the window its step declares, the wait the start supplies,
    //  the status the execution ends at, the status its step ends at)
    let rows: Vec<(&str, &str, i64, &str, &str, &str)> = vec![
        (
            "a supplied wait that finishes inside the step's window",
            "SuppliedWait-Inside",
            10,
            "PT1S",
            "Success",
            "Success",
        ),
        (
            "a supplied wait that outlives the step's window",
            "SuppliedWait-Outlast",
            1,
            "PT30S",
            "TimedOut",
            "TimedOut",
        ),
        (
            "a supplied wait of no span at all",
            "SuppliedWait-NoSpan",
            10,
            "PT0S",
            "Success",
            "Success",
        ),
    ];

    for (case, name, window, pause, expected, expected_step) in rows {
        runbook(&router, name, &waiting_runbook(window)).await;
        let id = started(
            &router,
            case,
            &json!({"DocumentName": name, "Parameters": {"Pause": [pause]}}),
        )
        .await;

        let execution = settled_on_the_clock(&router, case, &id).await;
        assert_eq!(
            text(&execution, "AutomationExecutionStatus"),
            expected,
            "case {case:?}: expected the execution to end {expected}, got {execution}"
        );
        // The wait it ran with can only be the one the start supplied: the runbook defaults
        // this parameter to nothing.
        assert_eq!(
            execution["Parameters"]["Pause"][0]
                .as_str()
                .unwrap_or("<unset>"),
            pause,
            "case {case:?}: expected the execution to report the supplied wait, got {execution}"
        );
        let held = step(&execution, STEP);
        assert_eq!(
            text(&held, "StepStatus"),
            expected_step,
            "case {case:?}: expected the step to end {expected_step}, got {held}"
        );
        // The step REPORT is its own read of that same step, so it says the same thing.
        assert_eq!(
            step_report(&router, case, &id).await,
            vec![(STEP.to_string(), expected_step.to_string())],
            "case {case:?}: expected the step report to say the step ended {expected_step}"
        );
        assert_eq!(
            listed_status(&router, case, &id).await,
            vec![expected.to_string()],
            "case {case:?}: expected the listing of this execution to agree with the read, \
             which said {expected}"
        );
    }
}

/// RULE: a rate-controlled start runs one child execution per resolved target value, each child
/// carrying the parent's id and the value its own target bound and walking the runbook itself,
/// and the parent ends `Success` while every child of it succeeded.
#[tokio::test]
async fn a_rate_controlled_start_over_one_value_settles_that_child_and_the_parent() {
    let router = router();
    runbook(&router, "SuppliedWait-FanOut", &waiting_runbook(10)).await;

    let case = "one target, whose wait finishes inside the step's window";
    let pause = "PT1S";
    let parent_id = started(
        &router,
        case,
        &json!({
            "DocumentName": "SuppliedWait-FanOut",
            "TargetParameterName": "Pause",
            "MaxConcurrency": "1",
            "MaxErrors": "0",
            "Targets": [{"Key": "ParameterValues", "Values": [pause]}],
        }),
    )
    .await;

    let parent = settled_on_the_clock(&router, case, &parent_id).await;
    assert_eq!(
        text(&parent, "AutomationExecutionStatus"),
        "Success",
        "case {case:?}: expected the parent of a child that succeeded to end Success, got \
         {parent}"
    );

    // Exactly one child, found the way a client finds them, bound to the one value the target
    // resolved and reporting the parent it belongs to.
    let children = listed_executions(&router, case, "ParentExecutionId", &parent_id).await;
    assert_eq!(
        children.len(),
        1,
        "case {case:?}: expected exactly one child for one resolved value, got {children:?}"
    );
    let child_id = text(&children[0], "AutomationExecutionId");
    assert_eq!(
        text(&children[0], "ParentAutomationExecutionId"),
        parent_id,
        "case {case:?}: expected the child row to carry the parent's id, got {:?}",
        children[0]
    );
    let child = settled_on_the_clock(&router, case, &child_id).await;
    assert_eq!(
        (
            text(&child, "AutomationExecutionStatus"),
            child["Parameters"]["Pause"][0]
                .as_str()
                .unwrap_or("<unset>")
                .to_string(),
        ),
        ("Success".to_string(), pause.to_string()),
        "case {case:?}: expected the child bound to {pause} to succeed, got {child}"
    );
    // The child walks the runbook itself, so its own step report says where its step ended.
    assert_eq!(
        step_report(&router, case, &child_id).await,
        vec![(STEP.to_string(), "Success".to_string())],
        "case {case:?}: expected the child's step report to agree with the child"
    );
    // And the listing of the parent agrees with the read of it.
    assert_eq!(
        listed_status(&router, case, &parent_id).await,
        vec!["Success".to_string()],
        "case {case:?}: expected the listing of the parent to agree with the read"
    );
}
