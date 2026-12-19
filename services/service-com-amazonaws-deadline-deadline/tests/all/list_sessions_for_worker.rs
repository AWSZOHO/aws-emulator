// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListSessionsForWorker`.
//!
//! The rules under test:
//!
//! * a listing of a worker's sessions reports the sessions the scheduler assigned to the
//!   worker in its path and no other worker's, each summary carrying what the stored session
//!   carries — the same values `GetSession` reports for every member the two shapes share;
//! * paging hands back every session exactly once in at most `maxResults` per page, in one
//!   stable order, and stops handing back a token at the end; an unknown token and a
//!   `maxResults` outside its modeled range are both a 400 `ValidationException`;
//! * a session hangs off the worker it was assigned to, a worker off its fleet and a fleet
//!   off its farm, so a listing naming a level this emulator does not hold is a 404
//!   `ResourceNotFoundException` naming that level, and a worker holding no session lists
//!   none;
//! * listing is a read: a second call answers the same.
//!
//! The harness (`Emulator`) and the fleet, worker and job-template helpers are the ones the
//! other suites drive the service with, so these tests go through routing, deserialization,
//! constraint validation, the handler and serialization, exactly as the router does in
//! production.

use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use crate::farm_queue_job::{absent_id, error_code, string_at, Emulator};
use crate::fleet::create_fleet;
use crate::get_session_action::template;
use crate::list_sessions::instant_of;
use crate::worker::started_worker;

/// Modeled `@range` bounds of `MaxResults`, the target of `maxResults` (`range 1..100`,
/// default 100), from `smithy_query(query="operation", operation="ListSessionsForWorker")`.
const MIN_MAX_RESULTS: i64 = 1;
const MAX_MAX_RESULTS: i64 = 100;

/// How long a test waits for a condition the clock owes before it gives up.
///
/// Generous on purpose: every wait here polls for the CONDITION and returns as soon as it
/// holds, so this bounds only a run in which the emulator never gets there.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop waits between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// Collection path of a worker's sessions, from
/// `smithy_query(query="operation", operation="ListSessionsForWorker")`:
/// `GET /2023-10-12/farms/{farmId}/fleets/{fleetId}/workers/{workerId}/sessions`.
fn list_path(farm_id: &str, fleet_id: &str, worker_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/fleets/{fleet_id}/workers/{worker_id}/sessions")
}

/// One session the scheduler handed a worker: its id and the job it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Handed {
    session_id: String,
    job_id: String,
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

    /// Create a job of one step holding `tasks` tasks under this fixture's queue.
    ///
    /// The create answers 200, the status the recorded wire answers a minted job with and
    /// the one every other create of this API answers with — not the stale 201 the on-disk
    /// model's `@http` binding for `CreateJob` still declares (see `SUCCESS_STATUS` in
    /// `src/ops/create_job.rs`, which the other suites of this crate assert alike).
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
        // 200, the status this service answers a create that minted a job with: the
        // on-disk model's `@http` code for `CreateJob` is stale and the recorded wire
        // answers 200, which is what the handler serves
        // (`crate::ops::create_job`'s `SUCCESS_STATUS`) and what every other suite of
        // this crate expects of a create.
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

    /// Drive `worker_id` until the scheduler has handed it `want` distinct sessions, and
    /// answer them in the order they were handed out.
    ///
    /// The worker reports each batch of actions finished on the FOLLOWING poll, which is what
    /// frees it for the next job's session — so every session but the last is ended by the
    /// time this returns and the last one is still open. A job becomes schedulable by the
    /// clock, so this waits for the CONDITION rather than for a span.
    async fn handed_sessions(&self, case: &str, worker_id: &str, want: usize) -> Vec<Handed> {
        let deadline = Instant::now() + CONDITION_DEADLINE;
        let mut seen: Vec<Handed> = Vec::new();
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
                let handed = Handed {
                    session_id: session_id.clone(),
                    job_id: string_at(session, "jobId"),
                };
                if !seen.contains(&handed) {
                    seen.push(handed);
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
            if seen.len() >= want {
                return seen;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the scheduler to hand {worker_id} {want} sessions \
                 before the deadline, got {seen:?}"
            );
            if reported.is_empty() {
                ::tokio::time::sleep(POLL_PAUSE).await;
            }
        }
    }

    /// `ListSessionsForWorker` for one worker of this fixture's fleet, with `query` appended.
    async fn list(&self, worker_id: &str, query: &str) -> (u16, Value) {
        self.emulator
            .get(&format!(
                "{}{query}",
                list_path(&self.farm_id, &self.fleet_id, worker_id)
            ))
            .await
    }

    /// `ListSessionsForWorker` for one worker, which must succeed, and its `sessions` array.
    async fn list_ok(&self, case: &str, worker_id: &str, query: &str) -> (Value, Vec<Value>) {
        let (status, body) = self.list(worker_id, query).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListSessionsForWorker to answer 200, got {status} with \
             {body}"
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

    /// Walk every page of the listing for `worker_id` at `max_results` and answer the session
    /// ids in the order they were handed back.
    async fn page_all(&self, case: &str, worker_id: &str, max_results: i64) -> Vec<String> {
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0usize;
        loop {
            let query = match &token {
                Some(token) => format!("?maxResults={max_results}&nextToken={token}"),
                None => format!("?maxResults={max_results}"),
            };
            let (body, page) = self.list_ok(case, worker_id, &query).await;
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

/// The members a `WorkerSessionSummary` and a `GetSession` answer SHARE, from
/// `smithy_query(query="shape", shape="WorkerSessionSummary")`, as comparable values: an
/// absent optional member is `Value::Null` here.
fn shared_members(item: &Value) -> Vec<(&'static str, Value)> {
    [
        "sessionId",
        "startedAt",
        "lifecycleStatus",
        "endedAt",
        "targetLifecycleStatus",
    ]
    .into_iter()
    .map(|member| (member, item.get(member).cloned().unwrap_or(Value::Null)))
    .collect()
}

#[tokio::test]
async fn a_listing_reports_every_session_scheduled_onto_that_worker_only() {
    let scheduled = Scheduled::new("sessions-for-worker").await;
    // Three jobs of one task each: a worker takes one session per job, so the worker that
    // polls first works through two of them and the second worker is handed the third.
    for (name, tasks) in [("first", 1), ("second", 1), ("third", 1)] {
        scheduled.job(name, tasks).await;
    }
    let worker_id = scheduled.worker().await;
    let other_worker_id = scheduled.worker().await;

    let case = "two sessions of one worker";
    let mine = scheduled.handed_sessions(case, &worker_id, 2).await;
    let theirs = scheduled
        .handed_sessions("a session of another worker", &other_worker_id, 1)
        .await;
    assert_eq!(
        mine.len(),
        2,
        "case {case:?}: expected two sessions handed to {worker_id}, got {mine:?}"
    );

    // The rule: the listing reports the sessions of the worker in its path and no other
    // worker's. The rows are the two workers of the one fleet, each with the sessions it was
    // handed.
    let rows: Vec<(&str, String, Vec<Handed>)> = vec![
        (
            "the worker handed two sessions",
            worker_id.clone(),
            mine.clone(),
        ),
        (
            "the worker handed one session",
            other_worker_id.clone(),
            theirs.clone(),
        ),
    ];
    for (row, listed_worker, handed) in &rows {
        let (body, items) = scheduled.list_ok(row, listed_worker, "").await;
        let mut got: Vec<String> = items
            .iter()
            .map(|item| string_at(item, "sessionId"))
            .collect();
        let mut want: Vec<String> = handed
            .iter()
            .map(|handed| handed.session_id.clone())
            .collect();
        got.sort();
        want.sort();
        assert_eq!(
            got, want,
            "case {row:?}: expected exactly this worker's sessions {want:?}, got {got:?} in \
             {body}"
        );
        assert!(
            body.get("nextToken").is_none(),
            "case {row:?}: expected no nextToken on a complete page, got {body}"
        );

        // The listing is in one order, oldest session first: every row starts no earlier
        // than the row before it. Compared as INSTANTS rather than as text, because the
        // modelled `@timestampFormat("date-time")` string carries sub-second precision only
        // where there is any — so `…:54Z` and `…:54.002Z` order the one way as instants and
        // the other way as strings (`date_time_wire_form` owns the form itself).
        let started: Vec<f64> = items
            .iter()
            .map(|item| instant_of(row, item, "startedAt"))
            .collect();
        let mut ordered = started.clone();
        ordered.sort_by(f64::total_cmp);
        assert_eq!(
            started, ordered,
            "case {row:?}: expected the sessions oldest first, got {:?}",
            items
                .iter()
                .map(|item| string_at(item, "startedAt"))
                .collect::<Vec<String>>()
        );

        for handed in handed {
            let item = items
                .iter()
                .find(|item| string_at(item, "sessionId") == handed.session_id)
                .unwrap_or_else(|| panic!("case {row:?}: expected {handed:?} in {body}"));
            // Each summary names the queue and the job the session runs for.
            assert_eq!(
                (string_at(item, "queueId"), string_at(item, "jobId")),
                (scheduled.queue_id.clone(), handed.job_id.clone()),
                "case {row:?}: expected the summary to name the queue and job of the session, \
                 got {item}"
            );
            assert!(
                // Modelled `@timestampFormat("date-time")`: an RFC 3339 string, never the
                // protocol-default epoch number (`date_time_wire_form` owns that rule).
                string_at(item, "startedAt").contains('T'),
                "case {row:?}: expected startedAt as an RFC 3339 string, got {item}"
            );
            // A session whose work the worker has finished has ENDED and carries when it
            // did; one it is still working on carries neither.
            let lifecycle = string_at(item, "lifecycleStatus");
            assert!(
                ["STARTED", "ENDED"].contains(&lifecycle.as_str()),
                "case {row:?}: expected a modelled SessionLifecycleStatus, got {lifecycle:?} \
                 in {item}"
            );
            assert_eq!(
                item.get("endedAt").is_some(),
                lifecycle == "ENDED",
                "case {row:?}: expected endedAt only on a session that has ended, got {item}"
            );
            // Nothing has asked this session to reach a lifecycle of its own, so the member
            // is left out rather than invented.
            assert!(
                item.get("targetLifecycleStatus").is_none(),
                "case {row:?}: expected no targetLifecycleStatus on a session nothing asked \
                 to end, got {item}"
            );

            // A summary is the stored session, so every member it shares with `GetSession`
            // agrees.
            let read = scheduled
                .read_session(row, &handed.job_id, &handed.session_id)
                .await;
            assert_eq!(
                shared_members(item),
                shared_members(&read),
                "case {row:?}: expected the summary to agree with GetSession, got {item} \
                 against {read}"
            );
            assert_eq!(
                &string_at(&read, "workerId"),
                listed_worker,
                "case {row:?}: expected the session to belong to the worker it was listed \
                 under, got {read}"
            );
        }

        // A read does not change what the next reader sees.
        let (again, _) = scheduled.list_ok(row, listed_worker, "").await;
        assert_eq!(
            again, body,
            "case {row:?}: a second listing answered differently, got {again} after {body}"
        );
    }

    // Neither worker's listing carries the other's sessions.
    let (body, items) = scheduled.list_ok(case, &worker_id, "").await;
    for handed in &theirs {
        assert!(
            !items
                .iter()
                .any(|item| string_at(item, "sessionId") == handed.session_id),
            "case {case:?}: expected {handed:?} to be absent from {worker_id}'s listing, got \
             {body}"
        );
    }
}

#[tokio::test]
async fn a_listing_pages_over_every_session_exactly_once() {
    let scheduled = Scheduled::new("paging-sessions").await;
    // Four jobs of one task each, so the one worker is handed four sessions in turn and the
    // page sizes below divide the set evenly, unevenly and exceed it.
    for name in ["one", "two", "three", "four"] {
        scheduled.job(name, 1).await;
    }
    let worker_id = scheduled.worker().await;
    let handed = scheduled.handed_sessions("paging", &worker_id, 4).await;
    let mut want: Vec<String> = handed
        .iter()
        .map(|handed| handed.session_id.clone())
        .collect();
    want.sort();

    for max_results in [MIN_MAX_RESULTS, 2, 3, 4, MAX_MAX_RESULTS] {
        let case = format!("maxResults {max_results}");
        let seen = scheduled.page_all(&case, &worker_id, max_results).await;
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(
            sorted, want,
            "case {case:?}: expected every session exactly once, got {seen:?}"
        );
        // Paging order is stable, so the same walk at the same page size repeats itself.
        let again = scheduled.page_all(&case, &worker_id, max_results).await;
        assert_eq!(
            again, seen,
            "case {case:?}: expected a stable paging order, got {again:?} after {seen:?}"
        );
    }

    // Every page size walks the set in the one order the unpaged listing reports.
    let (_, items) = scheduled.list_ok("default page", &worker_id, "").await;
    let default_order: Vec<String> = items
        .iter()
        .map(|item| string_at(item, "sessionId"))
        .collect();
    for max_results in [MIN_MAX_RESULTS, 3, MAX_MAX_RESULTS] {
        let case = format!("order at maxResults {max_results}");
        let seen = scheduled.page_all(&case, &worker_id, max_results).await;
        assert_eq!(
            seen, default_order,
            "case {case:?}: expected the same order as the unpaged listing \
             {default_order:?}, got {seen:?}"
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
            .list(&worker_id, &format!("?maxResults={max_results}"))
            .await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ValidationException".to_string()),
            "case {case:?}: expected a 400 ValidationException, got {status} with {body}"
        );
    }

    // An unknown token is a client error, not an empty page.
    let unknown = absent_id("session", "00000000000000000000000000000051");
    let (status, body) = scheduled
        .list(&worker_id, &format!("?nextToken={unknown}"))
        .await;
    assert_eq!(
        (status, error_code(&body)),
        (400, "ValidationException".to_string()),
        "unknown nextToken: expected a 400 ValidationException, got {status} with {body}"
    );
}

#[tokio::test]
async fn a_listing_is_reached_only_through_its_own_farm_fleet_and_worker() {
    let scheduled = Scheduled::new("reached-sessions").await;
    scheduled.job("reached", 1).await;
    let worker_id = scheduled.worker().await;
    let idle_worker_id = scheduled.worker().await;
    let handed = scheduled.handed_sessions("reached", &worker_id, 1).await;

    // A worker the scheduler has handed nothing lists no session at all, rather than
    // failing.
    let (body, items) = scheduled.list_ok("an idle worker", &idle_worker_id, "").await;
    assert!(
        items.is_empty() && body.get("nextToken").is_none(),
        "expected an idle worker to list no session, got {body}"
    );

    // A second fleet of the same farm, whose own worker shares nothing with the first
    // fleet's.
    let other_fleet_id = create_fleet(&scheduled.emulator, &scheduled.farm_id, "sibling").await;
    let absent_farm = absent_id("farm", "00000000000000000000000000000052");
    let absent_fleet = absent_id("fleet", "00000000000000000000000000000053");
    let absent_worker = absent_id("worker", "00000000000000000000000000000054");
    let rows: Vec<(&str, String, String, String, &str, String)> = vec![
        (
            "an unheld farm",
            absent_farm.clone(),
            scheduled.fleet_id.clone(),
            worker_id.clone(),
            "farm",
            absent_farm.clone(),
        ),
        (
            "an unheld fleet",
            scheduled.farm_id.clone(),
            absent_fleet.clone(),
            worker_id.clone(),
            "fleet",
            absent_fleet.clone(),
        ),
        (
            "a worker this emulator never registered",
            scheduled.farm_id.clone(),
            scheduled.fleet_id.clone(),
            absent_worker.clone(),
            "worker",
            absent_worker.clone(),
        ),
        (
            "a worker of another fleet of the same farm",
            scheduled.farm_id.clone(),
            other_fleet_id.clone(),
            worker_id.clone(),
            "worker",
            worker_id.clone(),
        ),
    ];
    for (case, farm, fleet, worker, resource_type, resource_id) in rows {
        let (status, body) = scheduled
            .emulator
            .get(&list_path(&farm, &fleet, &worker))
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

    // The session is still listed under its own worker's path: the refused listings changed
    // nothing.
    let (body, items) = scheduled.list_ok("its own path", &worker_id, "").await;
    assert_eq!(
        items
            .iter()
            .map(|item| string_at(item, "sessionId"))
            .collect::<Vec<String>>(),
        handed
            .iter()
            .map(|handed| handed.session_id.clone())
            .collect::<Vec<String>>(),
        "expected the worker's own session to still be listed, got {body}"
    );
}
