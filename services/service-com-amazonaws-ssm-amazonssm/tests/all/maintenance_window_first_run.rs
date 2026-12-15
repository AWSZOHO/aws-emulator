// SPDX-License-Identifier: CC0-1.0

//! A scheduled maintenance window produces its FIRST run however far ahead the occurrence that
//! run belongs to stands.
//!
//! RULE under test: a window that is runnable — enabled, inside its activation interval, on a
//! `Schedule` naming an occurrence and carrying at least one registered task — opens the run its
//! first occurrence owes from the instant it became runnable
//! (`crate::state::maintenance_window_runs::runnable_at`), whatever instant that occurrence
//! stands at, and the clock then carries that run to a terminal status. So a client that creates
//! a window on a daily (or weekly, or monthly) schedule, registers a task and waits for the
//! window's first occurrence reads a window execution rather than an empty list for ever:
//! "Lists the executions of a maintenance window"
//! (`smithy_query(query="doc",shape="DescribeMaintenanceWindowExecutions")`) reports it for the
//! `WindowId` asked for, with the `WindowExecutionId` the service issued and a `Status` from the
//! modelled `MaintenanceWindowExecutionStatus` enum.
//!
//! The rows span the class the rule generalises over: the FORM of the schedule (a one-time
//! `at(...)` instant, a rate in minutes and in days and in months, a cron naming every fifth
//! minute, a daily cron, a weekly cron, a body in this service's own cron dialect) and how far
//! ahead of the create its first occurrence stands (a minute, an hour, a day, a month, a year,
//! a decade).
//!
//! The harness is the one in `all/maintenance_window_first_run_lead.rs`, which pins the other
//! side of the same rule — that the bring-forward belongs to the first run alone. Nothing here
//! sleeps for a transition and nothing asserts on elapsed time: a read that waits looks AGAIN
//! until the condition holds or the shared deadline passes.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ec2_instance_managed_nodes::Emulator;
use crate::maintenance_window_first_run_lead::{
    opened_runs, runs, window_on, DEADLINE, LOOKS, NON_TERMINAL, POLL_PAUSE,
};
use crate::maintenance_window_waits_for_the_work_it_started::{
    automation_task, given_runbook, is_terminal, reported_actions, run_until, ssm, status_of,
    window_service_role,
};
use crate::parameter_store::{call, router_with_engine};

/// Every `MaintenanceWindowExecutionStatus` the modelled enum declares
/// (`smithy_query(query="shape",shape="MaintenanceWindowExecutionStatus")`), so a row can pin
/// that a reported status is one of them.
const EXECUTION_STATUSES: [&str; 8] = [
    "PENDING",
    "IN_PROGRESS",
    "SUCCESS",
    "FAILED",
    "TIMED_OUT",
    "CANCELLING",
    "CANCELLED",
    "SKIPPED_OVERLAPPING",
];

/// The length the modelled `MaintenanceWindowExecutionId` states (@length 36..36), which the id
/// a run is issued carries.
const EXECUTION_ID_LENGTH: usize = 36;

/// A day, as a span.
const ONE_DAY: Duration = Duration::from_secs(24 * 3_600);

/// A one-time `at(...)` body naming the instant `ahead` from now, in the local-date-and-time
/// form that expression states its instant in (`at(yyyy-mm-ddThh:mm:ss)`, read in the window's
/// own zone, which is UTC when it states none).
fn at_in(ahead: Duration) -> String {
    let at = ::chrono::Utc::now()
        + ::chrono::Duration::from_std(ahead).expect("the span is a chrono duration");
    format!("at({})", at.format("%Y-%m-%dT%H:%M:%S"))
}

/// Look at `window_id`'s runs again until one of them reports a terminal status, or until
/// [`DEADLINE`] passes, and answer every run the window holds then.
async fn settled_runs(router: &MultiServiceRouter, case: &str, window_id: &str) -> Vec<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = runs(router, case, window_id).await;
        if listed.iter().any(|run| {
            run["Status"]
                .as_str()
                .is_some_and(|status| !NON_TERMINAL.contains(&status))
        }) {
            return listed;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the window's run to settle with nothing but the clock \
             running, got {listed:?}"
        );
        ::tokio::time::sleep(POLL_PAUSE).await;
    }
}

/// RULE: a runnable window has opened the run its first occurrence owes by the time its client
/// reads it, HOWEVER FAR AHEAD that occurrence stands — and that occurrence opens exactly one
/// run however often the window is read.
#[tokio::test]
async fn a_window_opens_its_first_run_however_far_ahead_its_occurrence_stands() {
    // (case, the schedule, how far the window's creation is moved back)
    let rows: [(&str, String, Duration); 10] = [
        (
            "a one-time instant a minute ahead",
            at_in(Duration::from_secs(60)),
            Duration::ZERO,
        ),
        (
            "a one-time instant an hour ahead",
            at_in(Duration::from_secs(3_600)),
            Duration::ZERO,
        ),
        (
            "a one-time instant a year ahead",
            at_in(365 * ONE_DAY),
            Duration::ZERO,
        ),
        (
            // One occurrence a day, so the first of them stands up to a whole day ahead of the
            // create: the schedule the reported defect was filed about.
            "a daily cron at a fixed hour",
            "cron(0 3 ? * * *)".to_string(),
            Duration::ZERO,
        ),
        (
            "a weekly cron on one weekday",
            "cron(0 2 ? * SUN *)".to_string(),
            Duration::ZERO,
        ),
        (
            "a rate of one day",
            "rate(1 day)".to_string(),
            Duration::ZERO,
        ),
        (
            "a rate of thirty days",
            "rate(30 days)".to_string(),
            Duration::ZERO,
        ),
        (
            // The series is anchored at the creation, so a window created half a period ago has
            // its first occurrence half a period ahead.
            "a rate in minutes whose first occurrence is still ahead",
            "rate(4 minutes)".to_string(),
            Duration::from_secs(120),
        ),
        (
            // A body in this service's own cron dialect, naming the last day of one January
            // years from now.
            "a dialect cron naming an instant years ahead",
            "cron(0 0 L 1 ? 2099)".to_string(),
            Duration::ZERO,
        ),
        (
            // Occurrences at every fifth minute of the hour, so the next one stands at most five
            // minutes ahead of the clock however the row is timed.
            "a cron naming every fifth minute, whose next occurrence is still ahead",
            "cron(0/5 * * * ? *)".to_string(),
            Duration::ZERO,
        ),
    ];

    for (ordinal, (case, schedule, aged)) in rows.into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("first-run-window-{ordinal}"),
            &schedule,
            aged,
            true,
        )
        .await;

        let listed = opened_runs(&router, case, &window_id).await;
        assert_eq!(
            listed.len(),
            1,
            "case {case:?}: one occurrence opens one run, got {listed:?}"
        );
        let run = &listed[0];
        assert_eq!(
            run["WindowId"].as_str(),
            Some(window_id.as_str()),
            "case {case:?}: the run names the window it is a run of, got {run}"
        );
        let status = run["Status"].as_str().unwrap_or_default();
        assert!(
            EXECUTION_STATUSES.contains(&status),
            "case {case:?}: a run reports a modelled status, got {run}"
        );
        let first = run["WindowExecutionId"].as_str().unwrap_or_default();
        assert_eq!(
            first.len(),
            EXECUTION_ID_LENGTH,
            "case {case:?}: the run is issued an execution id of the modelled length, got {run}"
        );

        // And the run stays the one run of that occurrence: reading again neither opens another
        // nor replaces it.
        for look in 0..LOOKS {
            let again = runs(&router, case, &window_id).await;
            let ids: Vec<&str> = again
                .iter()
                .filter_map(|run| run["WindowExecutionId"].as_str())
                .collect();
            assert_eq!(
                ids,
                vec![first],
                "case {case:?}: look {look} must report the same single run, got {again:?}"
            );
        }
    }
}

/// RULE, for what that run DOES: the run a window scheduled far ahead opened is a real run of
/// the window — the clock carries it to a terminal status from the instant it opened at, like
/// any other, and it reads back by the id it was executed under.
#[tokio::test]
async fn the_first_run_of_a_window_scheduled_far_ahead_reaches_an_outcome() {
    // (case, the schedule) — each names its first occurrence a day or more ahead of the create.
    let rows: [(&str, &str); 2] = [
        ("a daily cron at a fixed hour", "cron(0 3 ? * * *)"),
        ("a rate of thirty days", "rate(30 days)"),
    ];

    for (ordinal, (case, schedule)) in rows.into_iter().enumerate() {
        let (router, engine) = router_with_engine();
        let window_id = window_on(
            &router,
            &engine,
            case,
            &format!("settling-window-{ordinal}"),
            schedule,
            Duration::ZERO,
            true,
        )
        .await;

        let settled = settled_runs(&router, case, &window_id).await;
        assert_eq!(
            settled.len(),
            1,
            "case {case:?}: the settled window still holds its one run, got {settled:?}"
        );
        let run = &settled[0];
        assert_eq!(
            run["Status"].as_str(),
            Some("SUCCESS"),
            "case {case:?}: a run nothing failed and nothing cancelled settles on SUCCESS, got \
             {run}"
        );
        // "The time the execution started" and "The time the execution finished"
        // (`MaintenanceWindowExecution$StartTime` / `$EndTime`) are both known of a run that is
        // over.
        assert!(
            run["StartTime"].is_number() && run["EndTime"].is_number(),
            "case {case:?}: a run that is over reports when it started and when it finished, got \
             {run}"
        );

        // The run is backed by state of its own: it reads back by the id it was executed under,
        // carrying the task execution its dispatch recorded.
        let execution_id = run["WindowExecutionId"].as_str().unwrap_or_default();
        let (status, read) = call(
            &router,
            "GetMaintenanceWindowExecution",
            &json!({ "WindowExecutionId": execution_id }),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the run must read back by its id, got {status} {read}"
        );
        assert_eq!(
            (
                read["WindowExecutionId"].as_str(),
                read["Status"].as_str(),
            ),
            (Some(execution_id), Some("SUCCESS")),
            "case {case:?}: the read reports the run the listing did, got {read}"
        );
        assert!(
            read["TaskIds"]
                .as_array()
                .is_some_and(|task_ids| !task_ids.is_empty()),
            "case {case:?}: the run carries the task execution it dispatched, got {read}"
        );
    }
}

/// RULE, end to end for the shape a client that schedules automation uses: a window on a daily
/// schedule carrying one `AUTOMATION` task opens its first run, really starts the runbook that
/// task names in Automation, and reports what that execution came to — so a client that creates
/// the window, registers the task and then waits for the window's first occurrence reads an
/// execution that reaches `SUCCESS` rather than an empty list.
///
/// The runbook is created over this service's own `CreateDocument` and the service role the task
/// runs as over IAM's `CreateRole`, through the harness in `all/ec2_instance_managed_nodes.rs`;
/// nothing of the window is reached through the engine, so the whole shape goes through the
/// front door.
#[tokio::test]
async fn a_daily_window_runs_the_automation_task_registered_with_it() {
    let emulator = Emulator::new();
    let case = "a daily window carrying one AUTOMATION task";
    let role = window_service_role(&emulator, case, "daily-window-automation-role").await;
    let runbook = "daily-window-runbook";
    given_runbook(&emulator, case, runbook, "PT0S").await;

    let created = ssm(
        &emulator,
        case,
        "CreateMaintenanceWindow",
        &json!({
            "Name": "daily-automation-window",
            // One occurrence a day, so the first of them stands up to a whole day ahead of this
            // create: nothing here moves the clock or the window.
            "Schedule": "cron(0 3 ? * * *)",
            "Duration": 2,
            "Cutoff": 1,
            "AllowUnassociatedTargets": true,
        }),
    )
    .await;
    let window = created["WindowId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the create reports a WindowId, got {created}"))
        .to_string();
    let mut register = automation_task(runbook, 1, &role);
    register["WindowId"] = json!(window);
    ssm(&emulator, case, "RegisterTaskWithMaintenanceWindow", &register).await;

    let settled = run_until(&emulator, case, &window, "the first run to settle", |run| {
        is_terminal(&status_of(run))
    })
    .await;
    assert_eq!(
        status_of(&settled),
        "SUCCESS",
        "case {case:?}: the run reports what the runbook its task started came to, got {settled}"
    );

    // The work really ran where that work lives: the dispatch reports the Automation execution
    // that handled it, and that execution is Automation's own record of this runbook.
    let run_id = settled["WindowExecutionId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: the run reports its id, got {settled}"));
    let actions = reported_actions(&emulator, case, run_id, runbook).await;
    assert_eq!(
        actions.len(),
        1,
        "case {case:?}: the task reports the one action that handled it, got {actions:?}"
    );
    let execution = ssm(
        &emulator,
        case,
        "GetAutomationExecution",
        &json!({ "AutomationExecutionId": actions[0] }),
    )
    .await;
    assert_eq!(
        (
            execution["AutomationExecution"]["AutomationExecutionStatus"].as_str(),
            execution["AutomationExecution"]["DocumentName"].as_str(),
        ),
        (Some("Success"), Some(runbook)),
        "case {case:?}: the run settled, so the execution it started has finished its own \
         runbook, got {execution}"
    );
}
