// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the state a job settles in once the worker holding its work has
//! reported that work complete — the loop a client runs when it submits a job, releases it to
//! its fleet and waits for it to finish.
//!
//! The rules under test:
//!
//! * a worker's completion report is applied to the task the reported action ran and
//!   reconciled up to the job that holds it: the job's `taskRunStatus` is what its tasks
//!   aggregate to, `taskRunStatusCounts` counts every task where it now is (nothing left
//!   under the status the scheduler assigned it in), and `startedAt` and `endedAt` date the
//!   run — so a read polled for a terminal run status reaches one instead of polling for
//!   ever;
//! * the update that released the job's tasks is what the job keeps describing: an
//!   `UpdateJob` carrying `targetTaskRunStatus` moves the tasks it can and leaves the job in
//!   `UPDATE_SUCCEEDED` with the three tallies of that move as its `lifecycleStatusMessage`,
//!   which the run the tasks then have does not re-word;
//! * a settled job stays settled: a later read reports the same thing and the worker is
//!   handed nothing further.
//!
//! The harness (`Emulator`) and the fleet and worker helpers are the ones the other suites
//! drive the service with, so these tests go through routing, deserialization, constraint
//! validation, the handler and serialization, exactly as the router does in production.

use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use crate::farm_queue_job::{string_at, tasks_updated_message, Emulator};
use crate::fleet::create_fleet;
use crate::service_made_updates::run_status_counts;
use crate::worker::started_worker;

/// How long a test waits for a condition the clock owes before it gives up.
///
/// Generous on purpose: every wait here polls for the CONDITION and returns as soon as it
/// holds, so this bounds only a run in which the emulator never gets there.
const CONDITION_DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll loop waits between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// How many times a test polls the schedule before it declares the worker stuck.
///
/// A session is handed one task at a time, so a job of `n` tasks is run in `n` rounds; the
/// slack above the largest row's task count is what lets a round that hands nothing end the
/// loop rather than trip this.
const MAX_WORKER_POLLS: usize = 16;

fn jobs_path(farm_id: &str, queue_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs")
}

fn job_path(farm_id: &str, queue_id: &str, job_id: &str) -> String {
    format!("{}/{job_id}", jobs_path(farm_id, queue_id))
}

fn schedule_path(farm_id: &str, fleet_id: &str, worker_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/fleets/{fleet_id}/workers/{worker_id}/schedule")
}

/// An Open Job Description job template declaring one step whose parameter space holds
/// `tasks` points, so the job holds exactly `tasks` tasks.
fn template(name: &str, tasks: i64) -> String {
    json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": name,
        "steps": [{
            "name": "Render",
            "parameterSpace": {"taskParameterDefinitions": [{
                "name": "Frame",
                "type": "INT",
                "range": (1..=tasks).collect::<Vec<i64>>(),
            }]},
            "script": {"actions": {"onRun": {"command": "echo", "args": ["{{Task.Param.Frame}}"]}}},
        }],
    })
    .to_string()
}

/// One worker of one fleet, on a queue whose work that fleet is scheduling.
struct Scheduled {
    emulator: Emulator,
    farm_id: String,
    queue_id: String,
    fleet_id: String,
    worker_id: String,
}

impl Scheduled {
    /// Build the farm, queue, fleet, worker and association this suite needs.
    ///
    /// The worker is registered AND reported STARTED, because only a worker serving its fleet
    /// is answered by the worker-facing data plane.
    async fn new(name: &str) -> Self {
        let emulator = Emulator::new();
        let farm_id = emulator.farm(name).await;
        let queue_id = emulator.queue(&farm_id, name).await;
        let fleet_id = create_fleet(&emulator, &farm_id, name).await;
        let worker_id = started_worker(&emulator, &farm_id, &fleet_id).await;
        let (status, body) = emulator
            .call(
                "PUT",
                &format!("/2023-10-12/farms/{farm_id}/queue-fleet-associations"),
                Some(json!({"queueId": queue_id, "fleetId": fleet_id})),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateQueueFleetAssociation: expected 200, got {status} with {body}"
        );
        Self {
            emulator,
            farm_id,
            queue_id,
            fleet_id,
            worker_id,
        }
    }

    /// Create a job under this queue from `body` and return its id.
    async fn create_job(&self, body: Value) -> String {
        let (status, created) = self
            .emulator
            .post(&jobs_path(&self.farm_id, &self.queue_id), body)
            .await;
        assert_eq!(
            status, 200,
            "CreateJob: expected 200, got {status} with {created}"
        );
        string_at(&created, "jobId")
    }

    /// `GetJob`, which must succeed.
    async fn read_job(&self, case: &str, job_id: &str) -> Value {
        let (status, job) = self
            .emulator
            .get(&job_path(&self.farm_id, &self.queue_id, job_id))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetJob {job_id} to answer 200, got {status} with {job}"
        );
        job
    }

    /// Poll `GetJob` until its `member` reads `wanted`, and answer the job then.
    ///
    /// Every move this service owes a job is owed by the CLOCK, so this waits for the
    /// condition: it looks again until the job is there or the deadline passes.
    async fn job_until(&self, case: &str, job_id: &str, member: &str, wanted: &str) -> Value {
        let deadline = Instant::now() + CONDITION_DEADLINE;
        loop {
            let job = self.read_job(case, job_id).await;
            if job.get(member).and_then(Value::as_str) == Some(wanted) {
                return job;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {member} {wanted:?} within the deadline, last read {job}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }

    /// `UpdateJob` with `patch`, which must succeed.
    async fn update_job(&self, case: &str, job_id: &str, patch: Value) {
        let (status, body) = self
            .emulator
            .call(
                "PATCH",
                &job_path(&self.farm_id, &self.queue_id, job_id),
                Some(patch.clone()),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateJob {patch} to answer 200, got {status} with {body}"
        );
    }

    /// One `UpdateWorkerSchedule` call carrying `reported`, which must succeed.
    async fn schedule(&self, case: &str, reported: Map<String, Value>) -> Value {
        let body = if reported.is_empty() {
            json!({})
        } else {
            json!({"updatedSessionActions": Value::Object(reported)})
        };
        let (status, response) = self
            .emulator
            .call(
                "PATCH",
                &schedule_path(&self.farm_id, &self.fleet_id, &self.worker_id),
                Some(body),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateWorkerSchedule to answer 200, got {status} with \
             {response}"
        );
        response
    }

    /// Run the worker until a poll hands it nothing, reporting every task action with
    /// `task_outcome` and every other action as succeeded, and answer how many task actions
    /// it reported.
    async fn run_worker(&self, case: &str, task_outcome: &str) -> usize {
        let mut task_runs = 0usize;
        for poll in 0..MAX_WORKER_POLLS {
            let response = self.schedule(case, Map::new()).await;
            let handed = handed_actions(case, &response);
            if handed.is_empty() {
                return task_runs;
            }
            let mut reported = Map::new();
            for (action_id, definition) in handed {
                if definition.get("taskRun").is_some() {
                    task_runs += 1;
                    reported.insert(
                        action_id,
                        json!({"completedStatus": task_outcome, "processExitCode": 0}),
                    );
                } else {
                    reported.insert(action_id, json!({"completedStatus": "SUCCEEDED"}));
                }
            }
            let response = self.schedule(case, reported).await;
            assert_eq!(
                response.get("cancelSessionActions"),
                Some(&json!({})),
                "case {case:?}: poll {poll} expected nothing to be taken back off the worker, \
                 got {response}"
            );
        }
        panic!("case {case:?}: the worker was still being handed work after {MAX_WORKER_POLLS} polls")
    }
}

/// Every action of every session a schedule response assigned, as `(id, definition)` pairs in
/// the order the sessions hold them.
fn handed_actions(case: &str, response: &Value) -> Vec<(String, Value)> {
    let sessions = response
        .get("assignedSessions")
        .and_then(Value::as_object)
        .unwrap_or_else(|| panic!("case {case:?}: expected an assignedSessions map in {response}"));
    let mut session_ids: Vec<&String> = sessions.keys().collect();
    session_ids.sort();
    let mut handed = Vec::new();
    for session_id in session_ids {
        let session = &sessions[session_id];
        let actions = session
            .get("sessionActions")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("case {case:?}: expected sessionActions in {session}"));
        for action in actions {
            handed.push((
                string_at(action, "sessionActionId"),
                action
                    .get("definition")
                    .cloned()
                    .unwrap_or_else(|| panic!("case {case:?}: expected a definition in {action}")),
            ));
        }
    }
    handed
}

/// One row of the table: the work the job declares, the `CompletedStatus` its worker reports
/// for each task run, and the run status the job then settles to.
struct Row {
    case: &'static str,
    /// How many points the step's parameter space holds, which is how many tasks the job has.
    tasks: i64,
    /// The members the create carries beyond the template, its type and the held-back target.
    created: Value,
    /// What the worker reports for every task action it is handed.
    reported: &'static str,
    /// The `TaskRunStatus` the job's tasks aggregate to once every run has been reported.
    settled: &'static str,
}

/// Assert `job` reports `counts` under `taskRunStatusCounts`.
fn assert_counts(case: &str, stage: &str, job: &Value, counts: &Value) {
    assert_eq!(
        job.get("taskRunStatusCounts"),
        Some(counts),
        "case {case:?}: expected the counts of a job {stage} to be {counts}, got {job}"
    );
}

#[tokio::test]
async fn a_released_jobs_run_status_settles_on_what_its_worker_reported() {
    // The rule: what a worker reports for the action it holds is applied to the task that
    // action ran and reconciled up to the job, so the job's reported run status, its
    // per-status counts and the instants its run is dated by all follow its tasks. The rows
    // differ along what the rule generalises over: how many tasks the job holds, which
    // `CompletedStatus` the worker reports for each of them
    // (`smithy_query(query="shape", shape="CompletedStatus")`: SUCCEEDED, FAILED,
    // INTERRUPTED, CANCELED, NEVER_ATTEMPTED — the three that END a run are the rows here,
    // since the other two put the task back in the queue), and the retry budget the job
    // allows a failed run.
    let rows = vec![
        Row {
            case: "one task reported succeeded",
            tasks: 1,
            created: json!({"priority": 50}),
            reported: "SUCCEEDED",
            settled: "SUCCEEDED",
        },
        Row {
            case: "three tasks reported succeeded",
            tasks: 3,
            created: json!({"priority": 100, "maxRetriesPerTask": 5}),
            reported: "SUCCEEDED",
            settled: "SUCCEEDED",
        },
        Row {
            case: "one task reported failed with no retry allowed",
            tasks: 1,
            created: json!({"priority": 0, "maxRetriesPerTask": 0}),
            reported: "FAILED",
            settled: "FAILED",
        },
        Row {
            case: "two tasks reported canceled",
            tasks: 2,
            created: json!({"priority": 25}),
            reported: "CANCELED",
            settled: "CANCELED",
        },
    ];

    let scheduled = Scheduled::new("settles").await;
    for row in rows {
        let case = row.case;
        let mut body = json!({
            "template": template(case, row.tasks),
            "templateType": "JSON",
            // Submitted held back, the way a client that wants its worker ready before the
            // work runs submits it: `CreateJobTargetTaskRunStatus` is `READY | SUSPENDED`
            // (`smithy_query(query="operation", operation="CreateJob")`), and SUSPENDED is
            // documented as not running until the job is requeued.
            "targetTaskRunStatus": "SUSPENDED",
        });
        if let (Some(body), Some(extra)) = (body.as_object_mut(), row.created.as_object()) {
            for (member, value) in extra {
                body.insert(member.clone(), value.clone());
            }
        }
        let job_id = scheduled.create_job(body).await;

        // Held back, the job's tasks are counted where the create left them and nothing has
        // run: a job reports no start and no end before its work has any.
        let held = scheduled
            .job_until(case, &job_id, "taskRunStatus", "SUSPENDED")
            .await;
        assert_counts(
            case,
            "held back from scheduling",
            &held,
            &run_status_counts(&[("SUSPENDED", row.tasks)]),
        );
        assert!(
            held.get("startedAt").is_none() && held.get("endedAt").is_none(),
            "case {case:?}: expected no run instants before the job's work has run, got {held}"
        );

        // Releasing the job's tasks moves every task the update can move and leaves the job
        // describing exactly that: the status asked for and the three tallies.
        scheduled
            .update_job(case, &job_id, json!({"targetTaskRunStatus": "READY"}))
            .await;
        let released = scheduled
            .job_until(case, &job_id, "lifecycleStatus", "UPDATE_SUCCEEDED")
            .await;
        let release_message = tasks_updated_message("READY", row.tasks, 0);
        assert_eq!(
            (
                released.get("taskRunStatus").and_then(Value::as_str),
                string_at(&released, "lifecycleStatusMessage"),
            ),
            (Some("READY"), release_message.clone()),
            "case {case:?}: expected the released job to report the update's own tallies, got \
             {released}"
        );
        assert_counts(
            case,
            "released to its fleet",
            &released,
            &run_status_counts(&[("READY", row.tasks)]),
        );
        assert!(
            released.get("startedAt").is_none() && released.get("endedAt").is_none(),
            "case {case:?}: expected no run instants before a worker has been handed the \
             work, got {released}"
        );

        // The worker is handed the job's tasks and reports each of them complete.
        let reported = scheduled.run_worker(case, row.reported).await;
        assert_eq!(
            reported as i64, row.tasks,
            "case {case:?}: expected one task action per task to be handed over and reported, \
             got {reported}"
        );

        // The reports are reconciled up to the job: it carries what its tasks settled to,
        // counts them there rather than where the scheduler assigned them, and dates the run
        // it has now had.
        let settled = scheduled
            .job_until(case, &job_id, "taskRunStatus", row.settled)
            .await;
        assert_counts(
            case,
            "whose work has been reported complete",
            &settled,
            &run_status_counts(&[(row.settled, row.tasks)]),
        );
        assert!(
            settled.get("startedAt").and_then(Value::as_str).is_some()
                && settled.get("endedAt").and_then(Value::as_str).is_some(),
            "case {case:?}: expected the run's start and end to be dated, got {settled}"
        );
        // The run moved the job's tasks; the update that released them is still what the
        // job's life-cycle describes, and a settled job is working towards nothing.
        assert_eq!(
            (
                settled.get("lifecycleStatus").and_then(Value::as_str),
                string_at(&settled, "lifecycleStatusMessage"),
                settled.get("targetTaskRunStatus").cloned(),
            ),
            (Some("UPDATE_SUCCEEDED"), release_message.clone(), None),
            "case {case:?}: expected the releasing update to be what the settled job \
             describes, got {settled}"
        );

        // Settled is settled: a later read reports the same job, and the worker is handed
        // nothing further.
        let again = scheduled.read_job(case, &job_id).await;
        assert_eq!(
            again, settled,
            "case {case:?}: two reads of a settled job disagreed: {settled} then {again}"
        );
        let response = scheduled.schedule(case, Map::new()).await;
        assert_eq!(
            response.get("assignedSessions"),
            Some(&json!({})),
            "case {case:?}: expected no further work for the worker, got {response}"
        );
    }
}
