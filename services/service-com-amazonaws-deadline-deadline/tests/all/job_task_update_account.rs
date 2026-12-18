// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for what a JOB reports about an update of its TASKS.
//!
//! The rules under test:
//!
//! * an update of the work under a job — one task (`UpdateTask`), every task of one step
//!   (`UpdateStep`) or a batch of tasks (`BatchUpdateTask`) — is an update of that job's
//!   tasks, so the job lands in `UPDATE_SUCCEEDED` and its `lifecycleStatusMessage` states
//!   the status asked for and the three tallies of its own tasks: updated, failed to update,
//!   skipped. The job dates that change and names the principal that asked for it;
//! * a task nothing can ever run (`NOT_COMPATIBLE`) is not moved into a run by an update
//!   addressed at it either, and neither is one already carrying the asked-for status: both
//!   are counted among the tasks the update SKIPPED, and the step holding them keeps the
//!   account of the last update that did move one of its tasks.
//!
//! The rows of the table differ along what those rules generalise over: which call carries
//! the update, how many of the job's tasks it addresses, how many of them it can move, the
//! status asked for, and whether the job's queue has a fleet that could run its work at all.
//!
//! Every assertion is driven through a request on the harness the other suites use, so
//! routing, deserialization, constraint validation, the handler and serialization all run,
//! exactly as the router does in production.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::farm_queue_job::{
    assert_update_recorded, caller, string_at, tasks_updated_message, Emulator,
};
use crate::fleet::create_fleet;

/// How long a test waits for a move the clock owes a job before it gives up.
///
/// Generous on purpose: every wait here polls for the CONDITION and returns as soon as it
/// holds, so this bounds only a run in which the emulator never gets there.
const CONDITION_DEADLINE: Duration = Duration::from_secs(90);

/// How long a poll loop waits between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// An Open Job Description job template whose one step runs `tasks` tasks.
///
/// The parameter space is declared as the list of values the step runs over, which is one of
/// the forms an Open Job Description `INT` range takes, so the step holds one task per
/// element of that list.
fn template(name: &str, tasks: i64) -> String {
    let range: Vec<i64> = (1..=tasks).collect();
    json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": name,
        "steps": [{
            "name": "Render",
            "parameterSpace": {
                "taskParameterDefinitions": [
                    {"name": "Frame", "type": "INT", "range": range},
                ],
            },
            "script": {"actions": {"onRun": {"command": "echo"}}},
        }],
    })
    .to_string()
}

/// A farm and a queue of it, and the calls this suite makes about the jobs of that queue.
struct Fixture {
    emulator: Emulator,
    farm_id: String,
    queue_id: String,
}

impl Fixture {
    /// A farm and a queue NO fleet is associated with: the arrangement in which the service's
    /// own reconciliation settles a created job's tasks on the status nothing can pick up.
    async fn unscheduled(name: &str) -> Self {
        let emulator = Emulator::new();
        let farm_id = emulator.farm(name).await;
        let queue_id = emulator.queue(&farm_id, name).await;
        Self {
            emulator,
            farm_id,
            queue_id,
        }
    }

    /// [`Fixture::unscheduled`] with a fleet scheduling the queue's work, so a created job
    /// settles on the run status it was submitted with.
    async fn scheduled(name: &str) -> Self {
        let fixture = Self::unscheduled(name).await;
        let fleet_id = create_fleet(&fixture.emulator, &fixture.farm_id, name).await;
        let (status, body) = fixture
            .emulator
            .call(
                "PUT",
                &format!(
                    "/2023-10-12/farms/{}/queue-fleet-associations",
                    fixture.farm_id
                ),
                Some(json!({"queueId": fixture.queue_id, "fleetId": fleet_id})),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateQueueFleetAssociation {name}: expected 200, got {status} with {body}"
        );
        fixture
    }

    fn jobs_path(&self) -> String {
        format!(
            "/2023-10-12/farms/{}/queues/{}/jobs",
            self.farm_id, self.queue_id
        )
    }

    fn job_path(&self, job_id: &str) -> String {
        format!("{}/{job_id}", self.jobs_path())
    }

    /// Create a job whose one step runs `tasks` tasks and return its id.
    async fn job(&self, name: &str, tasks: i64) -> String {
        let (status, created) = self
            .emulator
            .post(
                &self.jobs_path(),
                json!({
                    "template": template(name, tasks),
                    "templateType": "JSON",
                    "priority": 50,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateJob {name}: expected 200, got {status} with {created}"
        );
        string_at(&created, "jobId")
    }

    /// `GetJob`, which must succeed.
    async fn read_job(&self, case: &str, job_id: &str) -> Value {
        let (status, job) = self.emulator.get(&self.job_path(job_id)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetJob to answer 200, got {status} with {job}"
        );
        job
    }

    /// Poll `GetJob` until the job's tasks have settled on `wanted`.
    ///
    /// The moves a created job makes are owed by the clock, so this waits for the CONDITION
    /// rather than for a span: it looks again until the job is there or the deadline passes.
    async fn job_whose_tasks_are(&self, case: &str, job_id: &str, wanted: &str) -> Value {
        let deadline = Instant::now() + CONDITION_DEADLINE;
        loop {
            let job = self.read_job(case, job_id).await;
            if job.get("taskRunStatus").and_then(Value::as_str) == Some(wanted) {
                return job;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected taskRunStatus {wanted:?} within the deadline, last \
                 read {job}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }

    /// The step summaries of a successful `ListSteps`.
    async fn list_steps(&self, case: &str, job_id: &str) -> Vec<Value> {
        let (status, body) = self
            .emulator
            .get(&format!("{}/steps", self.job_path(job_id)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListSteps to answer 200, got {status} with {body}"
        );
        body["steps"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a steps list in {body}"))
            .clone()
    }

    /// The task summaries of a successful `ListTasks` for `step_id`.
    async fn list_tasks(&self, case: &str, job_id: &str, step_id: &str) -> Vec<Value> {
        let (status, body) = self
            .emulator
            .get(&format!("{}/steps/{step_id}/tasks", self.job_path(job_id)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListTasks to answer 200, got {status} with {body}"
        );
        body["tasks"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a tasks list in {body}"))
            .clone()
    }
}

/// Which call carries the update of a job's tasks, and how many of them it addresses.
#[derive(Debug, Clone, Copy)]
enum Update {
    /// `BatchUpdateTask`, addressing every task of the job's step.
    BatchOfEveryTask,
    /// `UpdateTask`, addressing the first task of the job's step.
    OneTask,
    /// `UpdateStep`, addressing every task of the step at once.
    WholeStep,
}

/// Ask for `target` through `update`, which must be served.
async fn ask_for(fixture: &Fixture, case: &str, job_id: &str, update: Update, target: &str) {
    let steps = fixture.list_steps(case, job_id).await;
    let step = steps
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected the declared step, got {steps:?}"));
    let step_id = string_at(step, "stepId");
    let tasks = fixture.list_tasks(case, job_id, &step_id).await;
    let (method, path, body) = match update {
        Update::BatchOfEveryTask => {
            let entries: Vec<Value> = tasks
                .iter()
                .map(|task| {
                    json!({
                        "farmId": fixture.farm_id,
                        "queueId": fixture.queue_id,
                        "jobId": job_id,
                        "stepId": step_id,
                        "taskId": string_at(task, "taskId"),
                        "targetRunStatus": target,
                    })
                })
                .collect();
            (
                "PATCH",
                "/2023-10-12/batch-update-task".to_string(),
                json!({"tasks": entries}),
            )
        }
        Update::OneTask => {
            let task_id = string_at(
                tasks.first().unwrap_or_else(|| {
                    panic!("case {case:?}: expected a task of {step_id}, got {tasks:?}")
                }),
                "taskId",
            );
            (
                "PATCH",
                format!(
                    "{}/steps/{step_id}/tasks/{task_id}",
                    fixture.job_path(job_id)
                ),
                json!({"targetRunStatus": target}),
            )
        }
        Update::WholeStep => (
            "PATCH",
            format!("{}/steps/{step_id}", fixture.job_path(job_id)),
            json!({"targetTaskRunStatus": target}),
        ),
    };
    let (status, answer) = fixture
        .emulator
        .call(method, &path, Some(body), None)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the update to answer 200, got {status} with {answer}"
    );
    // A batch reports the outcome of each entry on its own, and an update this store can
    // apply is reported by nothing.
    if matches!(update, Update::BatchOfEveryTask) {
        assert_eq!(
            answer.get("errors").and_then(Value::as_array),
            Some(&Vec::new()),
            "case {case:?}: expected no batch entry to be refused, got {answer}"
        );
    }
}

#[tokio::test]
async fn a_job_reports_the_tallies_of_the_update_made_to_its_tasks() {
    let fixture = Fixture::scheduled("task updates").await;

    // The rule: whichever call carries it, an update of a job's tasks leaves the job
    // reporting what that update did to them. The rows differ along the call, the number of
    // tasks the job holds, how many of them the update addresses and moves, and the status
    // asked for — including one the tasks already carry, which moves nothing.
    let cases: [(&str, i64, Update, &str, i64, i64); 5] = [
        ("a batch of every task, canceled", 2, Update::BatchOfEveryTask, "CANCELED", 2, 0),
        ("a batch of every task, suspended", 3, Update::BatchOfEveryTask, "SUSPENDED", 3, 0),
        ("one task of three", 3, Update::OneTask, "SUSPENDED", 1, 2),
        ("the whole step", 2, Update::WholeStep, "CANCELED", 2, 0),
        // `CreateJob`'s `targetTaskRunStatus` defaults to `READY`, so a created job's tasks
        // already carry it once the job is assembled: the update moves none of them.
        ("the status the tasks already carry", 2, Update::OneTask, "READY", 0, 2),
    ];

    for (case, tasks, update, target, updated, skipped) in cases {
        let job_id = fixture.job(case, tasks).await;
        // The update lands on the tasks the job's creation settled, so each row waits for
        // that creation to converge before asking for a status.
        fixture.job_whose_tasks_are(case, &job_id, "READY").await;
        ask_for(&fixture, case, &job_id, update, target).await;

        let job = fixture.read_job(case, &job_id).await;
        assert_eq!(
            job.get("lifecycleStatus").and_then(Value::as_str),
            Some("UPDATE_SUCCEEDED"),
            "case {case:?}: expected the job to report the update as applied, got {job}"
        );
        assert_eq!(
            job.get("lifecycleStatusMessage").and_then(Value::as_str),
            Some(tasks_updated_message(target, updated, skipped).as_str()),
            "case {case:?}: expected the update's own tallies in the message, got {job}"
        );
        // The call asked for the status, so the call's principal is what the job names.
        assert_update_recorded(case, "the job", &job, &caller());
    }
}

#[tokio::test]
async fn an_update_moves_no_task_of_a_job_no_fleet_can_run_and_the_job_says_so() {
    let fixture = Fixture::unscheduled("incompatible").await;

    // The rule: a task nothing can ever run is not moved into a run by an update addressed at
    // it, so the update moves none of the job's tasks and the job reports every one of them
    // as skipped. The rows differ along the call carrying the update, the number of tasks and
    // the status asked for.
    let cases: [(&str, i64, Update, &str); 3] = [
        ("a batch cancel of both tasks", 2, Update::BatchOfEveryTask, "CANCELED"),
        ("one task asked to suspend", 3, Update::OneTask, "SUSPENDED"),
        ("the whole step canceled", 1, Update::WholeStep, "CANCELED"),
    ];

    for (case, tasks, update, target) in cases {
        let job_id = fixture.job(case, tasks).await;
        // Nothing a fleet can run is associated with the queue, so the service's own
        // reconciliation settles every task of the job on the status nothing can pick up.
        fixture
            .job_whose_tasks_are(case, &job_id, "NOT_COMPATIBLE")
            .await;
        // What that reconciliation recorded on the step, before the update is asked for.
        let before = fixture.list_steps(case, &job_id).await;
        let reconciled = before
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected the declared step, got {before:?}"))
            .clone();

        ask_for(&fixture, case, &job_id, update, target).await;

        let job = fixture.read_job(case, &job_id).await;
        assert_eq!(
            job.get("lifecycleStatusMessage").and_then(Value::as_str),
            Some(tasks_updated_message(target, 0, tasks).as_str()),
            "case {case:?}: expected the job to report every task as skipped, got {job}"
        );
        // Nothing moved, so the tasks are where the reconciliation left them and the step
        // still describes that reconciliation rather than this update.
        assert_eq!(
            job.get("taskRunStatus").and_then(Value::as_str),
            Some("NOT_COMPATIBLE"),
            "case {case:?}: expected the job's tasks to stay where nothing can run them, got \
             {job}"
        );
        let after = fixture.list_steps(case, &job_id).await;
        let summary = after
            .first()
            .unwrap_or_else(|| panic!("case {case:?}: expected the declared step, got {after:?}"));
        // A step records what an update ADDRESSED AT IT did, even when that update moved none
        // of its tasks; an update addressed at a task of it changed nothing about the step, so
        // the step keeps the account of the last update that did move one.
        let expected_step_message = match update {
            Update::WholeStep => json!(tasks_updated_message(target, 0, tasks)),
            Update::BatchOfEveryTask | Update::OneTask => reconciled
                .get("lifecycleStatusMessage")
                .cloned()
                .unwrap_or(Value::Null),
        };
        assert_eq!(
            summary
                .get("lifecycleStatusMessage")
                .cloned()
                .unwrap_or(Value::Null),
            expected_step_message,
            "case {case:?}: expected the step to report {expected_step_message}, got {summary} \
             after {reconciled}"
        );
        let step_id = string_at(summary, "stepId");
        for task in &fixture.list_tasks(case, &job_id, &step_id).await {
            assert_eq!(
                task.get("runStatus").and_then(Value::as_str),
                Some("NOT_COMPATIBLE"),
                "case {case:?}: expected the task to stay where nothing can run it, got {task}"
            );
        }
    }
}
