// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `UpdateStep`, and for `GetStep` as the read that reports what
//! it did.
//!
//! The rules under test:
//!
//! * `targetTaskRunStatus` is "the task status to update the step's tasks to", so every task
//!   of the addressed step the update can move carries it afterwards, the step records the
//!   update — `UPDATE_SUCCEEDED`, dated, attributed to the CALLER, with the three tallies of
//!   its tasks — and every reader of the step and of its tasks reports the run they are now
//!   in;
//! * a dependency edge is resolved only by a step whose run ran to completion, so a step
//!   whose run ENDS any other way never resolves the edges into the steps that declared it:
//!   the run those steps are still waiting to make can never happen, so the SERVICE cancels
//!   it, following the edges from a step to its consumers and on to THEIR consumers, while
//!   the steps the ended one itself waited for — and every step not downstream of it — are
//!   left exactly as they are;
//! * a step is reached only through its own job, its queue and its farm, so each level this
//!   emulator does not hold is a 404 `ResourceNotFoundException` naming that level — a step
//!   addressed through a SIBLING job is a step that job does not hold, so it is refused the
//!   same way and nothing is written — and a job at the end of its life accepts no update of
//!   the work under it (409 `ConflictException`).
//!
//! The harness (`Emulator`), the fleet helper and the wordings are the ones the other suites
//! drive the service with, so these tests go through routing, deserialization, constraint
//! validation, the handler and serialization, exactly as the router does in production.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::farm_queue_job::{
    absent_id, caller, error_code, string_at, tasks_updated_message, Emulator,
};
use crate::fleet::create_fleet;
use crate::resource_not_found_wording::not_found_message;
use crate::service_made_updates::{run_status_counts, SERVICE_PRINCIPAL};

/// Every value of `StepTargetTaskRunStatus`, from
/// `smithy_query(query="shape", shape="StepTargetTaskRunStatus")`: the statuses an update of
/// a step's tasks can ask for.
const STEP_TARGET_TASK_RUN_STATUSES: &[&str] = &[
    "CANCELED",
    "FAILED",
    "PENDING",
    "READY",
    "SUCCEEDED",
    "SUSPENDED",
];

/// The run status a task of an assembled job carries before anything updates it: the job
/// started on the `targetTaskRunStatus` `CreateJob` defaults to.
const RUN_STATUS_AFTER_CREATE: &str = "READY";

/// `StepLifecycleStatus` a step that has had no update applied to it carries, and the one a
/// step records an applied update under, from
/// `smithy_query(query="shape", shape="StepLifecycleStatus")`.
const LIFECYCLE_CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const LIFECYCLE_UPDATE_SUCCEEDED: &str = "UPDATE_SUCCEEDED";

/// How long a test waits for a condition the clock owes before it gives up.
///
/// Generous on purpose: every wait here polls for the CONDITION and returns as soon as it
/// holds, so this bounds only a run in which the emulator never gets there.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop waits between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// An Open Job Description job template declaring `steps`, written in JSON.
fn template(name: &str, steps: Value) -> String {
    json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": name,
        "steps": steps,
    })
    .to_string()
}

/// One declared step named `name`, waiting for the steps `dependencies` names.
fn step(name: &str, dependencies: &[&str]) -> Value {
    let mut declared = json!({
        "name": name,
        "script": {"actions": {"onRun": {"command": "echo"}}},
    });
    if !dependencies.is_empty() {
        declared["dependencies"] = dependencies
            .iter()
            .map(|on| json!({"dependsOn": on}))
            .collect();
    }
    declared
}

/// The work every graph case below is driven over: a chain of three steps, `root -> mid ->
/// leaf`, beside a step in no edge at all.
///
/// One shape covers every direction the rule distinguishes: `leaf` is downstream of `mid` at
/// one edge and of `root` at two, `root` is UPSTREAM of both, and `solo` is downstream of
/// nothing.
fn chain_steps() -> Value {
    json!([
        step("root", &[]),
        step("mid", &["root"]),
        step("leaf", &["mid"]),
        step("solo", &[]),
    ])
}

/// A farm, a queue, and a fleet scheduling that queue's work: the arrangement in which a
/// created job settles instead of being reconciled away as one no fleet can pick up.
struct Scheduled {
    emulator: Emulator,
    farm_id: String,
    queue_id: String,
}

impl Scheduled {
    async fn new(name: &str) -> Self {
        let emulator = Emulator::new();
        let farm_id = emulator.farm(name).await;
        let queue_id = emulator.queue(&farm_id, name).await;
        let fleet_id = create_fleet(&emulator, &farm_id, name).await;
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
            "CreateQueueFleetAssociation {name}: expected 200, got {status} with {body}"
        );
        Self {
            emulator,
            farm_id,
            queue_id,
        }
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

    fn step_path(&self, job_id: &str, step_id: &str) -> String {
        format!("{}/steps/{step_id}", self.job_path(job_id))
    }

    /// Create a job from the template declaring `steps`, wait until the service reports it
    /// assembled, and return its id.
    async fn job(&self, case: &str, steps: Value) -> String {
        let (status, created) = self
            .emulator
            .post(
                &self.jobs_path(),
                json!({
                    "template": template(case, steps),
                    "templateType": "JSON",
                    "priority": 50,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateJob to answer 200, got {status} with {created}"
        );
        let job_id = string_at(&created, "jobId");
        // The moves a created job makes are owed by the clock, so this waits for the
        // CONDITION rather than for a span.
        let deadline = Instant::now() + CONDITION_DEADLINE;
        loop {
            let (status, job) = self.emulator.get(&self.job_path(&job_id)).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetJob to answer 200, got {status} with {job}"
            );
            if job.get("taskRunStatus").and_then(Value::as_str) == Some(RUN_STATUS_AFTER_CREATE) {
                return job_id;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the job's tasks never reached {RUN_STATUS_AFTER_CREATE}, last \
                 read {job}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }

    /// The step ids of `job_id` by declared name, as `ListSteps` reports them.
    async fn step_ids(&self, case: &str, job_id: &str) -> BTreeMap<String, String> {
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
            .iter()
            .map(|summary| (string_at(summary, "name"), string_at(summary, "stepId")))
            .collect()
    }

    /// `GetStep` for one step, which must succeed.
    async fn get_step(&self, case: &str, job_id: &str, step_id: &str) -> Value {
        let (status, body) = self.emulator.get(&self.step_path(job_id, step_id)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetStep to answer 200, got {status} with {body}"
        );
        body
    }

    /// The run statuses `ListTasks` reports for one step, in served order.
    async fn task_run_statuses(&self, case: &str, job_id: &str, step_id: &str) -> Vec<String> {
        let (status, body) = self
            .emulator
            .get(&format!("{}/tasks", self.step_path(job_id, step_id)))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListTasks to answer 200, got {status} with {body}"
        );
        body["tasks"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a tasks list in {body}"))
            .iter()
            .map(|task| string_at(task, "runStatus"))
            .collect()
    }

    /// `UpdateStep` asking for `target`, answered as it stands.
    async fn update_step(
        &self,
        job_id: &str,
        step_id: &str,
        target: &str,
    ) -> (u16, Value) {
        self.emulator
            .call(
                "PATCH",
                &self.step_path(job_id, step_id),
                Some(json!({"targetTaskRunStatus": target})),
                None,
            )
            .await
    }

    /// `UpdateStep` asking for `target`, which must be applied.
    async fn update_step_ok(&self, case: &str, job_id: &str, step_id: &str, target: &str) {
        let (status, body) = self.update_step(job_id, step_id, target).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateStep to answer 200, got {status} with {body}"
        );
    }

    /// Archive the job `job_id`, which is the end of its life.
    async fn archive(&self, case: &str, job_id: &str) {
        let (status, body) = self
            .emulator
            .call(
                "PATCH",
                &self.job_path(job_id),
                Some(json!({"lifecycleStatus": "ARCHIVED"})),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateJob to answer 200, got {status} with {body}"
        );
    }
}

/// Assert that `document` reports a step whose tasks an update moved to `target`: the run
/// they are in, the lifecycle the step records it under, and the principal that asked for it.
fn assert_step_moved(case: &str, document: &Value, target: &str, updated: i64, by: &str) {
    assert_eq!(
        document.get("taskRunStatus").and_then(Value::as_str),
        Some(target),
        "case {case:?}: expected the step to report its tasks as {target}, got {document}"
    );
    assert_eq!(
        document.get("lifecycleStatus").and_then(Value::as_str),
        Some(LIFECYCLE_UPDATE_SUCCEEDED),
        "case {case:?}: expected the step to record the update, got {document}"
    );
    assert_eq!(
        document
            .get("lifecycleStatusMessage")
            .and_then(Value::as_str),
        Some(tasks_updated_message(target, updated, 1 - updated).as_str()),
        "case {case:?}: expected the step to state what the update did, got {document}"
    );
    assert_eq!(
        document.get("updatedBy").and_then(Value::as_str),
        Some(by),
        "case {case:?}: expected the update to name {by}, got {document}"
    );
    assert!(
        document.get("updatedAt").and_then(Value::as_str).is_some(),
        "case {case:?}: expected the update to be dated, got {document}"
    );
}

/// Assert that `document` reports a step nothing has been applied to.
fn assert_step_untouched(case: &str, document: &Value) {
    assert_eq!(
        document.get("taskRunStatus").and_then(Value::as_str),
        Some(RUN_STATUS_AFTER_CREATE),
        "case {case:?}: expected the step's tasks to be left waiting, got {document}"
    );
    assert_eq!(
        document.get("lifecycleStatus").and_then(Value::as_str),
        Some(LIFECYCLE_CREATE_COMPLETE),
        "case {case:?}: expected the step to record no update, got {document}"
    );
    for member in ["updatedAt", "updatedBy", "lifecycleStatusMessage"] {
        assert!(
            document.get(member).is_none(),
            "case {case:?}: expected no {member} on an untouched step, got {document}"
        );
    }
}

#[tokio::test]
async fn update_step_moves_every_task_of_the_step_to_the_status_asked_for() {
    let scheduled = Scheduled::new("Step targets").await;

    // The table: one row per value of `StepTargetTaskRunStatus`, applied to a step in no
    // dependency edge, so what a row proves is the move over the addressed step's own tasks.
    for target in STEP_TARGET_TASK_RUN_STATUSES {
        let case = format!("target {target}");
        let job_id = scheduled.job(&case, chain_steps()).await;
        let ids = scheduled.step_ids(&case, &job_id).await;
        let step_id = ids
            .get("solo")
            .unwrap_or_else(|| panic!("case {case:?}: the template declared a step named solo"));

        scheduled
            .update_step_ok(&case, &job_id, step_id, target)
            .await;

        // A task already carrying the asked-for status has nothing to move, so that row
        // updates none of the step's tasks and skips the one it holds.
        let updated = i64::from(*target != RUN_STATUS_AFTER_CREATE);
        let document = scheduled.get_step(&case, &job_id, step_id).await;
        assert_step_moved(&case, &document, target, updated, &caller());
        assert_eq!(
            document.get("taskRunStatusCounts"),
            Some(&run_status_counts(&[(target, 1)])),
            "case {case:?}: expected the counts to tally the step's one task, got {document}"
        );
        assert_eq!(
            document.get("stepId").and_then(Value::as_str),
            Some(step_id.as_str()),
            "case {case:?}: expected the step read back under its own id, got {document}"
        );
        // The tasks themselves are what the update moved, so the step's own reader of them
        // reports the same run.
        let statuses = scheduled.task_run_statuses(&case, &job_id, step_id).await;
        assert_eq!(
            statuses,
            [target.to_string()],
            "case {case:?}: expected the step's tasks to carry {target}, got {statuses:?}"
        );
        // Reading the step changes nothing a later caller sees.
        let again = scheduled.get_step(&case, &job_id, step_id).await;
        assert_eq!(
            again, document,
            "case {case:?}: expected a second GetStep to report the same step"
        );
    }
}

/// One row of the graph table: the step the call addresses, the status it asks for, and the
/// run status every step of the job is in afterwards, by declared step name.
struct GraphCase {
    case: &'static str,
    step: &'static str,
    target: &'static str,
    expected: &'static [(&'static str, &'static str)],
}

#[tokio::test]
async fn cancelling_a_step_reaches_its_consumers_and_not_its_dependencies() {
    // The table: the two ends a run reaches without succeeding, each addressed at a step one
    // edge and two edges upstream of the leaf, beside every other status an update can ask
    // for — which ends no run, so it blocks nothing.
    let rows: &[GraphCase] = &[
        GraphCase {
            case: "cancel the middle step",
            step: "mid",
            target: "CANCELED",
            expected: &[
                ("root", "READY"),
                ("mid", "CANCELED"),
                ("leaf", "CANCELED"),
                ("solo", "READY"),
            ],
        },
        GraphCase {
            case: "cancel the step the whole chain waits for",
            step: "root",
            target: "CANCELED",
            expected: &[
                ("root", "CANCELED"),
                ("mid", "CANCELED"),
                ("leaf", "CANCELED"),
                ("solo", "READY"),
            ],
        },
        GraphCase {
            case: "fail the middle step",
            step: "mid",
            target: "FAILED",
            expected: &[
                ("root", "READY"),
                ("mid", "FAILED"),
                ("leaf", "CANCELED"),
                ("solo", "READY"),
            ],
        },
        GraphCase {
            case: "the middle step succeeds",
            step: "mid",
            target: "SUCCEEDED",
            expected: &[
                ("root", "READY"),
                ("mid", "SUCCEEDED"),
                ("leaf", "READY"),
                ("solo", "READY"),
            ],
        },
        GraphCase {
            case: "the middle step is held back",
            step: "mid",
            target: "SUSPENDED",
            expected: &[
                ("root", "READY"),
                ("mid", "SUSPENDED"),
                ("leaf", "READY"),
                ("solo", "READY"),
            ],
        },
        GraphCase {
            case: "the middle step is sent back to pending",
            step: "mid",
            target: "PENDING",
            expected: &[
                ("root", "READY"),
                ("mid", "PENDING"),
                ("leaf", "READY"),
                ("solo", "READY"),
            ],
        },
        GraphCase {
            case: "the middle step is asked for the status it already has",
            step: "mid",
            target: "READY",
            expected: &[
                ("root", "READY"),
                ("mid", "READY"),
                ("leaf", "READY"),
                ("solo", "READY"),
            ],
        },
    ];

    let scheduled = Scheduled::new("Step graph").await;
    for row in rows {
        let case = row.case;
        let job_id = scheduled.job(case, chain_steps()).await;
        let ids = scheduled.step_ids(case, &job_id).await;
        let addressed = ids
            .get(row.step)
            .unwrap_or_else(|| panic!("case {case:?}: the template declared {:?}", row.step));

        scheduled
            .update_step_ok(case, &job_id, addressed, row.target)
            .await;

        for (name, expected) in row.expected {
            let step_case = format!("{case}: step {name}");
            let step_id = ids
                .get(*name)
                .unwrap_or_else(|| panic!("case {case:?}: the template declared {name:?}"));
            let document = scheduled.get_step(&step_case, &job_id, step_id).await;
            if name == &row.step {
                // The addressed step records the update for the caller that asked for it,
                // whether or not it had a task left to move.
                let updated = i64::from(row.target != RUN_STATUS_AFTER_CREATE);
                assert_step_moved(&step_case, &document, row.target, updated, &caller());
            } else if expected == &RUN_STATUS_AFTER_CREATE {
                assert_step_untouched(&step_case, &document);
            } else {
                // The service, not the caller, cancelled the run this step was waiting to
                // make, so the update it recorded is attributed to the service itself.
                assert_step_moved(&step_case, &document, expected, 1, SERVICE_PRINCIPAL);
            }
            let statuses = scheduled
                .task_run_statuses(&step_case, &job_id, step_id)
                .await;
            assert_eq!(
                statuses,
                [(*expected).to_string()],
                "case {step_case:?}: expected the step's tasks to carry {expected}, got \
                 {statuses:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_update_of_a_step_this_service_cannot_reach_is_refused_as_that_level() {
    let scheduled = Scheduled::new("Step refusals").await;
    let case = "refusals";
    let job_id = scheduled.job(case, chain_steps()).await;
    let ids = scheduled.step_ids(case, &job_id).await;
    let step_id = ids
        .get("solo")
        .unwrap_or_else(|| panic!("case {case:?}: the template declared a step named solo"))
        .clone();

    let absent_farm = absent_id("farm", &format!("{:032x}", 0x11));
    let absent_queue = absent_id("queue", &format!("{:032x}", 0x12));
    let absent_job = absent_id("job", &format!("{:032x}", 0x13));
    let absent_step = absent_id("step", &format!("{:032x}", 0x14));

    // One row per level of `farm -> queue -> job -> step`: every id is well formed for its
    // modelled label pattern, so the boundary validator passes the request and the handler is
    // what decides the outcome.
    let rows: &[(&str, String, &str, &str)] = &[
        (
            "an absent farm",
            format!(
                "/2023-10-12/farms/{absent_farm}/queues/{}/jobs/{job_id}/steps/{step_id}",
                scheduled.queue_id
            ),
            "farm",
            &absent_farm,
        ),
        (
            "an absent queue",
            format!(
                "/2023-10-12/farms/{}/queues/{absent_queue}/jobs/{job_id}/steps/{step_id}",
                scheduled.farm_id
            ),
            "queue",
            &absent_queue,
        ),
        (
            "an absent job",
            format!(
                "/2023-10-12/farms/{}/queues/{}/jobs/{absent_job}/steps/{step_id}",
                scheduled.farm_id, scheduled.queue_id
            ),
            "job",
            &absent_job,
        ),
        (
            "an absent step",
            format!(
                "/2023-10-12/farms/{}/queues/{}/jobs/{job_id}/steps/{absent_step}",
                scheduled.farm_id, scheduled.queue_id
            ),
            "step",
            &absent_step,
        ),
    ];

    for (case, path, resource_type, resource_id) in rows {
        let (status, body) = scheduled
            .emulator
            .call(
                "PATCH",
                path,
                Some(json!({"targetTaskRunStatus": "CANCELED"})),
                None,
            )
            .await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected the missing-resource error, got {body}"
        );
        assert_eq!(
            body.get("message").and_then(Value::as_str),
            Some(not_found_message(resource_type, resource_id).as_str()),
            "case {case:?}: expected the sentence for a missing {resource_type}, got {body}"
        );
        assert_eq!(
            body.get("resourceType").and_then(Value::as_str),
            Some(*resource_type),
            "case {case:?}: expected the refusal to name the kind it could not find, got {body}"
        );
    }

    // A job at the end of its life accepts no update of the work under it.
    let archived_case = "a job that was archived";
    scheduled.archive(archived_case, &job_id).await;
    let (status, body) = scheduled
        .update_step(&job_id, &step_id, "CANCELED")
        .await;
    assert_eq!(
        status, 409,
        "case {archived_case:?}: expected 409, got {status} with {body}"
    );
    assert_eq!(
        error_code(&body),
        "ConflictException",
        "case {archived_case:?}: expected the conflict error, got {body}"
    );
    assert_eq!(
        body.get("message").and_then(Value::as_str),
        Some("Job is in ARCHIVED status and cannot be updated."),
        "case {archived_case:?}: expected the sentence for an archived job, got {body}"
    );
    // Nothing was written for the refused update: the step's tasks are where they were.
    let document = scheduled.get_step(archived_case, &job_id, &step_id).await;
    assert_step_untouched(archived_case, &document);
}

#[tokio::test]
async fn an_update_of_a_step_addressed_through_another_job_is_refused() {
    let scheduled = Scheduled::new("Step isolation").await;
    // Two jobs of one queue from the same template, so each holds steps with the same names
    // under ids of its own: a step is reachable only through its OWN job, so one job's id
    // addresses none of the other's steps.
    let first = scheduled.job("the first job", chain_steps()).await;
    let second = scheduled.job("the second job", chain_steps()).await;
    let first_ids = scheduled.step_ids("the first job", &first).await;
    let second_ids = scheduled.step_ids("the second job", &second).await;

    // The rows: every declared step of the first job, addressed through the second job's id,
    // asking for each end of the status range an update can move a step's tasks to — so the
    // refusal is the addressing's, not one status's.
    for (name, target) in [
        ("root", "SUSPENDED"),
        ("mid", "CANCELED"),
        ("leaf", "SUCCEEDED"),
        ("solo", "READY"),
    ] {
        let case = format!("the step {name} through another job");
        let step_id = first_ids
            .get(name)
            .unwrap_or_else(|| panic!("case {case:?}: the template declared {name:?}"));
        let sibling = second_ids
            .get(name)
            .unwrap_or_else(|| panic!("case {case:?}: the template declared {name:?}"));

        let (status, body) = scheduled.update_step(&second, step_id, target).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} with {body}"
        );
        assert_eq!(
            error_code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected the missing-resource error, got {body}"
        );
        assert_eq!(
            body.get("message").and_then(Value::as_str),
            Some(not_found_message("step", step_id).as_str()),
            "case {case:?}: expected the sentence for a step this job does not hold, got {body}"
        );
        assert_eq!(
            (
                body.get("resourceType").and_then(Value::as_str),
                body.get("resourceId").and_then(Value::as_str),
            ),
            (Some("step"), Some(step_id.as_str())),
            "case {case:?}: expected the refusal to name the step it could not find, got {body}"
        );

        // The refused update left BOTH steps exactly as they were: the one it named under
        // its own job, and the sibling of the same name under the job it was addressed to.
        assert_step_untouched(&case, &scheduled.get_step(&case, &first, step_id).await);
        assert_step_untouched(&case, &scheduled.get_step(&case, &second, sibling).await);
    }

    // Addressed through its own job, the same update lands: it was the address that was
    // wrong, not the step.
    let solo = first_ids
        .get("solo")
        .unwrap_or_else(|| panic!("the template declared a step named solo"));
    scheduled
        .update_step_ok("the step through its own job", &first, solo, "SUSPENDED")
        .await;
    let document = scheduled
        .get_step("the step through its own job", &first, solo)
        .await;
    assert_step_moved(
        "the step through its own job",
        &document,
        "SUSPENDED",
        1,
        &caller(),
    );
}
