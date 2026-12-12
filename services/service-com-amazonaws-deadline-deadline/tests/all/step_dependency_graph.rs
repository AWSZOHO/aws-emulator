// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the step dependency graph a job's template declares:
//! `ListStepDependencies` and `ListStepConsumers`, and the `dependencyCounts` a step
//! summary carries.
//!
//! The rules under test:
//!
//! * a step's `dependencies: [{dependsOn: <step name>}]` declarations are the edges of its
//!   job's step dependency graph, resolved to the step ids of that job, and EVERY edge is
//!   reported from both of its steps — as a dependency of the step that declared it and as
//!   a consumer of the step it names — whichever order the template declares the two steps
//!   in;
//! * an edge is `UNRESOLVED` while the step it waits for still has work to do and
//!   `RESOLVED` once that step's run has completed, read from either end;
//! * `dependencyCounts` tallies the same edges in both directions for a step that is in one;
//! * paging hands back every edge exactly once in at most `maxResults` per page and stops
//!   handing back a token at the end; an unknown token is a 400 `ValidationException`;
//! * a step is reached only through its own job, queue and farm, so each level this emulator
//!   does not hold is a 404 `ResourceNotFoundException` naming that level;
//! * listing is a read: a second call answers the same thing.
//!
//! The harness (`Emulator`) and the fleet helper are the ones the other suites drive the
//! service with, so these tests go through routing, deserialization, constraint validation,
//! the handler and serialization, exactly as the router does in production.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::farm_queue_job::{absent_id, error_code, string_at, Emulator};
use crate::fleet::create_fleet;

/// The two `DependencyConsumerResolutionStatus` values, from
/// `smithy_query(query="shape", shape="DependencyConsumerResolutionStatus")`.
const STATUS_RESOLVED: &str = "RESOLVED";
const STATUS_UNRESOLVED: &str = "UNRESOLVED";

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

/// One step named `name` waiting for the steps `dependencies` names.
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
            if job.get("lifecycleStatus").and_then(Value::as_str) == Some("CREATE_COMPLETE") {
                return job_id;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the job was never assembled, last read {job}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }

    /// The step summaries `ListSteps` reports for `job_id`, in declared order.
    async fn steps(&self, case: &str, job_id: &str) -> Vec<Value> {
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

    /// The step ids of `job_id` by declared name.
    async fn step_ids(&self, case: &str, job_id: &str) -> BTreeMap<String, String> {
        self.steps(case, job_id)
            .await
            .iter()
            .map(|summary| (string_at(summary, "name"), string_at(summary, "stepId")))
            .collect()
    }

    /// `GET …/steps/{stepId}/dependencies` with `query` appended.
    async fn dependencies(&self, job_id: &str, step_id: &str, query: &str) -> (u16, Value) {
        self.emulator
            .get(&format!(
                "{}/steps/{step_id}/dependencies{query}",
                self.job_path(job_id)
            ))
            .await
    }

    /// `GET …/steps/{stepId}/consumers` with `query` appended.
    async fn consumers(&self, job_id: &str, step_id: &str, query: &str) -> (u16, Value) {
        self.emulator
            .get(&format!(
                "{}/steps/{step_id}/consumers{query}",
                self.job_path(job_id)
            ))
            .await
    }

    /// The `dependencies` a successful `ListStepDependencies` reports, as
    /// `(stepId, status)` pairs in the order they were served.
    async fn listed_dependencies(
        &self,
        case: &str,
        job_id: &str,
        step_id: &str,
    ) -> Vec<(String, String)> {
        let (status, body) = self.dependencies(job_id, step_id, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListStepDependencies to answer 200, got {status} with \
             {body}"
        );
        edges_of(case, &body, "dependencies")
    }

    /// The `consumers` a successful `ListStepConsumers` reports.
    async fn listed_consumers(
        &self,
        case: &str,
        job_id: &str,
        step_id: &str,
    ) -> Vec<(String, String)> {
        let (status, body) = self.consumers(job_id, step_id, "").await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListStepConsumers to answer 200, got {status} with {body}"
        );
        edges_of(case, &body, "consumers")
    }

    /// Move every task of `step_id` to `target` through `BatchUpdateTask`, which is how a
    /// step's run reaches a terminal status without a worker running it.
    async fn run_step_to(&self, case: &str, job_id: &str, step_id: &str, target: &str) {
        let (status, body) = self
            .emulator
            .get(&format!(
                "{}/steps/{step_id}/tasks",
                self.job_path(job_id)
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected ListTasks to answer 200, got {status} with {body}"
        );
        let tasks = body["tasks"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: expected a tasks list in {body}"))
            .clone();
        assert!(
            !tasks.is_empty(),
            "case {case:?}: expected the step to hold a task to run, got {body}"
        );
        let entries: Vec<Value> = tasks
            .iter()
            .map(|task| {
                json!({
                    "farmId": self.farm_id,
                    "queueId": self.queue_id,
                    "jobId": job_id,
                    "stepId": step_id,
                    "taskId": string_at(task, "taskId"),
                    "targetRunStatus": target,
                })
            })
            .collect();
        let (status, body) = self
            .emulator
            .call(
                "PATCH",
                "/2023-10-12/batch-update-task",
                Some(json!({"tasks": entries})),
                None,
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected BatchUpdateTask to answer 200, got {status} with {body}"
        );
        assert_eq!(
            body["errors"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: expected every task to move to {target}, got {body}"
        );
    }
}

/// The `(stepId, status)` pairs one edge listing reports, in served order.
fn edges_of(case: &str, body: &Value, member: &str) -> Vec<(String, String)> {
    body[member]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a required {member} list in {body}"))
        .iter()
        .map(|edge| (string_at(edge, "stepId"), string_at(edge, "status")))
        .collect()
}

/// The edges `expected` names, resolved to step ids through `ids`, each carrying `status`.
fn expected_edges(
    ids: &BTreeMap<String, String>,
    expected: &[&str],
    status: &str,
) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|name| {
            (
                ids.get(*name)
                    .unwrap_or_else(|| panic!("the template declared a step named {name:?}"))
                    .clone(),
                status.to_string(),
            )
        })
        .collect()
}

/// One row of the table below: the case, the steps its template declares, and, per step
/// name, the steps it waits for and the steps that wait for it.
type EdgeCase<'a> = (
    &'a str,
    Vec<Value>,
    Vec<(&'a str, Vec<&'a str>, Vec<&'a str>)>,
);

#[tokio::test]
async fn every_declared_edge_is_listed_from_both_of_its_steps() {
    let scheduled = Scheduled::new("edges").await;

    // The rule: a step's `dependencies` declarations are the edges of its job's dependency
    // graph, and each edge is reported from BOTH its ends — as a dependency of the step that
    // declared it and as a consumer of the step it names. The rows differ along what the
    // rule generalises over: how many steps the template declares, how many edges each step
    // is an end of (none, one, several in each direction), and the order the two steps of an
    // edge are declared in.
    let cases: Vec<EdgeCase> = vec![
        (
            "a template declaring no edge at all",
            vec![step("Solo", &[]), step("Also", &[])],
            vec![("Solo", vec![], vec![]), ("Also", vec![], vec![])],
        ),
        (
            "one edge, the step waited for declared first",
            vec![step("Render", &[]), step("Composite", &["Render"])],
            vec![
                ("Render", vec![], vec!["Composite"]),
                ("Composite", vec!["Render"], vec![]),
            ],
        ),
        (
            "one edge, the step waited for declared last",
            vec![step("Composite", &["Render"]), step("Render", &[])],
            vec![
                ("Composite", vec!["Render"], vec![]),
                ("Render", vec![], vec!["Composite"]),
            ],
        ),
        (
            "one step waiting for three",
            vec![
                step("One", &[]),
                step("Two", &[]),
                step("Three", &[]),
                step("Last", &["One", "Two", "Three"]),
            ],
            vec![
                ("One", vec![], vec!["Last"]),
                ("Two", vec![], vec!["Last"]),
                ("Three", vec![], vec!["Last"]),
                ("Last", vec!["One", "Two", "Three"], vec![]),
            ],
        ),
        (
            "three steps waiting for one",
            vec![
                step("Setup", &[]),
                step("A", &["Setup"]),
                step("B", &["Setup"]),
                step("C", &["Setup"]),
            ],
            vec![
                ("Setup", vec![], vec!["A", "B", "C"]),
                ("A", vec!["Setup"], vec![]),
                ("B", vec!["Setup"], vec![]),
                ("C", vec!["Setup"], vec![]),
            ],
        ),
        (
            "a chain, so the middle step is an end of an edge in each direction",
            vec![
                step("First", &[]),
                step("Middle", &["First"]),
                step("Last", &["Middle"]),
            ],
            vec![
                ("First", vec![], vec!["Middle"]),
                ("Middle", vec!["First"], vec!["Last"]),
                ("Last", vec!["Middle"], vec![]),
            ],
        ),
        (
            // An edge between two steps exists once, so a name the declaration repeats is
            // the one edge it names.
            "a declaration naming the same step twice",
            vec![
                step("Render", &[]),
                step("Composite", &["Render", "Render"]),
            ],
            vec![
                ("Render", vec![], vec!["Composite"]),
                ("Composite", vec!["Render"], vec![]),
            ],
        ),
    ];

    for (case, steps, expected) in &cases {
        let job_id = scheduled.job(case, Value::Array(steps.clone())).await;
        let ids = scheduled.step_ids(case, &job_id).await;
        assert_eq!(
            ids.len(),
            expected.len(),
            "case {case:?}: expected one step per declaration, got {ids:?}"
        );

        for (name, dependencies, consumers) in expected {
            let step_id = &ids[*name];
            let listed = scheduled.listed_dependencies(case, &job_id, step_id).await;
            assert_eq!(
                listed,
                // Nothing has run, so every edge of a freshly created job is still waiting
                // on the step at its other end.
                expected_edges(&ids, dependencies, STATUS_UNRESOLVED),
                "case {case:?}: expected step {name:?} to wait for {dependencies:?}, got \
                 {listed:?}"
            );
            // A read answers the same thing again: listing an edge neither resolves it nor
            // consumes it.
            let again = scheduled.listed_dependencies(case, &job_id, step_id).await;
            assert_eq!(
                again, listed,
                "case {case:?}: expected a second ListStepDependencies for {name:?} to answer \
                 the same, got {again:?}"
            );

            let listed = scheduled.listed_consumers(case, &job_id, step_id).await;
            assert_eq!(
                listed,
                expected_edges(&ids, consumers, STATUS_UNRESOLVED),
                "case {case:?}: expected {consumers:?} to wait for step {name:?}, got {listed:?}"
            );
            let again = scheduled.listed_consumers(case, &job_id, step_id).await;
            assert_eq!(
                again, listed,
                "case {case:?}: expected a second ListStepConsumers for {name:?} to answer the \
                 same, got {again:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_edge_resolves_once_the_step_it_waits_for_has_run_to_completion() {
    let scheduled = Scheduled::new("resolution").await;

    // The rule: an edge is UNRESOLVED while the step it waits for still has work to do and
    // RESOLVED once that step's run has completed, and both ends of the edge report the one
    // status. The rows differ along how the waited-for step's run ended: completed, so the
    // wait is over; ended any other way, so it is not; and still to run at all.
    let cases = [
        ("the step waited for succeeded", "SUCCEEDED", STATUS_RESOLVED),
        ("the step waited for failed", "FAILED", STATUS_UNRESOLVED),
        (
            "the step waited for was canceled",
            "CANCELED",
            STATUS_UNRESOLVED,
        ),
    ];

    for (case, target, expected) in &cases {
        let job_id = scheduled
            .job(
                case,
                json!([step("Render", &[]), step("Composite", &["Render"])]),
            )
            .await;
        let ids = scheduled.step_ids(case, &job_id).await;
        let render = &ids["Render"];
        let composite = &ids["Composite"];

        // Before the step waited for has run, the edge is waiting at both of its ends.
        let before = scheduled.listed_dependencies(case, &job_id, composite).await;
        assert_eq!(
            before,
            vec![(render.clone(), STATUS_UNRESOLVED.to_string())],
            "case {case:?}: expected the edge to be waiting before the run, got {before:?}"
        );

        scheduled.run_step_to(case, &job_id, render, target).await;

        let dependencies = scheduled.listed_dependencies(case, &job_id, composite).await;
        assert_eq!(
            dependencies,
            vec![(render.clone(), (*expected).to_string())],
            "case {case:?}: expected the dependency on the step run to {target} to be \
             {expected}, got {dependencies:?}"
        );
        let consumers = scheduled.listed_consumers(case, &job_id, render).await;
        assert_eq!(
            consumers,
            vec![(composite.clone(), (*expected).to_string())],
            "case {case:?}: expected the same edge read from the other end to be {expected}, \
             got {consumers:?}"
        );
    }
}

#[tokio::test]
async fn a_step_summary_counts_the_edges_it_is_an_end_of() {
    let case = "dependency counts";
    let scheduled = Scheduled::new("counts").await;
    let job_id = scheduled
        .job(
            case,
            json!([
                step("Render", &[]),
                step("Composite", &["Render"]),
                step("Report", &["Render"]),
                step("Solo", &[]),
            ]),
        )
        .await;

    // The rule: `dependencyCounts` tallies the same edges the two listings report, in both
    // directions, for a step that is an end of one; a step in no edge is in no dependency
    // relationship, so it reports none.
    let before: BTreeMap<String, Value> = scheduled
        .steps(case, &job_id)
        .await
        .iter()
        .map(|summary| {
            (
                string_at(summary, "name"),
                summary.get("dependencyCounts").cloned().unwrap_or(Value::Null),
            )
        })
        .collect();
    let waiting = |dependencies_unresolved: i64, consumers_unresolved: i64| {
        json!({
            "dependenciesResolved": 0,
            "dependenciesUnresolved": dependencies_unresolved,
            "consumersResolved": 0,
            "consumersUnresolved": consumers_unresolved,
        })
    };
    for (name, expected) in [
        ("Render", waiting(0, 2)),
        ("Composite", waiting(1, 0)),
        ("Report", waiting(1, 0)),
        ("Solo", Value::Null),
    ] {
        assert_eq!(
            before[name], expected,
            "case {case:?}: expected step {name:?} to count {expected}, got {}",
            before[name]
        );
    }

    // Running the step the other two wait for resolves both of its edges, which both ends
    // count.
    let ids = scheduled.step_ids(case, &job_id).await;
    scheduled
        .run_step_to(case, &job_id, &ids["Render"], "SUCCEEDED")
        .await;
    let after: BTreeMap<String, Value> = scheduled
        .steps(case, &job_id)
        .await
        .iter()
        .map(|summary| {
            (
                string_at(summary, "name"),
                summary.get("dependencyCounts").cloned().unwrap_or(Value::Null),
            )
        })
        .collect();
    let resolved = |dependencies_resolved: i64, consumers_resolved: i64| {
        json!({
            "dependenciesResolved": dependencies_resolved,
            "dependenciesUnresolved": 0,
            "consumersResolved": consumers_resolved,
            "consumersUnresolved": 0,
        })
    };
    for (name, expected) in [
        ("Render", resolved(0, 2)),
        ("Composite", resolved(1, 0)),
        ("Report", resolved(1, 0)),
        ("Solo", Value::Null),
    ] {
        assert_eq!(
            after[name], expected,
            "case {case:?}: expected step {name:?} to count {expected} after the run, got {}",
            after[name]
        );
    }
}

#[tokio::test]
async fn paging_hands_back_every_edge_exactly_once() {
    let case = "paging";
    let scheduled = Scheduled::new("paging").await;
    let job_id = scheduled
        .job(
            case,
            json!([
                step("One", &[]),
                step("Two", &[]),
                step("Three", &[]),
                step("Last", &["One", "Two", "Three"]),
            ]),
        )
        .await;
    let ids = scheduled.step_ids(case, &job_id).await;

    // The rule: a page holds at most `maxResults` edges and the token hands back the rest,
    // every edge exactly once, in the order an unpaged call serves them; the end of the list
    // hands back no token. The rows differ along the page size, including one of exactly the
    // list's length.
    let order: Vec<(String, String)> = scheduled
        .listed_dependencies(case, &job_id, &ids["Last"])
        .await;
    assert_eq!(
        order.len(),
        3,
        "case {case:?}: expected the three declared edges, got {order:?}"
    );
    for max_results in [1_usize, 2, 3, 4] {
        let mut seen: Vec<(String, String)> = Vec::new();
        let mut query = format!("?maxResults={max_results}");
        loop {
            let (status, body) = scheduled
                .dependencies(&job_id, &ids["Last"], &query)
                .await;
            assert_eq!(
                status, 200,
                "case {case:?} maxResults {max_results}: expected 200, got {status} with {body}"
            );
            let page = edges_of(case, &body, "dependencies");
            assert!(
                page.len() <= max_results,
                "case {case:?}: expected at most {max_results} edges on a page, got {page:?}"
            );
            seen.extend(page);
            match body.get("nextToken").and_then(Value::as_str) {
                Some(token) => query = format!("?maxResults={max_results}&nextToken={token}"),
                None => break,
            }
        }
        assert_eq!(
            seen, order,
            "case {case:?}: expected paging at {max_results} per page to hand back every edge \
             exactly once in order, got {seen:?}"
        );
    }

    // A token this emulator never minted names no page.
    let (status, body) = scheduled
        .dependencies(&job_id, &ids["Last"], "?nextToken=not-a-token")
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected an unknown token to be refused, got {status} with {body}"
    );
    let (status, body) = scheduled
        .consumers(&job_id, &ids["One"], "?nextToken=not-a-token")
        .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected an unknown token to be refused, got {status} with {body}"
    );
}

#[tokio::test]
async fn an_edge_listing_is_reached_only_through_the_resources_that_hold_the_step() {
    let case = "addressing";
    let scheduled = Scheduled::new("addressing").await;
    let job_id = scheduled
        .job(
            case,
            json!([step("Render", &[]), step("Composite", &["Render"])]),
        )
        .await;
    let ids = scheduled.step_ids(case, &job_id).await;
    let other_job = scheduled.job("another job", json!([step("Render", &[])])).await;

    // The rule: a step is reached only through its own job, queue and farm, so each level
    // this emulator does not hold is reported as that level. The rows differ along which
    // level of the path is the one that is not there — including a step of ANOTHER job,
    // which this job does not hold.
    let absent_farm = absent_id("farm", "00000000000000000000000000000000");
    let absent_queue = absent_id("queue", "00000000000000000000000000000000");
    let absent_job = absent_id("job", "00000000000000000000000000000000");
    let absent_step = absent_id("step", "00000000000000000000000000000000");
    let other_step = scheduled.step_ids("another job", &other_job).await["Render"].clone();
    let cases = [
        (
            "an unknown farm",
            format!(
                "/2023-10-12/farms/{absent_farm}/queues/{}/jobs/{job_id}/steps/{}",
                scheduled.queue_id, ids["Composite"]
            ),
            "farm",
            absent_farm.clone(),
        ),
        (
            "an unknown queue",
            format!(
                "/2023-10-12/farms/{}/queues/{absent_queue}/jobs/{job_id}/steps/{}",
                scheduled.farm_id, ids["Composite"]
            ),
            "queue",
            absent_queue.clone(),
        ),
        (
            "an unknown job",
            format!(
                "/2023-10-12/farms/{}/queues/{}/jobs/{absent_job}/steps/{}",
                scheduled.farm_id, scheduled.queue_id, ids["Composite"]
            ),
            "job",
            absent_job.clone(),
        ),
        (
            "an unknown step",
            format!(
                "/2023-10-12/farms/{}/queues/{}/jobs/{job_id}/steps/{absent_step}",
                scheduled.farm_id, scheduled.queue_id
            ),
            "step",
            absent_step.clone(),
        ),
        (
            "a step of another job",
            format!(
                "/2023-10-12/farms/{}/queues/{}/jobs/{job_id}/steps/{other_step}",
                scheduled.farm_id, scheduled.queue_id
            ),
            "step",
            other_step.clone(),
        ),
    ];

    for (row, prefix, resource_type, resource_id) in &cases {
        for collection in ["dependencies", "consumers"] {
            let (status, body) = scheduled
                .emulator
                .get(&format!("{prefix}/{collection}"))
                .await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (404, "ResourceNotFoundException"),
                "case {case:?} row {row:?} on {collection}: expected a 404, got {status} with \
                 {body}"
            );
            assert_eq!(
                body.get("message").and_then(Value::as_str),
                Some(
                    format!("Resource of type {resource_type} with id {resource_id} does not exist.")
                        .as_str()
                ),
                "case {case:?} row {row:?} on {collection}: expected the missing level to be \
                 named, got {body}"
            );
        }
    }
}
