// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the PHASES a created job's lifecycle passes through.
//!
//! The rule under test: a created job owes the clock two moves — the
//! `CREATE_IN_PROGRESS -> CREATE_COMPLETE` move its creation converges with, and the
//! reconciliation that places it against the fleets its queue schedules onto — and the second
//! is due a full span after the FIRST one rather than after the call that started both
//! (`crate::state::job_creation_due_instants`). The status creation settles a job to is
//! therefore one a client polling the job at an ordinary cadence is answered with, instead of
//! one the job passes through between two reads: a caller that submits a job and polls
//! `GetJob` until its creation has converged is the canonical client of this API, and that
//! loop has to terminate.
//!
//! Each row drives the service the way the router does in production, through the same
//! `Emulator` harness `farm_queue_job` builds.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::farm_queue_job::{string_at, Emulator};

/// The interval an ordinary client polls a fresh job's status at: seconds, not milliseconds —
/// a waiter, a submission script or a pipeline step asks again every few seconds. The phase
/// the job's creation settles it into has to be wider than this, which is what
/// [`the_reconciliation_is_due_a_span_after_creation_converges`] pins on the state machine and
/// what the slowest row below drives over the wire.
const ORDINARY_POLL_INTERVAL: Duration = Duration::from_secs(3);

/// How long a row's poll loop looks for the next status before giving up — many times over
/// the span the two moves together take, so a loaded host does not decide the verdict.
const POLL_DEADLINE: Duration = Duration::from_secs(30);

/// `JobLifecycleStatus` values this sequence passes through, from
/// `smithy_query(query="shape", shape="JobLifecycleStatus")`.
const CREATE_IN_PROGRESS: &str = "CREATE_IN_PROGRESS";
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const UPDATE_SUCCEEDED: &str = "UPDATE_SUCCEEDED";

/// The `TaskRunStatus` a job no fleet of its queue can run settles to.
const NOT_COMPATIBLE: &str = "NOT_COMPATIBLE";

/// A minimal OpenJD-shaped template, as `CreateJob` accepts it with `templateType=JSON`.
fn template(name: &str) -> String {
    json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": name,
        "steps": [],
    })
    .to_string()
}

fn create_job_path(farm_id: &str, queue_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs")
}

fn get_job_path(farm_id: &str, queue_id: &str, job_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs/{job_id}")
}

/// Create a job from `extra` (the members beyond the template and its type) and return its id.
async fn create_job(emulator: &Emulator, farm_id: &str, queue_id: &str, extra: &Value) -> String {
    let mut body = json!({
        "template": template("phases"),
        "templateType": "JSON",
    });
    if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        for (member, value) in extra {
            body.insert(member.clone(), value.clone());
        }
    }
    let (status, created) = emulator.post(&create_job_path(farm_id, queue_id), body).await;
    assert_eq!(
        status, 200,
        "CreateJob {extra}: expected 200, got {status} with {created}"
    );
    string_at(&created, "jobId")
}

/// Poll `GetJob` every `interval` and report the lifecycle statuses it answered with, each
/// recorded once when it first appears, until the job reports [`UPDATE_SUCCEEDED`] or
/// [`POLL_DEADLINE`] passes.
///
/// The last read is reported beside them, so a row can assert on what the settled job carries
/// as well as on the sequence it passed through.
async fn observed_statuses(
    emulator: &Emulator,
    case: &str,
    farm_id: &str,
    queue_id: &str,
    job_id: &str,
    interval: Duration,
) -> (Vec<String>, Value) {
    let path = get_job_path(farm_id, queue_id, job_id);
    let deadline = Instant::now() + POLL_DEADLINE;
    let mut seen: Vec<String> = Vec::new();
    loop {
        let (status, job) = emulator.get(&path).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetJob to answer 200, got {status} with {job}"
        );
        let lifecycle = string_at(&job, "lifecycleStatus");
        if seen.last() != Some(&lifecycle) {
            seen.push(lifecycle.clone());
        }
        if lifecycle == UPDATE_SUCCEEDED || Instant::now() >= deadline {
            return (seen, job);
        }
        tokio::time::sleep(interval).await;
    }
}

/// RULE: a client that submits a job and polls `GetJob` is answered `CREATE_COMPLETE` — the
/// status the job's creation settles it to — before the service's reconciliation takes the
/// job past it, so the statuses such a client observes are `CREATE_IN_PROGRESS` (while the
/// create is converging), then `CREATE_COMPLETE`, then `UPDATE_SUCCEEDED` once the job has
/// been placed against a queue no fleet schedules onto.
///
/// The rows span what the rule generalises over: the cadence the client polls at — as fast as
/// a client can, every second, and the several-seconds cadence an ordinary waiter or
/// submission script uses ([`ORDINARY_POLL_INTERVAL`]) — and the job each one submits, which
/// differs in the members the create persists so the sequence is not read off one shape of
/// job. Each row waits for the CONDITION (the next status) rather than for a span, and gives
/// up only after [`POLL_DEADLINE`].
#[tokio::test]
async fn a_polling_client_observes_create_complete_before_the_job_is_reconciled() {
    let emulator = Emulator::new();
    let farm_id = emulator.farm("phases").await;
    // No fleet is associated with this queue, so the reconciliation the clock owes every job
    // of it settles the job to NOT_COMPATIBLE: the later event that takes a job out of
    // CREATE_COMPLETE.
    let queue_id = emulator.queue(&farm_id, "phases").await;

    // (case, the interval the client polls at, the create request's own members)
    let cases: Vec<(&str, Duration, Value)> = vec![
        (
            "polled as fast as a client can",
            Duration::from_millis(50),
            json!({"priority": 50}),
        ),
        (
            "polled every second",
            Duration::from_secs(1),
            json!({"priority": 0, "targetTaskRunStatus": "READY", "maxRetriesPerTask": 3}),
        ),
        (
            "polled at an ordinary client's cadence",
            ORDINARY_POLL_INTERVAL,
            json!({"priority": 100, "nameOverride": "ordinary", "maxFailedTasksCount": 7}),
        ),
    ];

    for (case, interval, request) in cases {
        let job_id = create_job(&emulator, &farm_id, &queue_id, &request).await;
        let (seen, settled) =
            observed_statuses(&emulator, case, &farm_id, &queue_id, &job_id, interval).await;

        // The job is reported at the status its creation settled it to, and only then at the
        // one the reconciliation moved it to: whatever the cadence, neither is skipped.
        let [earlier @ .., settling, reconciled] = seen.as_slice() else {
            panic!("case {case:?}: expected at least two statuses, got {seen:?}");
        };
        assert_eq!(
            (settling.as_str(), reconciled.as_str()),
            (CREATE_COMPLETE, UPDATE_SUCCEEDED),
            "case {case:?}: expected the job to be reported {CREATE_COMPLETE} and then \
             {UPDATE_SUCCEEDED}, got {seen:?}"
        );
        assert!(
            earlier.iter().all(|status| status == CREATE_IN_PROGRESS),
            "case {case:?}: expected every status before {CREATE_COMPLETE} to be \
             {CREATE_IN_PROGRESS}, got {seen:?}"
        );

        // Where the reconciliation left it: a job no fleet of its queue can ever run.
        assert_eq!(
            string_at(&settled, "taskRunStatus"),
            NOT_COMPATIBLE,
            "case {case:?}: expected the settled job to report {NOT_COMPATIBLE}, got {settled}"
        );
        assert_eq!(
            settled.get("priority"),
            request.get("priority"),
            "case {case:?}: expected the submitted priority to survive both moves, got {settled}"
        );
        assert!(
            !string_at(&settled, "lifecycleStatusMessage").is_empty(),
            "case {case:?}: expected a lifecycleStatusMessage, got {settled}"
        );
    }
}

/// RULE: the reconciliation a created job owes the clock is due a full span AFTER the move
/// its creation converges with — counted from that move's own due instant, not from
/// `CreateJob` — and that span is wider than the interval an ordinary client polls at, which
/// is what leaves the status creation settles a job to observable to such a client.
///
/// Driven against the state machine's own derivation with a clock of the test's choosing, so
/// the rule holds for any instant a job is created at rather than for the one this process
/// happened to run at. The rows span what the rule generalises over: when the create
/// happened.
#[test]
fn the_reconciliation_is_due_a_span_after_creation_converges() {
    use service_com_amazonaws_deadline_deadline::state::{
        job_creation_due_instants, JOB_CREATE_COMPLETE_AFTER, JOB_RECONCILE_AFTER,
    };

    let now = Instant::now();
    // (case, the instant the job was created at)
    let rows: Vec<(&str, Instant)> = vec![
        ("created now", now),
        ("created a second later", now + Duration::from_secs(1)),
        ("created an hour later", now + Duration::from_secs(3_600)),
    ];

    for (case, created_at) in rows {
        let (create_complete_due_at, reconcile_due_at) = job_creation_due_instants(created_at);
        assert_eq!(
            create_complete_due_at,
            created_at + JOB_CREATE_COMPLETE_AFTER,
            "case {case:?}: expected the create move one span after the call, got \
             {create_complete_due_at:?}"
        );
        assert_eq!(
            reconcile_due_at,
            create_complete_due_at + JOB_RECONCILE_AFTER,
            "case {case:?}: expected the reconciliation one span after the create move, got \
             {reconcile_due_at:?}"
        );
        let phase = reconcile_due_at.saturating_duration_since(create_complete_due_at);
        assert!(
            phase > ORDINARY_POLL_INTERVAL,
            "case {case:?}: expected the settled-create phase to be wider than the \
             {ORDINARY_POLL_INTERVAL:?} an ordinary client polls at, got {phase:?}"
        );
    }
}
