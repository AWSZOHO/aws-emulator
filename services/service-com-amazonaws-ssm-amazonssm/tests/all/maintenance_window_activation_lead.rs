// SPDX-License-Identifier: CC0-1.0

//! What a maintenance window's own ACTIVATION decides about the runs it opens, and what every
//! level of a run reports once the work it started is over.
//!
//! RULE: a window runs at an occurrence of its `Schedule` that the clock has REACHED and that
//! stands inside its activation interval — "`StartDate` allows you to delay activation of the
//! maintenance window until the specified future date"
//! (`CreateMaintenanceWindowRequest$StartDate`) is a wait the client asked for, so a window whose
//! activation is still ahead has run nothing at all, however much is registered with it, and the
//! occurrence it will run at NEXT — "the next time the maintenance window will actually run,
//! taking into account any specified times for the maintenance window to become active or
//! inactive" (`MaintenanceWindowIdentity$NextExecutionTime`) — stands at or after that activation.
//! A window whose activation interval has already CLOSED, or that is disabled, will run at no
//! occurrence at all. Once an occurrence inside the interval HAS come round, the run it opens, the
//! task execution it dispatched, that task's invocation and the Automation execution the
//! invocation started all settle with a terminal status and the instant they finished at.
//!
//! The rows differ along how far the activation stands from the clock (a minute, an hour, a year
//! ahead; an hour behind), the FORM of the schedule the window carries, and the span the runbook
//! its task runs waits out.
//!
//! Nothing here sleeps for a transition and nothing asserts on elapsed time: every read that
//! waits looks AGAIN until the condition holds or a generous deadline passes, and a row that
//! expects NO run looks a fixed number of times instead of waiting out a span. The ONE thing
//! reached through the engine is a window's `CreatedDate`, moved BACK so an occurrence of its own
//! schedule has already passed. The runbooks are created over this service's `CreateDocument` and
//! the service role the tasks run as over IAM's `CreateRole`, through the harness in
//! `all/ec2_instance_managed_nodes.rs`.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_ssm_amazonssm::state::maintenance_window_runs::RUN_STEP;

use crate::ec2_instance_managed_nodes::{Emulator, REGION};
use crate::maintenance_window_waits_for_the_work_it_started::{
    automation_task, given_runbook, is_terminal, ssm, status_of, window_service_role, DEADLINE,
    POLL_PAUSE,
};

/// How many times a row that expects NO run looks again: a run opened by the READING rather than
/// by the clock shows up as a later look answering differently.
const LOOKS: usize = 4;

/// A day, as a span.
const ONE_DAY: Duration = Duration::from_secs(24 * 3_600);

/// An ISO-8601 Extended instant `ahead` from now, the form a window states its activation
/// interval in (`CreateMaintenanceWindowRequest$StartDate`).
fn instant_ahead(ahead: Duration) -> String {
    let at = ::chrono::Utc::now()
        + ::chrono::Duration::from_std(ahead).expect("the span is a chrono duration");
    at.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// An ISO-8601 Extended instant `behind` before now, written the same way.
fn instant_behind(behind: Duration) -> String {
    let at = ::chrono::Utc::now()
        - ::chrono::Duration::from_std(behind).expect("the span is a chrono duration");
    at.format("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// A one-time `at(...)` body naming the instant `ahead` from now, in the local-date-and-time
/// form that expression states its instant in (`at(yyyy-mm-ddThh:mm:ss)`, read in the window's
/// own zone, which is UTC when the window states none).
fn at_ahead(ahead: Duration) -> String {
    let at = ::chrono::Utc::now()
        + ::chrono::Duration::from_std(ahead).expect("the span is a chrono duration");
    format!("at({})", at.format("%Y-%m-%dT%H:%M:%S"))
}

/// The instant `stated` names, as the one reading this suite compares two ISO-8601 Extended
/// instants through: the forms a window states an instant in — the whole instant, and the
/// minute-precision form a reported execution time carries
/// (`MaintenanceWindowIdentity$NextExecutionTime`).
fn instant_of_text(stated: &str) -> Option<::chrono::DateTime<::chrono::Utc>> {
    if let Ok(at) = ::chrono::DateTime::parse_from_rfc3339(stated) {
        return Some(at.with_timezone(&::chrono::Utc));
    }
    ["%Y-%m-%dT%H:%M:%SZ", "%Y-%m-%dT%H:%MZ"]
        .into_iter()
        .find_map(|layout| ::chrono::NaiveDateTime::parse_from_str(stated, layout).ok())
        .map(|naive| naive.and_utc())
}

/// Create a window carrying `members` beside its name, DISABLE it when `disabled` — before it
/// has anything to run, so no run of it can have been opened by then — register one `AUTOMATION`
/// task naming `runbook` with it, and answer the `WindowId`.
async fn window_running(
    emulator: &Emulator,
    case: &str,
    name: &str,
    members: Value,
    runbook: &str,
    role: &str,
    disabled: bool,
) -> String {
    let mut body = json!({
        "Name": name,
        "Duration": 2,
        "Cutoff": 1,
        "AllowUnassociatedTargets": true,
    });
    for (member, value) in members.as_object().cloned().unwrap_or_default() {
        body[member] = value;
    }
    let created = ssm(emulator, case, "CreateMaintenanceWindow", &body).await;
    let window_id = created["WindowId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create reports a WindowId, got {created}"))
        .to_string();
    if disabled {
        ssm(
            emulator,
            case,
            "UpdateMaintenanceWindow",
            &json!({ "WindowId": window_id, "Enabled": false }),
        )
        .await;
    }
    let mut register = automation_task(runbook, 1, role);
    register["WindowId"] = json!(window_id);
    ssm(
        emulator,
        case,
        "RegisterTaskWithMaintenanceWindow",
        &register,
    )
    .await;
    window_id
}

/// The runs `window_id` holds, as the listing reports them.
async fn runs(emulator: &Emulator, case: &str, window_id: &str) -> Vec<Value> {
    let listed = ssm(
        emulator,
        case,
        "DescribeMaintenanceWindowExecutions",
        &json!({ "WindowId": window_id }),
    )
    .await;
    listed["WindowExecutions"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// Look at `window_id`'s runs again until one of them has settled, or until [`DEADLINE`] passes.
async fn settled_runs(emulator: &Emulator, case: &str, window_id: &str) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = runs(emulator, case, window_id).await;
        if listed.iter().any(|run| is_terminal(&status_of(run))) {
            return listed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the window's one run to settle with nothing but the clock \
             running, got {listed:?}"
        );
        ::tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// The instant `member` of `reported` states, or `None` when it reports none: every instant of
/// this surface is a modelled timestamp, serialised as epoch seconds.
fn instant_of(reported: &Value, member: &str) -> Option<f64> {
    reported[member].as_f64()
}

/// Assert `reported` — a run, a task execution or an invocation of one — reports `expected` and
/// the instant it finished at, which cannot stand before the instant it started at.
fn settled_with_an_end(reported: &Value, case: &str, level: &str, expected: &str) {
    assert_eq!(
        status_of(reported),
        expected,
        "case {case:?}: the {level} reports what the work it wrapped came to, got {reported}"
    );
    let started = instant_of(reported, "StartTime");
    let ended = instant_of(reported, "EndTime");
    assert!(
        matches!((started, ended), (Some(started), Some(ended)) if ended >= started),
        "case {case:?}: the {level} has finished, so it reports when, at or after it started, \
         got {reported}"
    );
}

/// Move `window_id`'s `CreatedDate` back by `aged`, so an occurrence its stored schedule names has
/// already passed.
///
/// The schedule is read against the clock and a rate series is anchored at the window's creation,
/// so this is the controllable clock these rows drive the scheduler with — rather than waiting for
/// an hour, or a day, to come round.
fn age_window(emulator: &Emulator, case: &str, window_id: &str, aged: Duration) {
    let state = emulator.ssm_state();
    let mut store = state.lock();
    let window = store
        .maintenance_window_mut(REGION, window_id)
        .unwrap_or_else(|| panic!("case {case:?}: the created window must be held"));
    window.created_date = window
        .created_date
        .checked_sub(aged)
        .unwrap_or(window.created_date);
}

/// RULE: a window whose ACTIVATION is still ahead has run nothing — the wait the `StartDate` states
/// is sat out, so however often the window is read it holds no execution — while the occurrence it
/// will run at next stands at or after that activation.
#[tokio::test]
async fn a_window_whose_activation_is_still_ahead_runs_nothing() {
    let emulator = Emulator::new();
    let case_role = "the activation-lead rows";
    let role = window_service_role(&emulator, case_role, "window-activation-lead-role").await;

    // (case, how far ahead the activation stands, the schedule the window carries)
    let rows: [(&str, Duration, String); 3] = [
        (
            "an activation a minute ahead, with a one-time instant after it",
            Duration::from_secs(60),
            at_ahead(Duration::from_secs(120)),
        ),
        (
            "an activation an hour ahead, on a daily cron",
            Duration::from_secs(3_600),
            "cron(0 3 ? * * *)".to_string(),
        ),
        (
            "an activation a year ahead, on a rate of one day",
            365 * ONE_DAY,
            "rate(1 day)".to_string(),
        ),
    ];

    for (ordinal, (case, ahead, schedule)) in rows.into_iter().enumerate() {
        let runbook = format!("activation-lead-runbook-{ordinal}");
        given_runbook(&emulator, case, &runbook, "PT0S").await;
        let active_from = instant_ahead(ahead);
        let window = window_running(
            &emulator,
            case,
            &format!("activation-lead-window-{ordinal}"),
            json!({ "Schedule": schedule, "StartDate": active_from }),
            &runbook,
            &role,
            false,
        )
        .await;

        // However often the window is read it holds no run: one opened by the READING rather than
        // by the clock shows up as a later look answering differently.
        for look in 0..LOOKS {
            let listed = runs(&emulator, case, &window).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: look {look} expected no run before the window is even active, got \
                 {listed:?}"
            );
            ::tokio::time::sleep(POLL_PAUSE).await;
        }

        // The window runs at no occurrence standing before its activation, so the one it will run
        // at next stands at or after it.
        let read = ssm(
            &emulator,
            case,
            "GetMaintenanceWindow",
            &json!({ "WindowId": window }),
        )
        .await;
        let next = read["NextExecutionTime"].as_str().unwrap_or_else(|| {
            panic!("case {case:?}: a window that will run reports its next execution, got {read}")
        });
        assert!(
            matches!(
                (instant_of_text(next), instant_of_text(&active_from)),
                (Some(next), Some(active_from)) if next >= active_from
            ),
            "case {case:?}: the window runs at no occurrence before {active_from}, so the one \
             it runs at next stands at or after it, got {read}"
        );
    }
}

/// RULE: once an occurrence inside the window's activation interval HAS come round, the run it
/// opened is a real run — every level of it, and the Automation execution it started, settles with
/// a terminal status and an EndTime.
#[tokio::test]
async fn a_window_past_an_occurrence_inside_its_interval_settles_every_level() {
    let emulator = Emulator::new();
    let case_role = "the settled-run rows";
    let role = window_service_role(&emulator, case_role, "window-activation-settled-role").await;

    // (case, how far behind the activation stands, the schedule, how far the creation is moved
    // back, the span its runbook waits out) — the span is also what the step's resolved inputs must
    // state, and each row is moved back just past ONE occurrence of its own series.
    let rows: [(&str, Duration, &str, Duration, &str); 2] = [
        (
            "an activation an hour behind, on a rate of one hour",
            Duration::from_secs(3_600),
            "rate(1 hour)",
            Duration::from_secs(3_600) + 6 * RUN_STEP,
            "PT0S",
        ),
        (
            "an activation a day behind, on a rate of one day",
            ONE_DAY,
            "rate(1 day)",
            ONE_DAY + 6 * RUN_STEP,
            "PT1S",
        ),
    ];

    for (ordinal, (case, behind, schedule, aged, span)) in rows.into_iter().enumerate() {
        let runbook = format!("activation-settled-runbook-{ordinal}");
        given_runbook(&emulator, case, &runbook, span).await;
        let active_from = instant_behind(behind);
        let window = window_running(
            &emulator,
            case,
            &format!("activation-settled-window-{ordinal}"),
            json!({ "Schedule": schedule, "StartDate": active_from }),
            &runbook,
            &role,
            false,
        )
        .await;
        age_window(&emulator, case, &window, aged);

        let listed = settled_runs(&emulator, case, &window).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: the one occurrence that has come round opens one run, got {listed:?}"
        );
        let run = listed[0].clone();
        assert_eq!(
            run["WindowId"].as_str(),
            Some(window.as_str()),
            "case {case:?}: a run names the window it is a run of, got {run}"
        );
        settled_with_an_end(&run, case, "run", "SUCCESS");
        let run_id = run["WindowExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a run reports its id, got {run}"))
            .to_string();

        // The window still runs at no occurrence standing before its activation, so the one it
        // will run at next — where its schedule names one at all — stands at or after it.
        let read = ssm(
            &emulator,
            case,
            "GetMaintenanceWindow",
            &json!({ "WindowId": window }),
        )
        .await;
        if let Some(next) = read["NextExecutionTime"].as_str() {
            assert!(
                matches!(
                    (instant_of_text(next), instant_of_text(&active_from)),
                    (Some(next), Some(active_from)) if next >= active_from
                ),
                "case {case:?}: the window runs at no occurrence before {active_from}, so the one \
                 it runs at next stands at or after it, got {read}"
            );
        }

        // The single-execution read reports the same settled run.
        let single = ssm(
            &emulator,
            case,
            "GetMaintenanceWindowExecution",
            &json!({ "WindowExecutionId": run_id }),
        )
        .await;
        settled_with_an_end(&single, case, "single-execution read", "SUCCESS");

        // The task execution the run dispatched, read both as the listing reports it and on its
        // own.
        let listed_tasks = ssm(
            &emulator,
            case,
            "DescribeMaintenanceWindowExecutionTasks",
            &json!({ "WindowExecutionId": run_id }),
        )
        .await;
        let identities = listed_tasks["WindowExecutionTaskIdentities"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            identities.len(),
            1,
            "case {case:?}: the run dispatched the one task registered with the window, got \
             {identities:?}"
        );
        settled_with_an_end(&identities[0], case, "listed task execution", "SUCCESS");
        let task_id = identities[0]["TaskExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: a task execution reports its id, got {}",
                    identities[0]
                )
            })
            .to_string();
        let task = ssm(
            &emulator,
            case,
            "GetMaintenanceWindowExecutionTask",
            &json!({ "WindowExecutionId": run_id, "TaskId": task_id }),
        )
        .await;
        settled_with_an_end(&task, case, "task execution", "SUCCESS");

        // The invocation that task execution holds, in both readings of it, naming the action
        // that handled it.
        let listed_invocations = ssm(
            &emulator,
            case,
            "DescribeMaintenanceWindowExecutionTaskInvocations",
            &json!({ "WindowExecutionId": run_id, "TaskId": task_id }),
        )
        .await;
        let held = listed_invocations["WindowExecutionTaskInvocationIdentities"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            held.len(),
            1,
            "case {case:?}: the task was dispatched once, so it reports one invocation, got \
             {held:?}"
        );
        settled_with_an_end(&held[0], case, "listed invocation", "SUCCESS");
        let invocation_id = held[0]["InvocationId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: an invocation reports its id, got {}",
                    held[0]
                )
            })
            .to_string();
        let invocation = ssm(
            &emulator,
            case,
            "GetMaintenanceWindowExecutionTaskInvocation",
            &json!({
                "WindowExecutionId": run_id,
                "TaskId": task_id,
                "InvocationId": invocation_id,
            }),
        )
        .await;
        settled_with_an_end(&invocation, case, "invocation", "SUCCESS");
        let execution_id = invocation["ExecutionId"]
            .as_str()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the invocation reports the action that handled it, got \
                     {invocation}"
                )
            })
            .to_string();

        // And the Automation execution that dispatch started really ran the runbook: a terminal
        // status, the instant it ended, and the one step it declares with the inputs that step
        // was resolved with.
        let read = ssm(
            &emulator,
            case,
            "GetAutomationExecution",
            &json!({ "AutomationExecutionId": execution_id }),
        )
        .await;
        let execution = read["AutomationExecution"].clone();
        assert_eq!(
            (
                execution["AutomationExecutionStatus"].as_str(),
                execution["DocumentName"].as_str(),
            ),
            (Some("Success"), Some(runbook.as_str())),
            "case {case:?}: the run settled, so the execution {execution_id} it started has \
             finished its own runbook, got {execution}"
        );
        assert!(
            instant_of(&execution, "ExecutionEndTime").is_some(),
            "case {case:?}: the execution {execution_id} has finished, so it reports when, got \
             {execution}"
        );
        let steps = execution["StepExecutions"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            steps.len(),
            1,
            "case {case:?}: the runbook declares one step, so the execution reports one, got \
             {steps:?}"
        );
        let step = steps[0].clone();
        assert_eq!(
            step["StepStatus"].as_str(),
            Some("Success"),
            "case {case:?}: the step the execution ran reports what it came to, got {step}"
        );
        assert!(
            instant_of(&step, "ExecutionStartTime").is_some()
                && instant_of(&step, "ExecutionEndTime").is_some(),
            "case {case:?}: the step ran, so it reports when it started and when it ended, got \
             {step}"
        );
        assert_eq!(
            step["Inputs"],
            json!({ "Duration": serde_json::to_string(span).expect("a span is a JSON string") }),
            "case {case:?}: the step reports the inputs it was resolved with, got {step}"
        );
        assert_eq!(
            step["Outputs"],
            json!({}),
            "case {case:?}: a step declaring no output produces none, got {step}"
        );
    }
}

/// RULE: what the activation interval still withholds — a window whose interval has already
/// CLOSED will run at no occurrence at all, and neither will a disabled one, however the
/// interval it states stands.
#[tokio::test]
async fn an_activation_interval_that_has_closed_opens_no_run() {
    let emulator = Emulator::new();
    let case_role = "the activation-bound rows";
    let role = window_service_role(&emulator, case_role, "window-activation-bound-role").await;

    // (case, the window's members beside its name, whether it is disabled before it has anything
    // to run)
    let rows: [(&str, Value, bool); 3] = [
        (
            "a window whose inactivation has already passed",
            json!({
                "Schedule": "cron(0 3 ? * * *)",
                "EndDate": instant_behind(Duration::from_secs(3_600)),
            }),
            false,
        ),
        (
            "a window whose activation interval ends before the instant its schedule names",
            json!({
                "Schedule": at_ahead(Duration::from_secs(2 * 3_600)),
                "StartDate": instant_ahead(Duration::from_secs(60)),
                "EndDate": instant_ahead(Duration::from_secs(3_600)),
            }),
            false,
        ),
        (
            "a disabled window whose activation is still ahead",
            json!({
                "Schedule": "cron(0 3 ? * * *)",
                "StartDate": instant_ahead(Duration::from_secs(60)),
            }),
            true,
        ),
    ];

    for (ordinal, (case, members, disabled)) in rows.into_iter().enumerate() {
        let runbook = format!("activation-bound-runbook-{ordinal}");
        given_runbook(&emulator, case, &runbook, "PT0S").await;
        let window = window_running(
            &emulator,
            case,
            &format!("activation-bound-window-{ordinal}"),
            members,
            &runbook,
            &role,
            disabled,
        )
        .await;

        // However often the window is read, it opens no run: one opened by the READING rather
        // than by the clock shows up as a later look answering differently.
        for look in 0..LOOKS {
            let listed = runs(&emulator, case, &window).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: look {look} expected no run at all, got {listed:?}"
            );
            ::tokio::time::sleep(POLL_PAUSE).await;
        }
    }
}
