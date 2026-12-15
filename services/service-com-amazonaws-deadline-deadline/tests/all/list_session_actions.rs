// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `ListSessionActions`.
//!
//! The rules under test:
//!
//! * a listing of a job's session actions reports every action the scheduler handed that
//!   job's workers and nothing else, each summary carrying what the stored action carries —
//!   the same values `GetSessionAction` reports for every member the two shapes share,
//!   including the definition of the work, in whichever member of the summary union that work
//!   belongs to;
//! * what the worker reports through `UpdateWorkerSchedule` is what the listing then reports,
//!   so an action is listed as `ASSIGNED` until its worker says anything, `RUNNING` while it
//!   is working on it and in the status the worker finally reported once it has finished;
//! * `sessionId` and `taskId` are filters: they narrow the listing to the actions of one
//!   session and to the actions that run one task, and a value the job holds no action for
//!   narrows it to nothing;
//! * paging hands back every action exactly once in at most `maxResults` per page, in one
//!   stable order, and stops handing back a token at the end; an unknown token and a
//!   `maxResults` outside its modeled range are both a 400 `ValidationException`;
//! * the actions of a job are reached only through that job's own farm and queue, so a
//!   listing naming a level this emulator does not hold is a 404 `ResourceNotFoundException`
//!   naming that level, and listing is a read: a second call answers the same.
//!
//! The harness (`Emulator`) and the fleet, worker and job-template helpers are the ones the
//! other suites drive the service with, so these tests go through routing, deserialization,
//! constraint validation, the handler and serialization, exactly as the router does in
//! production.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};

use crate::farm_queue_job::{absent_id, error_code, string_at, Emulator};
use crate::fleet::create_fleet;
use crate::get_session_action::template;
use crate::worker::started_worker;

/// Modeled `@range` bounds of `MaxResults`, the target of `maxResults` (`range 1..100`,
/// default 100), from `smithy_query(query="operation", operation="ListSessionActions")`.
const MIN_MAX_RESULTS: i64 = 1;
const MAX_MAX_RESULTS: i64 = 100;

/// How long a test waits for a condition the clock owes before it gives up.
///
/// Generous on purpose: every wait here polls for the CONDITION and returns as soon as it
/// holds, so this bounds only a run in which the emulator never gets there.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop waits between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// The `specificationVersion` an Open Job Description environment template carries.
const ENVIRONMENT_TEMPLATE_VERSION: &str = "environment-2023-09";

/// Collection path of a job's session actions, from
/// `smithy_query(query="operation", operation="ListSessionActions")`:
/// `GET /2023-10-12/farms/{farmId}/queues/{queueId}/jobs/{jobId}/session-actions`.
fn list_path(farm_id: &str, queue_id: &str, job_id: &str) -> String {
    format!("/2023-10-12/farms/{farm_id}/queues/{queue_id}/jobs/{job_id}/session-actions")
}

/// One action the scheduler handed a worker: the session holding it, its id, and the
/// definition the schedule carried for it.
#[derive(Debug, Clone)]
struct Handed {
    session_id: String,
    session_action_id: String,
    definition: Value,
}

impl Handed {
    /// The definition member this action's work belongs to.
    fn kind(&self) -> String {
        self.definition
            .as_object()
            .and_then(|members| members.keys().next().cloned())
            .unwrap_or_else(|| panic!("expected a definition member in {}", self.definition))
    }

    /// The task this action runs, for the one kind of action that runs one.
    fn task_id(&self) -> Option<String> {
        self.definition
            .get("taskRun")
            .and_then(|task_run| task_run.get("taskId"))
            .and_then(Value::as_str)
            .map(str::to_string)
    }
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

    /// Create one queue environment under this fixture's queue, so a session of its jobs
    /// enters an environment before it runs a task and exits it when it is done.
    async fn queue_environment(&self, name: &str) {
        let (status, created) = self
            .emulator
            .post(
                &format!(
                    "/2023-10-12/farms/{}/queues/{}/environments",
                    self.farm_id, self.queue_id
                ),
                json!({
                    "priority": 1,
                    "templateType": "JSON",
                    "template": json!({
                        "specificationVersion": ENVIRONMENT_TEMPLATE_VERSION,
                        "environment": {"name": name, "variables": {"SEAT": "1"}},
                    })
                    .to_string(),
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "CreateQueueEnvironment {name}: expected 200, got {status} with {created}"
        );
    }

    /// A worker of this fixture's fleet, registered and reported STARTED.
    async fn worker(&self) -> String {
        started_worker(&self.emulator, &self.farm_id, &self.fleet_id).await
    }

    /// Create a job of one step holding `tasks` tasks under this fixture's queue.
    ///
    /// `attached` gives the job input attachments, which a session synchronises onto the host
    /// before anything else runs.
    async fn job(&self, name: &str, tasks: i64, attached: bool) -> String {
        let mut body = json!({
            "template": template(name, tasks),
            "templateType": "JSON",
            "priority": 50,
        });
        if attached {
            body["attachments"] = json!({
                "manifests": [{
                    "rootPath": "/mnt/shared/scene",
                    "rootPathFormat": "posix",
                    "inputManifestPath": "manifests/scene.json",
                    "inputManifestHash": "0123456789abcdef",
                    "outputRelativeDirectories": ["output"],
                }],
                "fileSystem": "COPIED",
            });
        }
        let (status, created) = self
            .emulator
            .post(
                &format!(
                    "/2023-10-12/farms/{}/queues/{}/jobs",
                    self.farm_id, self.queue_id
                ),
                body,
            )
            .await;
        // 200, the status this service answers a create that minted a job with (see
        // `crate::ops::create_job`'s `SUCCESS_STATUS`).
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

    /// Poll `worker_id`'s schedule, reporting nothing, until the scheduler has handed it
    /// `want` actions, and answer them in the order they were handed out.
    ///
    /// A created job becomes schedulable by the clock, so this waits for the CONDITION rather
    /// than for a span.
    async fn handed(&self, case: &str, worker_id: &str, want: usize) -> Vec<Handed> {
        self.drive(case, worker_id, want, false).await
    }

    /// Drive `worker_id` through its work, reporting every action it is handed SUCCEEDED on
    /// the following poll, until the scheduler has handed it `want` actions.
    async fn worked_through(&self, case: &str, worker_id: &str, want: usize) -> Vec<Handed> {
        self.drive(case, worker_id, want, true).await
    }

    /// The loop both of the two above are: poll, record what was handed, and — when
    /// `reporting` — hand back a success for it so the session moves on to its next action.
    async fn drive(
        &self,
        case: &str,
        worker_id: &str,
        want: usize,
        reporting: bool,
    ) -> Vec<Handed> {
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
            let mut session_ids: Vec<&String> = assigned.keys().collect();
            session_ids.sort();
            for session_id in session_ids {
                for action in assigned[session_id]
                    .get("sessionActions")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let session_action_id = string_at(action, "sessionActionId");
                    if !seen
                        .iter()
                        .any(|handed| handed.session_action_id == session_action_id)
                    {
                        seen.push(Handed {
                            session_id: session_id.clone(),
                            session_action_id: session_action_id.clone(),
                            definition: action.get("definition").cloned().unwrap_or_else(|| {
                                panic!("case {case:?}: expected a definition in {action}")
                            }),
                        });
                    }
                    if reporting {
                        reported.insert(
                            session_action_id,
                            json!({"completedStatus": "SUCCEEDED", "processExitCode": 0}),
                        );
                    }
                }
            }
            if seen.len() >= want {
                return seen;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the scheduler to hand {worker_id} {want} actions \
                 before the deadline, got {seen:?}"
            );
            if reported.is_empty() {
                ::tokio::time::sleep(POLL_PAUSE).await;
            }
        }
    }

    /// `ListSessionActions` for one job of this fixture's queue, with `query` appended.
    async fn list(&self, job_id: &str, query: &str) -> (u16, Value) {
        self.emulator
            .get(&format!(
                "{}{query}",
                list_path(&self.farm_id, &self.queue_id, job_id)
            ))
            .await
    }

    /// `ListSessionActions`, which must succeed, and its `sessionActions` array.
    async fn list_ok(&self, case: &str, job_id: &str, query: &str) -> (Value, Vec<Value>) {
        let (status, body) = self.list(job_id, query).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListSessionActions to answer 200, got {status} with {body}"
        );
        let actions = body["sessionActions"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a sessionActions list in {body}"))
            .clone();
        (body, actions)
    }

    /// The ids a listing reports, in the order it reports them.
    async fn listed_ids(&self, case: &str, job_id: &str, query: &str) -> Vec<String> {
        let (_, actions) = self.list_ok(case, job_id, query).await;
        actions
            .iter()
            .map(|action| string_at(action, "sessionActionId"))
            .collect()
    }

    /// The summary of one action out of a listing of `job_id`'s actions.
    async fn listed(&self, case: &str, job_id: &str, session_action_id: &str) -> Value {
        let (body, actions) = self.list_ok(case, job_id, "").await;
        actions
            .iter()
            .find(|action| string_at(action, "sessionActionId") == session_action_id)
            .cloned()
            .unwrap_or_else(|| {
                panic!("case {case:?}: expected {session_action_id} to be listed in {body}")
            })
    }

    /// `GetSessionAction` for one action of `job_id`, which must succeed.
    async fn read_action(&self, case: &str, job_id: &str, session_action_id: &str) -> Value {
        let (status, body) = self
            .emulator
            .get(&format!(
                "{}/{session_action_id}",
                list_path(&self.farm_id, &self.queue_id, job_id)
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetSessionAction {session_action_id} to answer 200, got \
             {status} with {body}"
        );
        body
    }

    /// Walk every page of `job_id`'s listing at `max_results` and answer the action ids in
    /// the order they were handed back.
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
                "case {case:?}: expected at most {max_results} actions on a page, got {}",
                page.len()
            );
            for action in &page {
                seen.push(string_at(action, "sessionActionId"));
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

/// The members a `SessionActionSummary` and a `GetSessionAction` answer SHARE, from
/// `smithy_query(query="shape", shape="SessionActionSummary")`, as comparable values: an
/// absent optional member is `Value::Null` here.
fn shared_members(action: &Value) -> Vec<(&'static str, Value)> {
    [
        "sessionActionId",
        "status",
        "startedAt",
        "endedAt",
        "workerUpdatedAt",
        "progressPercent",
        "manifests",
        "definition",
    ]
    .into_iter()
    .map(|member| (member, action.get(member).cloned().unwrap_or(Value::Null)))
    .collect()
}

/// Which members of a listed action are absent, out of those a worker fills in only by
/// reporting.
///
/// `progressPercent` is not one of them: the action's record carries a completion percentage
/// from the moment the scheduler created it, so the summary reports one for every action
/// (`crate::session_action_numbers` owns that rule).
fn absent_reported_members(action: &Value) -> Vec<&'static str> {
    ["startedAt", "endedAt", "workerUpdatedAt", "manifests"]
        .into_iter()
        .filter(|member| action.get(member).is_none())
        .collect()
}

#[tokio::test]
async fn a_listing_reports_every_action_the_scheduler_handed_the_jobs_workers() {
    let case = "every action of one job";
    let scheduled = Scheduled::new("session-actions").await;
    scheduled.queue_environment("Seat").await;
    // A job with attachments, under a queue environment, whose step holds two tasks: its
    // session synchronises the attachments, enters the environment, runs each task and exits
    // the environment again, so the listing spans every member of the definition union.
    let job_id = scheduled.job("Listed", 2, true).await;
    let worker_id = scheduled.worker().await;
    let handed = scheduled.worked_through(case, &worker_id, 5).await;
    // A second job of the same queue, created once the first job's work is done: its own
    // actions belong to its own listing, and nothing has been scheduled onto it yet.
    let other_job_id = scheduled.job("Other", 1, false).await;

    let listed = scheduled.listed_ids(case, &job_id, "").await;
    let expected: Vec<String> = handed
        .iter()
        .map(|handed| handed.session_action_id.clone())
        .collect();
    assert_eq!(
        listed, expected,
        "case {case:?}: expected the job's actions in the order the scheduler handed them, got \
         {listed:?}"
    );

    // Every member the summary shares with a read of the action itself agrees, so a listing
    // and a read describe one stored action.
    for action in &handed {
        let kind = action.kind();
        let summary = scheduled
            .listed(case, &job_id, &action.session_action_id)
            .await;
        let read = scheduled
            .read_action(case, &job_id, &action.session_action_id)
            .await;
        assert_eq!(
            shared_members(&summary),
            shared_members(&read),
            "case {case:?}: expected the {kind} summary to agree with GetSessionAction, got \
             {summary} against {read}"
        );
    }

    // The definitions span the four members of the summary union, each naming the work the
    // scheduler handed the worker.
    let kinds: BTreeSet<String> = handed.iter().map(Handed::kind).collect();
    assert_eq!(
        kinds,
        [
            "envEnter".to_string(),
            "envExit".to_string(),
            "syncInputJobAttachments".to_string(),
            "taskRun".to_string(),
        ]
        .into_iter()
        .collect::<BTreeSet<String>>(),
        "case {case:?}: expected the listing to span every definition member, got {kinds:?}"
    );

    // Nothing has been handed the second job's session yet, so its listing is empty rather
    // than the first job's.
    let (body, actions) = scheduled.list_ok(case, &other_job_id, "").await;
    assert!(
        actions.is_empty() && body.get("nextToken").is_none(),
        "case {case:?}: expected a job whose work has not been scheduled to list no action, \
         got {body}"
    );

    // Listing is a read: a second call answers the same.
    let (first, _) = scheduled.list_ok(case, &job_id, "").await;
    let (again, _) = scheduled.list_ok(case, &job_id, "").await;
    assert_eq!(
        first, again,
        "case {case:?}: a second listing answered differently, got {again} after {first}"
    );
}

#[tokio::test]
async fn a_listed_action_carries_what_its_worker_has_reported() {
    // The rule: what the worker reports for an action is what the listing reports for it —
    // `ASSIGNED` before it says anything, `RUNNING` while it is working, and the status it
    // finally reported once it has finished. The rows differ along that final status
    // (`smithy_query(query="shape", shape="CompletedStatus")`).
    let cases: Vec<(&str, &str)> = vec![
        ("a run that succeeded", "SUCCEEDED"),
        ("a run that failed", "FAILED"),
        ("a run that was cancelled", "CANCELED"),
    ];
    for (case, completed) in cases {
        let scheduled = Scheduled::new("reported-actions").await;
        let job_id = scheduled.job("Reported", 1, false).await;
        let worker_id = scheduled.worker().await;
        let handed = scheduled.handed(case, &worker_id, 1).await;
        let action_id = handed[0].session_action_id.clone();

        // Before the worker has said anything the action is the scheduler's assignment and
        // carries nothing a worker fills in by reporting.
        let assigned = scheduled.listed(case, &job_id, &action_id).await;
        assert_eq!(
            string_at(&assigned, "status"),
            "ASSIGNED",
            "case {case:?}: expected an unreported action to be listed as ASSIGNED, got \
             {assigned}"
        );
        assert_eq!(
            absent_reported_members(&assigned).len(),
            4,
            "case {case:?}: expected an unreported action to carry nothing the worker has not \
             reported, got {assigned}"
        );

        // A report that completes no action is the worker working on it: the action is
        // RUNNING and carries how far it has got.
        let mut reported = Map::new();
        reported.insert(
            action_id.clone(),
            json!({"updatedAt": "2026-01-01T00:00:00Z", "progressPercent": 25.0}),
        );
        scheduled.poll(case, &worker_id, reported).await;
        let running = scheduled.listed(case, &job_id, &action_id).await;
        assert_eq!(
            (
                string_at(&running, "status"),
                running.get("progressPercent").cloned(),
                running.get("startedAt").is_some(),
                running.get("workerUpdatedAt").is_some(),
                running.get("endedAt").is_some(),
            ),
            (
                "RUNNING".to_string(),
                Some(json!(25.0)),
                true,
                true,
                false,
            ),
            "case {case:?}: expected the action the worker is working on to be listed as \
             RUNNING with its progress, got {running}"
        );

        // The status the worker finally reported is the one the listing then reports, with
        // the manifests of its run and when it ended.
        let manifests = json!([{
            "outputManifestPath": "output/frame.exr",
            "outputManifestHash": "fedcba9876543210",
        }]);
        let mut reported = Map::new();
        reported.insert(
            action_id.clone(),
            json!({
                "completedStatus": completed,
                "progressPercent": 100.0,
                "manifests": manifests.clone(),
            }),
        );
        scheduled.poll(case, &worker_id, reported).await;
        let done = scheduled.listed(case, &job_id, &action_id).await;
        assert_eq!(
            (
                string_at(&done, "status"),
                done.get("progressPercent").cloned(),
                done.get("manifests").cloned(),
                done.get("endedAt").is_some(),
            ),
            (
                completed.to_string(),
                Some(json!(100.0)),
                Some(manifests.clone()),
                true,
            ),
            "case {case:?}: expected the listing to report what the worker finally reported, \
             got {done}"
        );
    }
}

#[tokio::test]
async fn a_listing_narrows_to_the_session_and_the_task_the_request_names() {
    let case = "filters";
    let scheduled = Scheduled::new("narrowed-actions").await;
    scheduled.queue_environment("Seat").await;
    // Attachments, one environment and two tasks: one session whose actions span the work
    // that is about a task and the work around it that is not, so a filter on a task has
    // something to leave out.
    let job_id = scheduled.job("Narrowed", 2, true).await;
    let worker_id = scheduled.worker().await;
    let handed = scheduled.worked_through(case, &worker_id, 5).await;
    let every: Vec<String> = handed
        .iter()
        .map(|handed| handed.session_action_id.clone())
        .collect();
    let session_id = handed[0].session_id.clone();
    let runs: Vec<&Handed> = handed
        .iter()
        .filter(|handed| handed.task_id().is_some())
        .collect();
    assert_eq!(
        runs.len(),
        2,
        "case {case:?}: expected one task run per task of the step, got {handed:?}"
    );
    let (first_run, second_run) = (runs[0], runs[1]);
    let first_task = first_run
        .task_id()
        .unwrap_or_else(|| panic!("case {case:?}: expected a task run in {first_run:?}"));
    let second_task = second_run
        .task_id()
        .unwrap_or_else(|| panic!("case {case:?}: expected a task run in {second_run:?}"));

    // A well-formed id this emulator holds no action for, so the request passes the boundary
    // validator and the handler is what decides the outcome. The modeled `TaskId` pattern is
    // `^task-[0-9a-f]{32}-(0|([1-9][0-9]{0,9}))$`, so an absent task id carries an index.
    let absent_session = absent_id("session", "00000000000000000000000000000071");
    let absent_task = format!("{}-0", absent_id("task", "00000000000000000000000000000072"));
    let rows: Vec<(&str, String, Vec<String>)> = vec![
        ("no filter", String::new(), every.clone()),
        (
            "the session holding every action",
            format!("?sessionId={session_id}"),
            every.clone(),
        ),
        (
            "the first task",
            format!("?taskId={first_task}"),
            vec![first_run.session_action_id.clone()],
        ),
        (
            "the second task",
            format!("?taskId={second_task}"),
            vec![second_run.session_action_id.clone()],
        ),
        (
            "the session and one of its tasks",
            format!("?sessionId={session_id}&taskId={second_task}"),
            vec![second_run.session_action_id.clone()],
        ),
        (
            "a task of this job under another session",
            format!("?sessionId={absent_session}&taskId={first_task}"),
            Vec::new(),
        ),
        (
            "a session this emulator never assigned",
            format!("?sessionId={absent_session}"),
            Vec::new(),
        ),
        (
            "a task this job never held",
            format!("?taskId={absent_task}"),
            Vec::new(),
        ),
    ];
    for (row, query, want) in rows {
        let got = scheduled.listed_ids(row, &job_id, &query).await;
        assert_eq!(
            got, want,
            "case {row:?}: expected the listing at {query:?} to report {want:?}, got {got:?}"
        );
    }
}

#[tokio::test]
async fn a_listing_pages_over_every_action_exactly_once() {
    let case = "paging";
    let scheduled = Scheduled::new("paged-actions").await;
    scheduled.queue_environment("Seat").await;
    // Attachments, one environment and four tasks: seven actions in one session, so the page
    // sizes below divide the set evenly, unevenly and exceed it.
    let job_id = scheduled.job("Paged", 4, true).await;
    let worker_id = scheduled.worker().await;
    let handed = scheduled.worked_through(case, &worker_id, 7).await;
    let mut want: Vec<String> = handed
        .iter()
        .map(|handed| handed.session_action_id.clone())
        .collect();
    want.sort();

    let default_order = scheduled.listed_ids("default page", &job_id, "").await;
    for max_results in [MIN_MAX_RESULTS, 2, 3, 7, MAX_MAX_RESULTS] {
        let row = format!("maxResults {max_results}");
        let seen = scheduled.page_all(&row, &job_id, max_results).await;
        let mut sorted = seen.clone();
        sorted.sort();
        sorted.dedup();
        assert_eq!(
            sorted, want,
            "case {row:?}: expected every action exactly once, got {seen:?}"
        );
        // Every page size walks the set in the one order the unpaged listing reports.
        assert_eq!(
            seen, default_order,
            "case {row:?}: expected the same order as the unpaged listing {default_order:?}, \
             got {seen:?}"
        );
    }

    // The rule: `maxResults` stays inside its modeled range, so a value outside it is a 400
    // ValidationException rather than a page. The values AT the published bounds are walked
    // by the table above.
    let refused: Vec<(&str, String)> = vec![
        (
            "one below the modeled minimum",
            format!("?maxResults={}", MIN_MAX_RESULTS - 1),
        ),
        (
            "one above the modeled maximum",
            format!("?maxResults={}", MAX_MAX_RESULTS + 1),
        ),
        (
            // An unknown token is a client error, not an empty page.
            "a token this listing never handed back",
            format!(
                "?nextToken={}-0",
                absent_id("sessionaction", "00000000000000000000000000000073")
            ),
        ),
    ];
    for (row, query) in refused {
        let (status, body) = scheduled.list(&job_id, &query).await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ValidationException".to_string()),
            "case {row:?}: expected a 400 ValidationException for {query:?}, got {status} with \
             {body}"
        );
    }
}

#[tokio::test]
async fn a_listing_is_reached_only_through_its_own_farm_queue_and_job() {
    let case = "reached through its own path";
    let scheduled = Scheduled::new("reached-actions").await;
    let job_id = scheduled.job("Reached", 1, false).await;
    let worker_id = scheduled.worker().await;
    let handed = scheduled.handed(case, &worker_id, 1).await;

    let absent_farm = absent_id("farm", "00000000000000000000000000000081");
    let absent_queue = absent_id("queue", "00000000000000000000000000000082");
    let absent_job = absent_id("job", "00000000000000000000000000000083");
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
    ];
    for (row, farm, queue, job, resource_type, resource_id) in rows {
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
            "case {row:?}: expected a 404 naming what is missing, got {status} with {body}"
        );
    }

    // The action is still listed under its own job's path: the refused listings changed
    // nothing.
    let listed = scheduled.listed_ids(case, &job_id, "").await;
    assert_eq!(
        listed,
        handed
            .iter()
            .map(|handed| handed.session_action_id.clone())
            .collect::<Vec<String>>(),
        "case {case:?}: expected the job's own action to still be listed, got {listed:?}"
    );
}
