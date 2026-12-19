// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListSessions`.
//!
//! The rules under test:
//!
//! * a listing of a job's sessions reports every session stored under the job in its path and
//!   no other job's, each summary carrying what the stored session carries — the same values
//!   `GetSession` reports for every member the two shapes share;
//! * a listed session carries where its own lifecycle stands: `STARTED` and no `endedAt`
//!   while its worker is still working through it, `ENDED` with the instant it finished once
//!   the worker has reported everything it held;
//! * paging hands back every session exactly once in at most `maxResults` per page, in one
//!   stable order, and stops handing back a token at the end; an unknown token and a
//!   `maxResults` outside its modeled range are both a 400 `ValidationException`;
//! * a session hangs off the job it runs, a job off its queue and a queue off its farm, so a
//!   listing naming a level this emulator does not hold is a 404 `ResourceNotFoundException`
//!   naming that level, and a job nothing has been scheduled onto lists no session;
//! * listing is a read: a second call answers the same.
//!
//! The harness (`Emulator`) and the fleet, worker and job-template helpers are the ones the
//! other suites drive the service with, so these tests go through routing, deserialization,
//! constraint validation, the handler and serialization, exactly as the router does in
//! production.

use std::time::{Duration, Instant};

use aws_smithy_types::date_time::Format;
use aws_smithy_types::DateTime;
use serde_json::{json, Map, Value};

use crate::farm_queue_job::{absent_id, error_code, string_at, Emulator};
use crate::fleet::create_fleet;
use crate::get_session_action::template;
use crate::worker::started_worker;

/// Modeled `@range` bounds of `MaxResults`, the target of `maxResults` (`range 1..100`,
/// default 100), from `smithy_query(query="operation", operation="ListSessions")`.
const MIN_MAX_RESULTS: i64 = 1;
const MAX_MAX_RESULTS: i64 = 100;

/// How long a test waits for a condition the clock owes before it gives up.
///
/// Generous on purpose: every wait here polls for the CONDITION and returns as soon as it
/// holds, so this bounds only a run in which the emulator never gets there.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop waits between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// The `specificationVersion` an Open Job Description job template carries, as the
/// single-step helper this suite also drives the service with spells it
/// (`crate::get_session_action::template`).
const JOB_TEMPLATE_VERSION: &str = "jobtemplate-2023-09";

/// A job template declaring one step per entry of `steps`, each holding that entry's number
/// of tasks.
///
/// One session runs the tasks of ONE step, so a job of several steps is what gives a job
/// several sessions; the one-step case is `crate::get_session_action::template`, which the
/// rows that need a single session use as it stands.
fn stepped_template(name: &str, steps: &[(&str, i64)]) -> String {
    json!({
        "specificationVersion": JOB_TEMPLATE_VERSION,
        "name": name,
        "steps": steps
            .iter()
            .map(|(step, tasks)| json!({
                "name": step,
                "parameterSpace": {"taskParameterDefinitions": [{
                    "name": "Frame",
                    "type": "INT",
                    "range": (1..=*tasks).collect::<Vec<i64>>(),
                }]},
                "script": {"actions": {"onRun": {
                    "command": "echo",
                    "args": ["{{Task.Param.Frame}}"],
                }}},
            }))
            .collect::<Vec<Value>>(),
    })
    .to_string()
}

/// Collection path of a job's sessions, from
/// `smithy_query(query="operation", operation="ListSessions")`:
/// `GET /2023-10-12/farms/{farmId}/queues/{queueId}/jobs/{jobId}/sessions`.
fn list_path(farm_id: &str, queue_id: &str, job_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs/{job_id}/sessions")
}

/// A farm with one queue and one fleet scheduling its work, so a worker of that fleet is
/// handed sessions of that queue's jobs.
struct Scheduled {
    emulator: Emulator,
    farm_id: String,
    queue_id: String,
    fleet_id: String,
}

impl Scheduled {
    /// Build the farm, queue, fleet and association every test below needs.
    async fn new(name: &str) -> Self {
        let emulator = Emulator::new();
        let farm_id = emulator.farm(name).await;
        let queue_id = emulator.queue(&farm_id, name).await;
        let fleet_id = create_fleet(&emulator, &farm_id, name).await;
        let scheduled = Self {
            emulator,
            farm_id,
            queue_id,
            fleet_id,
        };
        let (status, body) = scheduled
            .emulator
            .call(
                "PUT",
                &format!(
                    "/2023-10-12/farms/{}/queue-fleet-associations",
                    scheduled.farm_id
                ),
                Some(json!({"queueId": scheduled.queue_id, "fleetId": scheduled.fleet_id})),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateQueueFleetAssociation: expected 200, got {status} with {body}"
        );
        scheduled
    }

    /// A worker of this fixture's fleet, registered and reported STARTED.
    async fn worker(&self) -> String {
        started_worker(&self.emulator, &self.farm_id, &self.fleet_id).await
    }

    /// Create a job from `template` at `priority` under this fixture's queue.
    ///
    /// The create answers 200, the status the recorded wire answers a minted job with and
    /// the one every other create of this API answers with — not the stale 201 the on-disk
    /// model's `@http` binding for `CreateJob` still declares (see `SUCCESS_STATUS` in
    /// `src/ops/create_job.rs`, which the other suites of this crate assert alike).
    async fn job(&self, name: &str, template: String, priority: i64) -> String {
        let (status, created) = self
            .emulator
            .post(
                &format!(
                    "/2023-10-12/farms/{}/queues/{}/jobs",
                    self.farm_id, self.queue_id
                ),
                json!({
                    "template": template,
                    "templateType": "JSON",
                    "priority": priority,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateJob {name}: expected 200, got {status} with {created}"
        );
        string_at(&created, "jobId")
    }

    /// One `UpdateWorkerSchedule` poll for `worker_id` carrying `reported`, which must
    /// succeed.
    async fn poll(&self, case: &str, worker_id: &str, reported: Map<String, Value>) -> Value {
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
                    "/2023-10-12/farms/{}/fleets/{}/workers/{worker_id}/schedule",
                    self.farm_id, self.fleet_id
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

    /// Drive `worker_id` until `job_id` has been handed `want` distinct sessions, and answer
    /// their ids.
    ///
    /// The worker reports every action it was handed as finished on its FOLLOWING poll, which
    /// is what ends a session whose step holds no further task and frees the worker for the
    /// next one; with `finish` set this keeps going until the worker holds no action at all,
    /// so every session it was handed has ended by the time this returns. A job becomes
    /// schedulable by the clock, so this waits for the CONDITION rather than for a span.
    async fn handed_sessions(
        &self,
        case: &str,
        worker_id: &str,
        job_id: &str,
        want: usize,
        finish: bool,
    ) -> Vec<String> {
        let deadline = Instant::now() + CONDITION_DEADLINE;
        let mut seen: Vec<String> = Vec::new();
        let mut reported = Map::new();
        loop {
            let response = self.poll(case, worker_id, reported).await;
            reported = Map::new();
            let assigned = response
                .get("assignedSessions")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            for (session_id, session) in &assigned {
                if string_at(session, "jobId") == job_id && !seen.contains(session_id) {
                    seen.push(session_id.clone());
                }
                for action in session
                    .get("sessionActions")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    reported.insert(
                        string_at(action, "sessionActionId"),
                        json!({"completedStatus": "SUCCEEDED", "processExitCode": 0}),
                    );
                }
            }
            if seen.len() >= want && (!finish || reported.is_empty()) {
                return seen;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {want} sessions of {job_id} (finished: {finish}) before \
                 the deadline, got {seen:?}"
            );
            if reported.is_empty() {
                ::tokio::time::sleep(POLL_PAUSE).await;
            }
        }
    }

    /// `ListSessions` for one job of this fixture's queue, with `query` appended.
    async fn list(&self, job_id: &str, query: &str) -> (u16, Value) {
        self.emulator
            .get(&format!(
                "{}{query}",
                list_path(&self.farm_id, &self.queue_id, job_id)
            ))
            .await
    }

    /// `ListSessions` for one job, which must succeed, and its `sessions` array.
    async fn list_ok(&self, case: &str, job_id: &str, query: &str) -> (Value, Vec<Value>) {
        let (status, body) = self.list(job_id, query).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListSessions to answer 200, got {status} with {body}"
        );
        let sessions = sessions_of(case, &body);
        (body, sessions)
    }

    /// `GetSession` for one session of this fixture's queue, which must succeed.
    async fn read_session(&self, case: &str, job_id: &str, session_id: &str) -> Value {
        let (status, body) = self
            .emulator
            .get(&format!(
                "/2023-10-12/farms/{}/queues/{}/jobs/{job_id}/sessions/{session_id}",
                self.farm_id, self.queue_id
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetSession {session_id} to answer 200, got {status} with \
             {body}"
        );
        body
    }

    /// Walk every page of the listing for `job_id` at `max_results` and answer the session
    /// ids in the order they were handed back.
    async fn page_all(&self, case: &str, job_id: &str, max_results: i64) -> Vec<String> {
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let query = match &token {
                Some(token) => format!("?maxResults={max_results}&nextToken={token}"),
                None => format!("?maxResults={max_results}"),
            };
            let (body, page) = self.list_ok(case, job_id, &query).await;
            assert!(
                page.len() as i64 <= max_results,
                "case {case:?}: expected at most {max_results} sessions on a page, got {}",
                page.len()
            );
            for item in &page {
                seen.push(string_at(item, "sessionId"));
            }
            pages += 1;
            assert!(
                pages <= seen.len() + 2,
                "case {case:?}: paging did not terminate after {pages} pages"
            );
            match body.get("nextToken").and_then(Value::as_str) {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
        }
        seen
    }
}

/// The `sessions` array of a successful answer.
fn sessions_of(case: &str, body: &Value) -> Vec<Value> {
    body["sessions"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a sessions list in {body}"))
        .clone()
}

/// The members a `SessionSummary` and a `GetSession` answer SHARE, from
/// `smithy_query(query="shape", shape="SessionSummary")`, as comparable values: an absent
/// optional member is `Value::Null` here.
fn shared_members(item: &Value) -> Vec<(&'static str, Value)> {
    [
        "sessionId",
        "fleetId",
        "workerId",
        "startedAt",
        "lifecycleStatus",
        "endedAt",
        "targetLifecycleStatus",
        "updatedAt",
        "updatedBy",
    ]
    .into_iter()
    .map(|member| (member, item.get(member).cloned().unwrap_or(Value::Null)))
    .collect()
}

/// The session the listing of `job_id` reports under `session_id`.
fn listed<'a>(case: &str, items: &'a [Value], session_id: &str) -> &'a Value {
    items
        .iter()
        .find(|item| string_at(item, "sessionId") == session_id)
        .unwrap_or_else(|| panic!("case {case:?}: expected {session_id} among {items:?}"))
}

/// The instant `member` of `item` names, in epoch seconds.
///
/// Compared as instants rather than as text: the modelled `@timestampFormat("date-time")`
/// string carries sub-second precision, so ordering is a question for the date-time parser
/// every SDK reads these members with (`date_time_wire_form` owns the form itself).
///
/// `pub(crate)` because the sibling listing suites assert the same ordering over the same
/// members: one reading of a reported instant for all of them, not one per suite.
pub(crate) fn instant_of(case: &str, item: &Value, member: &str) -> f64 {
    let text = string_at(item, member);
    DateTime::from_str(&text, Format::DateTime)
        .unwrap_or_else(|error| {
            panic!("case {case:?}: {member} = {text:?} must be an RFC 3339 date-time: {error}")
        })
        .as_secs_f64()
}

#[tokio::test]
async fn a_listing_reports_every_session_of_the_job_in_its_path_only() {
    let scheduled = Scheduled::new("sessions-of-a-job").await;
    let worker_id = scheduled.worker().await;

    // The rule, over jobs of one queue holding different numbers of sessions: a job of three
    // steps, whose worker ran each step in a session of its own, a job of one step the worker
    // is still working on, and a job nothing has been scheduled onto yet.
    let busy_job = scheduled
        .job(
            "busy",
            stepped_template("Busy", &[("First", 1), ("Second", 2), ("Third", 1)]),
            100,
        )
        .await;
    let busy = scheduled
        .handed_sessions("three sessions of one job", &worker_id, &busy_job, 3, true)
        .await;
    let one_job = scheduled
        .job("one", template("One", 1), 50)
        .await;
    let one = scheduled
        .handed_sessions("one session of one job", &worker_id, &one_job, 1, false)
        .await;
    // Created last and polled for by nobody, so the scheduler has placed nothing on it.
    let idle_job = scheduled.job("idle", template("Idle", 1), 1).await;

    let rows: Vec<(&str, String, Vec<String>)> = vec![
        ("a job of three steps run in turn", busy_job.clone(), busy),
        ("a job one worker is working on", one_job.clone(), one),
        ("a job nothing was scheduled onto", idle_job.clone(), vec![]),
    ];
    for (case, job_id, handed) in &rows {
        let (body, items) = scheduled.list_ok(case, job_id, "").await;
        let mut got: Vec<String> = items
            .iter()
            .map(|item| string_at(item, "sessionId"))
            .collect();
        let mut want = handed.clone();
        got.sort();
        want.sort();
        assert_eq!(
            got, want,
            "case {case:?}: expected exactly this job's sessions {want:?}, got {got:?} in {body}"
        );
        assert!(
            body.get("nextToken").is_none(),
            "case {case:?}: expected no nextToken on a complete page, got {body}"
        );

        // The listing is in one order, oldest session first: every row starts no earlier
        // than the row before it.
        let started: Vec<f64> = items
            .iter()
            .map(|item| instant_of(case, item, "startedAt"))
            .collect();
        assert!(
            started.windows(2).all(|pair| pair[0] <= pair[1]),
            "case {case:?}: expected the sessions oldest first, got {started:?}"
        );

        for session_id in handed {
            let item = listed(case, &items, session_id);
            // Modelled `@timestampFormat("date-time")`: an RFC 3339 string, never the
            // protocol-default epoch number (`date_time_wire_form` owns that rule).
            assert!(
                string_at(item, "startedAt").contains('T'),
                "case {case:?}: expected startedAt as an RFC 3339 string, got {item}"
            );
            // Each summary names the fleet and the worker running the session, and the
            // worker it names is one of this fleet's.
            assert_eq!(
                string_at(item, "fleetId"),
                scheduled.fleet_id,
                "case {case:?}: expected the summary to name the fleet of the session, got {item}"
            );
            assert_eq!(
                string_at(item, "workerId"),
                worker_id,
                "case {case:?}: expected the summary to name the worker running the session, got \
                 {item}"
            );
            // Nothing has asked these sessions to reach a lifecycle of their own and no
            // caller has updated one, so those members are left out rather than invented;
            // the instant the worker's own report stamped, where it holds, is no earlier
            // than the session's start.
            for member in ["targetLifecycleStatus", "updatedBy"] {
                assert!(
                    item.get(member).is_none(),
                    "case {case:?}: expected no {member} on a session no caller updated, got \
                     {item}"
                );
            }
            if item.get("updatedAt").is_some() {
                assert!(
                    instant_of(case, item, "updatedAt")
                        >= instant_of(case, item, "startedAt"),
                    "case {case:?}: expected updatedAt no earlier than startedAt, got {item}"
                );
            }

            // A summary is the stored session, so every member it shares with `GetSession`
            // agrees.
            let read = scheduled.read_session(case, job_id, session_id).await;
            assert_eq!(
                shared_members(item),
                shared_members(&read),
                "case {case:?}: expected the summary to agree with GetSession, got {item} against \
                 {read}"
            );
        }

        // A read does not change what the next reader sees.
        let (again, _) = scheduled.list_ok(case, job_id, "").await;
        assert_eq!(
            again, body,
            "case {case:?}: a second listing answered differently, got {again} after {body}"
        );
    }

    // No job's listing carries another job's sessions.
    for (case, job_id, handed) in &rows {
        let (_, items) = scheduled.list_ok(case, job_id, "").await;
        for (other_case, other_job, other_handed) in &rows {
            if other_job == job_id {
                continue;
            }
            for session_id in other_handed {
                assert!(
                    !items
                        .iter()
                        .any(|item| &string_at(item, "sessionId") == session_id),
                    "case {case:?}: expected {session_id} of {other_case:?} to be absent from \
                     {job_id}'s listing, got {items:?}"
                );
            }
        }
        assert_eq!(
            items.len(),
            handed.len(),
            "case {case:?}: expected {} sessions, got {items:?}",
            handed.len()
        );
    }
}

#[tokio::test]
async fn a_listed_session_carries_the_lifecycle_the_stored_session_is_in() {
    let scheduled = Scheduled::new("session-lifecycle").await;
    let worker_id = scheduled.worker().await;
    // Two steps, so the worker runs the first in one session and the second in another: the
    // listing then carries one session of each lifecycle at once.
    let job_id = scheduled
        .job(
            "lifecycle",
            stepped_template("Lifecycle", &[("First", 1), ("Second", 1)]),
            50,
        )
        .await;

    // The rule, over the two lifecycles a session of this emulator passes through: it is
    // STARTED from the moment the scheduler assigns it, and ENDED once its worker has
    // reported everything it held — the row that is the assignment, then the row that is its
    // end.
    let case = "a session the worker is working on";
    let handed = scheduled
        .handed_sessions(case, &worker_id, &job_id, 1, false)
        .await;
    let session_id = handed
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected a session of {job_id}"))
        .clone();

    let (body, items) = scheduled.list_ok(case, &job_id, "").await;
    let item = listed(case, &items, &session_id);
    assert_eq!(
        string_at(item, "lifecycleStatus"),
        "STARTED",
        "case {case:?}: expected a session its worker is working on to be STARTED, got {body}"
    );
    assert!(
        item.get("endedAt").is_none(),
        "case {case:?}: expected no endedAt on a session that has not ended, got {item}"
    );
    let started_at = string_at(item, "startedAt");
    assert_eq!(
        shared_members(item),
        shared_members(&scheduled.read_session(case, &job_id, &session_id).await),
        "case {case:?}: expected the summary to agree with GetSession, got {item}"
    );

    // The worker reports the first step's work finished, which is what ends that session and
    // frees it for the next step's.
    let case = "the session after its end";
    let ended = scheduled
        .handed_sessions(case, &worker_id, &job_id, 2, false)
        .await;
    assert!(
        ended.contains(&session_id) && ended.len() == 2,
        "case {case:?}: expected the first session and one more of {job_id}, got {ended:?}"
    );

    let (body, items) = scheduled.list_ok(case, &job_id, "").await;
    let item = listed(case, &items, &session_id);
    assert_eq!(
        string_at(item, "lifecycleStatus"),
        "ENDED",
        "case {case:?}: expected the finished session to be ENDED, got {body}"
    );
    assert!(
        string_at(item, "endedAt").contains('T'),
        "case {case:?}: expected endedAt as an RFC 3339 string on an ended session, got {item}"
    );
    // The session is the same one: when it started did not move, and the instant it ended is
    // no earlier than that.
    assert_eq!(
        string_at(item, "startedAt"),
        started_at,
        "case {case:?}: expected startedAt to stay as it was, got {item}"
    );
    assert!(
        instant_of(case, item, "endedAt") >= instant_of(case, item, "startedAt"),
        "case {case:?}: expected the session to end no earlier than it started, got {item}"
    );
    assert_eq!(
        shared_members(item),
        shared_members(&scheduled.read_session(case, &job_id, &session_id).await),
        "case {case:?}: expected the ended summary to agree with GetSession, got {item}"
    );

    // The session the worker moved on to is listed beside it, STARTED and unfinished: the two
    // lifecycles stand side by side in the one listing, oldest first.
    let next_id = ended
        .iter()
        .find(|id| *id != &session_id)
        .unwrap_or_else(|| panic!("case {case:?}: expected a second session in {ended:?}"))
        .clone();
    let next = listed(case, &items, &next_id);
    assert_eq!(
        (
            string_at(next, "lifecycleStatus"),
            next.get("endedAt").is_some()
        ),
        ("STARTED".to_string(), false),
        "case {case:?}: expected the session the worker moved on to to be STARTED and unfinished, \
         got {next}"
    );
    assert_eq!(
        items
            .iter()
            .map(|item| string_at(item, "sessionId"))
            .collect::<Vec<String>>(),
        vec![session_id.clone(), next_id.clone()],
        "case {case:?}: expected the ended session before the one that started after it, got \
         {body}"
    );
}

#[tokio::test]
async fn a_listing_pages_over_every_session_exactly_once() {
    let scheduled = Scheduled::new("paging-sessions").await;
    // A job of four steps: its worker runs each step in a session of its own, so the job holds
    // four sessions and the page sizes below divide the set evenly, unevenly and exceed it.
    let worker_id = scheduled.worker().await;
    let job_id = scheduled
        .job(
            "paging",
            stepped_template(
                "Paging",
                &[("First", 1), ("Second", 1), ("Third", 1), ("Fourth", 1)],
            ),
            50,
        )
        .await;
    let handed = scheduled
        .handed_sessions("paging", &worker_id, &job_id, 4, false)
        .await;
    let mut want = handed.clone();
    want.sort();

    for max_results in [MIN_MAX_RESULTS, 2, 3, 4, MAX_MAX_RESULTS] {
        let case = format!("maxResults {max_results}");
        let seen = scheduled.page_all(&case, &job_id, max_results).await;
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(
            sorted, want,
            "case {case:?}: expected every session exactly once, got {seen:?}"
        );
        // Paging order is stable, so the same walk at the same page size repeats itself.
        let again = scheduled.page_all(&case, &job_id, max_results).await;
        assert_eq!(
            again, seen,
            "case {case:?}: expected a stable paging order, got {again:?} after {seen:?}"
        );
    }

    // Every page size walks the set in the one order the unpaged listing reports.
    let (_, items) = scheduled.list_ok("default page", &job_id, "").await;
    let default_order: Vec<String> = items
        .iter()
        .map(|item| string_at(item, "sessionId"))
        .collect();
    for max_results in [MIN_MAX_RESULTS, 3, MAX_MAX_RESULTS] {
        let case = format!("order at maxResults {max_results}");
        let seen = scheduled.page_all(&case, &job_id, max_results).await;
        assert_eq!(
            seen, default_order,
            "case {case:?}: expected the same order as the unpaged listing {default_order:?}, got \
             {seen:?}"
        );
    }

    // The rule: `maxResults` stays inside its modeled range, so a value outside it is a 400
    // ValidationException rather than a page. The values AT the published bounds are walked
    // by the table above.
    let refused: Vec<(&str, i64)> = vec![
        ("one below the modeled minimum", MIN_MAX_RESULTS - 1),
        ("one above the modeled maximum", MAX_MAX_RESULTS + 1),
    ];
    for (case, max_results) in refused {
        let (status, body) = scheduled
            .list(&job_id, &format!("?maxResults={max_results}"))
            .await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ValidationException".to_string()),
            "case {case:?}: expected a 400 ValidationException, got {status} with {body}"
        );
    }

    // An unknown token is a client error, not an empty page.
    let unknown = absent_id("session", "00000000000000000000000000000061");
    let (status, body) = scheduled
        .list(&job_id, &format!("?nextToken={unknown}"))
        .await;
    assert_eq!(
        (status, error_code(&body)),
        (400, "ValidationException".to_string()),
        "unknown nextToken: expected a 400 ValidationException, got {status} with {body}"
    );
}

#[tokio::test]
async fn a_listing_is_reached_only_through_its_own_farm_queue_and_job() {
    let scheduled = Scheduled::new("reached-sessions").await;
    let worker_id = scheduled.worker().await;
    let job_id = scheduled.job("reached", template("Reached", 1), 50).await;
    let handed = scheduled
        .handed_sessions("reached", &worker_id, &job_id, 1, false)
        .await;

    // A second queue of the same farm, which holds none of the first queue's jobs.
    let other_queue_id = scheduled.emulator.queue(&scheduled.farm_id, "sibling").await;
    let absent_farm = absent_id("farm", "00000000000000000000000000000062");
    let absent_queue = absent_id("queue", "00000000000000000000000000000063");
    let absent_job = absent_id("job", "00000000000000000000000000000064");
    let rows: Vec<(&str, String, String, String, &str, String)> = vec![
        (
            "an unheld farm",
            absent_farm.clone(),
            scheduled.queue_id.clone(),
            job_id.clone(),
            "farm",
            absent_farm.clone(),
        ),
        (
            "an unheld queue",
            scheduled.farm_id.clone(),
            absent_queue.clone(),
            job_id.clone(),
            "queue",
            absent_queue.clone(),
        ),
        (
            "a job this emulator never created",
            scheduled.farm_id.clone(),
            scheduled.queue_id.clone(),
            absent_job.clone(),
            "job",
            absent_job.clone(),
        ),
        (
            "a job of another queue of the same farm",
            scheduled.farm_id.clone(),
            other_queue_id.clone(),
            job_id.clone(),
            "job",
            job_id.clone(),
        ),
    ];
    for (case, farm, queue, job, resource_type, resource_id) in rows {
        let (status, body) = scheduled
            .emulator
            .get(&list_path(&farm, &queue, &job))
            .await;
        assert_eq!(
            (
                status,
                error_code(&body),
                string_at(&body, "resourceType"),
                string_at(&body, "resourceId"),
            ),
            (
                404,
                "ResourceNotFoundException".to_string(),
                resource_type.to_string(),
                resource_id.clone(),
            ),
            "case {case:?}: expected a 404 naming what is missing, got {status} with {body}"
        );
    }

    // The session is still listed under its own job's path: the refused listings changed
    // nothing.
    let (body, items) = scheduled.list_ok("its own path", &job_id, "").await;
    assert_eq!(
        items
            .iter()
            .map(|item| string_at(item, "sessionId"))
            .collect::<Vec<String>>(),
        handed,
        "expected the job's own session to still be listed, got {body}"
    );
}
