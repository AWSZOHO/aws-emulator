// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `UpdateSession`: asking one session to reach a lifecycle status.
//!
//! The rules under test:
//!
//! * a session is ASKED for a lifecycle status rather than put in one: the ask is recorded on
//!   the session as its `targetLifecycleStatus`, every action its worker has not finished is
//!   taken back off that worker, and the session reports the update as in progress until the
//!   end comes due — whatever the actions it was holding were doing when the ask arrived;
//! * an action already finished when the ask arrives is left exactly as its worker reported
//!   it;
//! * the ask is idempotent: asking again for the status a session is already working towards
//!   changes nothing about it, and a retry carrying the same client token answers as the first
//!   call did;
//! * a session that has ENDED is at the end of its life, so a later ask of it is a 409
//!   `ConflictException` naming the session and the status it is in;
//! * a session is reached only through its own job, queue and farm, so each level the request
//!   names and this emulator does not hold is a 404 `ResourceNotFoundException` naming THAT
//!   level — a session of another job of the same queue included, because the model reaches a
//!   session only through its own job's path.
//!
//! The harness (`Emulator`) and the fleet, worker and job-template helpers are the ones the
//! other suites drive the service with, so these tests go through routing, deserialization,
//! constraint validation, the handler and serialization, exactly as the router does in
//! production.

use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use crate::farm_queue_job::{absent_id, caller, error_code, string_at, Emulator};
use crate::fleet::create_fleet;
use crate::get_session_action::template;
use crate::resource_not_found_wording::not_found_message;
use crate::worker::started_worker;

/// How long a test waits for a condition the clock owes before it gives up.
///
/// Generous on purpose: every wait here polls for the CONDITION and returns as soon as it
/// holds, so this bounds only a run in which the emulator never gets there.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop waits between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// The only `SessionLifecycleTargetStatus` the model spells, from
/// `smithy_query(query="shape", shape="SessionLifecycleTargetStatus")`.
const TARGET_ENDED: &str = "ENDED";

/// A farm with one queue, one fleet scheduling its work and one started worker of that fleet,
/// so a job of the queue is handed to that worker as a session.
struct Fixture {
    emulator: Emulator,
    farm_id: String,
    queue_id: String,
    fleet_id: String,
    worker_id: String,
}

impl Fixture {
    /// Build the farm, queue, fleet, worker and association every test below needs.
    async fn new(name: &str) -> Self {
        let emulator = Emulator::new();
        let farm_id = emulator.farm(name).await;
        let queue_id = emulator.queue(&farm_id, name).await;
        let fleet_id = create_fleet(&emulator, &farm_id, name).await;
        let worker_id = started_worker(&emulator, &farm_id, &fleet_id).await;
        let fixture = Self {
            emulator,
            farm_id,
            queue_id,
            fleet_id,
            worker_id,
        };
        let (status, body) = fixture
            .emulator
            .call(
                "PUT",
                &format!(
                    "/2023-10-12/farms/{}/queue-fleet-associations",
                    fixture.farm_id
                ),
                Some(json!({"queueId": fixture.queue_id, "fleetId": fixture.fleet_id})),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateQueueFleetAssociation: expected 200, got {status} with {body}"
        );
        fixture
    }

    /// Create a job of `tasks` tasks under this fixture's queue and return its id.
    async fn job(&self, name: &str, tasks: i64) -> String {
        let (status, created) = self
            .emulator
            .post(
                &format!(
                    "/2023-10-12/farms/{}/queues/{}/jobs",
                    self.farm_id, self.queue_id
                ),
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

    /// One `UpdateWorkerSchedule` poll carrying `reported`, which must succeed.
    async fn poll(&self, case: &str, reported: Map<String, Value>) -> Value {
        let body = if reported.is_empty() {
            json!({})
        } else {
            json!({"updatedSessionActions": Value::Object(reported)})
        };
        let (status, response) = self
            .emulator
            .call(
                "PATCH",
                &format!(
                    "/2023-10-12/farms/{}/fleets/{}/workers/{}/schedule",
                    self.farm_id, self.fleet_id, self.worker_id
                ),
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

    /// Poll the schedule until the worker holds an action of `job_id`, and answer the session
    /// it belongs to with the ids of the actions that session carried.
    ///
    /// A created job becomes schedulable by the clock, so this waits for the CONDITION rather
    /// than for a span.
    async fn handed(&self, case: &str, job_id: &str) -> (String, Vec<String>) {
        let deadline = Instant::now() + CONDITION_DEADLINE;
        loop {
            let response = self.poll(case, Map::new()).await;
            let assigned = response
                .get("assignedSessions")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            for (session_id, session) in &assigned {
                if string_at(session, "jobId") != job_id {
                    continue;
                }
                let actions: Vec<String> = session
                    .get("sessionActions")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|action| string_at(action, "sessionActionId"))
                    .collect();
                if !actions.is_empty() {
                    return (session_id.clone(), actions);
                }
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the schedule to hand the worker an action of {job_id} \
                 within the deadline, last read {response}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }

    /// `GetSession` under this fixture's farm and queue.
    async fn read_session(&self, case: &str, job_id: &str, session_id: &str) -> Value {
        let (status, session) = self
            .emulator
            .get(&session_path(&self.farm_id, &self.queue_id, job_id, session_id))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetSession {session_id} to answer 200, got {status} with \
             {session}"
        );
        session
    }

    /// `GetSessionAction` under this fixture's farm and queue.
    async fn read_action(&self, case: &str, job_id: &str, session_action_id: &str) -> Value {
        let (status, action) = self
            .emulator
            .get(&format!(
                "/2023-10-12/farms/{}/queues/{}/jobs/{job_id}/session-actions/{session_action_id}",
                self.farm_id, self.queue_id
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetSessionAction {session_action_id} to answer 200, got \
             {status} with {action}"
        );
        action
    }

    /// One `UpdateSession` call asking `session_id` for `target`, whatever it answers.
    async fn ask(&self, job_id: &str, session_id: &str, target: &str) -> (u16, Value) {
        self.ask_under(&self.farm_id, &self.queue_id, job_id, session_id, target)
            .await
    }

    /// One `UpdateSession` call under ids of this test's choosing, whatever it answers.
    async fn ask_under(
        &self,
        farm_id: &str,
        queue_id: &str,
        job_id: &str,
        session_id: &str,
        target: &str,
    ) -> (u16, Value) {
        self.emulator
            .call(
                "PATCH",
                &session_path(farm_id, queue_id, job_id, session_id),
                Some(json!({"targetLifecycleStatus": target})),
                None,
            )
            .await
    }

    /// One `UpdateSession` call that must succeed.
    async fn ask_ok(&self, case: &str, job_id: &str, session_id: &str) {
        let (status, body) = self.ask(job_id, session_id, TARGET_ENDED).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected UpdateSession {session_id} to answer 200, got {status} \
             with {body}"
        );
    }

    /// Poll `GetSession` until the session reports `ENDED`, and answer that reading.
    async fn ended_session(&self, case: &str, job_id: &str, session_id: &str) -> Value {
        let deadline = Instant::now() + CONDITION_DEADLINE;
        loop {
            let session = self.read_session(case, job_id, session_id).await;
            if string_at(&session, "lifecycleStatus") == "ENDED" {
                return session;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {session_id} to reach ENDED within the deadline, last \
                 read {session}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }
}

/// `PATCH /2023-10-12/farms/{farmId}/queues/{queueId}/jobs/{jobId}/sessions/{sessionId}`, the
/// path both `UpdateSession` and `GetSession` are bound to, from
/// `smithy_query(query="operation", operation="UpdateSession")`.
fn session_path(farm_id: &str, queue_id: &str, job_id: &str, session_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs/{job_id}/sessions/{session_id}")
}

/// A report of one action the worker is still working on: no `completedStatus`, so the action
/// is RUNNING rather than finished.
///
/// A progress report says WHEN it was taken and never when the action ended, which the
/// worker-facing data plane requires of it (`crate::update_worker_schedule_reports` owns that
/// rule); the instant is in the modeled `date-time` wire form, an RFC 3339 string.
fn working_on(session_action_id: &str) -> Map<String, Value> {
    [(
        session_action_id.to_string(),
        json!({
            "updatedAt": "2026-01-01T00:00:00Z",
            "progressPercent": 25.0,
            "progressMessage": "rendering",
        }),
    )]
    .into_iter()
    .collect()
}

/// A report of one action the worker finished successfully.
fn finished(session_action_id: &str) -> Map<String, Value> {
    [(
        session_action_id.to_string(),
        json!({"completedStatus": "SUCCEEDED", "processExitCode": 0}),
    )]
    .into_iter()
    .collect()
}

#[tokio::test]
async fn asking_a_session_to_end_takes_back_what_its_worker_holds_and_ends_it() {
    // The rule, over what the actions of the session were doing when the ask arrived: one the
    // worker had not started, one it had reported itself working on, and a session in which
    // one action was already finished and another was not. Each row is the same ask of the
    // same shape of session; what differs is the state of the work it was holding.
    for (case, report_running, finish_first) in [
        ("an action the worker has not started", false, false),
        ("an action the worker reported running", true, false),
        ("a session that already finished an action", false, true),
    ] {
        let fixture = Fixture::new("update-session").await;
        // Two tasks, so the row that finishes one still leaves the session an unfinished
        // action to take back.
        let job_id = fixture.job("Render", 2).await;
        let (session_id, mut held) = fixture.handed(case, &job_id).await;
        if report_running {
            fixture.poll(case, working_on(&held[0])).await;
        }
        let mut already_finished = Vec::new();
        if finish_first {
            fixture.poll(case, finished(&held[0])).await;
            already_finished.push(held.remove(0));
            // The worker is handed the second task in the session it already holds.
            let (same_session, handed) = fixture.handed(case, &job_id).await;
            assert_eq!(
                same_session, session_id,
                "case {case:?}: expected the worker to keep the session it holds, got \
                 {same_session}"
            );
            held = handed;
        }
        assert!(
            !held.is_empty(),
            "case {case:?}: expected the worker to hold an unfinished action"
        );

        fixture.ask_ok(case, &job_id, &session_id).await;

        // The ask is recorded on the session, which reports the update as in progress: the
        // actions have to come back off the worker before the session can reach the end.
        let session = fixture.read_session(case, &job_id, &session_id).await;
        assert_eq!(
            string_at(&session, "targetLifecycleStatus"),
            TARGET_ENDED,
            "case {case:?}: expected the asked-for target on the session, got {session}"
        );
        assert_eq!(
            string_at(&session, "lifecycleStatus"),
            "UPDATE_IN_PROGRESS",
            "case {case:?}: expected the session to report the update in progress, got {session}"
        );
        assert_eq!(
            session.get("updatedBy").and_then(Value::as_str),
            Some(caller().as_str()),
            "case {case:?}: expected the session to name the caller that asked, got {session}"
        );
        assert!(
            session.get("endedAt").is_none(),
            "case {case:?}: expected no endedAt before the session ends, got {session}"
        );
        for session_action_id in &held {
            let action = fixture.read_action(case, &job_id, session_action_id).await;
            assert_eq!(
                string_at(&action, "status"),
                "CANCELING",
                "case {case:?}: expected the unfinished action to be taken back, got {action}"
            );
        }
        for session_action_id in &already_finished {
            let action = fixture.read_action(case, &job_id, session_action_id).await;
            assert_eq!(
                string_at(&action, "status"),
                "SUCCEEDED",
                "case {case:?}: expected a finished action to be left as its worker reported \
                 it, got {action}"
            );
        }

        // The worker is asked for the actions it still holds rather than given work.
        let schedule = fixture.poll(case, Map::new()).await;
        let asked_back: Vec<String> = schedule
            .get("cancelSessionActions")
            .and_then(Value::as_object)
            .and_then(|sessions| sessions.get(&session_id))
            .and_then(Value::as_array)
            .map(|ids| {
                ids.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            asked_back, held,
            "case {case:?}: expected the schedule to ask the worker for the actions it holds, \
             got {schedule}"
        );
        assert!(
            schedule
                .get("assignedSessions")
                .and_then(Value::as_object)
                .is_none_or(|sessions| !sessions.contains_key(&session_id)),
            "case {case:?}: expected a session being ended not to be assigned work, got \
             {schedule}"
        );

        // The end itself comes due, and the session reports it without anything else being
        // called: the actions taken back are cancelled, and the session keeps reporting the
        // target it was asked for.
        let session = fixture.ended_session(case, &job_id, &session_id).await;
        assert!(
            string_at(&session, "endedAt").contains('T'),
            "case {case:?}: expected endedAt as an RFC 3339 string on the ended session, got \
             {session}"
        );
        assert_eq!(
            string_at(&session, "targetLifecycleStatus"),
            TARGET_ENDED,
            "case {case:?}: expected the ended session to keep the target it was asked for, got \
             {session}"
        );
        for session_action_id in &held {
            let action = fixture.read_action(case, &job_id, session_action_id).await;
            assert_eq!(
                string_at(&action, "status"),
                "CANCELED",
                "case {case:?}: expected the action taken back to be cancelled, got {action}"
            );
            assert!(
                string_at(&action, "endedAt").contains('T'),
                "case {case:?}: expected the cancelled action to date its end, got {action}"
            );
        }
        for session_action_id in &already_finished {
            let action = fixture.read_action(case, &job_id, session_action_id).await;
            assert_eq!(
                string_at(&action, "status"),
                "SUCCEEDED",
                "case {case:?}: expected a finished action to stay as its worker reported it, \
                 got {action}"
            );
        }
    }
}

#[tokio::test]
async fn a_task_run_taken_back_goes_back_to_waiting_for_a_worker() {
    // The rule for the WORK a cancelled task run was holding: the caller ended the session,
    // not the job's work, so the task the session gave up waits for a worker again.
    let case = "the task of a session that was ended";
    let fixture = Fixture::new("update-session-task").await;
    let job_id = fixture.job("Render", 1).await;
    let (session_id, held) = fixture.handed(case, &job_id).await;

    // The task the handed action runs, named by the action itself.
    let action = fixture.read_action(case, &job_id, &held[0]).await;
    let task_id = action
        .get("definition")
        .and_then(|definition| definition.get("taskRun"))
        .map(|run| string_at(run, "taskId"))
        .unwrap_or_else(|| panic!("case {case:?}: expected a taskRun definition, got {action}"));
    let step_id = action
        .get("definition")
        .and_then(|definition| definition.get("taskRun"))
        .map(|run| string_at(run, "stepId"))
        .unwrap_or_else(|| panic!("case {case:?}: expected a taskRun definition, got {action}"));

    fixture.ask_ok(case, &job_id, &session_id).await;
    fixture.ended_session(case, &job_id, &session_id).await;

    let (status, task) = fixture
        .emulator
        .get(&format!(
            "/2023-10-12/farms/{}/queues/{}/jobs/{job_id}/steps/{step_id}/tasks/{task_id}",
            fixture.farm_id, fixture.queue_id
        ))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected GetTask to answer 200, got {status} with {task}"
    );
    assert_eq!(
        string_at(&task, "runStatus"),
        "READY",
        "case {case:?}: expected the task of the ended session to wait for a worker again, got \
         {task}"
    );
}

#[tokio::test]
async fn asking_again_for_the_status_a_session_is_working_towards_changes_nothing() {
    // The rule: the ask is idempotent — the second call answers as the first did and leaves
    // the session exactly as the first call left it, whether it carries the client token of
    // the first call or none at all.
    let case = "a second ask of a session already ending";
    let fixture = Fixture::new("update-session-again").await;
    let job_id = fixture.job("Render", 1).await;
    let (session_id, _) = fixture.handed(case, &job_id).await;

    let token = "update-session-idempotency-token";
    let (status, body) = fixture
        .emulator
        .call(
            "PATCH",
            &session_path(&fixture.farm_id, &fixture.queue_id, &job_id, &session_id),
            Some(json!({"targetLifecycleStatus": TARGET_ENDED})),
            Some(token),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the first ask to answer 200, got {status} with {body}"
    );
    let asked = fixture.read_session(case, &job_id, &session_id).await;

    for (row, retried_token) in [
        ("the same client token", Some(token)),
        ("no client token", None),
    ] {
        let (status, body) = fixture
            .emulator
            .call(
                "PATCH",
                &session_path(&fixture.farm_id, &fixture.queue_id, &job_id, &session_id),
                Some(json!({"targetLifecycleStatus": TARGET_ENDED})),
                retried_token,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?} with {row}: expected 200, got {status} with {body}"
        );
        let again = fixture.read_session(case, &job_id, &session_id).await;
        assert_eq!(
            again.get("updatedAt"),
            asked.get("updatedAt"),
            "case {case:?} with {row}: expected the session to keep the instant of the call \
             that asked, got {again}"
        );
        assert_eq!(
            string_at(&again, "targetLifecycleStatus"),
            TARGET_ENDED,
            "case {case:?} with {row}: expected the target to stand, got {again}"
        );
    }
}

#[tokio::test]
async fn a_session_that_has_ended_cannot_be_asked_again() {
    // The rule: a session at the end of its life is refused with the status it is in, whether
    // it ended because its worker finished everything it held or because a caller asked it to.
    let case = "a session its worker finished";
    let fixture = Fixture::new("update-session-ended").await;
    let job_id = fixture.job("Render", 1).await;
    let (session_id, held) = fixture.handed(case, &job_id).await;
    // The worker reports the one task finished, which is what ends the session.
    fixture.poll(case, finished(&held[0])).await;
    let session = fixture.ended_session(case, &job_id, &session_id).await;
    assert!(
        session.get("targetLifecycleStatus").is_none(),
        "case {case:?}: expected no target on a session nothing asked to end, got {session}"
    );

    let (status, body) = fixture.ask(&job_id, &session_id, TARGET_ENDED).await;
    assert_eq!(
        (status, error_code(&body), string_at(&body, "message")),
        (
            409,
            "ConflictException".to_string(),
            "Session is in ENDED status and cannot be updated.".to_string(),
        ),
        "case {case:?}: expected the ended session to be refused, got {status} with {body}"
    );
    assert_eq!(
        (
            string_at(&body, "resourceId"),
            string_at(&body, "resourceType"),
            string_at(&body, "reason"),
        ),
        (
            session_id.clone(),
            "session".to_string(),
            "STATUS_CONFLICT".to_string(),
        ),
        "case {case:?}: expected the session to be named as the resource in conflict, got {body}"
    );

    // The same refusal for a session a caller ended: the end is the end, however it was
    // reached.
    let case = "a session a caller ended";
    let job_id = fixture.job("Render", 1).await;
    let (session_id, _) = fixture.handed(case, &job_id).await;
    fixture.ask_ok(case, &job_id, &session_id).await;
    fixture.ended_session(case, &job_id, &session_id).await;
    let (status, body) = fixture.ask(&job_id, &session_id, TARGET_ENDED).await;
    assert_eq!(
        (status, error_code(&body), string_at(&body, "message")),
        (
            409,
            "ConflictException".to_string(),
            "Session is in ENDED status and cannot be updated.".to_string(),
        ),
        "case {case:?}: expected the ended session to be refused, got {status} with {body}"
    );
}

#[tokio::test]
async fn each_level_of_the_path_this_emulator_does_not_hold_is_reported_as_itself() {
    let case = "addressing";
    let fixture = Fixture::new("update-session-addressing").await;
    let job_id = fixture.job("Render", 1).await;
    let (session_id, _) = fixture.handed(case, &job_id).await;
    // A second job of the same queue, which that session does not hang off: the model reaches
    // a session only through its own job's path.
    let other_job_id = fixture.job("Other", 1).await;

    let absent_farm = absent_id("farm", "00000000000000000000000000000001");
    let absent_queue = absent_id("queue", "00000000000000000000000000000002");
    let absent_job = absent_id("job", "00000000000000000000000000000003");
    let absent_session = absent_id("session", "00000000000000000000000000000004");

    // The rule, over every level of the path a session hangs off, plus the session of another
    // job of the queue the request does hold.
    let rows: Vec<(&str, String, String, String, String, &str, String)> = vec![
        (
            "unknown farm",
            absent_farm.clone(),
            fixture.queue_id.clone(),
            job_id.clone(),
            session_id.clone(),
            "farm",
            absent_farm.clone(),
        ),
        (
            "unknown queue",
            fixture.farm_id.clone(),
            absent_queue.clone(),
            job_id.clone(),
            session_id.clone(),
            "queue",
            absent_queue.clone(),
        ),
        (
            "unknown job",
            fixture.farm_id.clone(),
            fixture.queue_id.clone(),
            absent_job.clone(),
            session_id.clone(),
            "job",
            absent_job.clone(),
        ),
        (
            "unknown session",
            fixture.farm_id.clone(),
            fixture.queue_id.clone(),
            job_id.clone(),
            absent_session.clone(),
            "session",
            absent_session.clone(),
        ),
        (
            "a session the job never had",
            fixture.farm_id.clone(),
            fixture.queue_id.clone(),
            other_job_id.clone(),
            session_id.clone(),
            "session",
            session_id.clone(),
        ),
    ];

    for (row, farm_id, queue_id, job, session, resource_type, resource_id) in rows {
        let (status, body) = fixture
            .ask_under(&farm_id, &queue_id, &job, &session, TARGET_ENDED)
            .await;
        assert_eq!(
            (status, error_code(&body), string_at(&body, "message")),
            (
                404,
                "ResourceNotFoundException".to_string(),
                not_found_message(resource_type, &resource_id),
            ),
            "case {row:?}: expected a 404 naming the {resource_type} it does not hold, got \
             {status} with {body}"
        );
        assert_eq!(
            (
                string_at(&body, "resourceId"),
                string_at(&body, "resourceType"),
            ),
            (resource_id.clone(), resource_type.to_string()),
            "case {row:?}: expected the missing level to be named in the members, got {body}"
        );
    }

    // The session the refused calls named is untouched: nothing was asked of it.
    let session = fixture.read_session(case, &job_id, &session_id).await;
    assert!(
        session.get("targetLifecycleStatus").is_none(),
        "case {case:?}: expected a refused ask to leave the session alone, got {session}"
    );
    assert_eq!(
        string_at(&session, "lifecycleStatus"),
        "STARTED",
        "case {case:?}: expected a refused ask to leave the session alone, got {session}"
    );
}
