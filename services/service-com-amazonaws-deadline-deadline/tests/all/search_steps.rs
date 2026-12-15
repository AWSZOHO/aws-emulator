// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for `SearchSteps`.
//!
//! The rules under test:
//!
//! * a step search reports the steps of the jobs held by the QUEUES it names under the farm
//!   it is addressed to, and `jobId` narrows that to the one job it names, so a step is
//!   reported only through its own job and queue — a sibling job's steps are not in the
//!   answer;
//! * each reported step carries what every other reader of that step reports (`GetStep`,
//!   `ListSteps`) plus the queue and job it belongs to, so a search and a read cannot
//!   disagree about one step;
//! * the request's filter expressions select which of those steps are reported, its sort
//!   expressions order them, and `itemOffset`/`pageSize` cut the page out of them, with
//!   `totalResults` counting every match and `nextItemOffset` stated only while matches
//!   remain past the page;
//! * a filter expression tree arrives from the request, so the walk over it is bounded: a
//!   nesting deeper than the service evaluates is refused with a 400 `ValidationException`
//!   stating the bound, and nothing is matched against it;
//! * a job on a queue no fleet schedules can never be picked up, so the service's own
//!   reconciliation settles it and the search reports its steps in the run status that
//!   settlement left them in;
//! * each level of `farm -> queue` the request names and this emulator does not hold is a 404
//!   `ResourceNotFoundException` naming that level.
//!
//! The harness (`Emulator`) is the one the other suites drive the service with, so these
//! tests go through routing, deserialization, constraint validation, the handler and
//! serialization, exactly as the router does in production.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_deadline_deadline::state as deadline_state;

use crate::farm_queue_job::{absent_id, error_code, string_at, Emulator};
use crate::fleet::create_fleet;
use crate::resource_not_found_wording::not_found_message;

/// How long a test waits for a condition the clock owes before it gives up.
///
/// Generous on purpose: every wait here polls for the CONDITION and returns as soon as it
/// holds, so this bounds only a run in which the emulator never gets there.
const CONDITION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll loop waits between looks.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// The run status an assembled job's tasks carry on a queue a fleet schedules: the
/// `targetTaskRunStatus` `CreateJob` defaults to.
const RUN_STATUS_READY: &str = "READY";

/// The run status the service's own reconciliation settles a job to when no fleet associated
/// with its queue can run it, from `smithy_query(query="shape", shape="TaskRunStatus")`.
const RUN_STATUS_NOT_COMPATIBLE: &str = "NOT_COMPATIBLE";

/// The names the template below declares its steps under, in no particular order, so an
/// ordering asserted on them is the search's and not the template's.
const STEP_NAMES: [&str; 3] = ["simulate", "compose", "render"];

/// An Open Job Description job template declaring one step per name in `steps`.
fn template(name: &str, steps: &[&str]) -> String {
    json!({
        "specificationVersion": "jobtemplate-2023-09",
        "name": name,
        "steps": steps
            .iter()
            .map(|step| json!({
                "name": step,
                "script": {"actions": {"onRun": {"command": "echo"}}},
            }))
            .collect::<Vec<Value>>(),
    })
    .to_string()
}

/// A farm holding two queues: one a fleet schedules the work of, and one no fleet does.
struct Searched {
    emulator: Emulator,
    farm_id: String,
    queue_id: String,
    lonely_queue_id: String,
}

impl Searched {
    async fn new(name: &str) -> Self {
        let emulator = Emulator::new();
        let farm_id = emulator.farm(name).await;
        let queue_id = emulator.queue(&farm_id, name).await;
        let lonely_queue_id = emulator.queue(&farm_id, &format!("{name}-lonely")).await;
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
            lonely_queue_id,
        }
    }

    fn jobs_path(&self, queue_id: &str) -> String {
        format!(
            "/2023-10-12/farms/{}/queues/{queue_id}/jobs",
            self.farm_id
        )
    }

    /// Create a job of the steps `steps` under `queue_id` and return its id.
    async fn job(&self, case: &str, queue_id: &str, steps: &[&str]) -> String {
        let (status, created) = self
            .emulator
            .post(
                &self.jobs_path(queue_id),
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
        string_at(&created, "jobId")
    }

    /// Create a job on the scheduled queue and wait until the service reports it assembled.
    ///
    /// The moves a created job makes are owed by the clock, so this waits for the CONDITION
    /// rather than for a span.
    async fn settled_job(&self, case: &str, steps: &[&str]) -> String {
        let job_id = self.job(case, &self.queue_id, steps).await;
        let deadline = Instant::now() + CONDITION_DEADLINE;
        loop {
            let (status, job) = self
                .emulator
                .get(&format!("{}/{job_id}", self.jobs_path(&self.queue_id)))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected GetJob to answer 200, got {status} with {job}"
            );
            if job.get("taskRunStatus").and_then(Value::as_str) == Some(RUN_STATUS_READY) {
                return job_id;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the job's tasks never reached {RUN_STATUS_READY}, last read {job}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }

    /// One `SearchSteps` call carrying `body`, answered as it stands.
    async fn search(&self, body: Value) -> (u16, Value) {
        self.emulator
            .post(
                &format!("/2023-10-12/farms/{}/search/steps", self.farm_id),
                body,
            )
            .await
    }

    /// [`Searched::search`] for a search that must succeed.
    async fn search_ok(&self, case: &str, body: Value) -> Value {
        let (status, answer) = self.search(body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected SearchSteps to answer 200, got {status} with {answer}"
        );
        answer
    }

    /// `GetStep` for one step, which must succeed.
    async fn get_step(&self, case: &str, job_id: &str, step_id: &str) -> Value {
        let (status, body) = self
            .emulator
            .get(&format!(
                "{}/{job_id}/steps/{step_id}",
                self.jobs_path(&self.queue_id)
            ))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetStep to answer 200, got {status} with {body}"
        );
        body
    }
}

/// The steps one search answer reports, as `(jobId, name)` pairs in served order.
fn reported(case: &str, answer: &Value) -> Vec<(String, String)> {
    answer["steps"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a steps list in {answer}"))
        .iter()
        .map(|step| (string_at(step, "jobId"), string_at(step, "name")))
        .collect()
}

#[tokio::test]
async fn a_step_search_reports_the_steps_of_the_jobs_it_is_scoped_to() {
    let searched = Searched::new("search-scope").await;
    let first = searched.settled_job("the first job", &STEP_NAMES).await;
    let second = searched.settled_job("the second job", &STEP_NAMES).await;

    // The rows differ along the scope the request asks for: one job, the other job, and the
    // queue as a whole — which is what `jobId` narrows.
    let rows: Vec<(&str, Option<&str>, Vec<&String>)> = vec![
        ("scoped to the first job", Some(&first), vec![&first]),
        ("scoped to the second job", Some(&second), vec![&second]),
        ("the whole queue", None, vec![&first, &second]),
    ];

    for (case, job_id, expected_jobs) in rows {
        let mut request = json!({
            "queueIds": [searched.queue_id],
            "itemOffset": 0,
        });
        if let Some(job_id) = job_id {
            request["jobId"] = json!(job_id);
        }
        let answer = searched.search_ok(case, request).await;

        let steps = reported(case, &answer);
        let expected: Vec<(String, String)> = expected_jobs
            .iter()
            .flat_map(|job| {
                STEP_NAMES
                    .iter()
                    .map(move |name| ((*job).clone(), (*name).to_string()))
            })
            .collect();
        assert_eq!(
            steps, expected,
            "case {case:?}: expected the steps of {expected_jobs:?} in declared order, got \
             {answer}"
        );
        assert_eq!(
            answer.get("totalResults").and_then(Value::as_i64),
            Some(i64::try_from(expected.len()).unwrap_or_default()),
            "case {case:?}: expected every match counted, got {answer}"
        );
        assert!(
            answer.get("nextItemOffset").is_none(),
            "case {case:?}: expected no next offset for a page that ends the search, got \
             {answer}"
        );

        // A search reports no step of a job it is not scoped to.
        for (reported_job, name) in &steps {
            assert!(
                expected_jobs.contains(&reported_job),
                "case {case:?}: the step {name} of {reported_job} is out of the search's scope, \
                 got {answer}"
            );
        }
    }

    // Each reported step carries what the read of that step reports.
    let case = "a searched step against the read of it";
    let answer = searched
        .search_ok(
            case,
            json!({"queueIds": [searched.queue_id], "jobId": first, "itemOffset": 0}),
        )
        .await;
    for step in answer["steps"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a steps list in {answer}"))
    {
        let step_id = string_at(step, "stepId");
        let read = searched.get_step(case, &first, &step_id).await;
        for member in [
            "name",
            "lifecycleStatus",
            "taskRunStatus",
            "taskRunStatusCounts",
            "createdAt",
            "createdBy",
            "targetTaskRunStatus",
            "updatedAt",
            "updatedBy",
        ] {
            assert_eq!(
                step.get(member),
                read.get(member),
                "case {case:?}: expected the search and the read of {step_id} to agree on \
                 {member}: {step} against {read}"
            );
        }
        assert_eq!(
            string_at(step, "queueId"),
            searched.queue_id,
            "case {case:?}: expected the step to name the queue it belongs to, got {step}"
        );
    }
}

#[tokio::test]
async fn a_step_searchs_filters_select_the_steps_it_reports() {
    let searched = Searched::new("search-filters").await;
    let job_id = searched.settled_job("filtered", &STEP_NAMES).await;

    // The rows differ along the kind of filter expression and the operator it carries — the
    // string, string-list, date-time and search-term forms of `SearchFilterExpression`, a
    // nested group, and both ends of the equality operators
    // (`smithy_query(query="shape", shape="SearchFilterExpression")`).
    let past = "2000-01-01T00:00:00Z";
    let rows: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "a string filter on the step name",
            json!({"filters": [{"stringFilter": {"name": "name", "operator": "EQUAL", "value": "render"}}], "operator": "AND"}),
            vec!["render"],
        ),
        (
            "a string filter excluding one name",
            json!({"filters": [{"stringFilter": {"name": "name", "operator": "NOT_EQUAL", "value": "render"}}], "operator": "AND"}),
            vec!["simulate", "compose"],
        ),
        (
            "a list filter naming two of the steps",
            json!({"filters": [{"stringListFilter": {"name": "name", "operator": "ANY_EQUALS", "values": ["compose", "render"]}}], "operator": "AND"}),
            vec!["compose", "render"],
        ),
        (
            "a search term carried by one name",
            json!({"filters": [{"searchTermFilter": {"searchTerm": "simul", "matchType": "CONTAINS"}}], "operator": "AND"}),
            vec!["simulate"],
        ),
        (
            "a date-time filter every step is after",
            json!({"filters": [{"dateTimeFilter": {"name": "createdAt", "operator": "GREATER_THAN", "dateTime": past}}], "operator": "AND"}),
            vec!["simulate", "compose", "render"],
        ),
        (
            "a date-time filter no step is before",
            json!({"filters": [{"dateTimeFilter": {"name": "createdAt", "operator": "LESS_THAN", "dateTime": past}}], "operator": "AND"}),
            vec![],
        ),
        (
            "either of two names, as a nested group",
            json!({
                "filters": [{"groupFilter": {
                    "filters": [
                        {"stringFilter": {"name": "name", "operator": "EQUAL", "value": "simulate"}},
                        {"stringFilter": {"name": "name", "operator": "EQUAL", "value": "compose"}},
                    ],
                    "operator": "OR",
                }}],
                "operator": "AND",
            }),
            vec!["simulate", "compose"],
        ),
        (
            "two filters that cannot both hold",
            json!({
                "filters": [
                    {"stringFilter": {"name": "name", "operator": "EQUAL", "value": "simulate"}},
                    {"stringFilter": {"name": "name", "operator": "EQUAL", "value": "compose"}},
                ],
                "operator": "AND",
            }),
            vec![],
        ),
        (
            "the run status every step of the job is in",
            json!({"filters": [{"stringFilter": {"name": "taskRunStatus", "operator": "EQUAL", "value": RUN_STATUS_READY}}], "operator": "AND"}),
            vec!["simulate", "compose", "render"],
        ),
    ];

    for (case, filters, expected) in rows {
        let answer = searched
            .search_ok(
                case,
                json!({
                    "queueIds": [searched.queue_id],
                    "jobId": job_id,
                    "itemOffset": 0,
                    "filterExpressions": filters,
                }),
            )
            .await;
        let names: Vec<String> = reported(case, &answer)
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        assert_eq!(
            names,
            expected
                .iter()
                .map(|name| (*name).to_string())
                .collect::<Vec<String>>(),
            "case {case:?}: expected the filter to select {expected:?}, got {answer}"
        );
        assert_eq!(
            answer.get("totalResults").and_then(Value::as_i64),
            Some(i64::try_from(expected.len()).unwrap_or_default()),
            "case {case:?}: expected the matches counted, got {answer}"
        );
    }
}

#[tokio::test]
async fn a_step_search_orders_and_pages_the_steps_it_reports() {
    let searched = Searched::new("search-paging").await;
    let job_id = searched.settled_job("ordered", &STEP_NAMES).await;

    // Ordering: the rows are the two published sort orders
    // (`smithy_query(query="shape", shape="SortOrder")`), over the one field the steps differ
    // in, so each row's expected order is the names sorted that way.
    let mut ascending: Vec<String> = STEP_NAMES.iter().map(|name| (*name).to_string()).collect();
    ascending.sort();
    let mut descending = ascending.clone();
    descending.reverse();
    for (case, order, expected) in [
        ("sorted by name ascending", "ASCENDING", &ascending),
        ("sorted by name descending", "DESCENDING", &descending),
    ] {
        let answer = searched
            .search_ok(
                case,
                json!({
                    "queueIds": [searched.queue_id],
                    "jobId": job_id,
                    "itemOffset": 0,
                    "sortExpressions": [{"fieldSort": {"name": "name", "sortOrder": order}}],
                }),
            )
            .await;
        let names: Vec<String> = reported(case, &answer)
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        assert_eq!(
            &names, expected,
            "case {case:?}: expected the steps in {order} name order, got {answer}"
        );
    }

    // Paging: the rows are the page sizes a client walks the same three steps with, from one
    // at a time to a page larger than the search itself.
    for (case, page_size) in [
        ("one step per page", 1),
        ("two steps per page", 2),
        ("a page larger than the search", 10),
    ] {
        let mut offset = 0_i64;
        let mut walked: Vec<String> = Vec::new();
        loop {
            let answer = searched
                .search_ok(
                    case,
                    json!({
                        "queueIds": [searched.queue_id],
                        "jobId": job_id,
                        "itemOffset": offset,
                        "pageSize": page_size,
                        "sortExpressions": [{"fieldSort": {"name": "name", "sortOrder": "ASCENDING"}}],
                    }),
                )
                .await;
            let names: Vec<String> = reported(case, &answer)
                .into_iter()
                .map(|(_, name)| name)
                .collect();
            assert!(
                names.len() <= page_size,
                "case {case:?}: expected at most {page_size} steps in a page, got {answer}"
            );
            assert_eq!(
                answer.get("totalResults").and_then(Value::as_i64),
                Some(i64::try_from(STEP_NAMES.len()).unwrap_or_default()),
                "case {case:?}: expected every match counted on every page, got {answer}"
            );
            walked.extend(names);
            match answer.get("nextItemOffset").and_then(Value::as_i64) {
                Some(next) => {
                    assert!(
                        next > offset,
                        "case {case:?}: expected the next page to start past {offset}, got \
                         {answer}"
                    );
                    offset = next;
                }
                None => break,
            }
        }
        assert_eq!(
            walked, ascending,
            "case {case:?}: expected the pages to walk every step exactly once"
        );
    }
}

#[tokio::test]
async fn a_filter_expression_larger_than_the_service_evaluates_is_refused() {
    let searched = Searched::new("search-bounds").await;
    let job_id = searched.settled_job("bounded", &STEP_NAMES).await;

    /// The deepest nesting of `groupFilter` expressions the service evaluates, from
    /// `service_com_amazonaws_deadline_deadline::state::MAX_FILTER_DEPTH`: the tree arrives
    /// from the request, so the walk over it is bounded rather than trusted.
    const MAX_FILTER_DEPTH: usize = deadline_state::MAX_FILTER_DEPTH;

    /// A filter that holds for every step of the job, as the innermost expression of a
    /// nesting: what is under test is the nesting, not the comparison.
    fn innermost() -> Value {
        json!({
            "filters": [{"stringFilter": {"name": "jobId", "operator": "NOT_EQUAL", "value": "nothing"}}],
            "operator": "AND",
        })
    }

    /// A filter expression nesting `depth` levels of `groupFilter`, the innermost holding.
    fn nested(depth: usize) -> Value {
        let mut expression = innermost();
        for _ in 1..depth {
            expression = json!({
                "filters": [{"groupFilter": expression}],
                "operator": "AND",
            });
        }
        expression
    }

    // The rows are the published bounds of the nesting and the step past each: the deepest
    // nesting the service evaluates is answered, and one level deeper is refused.
    for (case, depth) in [
        ("a single level", 1),
        ("two levels", 2),
        ("the deepest nesting evaluated", MAX_FILTER_DEPTH),
    ] {
        let answer = searched
            .search_ok(
                case,
                json!({
                    "queueIds": [searched.queue_id],
                    "jobId": job_id,
                    "itemOffset": 0,
                    "filterExpressions": nested(depth),
                }),
            )
            .await;
        assert_eq!(
            answer.get("totalResults").and_then(Value::as_i64),
            Some(i64::try_from(STEP_NAMES.len()).unwrap_or_default()),
            "case {case:?}: expected the nesting to be evaluated, got {answer}"
        );
    }

    let case = "one level deeper than the service evaluates";
    let (status, answer) = searched
        .search(json!({
            "queueIds": [searched.queue_id],
            "jobId": job_id,
            "itemOffset": 0,
            "filterExpressions": nested(MAX_FILTER_DEPTH + 1),
        }))
        .await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected the request to be refused, got {status} with {answer}"
    );
    assert_eq!(
        error_code(&answer),
        "ValidationException",
        "case {case:?}: expected the invalid-request error, got {answer}"
    );
    assert_eq!(
        answer.get("message").and_then(Value::as_str),
        Some(
            format!(
                "The filter expression nests deeper than the {MAX_FILTER_DEPTH} levels this \
                 service evaluates."
            )
            .as_str()
        ),
        "case {case:?}: expected the refusal to state the bound it passed, got {answer}"
    );

    // The refused request changed nothing: the steps are still reported as they were.
    let answer = searched
        .search_ok(
            "after the refusal",
            json!({"queueIds": [searched.queue_id], "jobId": job_id, "itemOffset": 0}),
        )
        .await;
    assert_eq!(
        answer.get("totalResults").and_then(Value::as_i64),
        Some(i64::try_from(STEP_NAMES.len()).unwrap_or_default()),
        "expected the refused search to have left the job's steps alone, got {answer}"
    );
}

#[tokio::test]
async fn a_step_search_reports_the_steps_of_a_job_no_fleet_can_pick_up_as_settled() {
    let searched = Searched::new("search-settled").await;
    // The job is created on the queue NO fleet schedules, so the service's own reconciliation
    // settles it: nothing can ever pick its tasks up.
    let case = "a job on a queue with no fleet association";
    let job_id = searched
        .job(case, &searched.lonely_queue_id, &STEP_NAMES)
        .await;

    // The settlement is owed by the clock, so this waits for the CONDITION — the search
    // reporting the steps in the status it leaves them in — and never for a fixed time.
    let deadline = Instant::now() + CONDITION_DEADLINE;
    let answer = loop {
        let answer = searched
            .search_ok(
                case,
                json!({
                    "queueIds": [searched.lonely_queue_id],
                    "jobId": job_id,
                    "itemOffset": 0,
                }),
            )
            .await;
        let settled = answer["steps"]
            .as_array()
            .is_some_and(|steps| {
                !steps.is_empty()
                    && steps.iter().all(|step| {
                        step.get("taskRunStatus").and_then(Value::as_str)
                            == Some(RUN_STATUS_NOT_COMPATIBLE)
                    })
            });
        if settled {
            break answer;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the steps never settled to {RUN_STATUS_NOT_COMPATIBLE}, last read \
             {answer}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    };

    for step in answer["steps"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a steps list in {answer}"))
    {
        // The service applied the settlement to the step's tasks, so the step records that
        // update: `StepLifecycleStatus` `UPDATE_SUCCEEDED`
        // (`smithy_query(query="shape", shape="StepLifecycleStatus")`).
        assert_eq!(
            step.get("lifecycleStatus").and_then(Value::as_str),
            Some("UPDATE_SUCCEEDED"),
            "case {case:?}: expected the step to record the settlement, got {step}"
        );
        assert_eq!(
            string_at(step, "queueId"),
            searched.lonely_queue_id,
            "case {case:?}: expected the step to name its own queue, got {step}"
        );
    }

    // The job itself reports the same verdict its steps do.
    let (status, job) = searched
        .emulator
        .get(&format!(
            "{}/{job_id}",
            searched.jobs_path(&searched.lonely_queue_id)
        ))
        .await;
    assert_eq!(
        (status, job.get("taskRunStatus").and_then(Value::as_str)),
        (200, Some(RUN_STATUS_NOT_COMPATIBLE)),
        "case {case:?}: expected the job to report the settlement too, got {job}"
    );
}

#[tokio::test]
async fn a_step_search_of_a_resource_this_emulator_does_not_hold_is_refused_as_that_level() {
    let searched = Searched::new("search-refusals").await;
    let job_id = searched.settled_job("refused", &STEP_NAMES).await;
    let absent_farm = absent_id("farm", &format!("{:032x}", 0x21));
    let absent_queue = absent_id("queue", &format!("{:032x}", 0x22));

    // A level of `farm -> queue` this store does not hold is reported as that level; every id
    // is well formed for its modelled label pattern, so the handler is what decides.
    let rows: Vec<(&str, String, Value, &str, &String)> = vec![
        (
            "an unheld farm",
            format!("/2023-10-12/farms/{absent_farm}/search/steps"),
            json!({"queueIds": [searched.queue_id], "itemOffset": 0}),
            "farm",
            &absent_farm,
        ),
        (
            "an unheld queue",
            format!("/2023-10-12/farms/{}/search/steps", searched.farm_id),
            json!({"queueIds": [absent_queue], "itemOffset": 0}),
            "queue",
            &absent_queue,
        ),
        (
            "a held queue named beside an unheld one",
            format!("/2023-10-12/farms/{}/search/steps", searched.farm_id),
            json!({"queueIds": [searched.queue_id, absent_queue], "itemOffset": 0}),
            "queue",
            &absent_queue,
        ),
    ];

    for (case, path, body, resource_type, resource_id) in rows {
        let (status, answer) = searched.emulator.post(&path, body).await;
        assert_eq!(
            status, 404,
            "case {case:?}: expected 404, got {status} with {answer}"
        );
        assert_eq!(
            error_code(&answer),
            "ResourceNotFoundException",
            "case {case:?}: expected the missing-resource error, got {answer}"
        );
        assert_eq!(
            answer.get("message").and_then(Value::as_str),
            Some(not_found_message(resource_type, resource_id).as_str()),
            "case {case:?}: expected the sentence for a missing {resource_type}, got {answer}"
        );
    }

    // A job id of a job the searched queue does not hold is a scope with nothing in it, not a
    // refusal: the search ran over the queues it names and found no step of that job.
    let case = "a job the queue does not hold";
    let answer = searched
        .search_ok(
            case,
            json!({
                "queueIds": [searched.lonely_queue_id],
                "jobId": job_id,
                "itemOffset": 0,
            }),
        )
        .await;
    assert_eq!(
        (
            answer["steps"].as_array().map(Vec::len),
            answer.get("totalResults").and_then(Value::as_i64),
        ),
        (Some(0), Some(0)),
        "case {case:?}: expected an empty search, got {answer}"
    );
}
