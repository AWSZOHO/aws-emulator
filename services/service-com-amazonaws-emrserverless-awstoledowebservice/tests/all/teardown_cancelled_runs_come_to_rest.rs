// SPDX-License-Identifier: CC0-1.0

//! WHAT BECOMES OF THE RUNS the documented teardown cancelled, once the stop it admitted has
//! carried the application away.
//!
//! RULE: an accepted `CancelJobRun` does two things at once, and the second one is not dropped
//! because of the first — it clears the run from `StopApplication`'s documented precondition
//! ("All scheduled and running jobs must be completed or cancelled before stopping an
//! application") from the instant it is accepted, AND it leaves the run owing the terminal
//! `CANCELLED` the `JobRunState` enum lists behind the in-flight `CANCELLING`, which the clock
//! then delivers whatever the application did meanwhile. So the teardown a client performs —
//! cancel every run, stop the application, poll it to `STOPPED`, delete it — resolves, and
//! every run it cancelled comes to REST in `CANCELLED`, as `GetJobRun` and `ListJobRuns` both
//! report; a run the caller did NOT cancel keeps the terminal state its own work came to.
//!
//! This is the half the stop does not wait for: the suites beside this one pin which fact
//! admits the stop (`stop_application_after_cancel.rs`) and that the whole concurrent flow
//! reaches a verdict (`concurrent_submission_teardown.rs`), while nothing pins that the
//! bookkeeping the stop was admitted ON is really delivered afterwards rather than stranded by
//! the application leaving `STARTED`.
//!
//! The rows differ along what the rule generalises over: how many runs the teardown cancels
//! (one, a few, the handful a concurrent client submits), and whether every run of the
//! application was cancelled or one of them was left to come to rest on its own first — so a
//! run that finished by itself is seen to keep what it finished as.
//!
//! Every call goes through the real router (restJson1, SigV4 signing name `emr-serverless`),
//! and every wait is on a CONDITION, polled for until it holds or a generous deadline passes:
//! nothing here waits a span out and nothing asserts on elapsed time.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use super::application_lifecycle::{
    cancel_job_run, create_application, delete_application, emulator, get_application, get_job_run,
    list_job_runs, minimal_create, minimal_job_run, settled_job_run, start_application,
    start_job_run, stop_application,
};

/// How long a case polls for a state before it gives up. Generous: every state polled for here
/// is owed within one clock-owed span, so this budget is only ever spent on a host that has
/// stopped making progress.
const BUDGET: Duration = Duration::from_secs(60);

/// How often a case looks again while it polls.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The states a job run never leaves. Source: the `JobRunState` enum
/// (`smithy_query(query="shape",shape="JobRunState")`), whose terminal values these are —
/// written out here rather than read from `crate::state`, so a wrong set in `src/` cannot make
/// this suite pass.
const TERMINAL_JOB_RUN_STATES: &[&str] = &["SUCCESS", "FAILED", "CANCELLED"];

/// One row: how many runs the application holds, and how many of them the teardown cancels.
struct Row {
    case: &'static str,
    runs: usize,
    /// Whether one run is left to come to rest on its own before the teardown runs, so the row
    /// tears an application down whose runs are not all cancelled ones.
    one_run_finishes_on_its_own: bool,
}

/// The rows, spanning how many runs the teardown cancels and whether every run of the
/// application is one it cancelled.
const ROWS: &[Row] = &[
    Row {
        case: "one cancelled run",
        runs: 1,
        one_run_finishes_on_its_own: false,
    },
    Row {
        case: "three cancelled runs",
        runs: 3,
        one_run_finishes_on_its_own: false,
    },
    Row {
        case: "six cancelled runs, the handful a concurrent client submits",
        runs: 6,
        one_run_finishes_on_its_own: false,
    },
    Row {
        case: "two cancelled runs beside one that came to rest on its own",
        runs: 3,
        one_run_finishes_on_its_own: true,
    },
];

/// Poll `GetApplication` until the application reports `want`.
async fn poll_application_state(
    router: &MultiServiceRouter,
    case: &str,
    application_id: &str,
    want: &str,
) {
    let deadline = Instant::now() + BUDGET;
    loop {
        let answer = get_application(router, application_id).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: GetApplication expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        let state = answer
            .at("/application/state")
            .as_str()
            .unwrap_or_default()
            .to_string();
        if state == want {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the application must reach {want:?}, last saw {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Poll `GetJobRun` until the run reports `want`, and answer that read.
async fn poll_job_run_state(
    router: &MultiServiceRouter,
    case: &str,
    application_id: &str,
    job_run_id: &str,
    want: &str,
) -> serde_json::Value {
    let deadline = Instant::now() + BUDGET;
    loop {
        let answer = get_job_run(router, application_id, job_run_id).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: GetJobRun expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        let state = answer
            .at("/jobRun/state")
            .as_str()
            .unwrap_or_default()
            .to_string();
        if state == want {
            return answer.body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the run {job_run_id} must come to rest in {want:?}, last saw \
             {state:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The state `ListJobRuns` reports for every run of an application, following the cursor it
/// issues.
async fn listed_run_states(
    router: &MultiServiceRouter,
    case: &str,
    application_id: &str,
    query: &str,
) -> Vec<(String, String)> {
    let mut reported: Vec<(String, String)> = Vec::new();
    let mut page_query = query.to_string();
    loop {
        let answer = list_job_runs(router, application_id, &page_query).await;
        assert_eq!(
            answer.status, 200,
            "case {case:?}: ListJobRuns expected 200, got {} with {:?}",
            answer.status, answer.body
        );
        for summary in answer.at("/jobRuns").as_array().cloned().unwrap_or_default() {
            reported.push((
                summary["id"].as_str().unwrap_or_default().to_string(),
                summary["state"].as_str().unwrap_or_default().to_string(),
            ));
        }
        match answer.at("/nextToken").as_str() {
            Some(token) if !token.is_empty() => {
                let separator = if query.is_empty() { '?' } else { '&' };
                page_query = format!("{query}{separator}nextToken={token}");
            }
            _ => {
                reported.sort();
                return reported;
            }
        }
    }
}

/// An application brought up to `STARTED`, polling for each state rather than waiting a span
/// out.
async fn started_application(router: &MultiServiceRouter, case: &str, token: &str) -> String {
    let created = create_application(router, minimal_create(token)).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateApplication expected 200, got {} with {:?}",
        created.status, created.body
    );
    let application_id = created
        .at("/applicationId")
        .as_str()
        .unwrap_or_default()
        .to_string();
    poll_application_state(router, case, &application_id, "CREATED").await;
    let started = start_application(router, &application_id).await;
    assert_eq!(
        started.status, 200,
        "case {case:?}: StartApplication expected 200, got {} with {:?}",
        started.status, started.body
    );
    poll_application_state(router, case, &application_id, "STARTED").await;
    application_id
}

/// Submit ONE job run under its own client token and answer the id it was given.
async fn submit_run(
    router: &MultiServiceRouter,
    case: &str,
    application_id: &str,
    index: usize,
    already: &[String],
) -> String {
    let submitted = start_job_run(
        router,
        application_id,
        minimal_job_run(&format!("run-{index}")),
    )
    .await;
    assert_eq!(
        submitted.status, 200,
        "case {case:?}: StartJobRun {index} expected 200, got {} with {:?}",
        submitted.status, submitted.body
    );
    let id = submitted
        .at("/jobRunId")
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        !already.contains(&id),
        "case {case:?}: StartJobRun {index} must mint a distinct job run id, got {id:?} again \
         among {already:?}"
    );
    id
}

/// The whole table: the teardown resolves, every run it cancelled comes to rest `CANCELLED`,
/// and a run it did not cancel keeps what its own work came to.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_teardown_leaves_every_cancelled_run_at_rest_cancelled() {
    for row in ROWS {
        let case = row.case;
        let router = emulator();
        let application_id = started_application(&router, case, "tok-teardown-rest").await;

        let mut job_run_ids: Vec<String> = Vec::with_capacity(row.runs);
        // The row's uncancelled run, if it has one, is submitted FIRST and waited for: what the
        // teardown must not touch is the state its own work came to rest in, so the runs the
        // teardown cancels are submitted afterwards and are still in flight when it reaches
        // them.
        let finished_by_itself: Option<(String, String)> = if row.one_run_finishes_on_its_own {
            let job_run_id = submit_run(&router, case, &application_id, 0, &job_run_ids).await;
            job_run_ids.push(job_run_id.clone());
            let at_rest = settled_job_run(&router, &application_id, &job_run_id).await;
            let state = at_rest
                .at("/jobRun/state")
                .as_str()
                .unwrap_or_default()
                .to_string();
            assert!(
                TERMINAL_JOB_RUN_STATES.contains(&state.as_str()),
                "case {case:?}: the run left to itself must come to rest in a terminal state, \
                 got {state:?}"
            );
            Some((job_run_id, state))
        } else {
            None
        };

        // The runs the teardown cancels, each under its own client token.
        let mut cancelled_ids: Vec<String> = Vec::new();
        for index in job_run_ids.len()..row.runs {
            let id = submit_run(&router, case, &application_id, index, &job_run_ids).await;
            job_run_ids.push(id.clone());
            cancelled_ids.push(id);
        }

        // The teardown: cancel every remaining run, then stop the application straight away —
        // while those runs are still owed their terminal state.
        for (index, job_run_id) in cancelled_ids.iter().enumerate() {
            let cancelled = cancel_job_run(&router, &application_id, job_run_id, "").await;
            assert_eq!(
                cancelled.status, 200,
                "case {case:?}: CancelJobRun {index} expected 200, got {} with {:?}",
                cancelled.status, cancelled.body
            );
            assert_eq!(
                cancelled.at("/jobRunId"),
                json!(job_run_id),
                "case {case:?}: CancelJobRun {index} must answer the run it cancelled, got {:?}",
                cancelled.at("/jobRunId")
            );
        }
        let stopped = stop_application(&router, &application_id).await;
        assert_eq!(
            stopped.status, 200,
            "case {case:?}: StopApplication must be admitted once every cancel was accepted, \
             got {} with {:?}",
            stopped.status, stopped.body
        );
        poll_application_state(&router, case, &application_id, "STOPPED").await;

        // What the stop did NOT wait for is delivered all the same: every cancelled run comes
        // to rest in the terminal `CANCELLED`, dated and closed like any other finished run.
        for job_run_id in &cancelled_ids {
            let at_rest =
                poll_job_run_state(&router, case, &application_id, job_run_id, "CANCELLED").await;
            let ended_at = at_rest
                .pointer("/jobRun/endedAt")
                .cloned()
                .unwrap_or(serde_json::Value::Null);
            assert!(
                ended_at.is_number(),
                "case {case:?}: the cancelled run {job_run_id} must report when it ended, got \
                 {ended_at:?}"
            );
            let details = at_rest
                .pointer("/jobRun/stateDetails")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string();
            assert!(
                !details.is_empty(),
                "case {case:?}: the cancelled run {job_run_id} must say how it came to rest, \
                 got {details:?}"
            );
        }

        // ... and a run the teardown did not cancel keeps the state its own work came to.
        if let Some((job_run_id, state)) = &finished_by_itself {
            let after = get_job_run(&router, &application_id, job_run_id).await;
            assert_eq!(
                after.at("/jobRun/state"),
                json!(state),
                "case {case:?}: the uncancelled run must keep the state it came to rest in \
                 ({state:?}), got {:?}",
                after.at("/jobRun/state")
            );
        }

        // Both reads agree: the listing reports every run of the application with the state it
        // came to rest in, and the `states` filter reports exactly the cancelled ones.
        let mut expected: Vec<(String, String)> = cancelled_ids
            .iter()
            .map(|id| (id.clone(), "CANCELLED".to_string()))
            .collect();
        if let Some((job_run_id, state)) = &finished_by_itself {
            expected.push((job_run_id.clone(), state.clone()));
        }
        expected.sort();
        let listed = listed_run_states(&router, case, &application_id, "").await;
        assert_eq!(
            listed, expected,
            "case {case:?}: ListJobRuns must report every run with the state it rests in, \
             expected {expected:?}, got {listed:?}"
        );
        let only_cancelled =
            listed_run_states(&router, case, &application_id, "?states=CANCELLED").await;
        let want: Vec<(String, String)> = expected
            .iter()
            .filter(|(_, state)| state == "CANCELLED")
            .cloned()
            .collect();
        assert_eq!(
            only_cancelled, want,
            "case {case:?}: ListJobRuns(states=CANCELLED) must report exactly the cancelled \
             runs, expected {want:?}, got {only_cancelled:?}"
        );

        // The application the teardown stopped is then deletable, and the runs it cancelled
        // read back exactly as they rest — a later reader sees what the earlier one saw.
        let deleted = delete_application(&router, &application_id).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: DeleteApplication expected 200, got {} with {:?}",
            deleted.status, deleted.body
        );
        let after = get_application(&router, &application_id).await;
        assert_eq!(
            after.at("/application/state"),
            json!("TERMINATED"),
            "case {case:?}: the deleted application must report the terminal state, got {:?}",
            after.at("/application/state")
        );
        let still: BTreeSet<(String, String)> =
            listed_run_states(&router, case, &application_id, "")
                .await
                .into_iter()
                .collect();
        assert_eq!(
            still,
            expected.iter().cloned().collect::<BTreeSet<_>>(),
            "case {case:?}: the runs must read back as they rest after the delete, expected \
             {expected:?}, got {still:?}"
        );
    }
}
