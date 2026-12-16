// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `ListTrainingJobsForHyperParameterTuningJob`.
//!
//! Every case goes over the wire through the same router the production binary builds,
//! reusing the harness in `inference_deployment_lifecycle` (`Emulator`) and the one valid
//! create body in `hyperparameter_tuning_job`, so what these tests exercise is what a real
//! SDK client gets.
//!
//! The suites assert RULES over TABLES of inputs rather than one recorded call:
//!
//! * the listing reports one summary per training job the tuning job LAUNCHED, and each
//!   summary's status, times and failure reason are the ones the training-job reader
//!   reports for the same job — tested for every number of children the search may launch;
//! * `ObjectiveStatus` follows the child's own work: `Pending` while it is still running
//!   and no metric beside it, and the status the search evaluated once that work is over;
//! * `SortBy`/`SortOrder` order the result set and the tie-break stays the job's name
//!   ascending in both directions, so children sharing a key keep one order;
//! * `MaxResults` and `NextToken` walk the children exactly once, whatever the page size;
//! * `StatusEquals` selects on the child's own status;
//! * a name this account holds no tuning job under is 400 `ResourceNotFound` carrying the
//!   tuning-job family's not-found sentence, and a value outside a modelled enum is a 400
//!   `ValidationException`.
//!
//! # What the objective-metric cases can observe here
//!
//! No Amazon S3 is mounted beside this service in these tests, so the training jobs a search
//! launches cannot read the channels their definition names: every one of them fails and
//! evaluates no objective metric (the sibling suite `hyperparameter_tuning_job` asserts the
//! same thing of the tuning job's own counters). So the `Succeeded` objective status and the
//! ordering by `FinalObjectiveMetricValue` have no child to report here, and what these cases
//! pin instead is the half that IS observable: `Pending` while a child runs, `Failed` for one
//! that emitted no metric, no metric value in either, and a child without one left out of the
//! results ordered by that metric altogether.

use std::collections::BTreeSet;
use std::time::Duration;

use serde_json::{json, Value};

use crate::hyperparameter_tuning_job::valid_body;
use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator};

/// How long a poll for the children's own terminal status may take before the test gives up.
///
/// A launched training job is over only once the clock owes its terminal status, so the wait
/// is for that CONDITION rather than for a fixed time; this deadline is generous against the
/// span those jobs take so the test does not depend on how fast the host runs.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(120);

/// How long the polls below wait between reads.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// `TrainingJobStatus`' members, as the model declares them — the set `StatusEquals` selects
/// on (`smithy_query(query="shape",shape="TrainingJobStatus")`).
const TRAINING_JOB_STATUSES: [&str; 6] = [
    "Completed",
    "Deleting",
    "Failed",
    "InProgress",
    "Stopped",
    "Stopping",
];

/// A create body whose search launches `total` training jobs.
fn tuning_body(name: &str, total: i64) -> Value {
    let mut body = valid_body(name);
    body["HyperParameterTuningJobConfig"]["ResourceLimits"] = json!({
        "MaxNumberOfTrainingJobs": total,
        "MaxParallelTrainingJobs": 1,
    });
    body
}

/// The summaries `ListTrainingJobsForHyperParameterTuningJob` answers `request` with.
async fn listed(emulator: &Emulator, request: &Value) -> Vec<Value> {
    let answer = emulator
        .ok("ListTrainingJobsForHyperParameterTuningJob", request)
        .await;
    summaries(&answer)
}

/// The `TrainingJobSummaries` of one answer; a list is required, so an answer without one is
/// a failure rather than an empty page.
fn summaries(answer: &Value) -> Vec<Value> {
    answer
        .get("TrainingJobSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected TrainingJobSummaries in {answer}"))
        .clone()
}

/// The `TrainingJobName` of every summary, in the order the listing reported them.
fn names(summaries: &[Value]) -> Vec<String> {
    summaries
        .iter()
        .map(|summary| str_field(summary, "TrainingJobName"))
        .collect()
}

/// Whether `status` is one a training job never leaves on its own.
fn terminal(status: &str) -> bool {
    matches!(status, "Completed" | "Failed" | "Stopped")
}

/// List the tuning job's children until every one of them has reached a terminal status, and
/// answer that listing.
///
/// Waits for the CONDITION — the children leaving `InProgress` — rather than for a duration,
/// because the status each of them moves into is owed by the clock and a loaded host must not
/// decide whether the test sees it.
async fn poll_until_children_settle(emulator: &Emulator, name: &str, case: &str) -> Vec<Value> {
    let request = json!({ "HyperParameterTuningJobName": name });
    let deadline = ::std::time::Instant::now() + TERMINAL_DEADLINE;
    loop {
        let page = listed(emulator, &request).await;
        if !page.is_empty()
            && page
                .iter()
                .all(|summary| terminal(&str_field(summary, "TrainingJobStatus")))
        {
            return page;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: the launched training jobs never settled, last read {page:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: the listing reports one summary per training job the tuning job LAUNCHED, and every
/// member a summary shares with the training job itself — its ARN, status, creation and
/// training times and failure reason — is the one the training-job reader reports for that
/// same job, because the listing reads those jobs' own records.
///
/// The rows differ in how many children the search launches, from one to the most this
/// emulator's search performs.
#[tokio::test]
async fn the_listing_reports_the_launched_training_jobs_as_their_own_reader_does() {
    // (case, the tuning job's name, how many training jobs its search launches)
    let rows = [
        ("one child", "list-children-one", 1_i64),
        ("two children", "list-children-two", 2),
        ("the search's own bound", "list-children-four", 4),
    ];

    for (case, name, total) in rows {
        // One store per row, so the training jobs this row reads back are the children of
        // the one tuning job it created.
        let emulator = Emulator::new();
        emulator
            .ok("CreateHyperParameterTuningJob", &tuning_body(name, total))
            .await;

        let page = poll_until_children_settle(&emulator, name, case).await;
        assert_eq!(
            page.len(),
            usize::try_from(total).expect("a positive child count"),
            "case {case:?}: the listing reports every launched training job, got {page:?}"
        );

        // The same jobs the training-job listing reports: this store holds no other training
        // job, so the two listings name the same set.
        let every_training_job = emulator.ok("ListTrainingJobs", &json!({})).await;
        let held: BTreeSet<String> = summaries(&every_training_job)
            .iter()
            .map(|summary| str_field(summary, "TrainingJobName"))
            .collect();
        assert_eq!(
            names(&page).into_iter().collect::<BTreeSet<String>>(),
            held,
            "case {case:?}: the children are the account's training jobs, got {page:?}"
        );

        for summary in &page {
            let child = str_field(summary, "TrainingJobName");
            assert_eq!(
                summary.get("TuningJobName").and_then(Value::as_str),
                Some(name),
                "case {case:?}/{child}: the summary names the tuning job that launched it, \
                 got {summary}"
            );
            // "A list of the hyperparameters for which you specified ranges to search": the
            // ranges this body declares, and not the static hyperparameters beside them.
            let tuned: BTreeSet<String> = summary
                .get("TunedHyperParameters")
                .and_then(Value::as_object)
                .unwrap_or_else(|| {
                    panic!("case {case:?}/{child}: expected TunedHyperParameters in {summary}")
                })
                .keys()
                .cloned()
                .collect();
            assert_eq!(
                tuned,
                BTreeSet::from(["eta".to_string(), "max_depth".to_string()]),
                "case {case:?}/{child}: the search's own values are reported, got {summary}"
            );

            let described = emulator
                .ok("DescribeTrainingJob", &json!({ "TrainingJobName": child }))
                .await;
            for member in [
                "TrainingJobArn",
                "TrainingJobStatus",
                "CreationTime",
                "TrainingStartTime",
                "TrainingEndTime",
                "FailureReason",
            ] {
                assert_eq!(
                    summary.get(member),
                    described.get(member),
                    "case {case:?}/{child}: {member} is the training job's own, got {summary} \
                     against {described}"
                );
            }
        }
    }
}

/// RULE: `ObjectiveStatus` follows the CHILD's own work — `Pending` with no metric beside it
/// while the job is still running, and the status the search evaluated once that work is over;
/// a job that returned no objective metric carries none, and is not listed at all when the
/// results are ordered by that metric's value.
#[tokio::test]
async fn the_objective_metric_is_reported_only_for_work_that_evaluated_one() {
    let emulator = Emulator::new();
    let name = "objective-status-job";
    emulator
        .ok("CreateHyperParameterTuningJob", &tuning_body(name, 1))
        .await;
    let request = json!({ "HyperParameterTuningJobName": name });

    // A caller listing straight after the create still observes the running child: the span
    // before a training job's terminal status is never zero.
    let running = listed(&emulator, &request).await;
    assert_eq!(
        running.len(),
        1,
        "case {name:?}: the search launched one training job, so the listing reports it \
         whatever status it is in, got {running:?}"
    );
    for summary in &running {
        assert_eq!(
            summary.get("TrainingJobStatus").and_then(Value::as_str),
            Some("InProgress"),
            "case {name:?}: the launched job is still running, got {summary}"
        );
        assert_eq!(
            summary.get("ObjectiveStatus").and_then(Value::as_str),
            Some("Pending"),
            "case {name:?}: evaluation of a running job's objective metric is pending, got \
             {summary}"
        );
        assert!(
            summary
                .get("FinalHyperParameterTuningJobObjectiveMetric")
                .is_none(),
            "case {name:?}: no metric value for work that has not finished, got {summary}"
        );
    }

    // Once the work is over: nothing here mounts the Amazon S3 the channels name, so the run
    // emitted no objective metric at all — which is the `Failed` objective status, with no
    // metric value beside it.
    let settled = poll_until_children_settle(&emulator, name, name).await;
    for summary in &settled {
        assert_eq!(
            summary.get("ObjectiveStatus").and_then(Value::as_str),
            Some("Failed"),
            "case {name:?}: a job that emitted no objective metric evaluated none, got {summary}"
        );
        assert!(
            summary
                .get("FinalHyperParameterTuningJobObjectiveMetric")
                .is_none(),
            "case {name:?}: never a metric value for work nothing measured, got {summary}"
        );
    }

    // "If the value of this field is FinalObjectiveMetricValue, any training jobs that did
    // not return an objective metric are not listed."
    let by_metric = listed(
        &emulator,
        &json!({
            "HyperParameterTuningJobName": name,
            "SortBy": "FinalObjectiveMetricValue",
        }),
    )
    .await;
    assert!(
        by_metric.is_empty(),
        "case {name:?}: a child that returned no objective metric is not listed under that \
         sort key, got {by_metric:?}"
    );
}

/// RULE: `SortBy` and `SortOrder` order the result set, and the tie-break stays
/// `TrainingJobName` ascending in BOTH directions — so children sharing a sort key (one
/// launch instant, one status) keep a single order whichever way the page is sorted.
#[tokio::test]
async fn sort_by_and_sort_order_order_the_children() {
    let emulator = Emulator::new();
    let name = "sorted-children-job";
    emulator
        .ok("CreateHyperParameterTuningJob", &tuning_body(name, 4))
        .await;
    let settled = poll_until_children_settle(&emulator, name, name).await;
    let mut ascending = names(&settled);
    ascending.sort();
    let descending: Vec<String> = ascending.iter().rev().cloned().collect();

    // (case, SortBy, SortOrder, whether the children are reported in reverse name order)
    let rows = [
        ("the documented defaults", None, None, false),
        ("by name", Some("Name"), Some("Ascending"), false),
        ("by name, reversed", Some("Name"), Some("Descending"), true),
        // The search launches every child of one create at one instant, so the creation-time
        // key TIES and the name tie-break decides — in both directions.
        ("by creation time", Some("CreationTime"), Some("Ascending"), false),
        (
            "by creation time, reversed",
            Some("CreationTime"),
            Some("Descending"),
            false,
        ),
        // Every child of this create ends in the same status, so the status key ties too.
        ("by status", Some("Status"), Some("Ascending"), false),
        ("by status, reversed", Some("Status"), Some("Descending"), false),
    ];

    for (case, sort_by, sort_order, reversed) in rows {
        let expected = if reversed { &descending } else { &ascending };
        let mut request = json!({ "HyperParameterTuningJobName": name });
        if let Some(sort_by) = sort_by {
            request["SortBy"] = json!(sort_by);
        }
        if let Some(sort_order) = sort_order {
            request["SortOrder"] = json!(sort_order);
        }
        let page = listed(&emulator, &request).await;
        assert_eq!(
            &names(&page),
            expected,
            "case {case:?}: the children are reported in that order, got {page:?}"
        );
    }
}

/// RULE: `MaxResults` bounds one page and `NextToken` resumes after it, so a paginating client
/// walks the children exactly once and stops — whatever the page size, and with no token on
/// the page that reaches the end.
#[tokio::test]
async fn max_results_and_next_token_walk_the_children_once() {
    let emulator = Emulator::new();
    let name = "paged-children-job";
    emulator
        .ok("CreateHyperParameterTuningJob", &tuning_body(name, 4))
        .await;
    let settled = poll_until_children_settle(&emulator, name, name).await;
    let mut every = names(&settled);
    every.sort();

    // A page size per row: under, at and over the number of children, plus the documented
    // default an absent `MaxResults` takes.
    for page_size in [None, Some(1_i64), Some(2), Some(3), Some(4), Some(100)] {
        let case = format!("MaxResults {page_size:?}");
        let mut walked: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        loop {
            let mut request = json!({ "HyperParameterTuningJobName": name });
            if let Some(page_size) = page_size {
                request["MaxResults"] = json!(page_size);
            }
            if let Some(token) = token.as_deref() {
                request["NextToken"] = json!(token);
            }
            let answer = emulator
                .ok("ListTrainingJobsForHyperParameterTuningJob", &request)
                .await;
            let page = summaries(&answer);
            if let Some(page_size) = page_size {
                assert!(
                    i64::try_from(page.len()).unwrap_or(i64::MAX) <= page_size,
                    "case {case:?}: a page holds at most MaxResults entries, got {page:?}"
                );
            }
            walked.extend(names(&page));
            match answer.get("NextToken").and_then(Value::as_str) {
                Some(next) => token = Some(next.to_string()),
                None => break,
            }
            assert!(
                walked.len() <= every.len(),
                "case {case:?}: the walk must terminate, got {walked:?}"
            );
        }
        assert_eq!(
            walked, every,
            "case {case:?}: the pages cover every child exactly once, in order"
        );
    }

    // A token that resolves to no child of this result set is refused rather than silently
    // restarting the walk.
    let (status, refused) = emulator
        .call(
            "ListTrainingJobsForHyperParameterTuningJob",
            &json!({ "HyperParameterTuningJobName": name, "NextToken": "not-a-token" }),
        )
        .await;
    assert_eq!(
        (status, error_code(&refused).as_str()),
        (400, "ValidationException"),
        "case {name:?}: a stale token is refused, got {status} with {refused}"
    );
}

/// RULE: `StatusEquals` returns only the children whose OWN status is the one it names, so a
/// member no child is in selects nothing. Every member of the modelled enum is a row, and
/// which children each row expects is derived from the statuses they really reached rather
/// than assumed.
#[tokio::test]
async fn status_equals_selects_on_the_childs_own_status() {
    let emulator = Emulator::new();
    let name = "status-filtered-job";
    emulator
        .ok("CreateHyperParameterTuningJob", &tuning_body(name, 2))
        .await;
    let settled = poll_until_children_settle(&emulator, name, name).await;

    for status in TRAINING_JOB_STATUSES {
        // The children this status selects, derived per child from the statuses they really
        // reached rather than from an assumption that one create's children share one — and
        // in the default `Name` ascending order the listing reports them in.
        let mut expected: Vec<String> = settled
            .iter()
            .filter(|summary| str_field(summary, "TrainingJobStatus") == status)
            .map(|summary| str_field(summary, "TrainingJobName"))
            .collect();
        expected.sort();
        let page = listed(
            &emulator,
            &json!({ "HyperParameterTuningJobName": name, "StatusEquals": status }),
        )
        .await;
        assert_eq!(
            names(&page),
            expected,
            "case {status:?}: only the children in that status are reported (the settled \
             children are {settled:?}), got {page:?}"
        );
    }
}

/// RULE: a name this account holds no tuning job under names nothing to list, so the call is
/// refused 400 `ResourceNotFound` with the tuning-job family's not-found sentence naming the
/// name the request sent — never a 200 with an empty list, which a caller could not tell from
/// a tuning job that launched nothing. A name the account DOES hold is resolved whatever its
/// casing, because the name is not case sensitive.
#[tokio::test]
async fn an_unknown_tuning_job_name_names_nothing_to_list() {
    let emulator = Emulator::new();
    let held = "listed-tuning-job";
    emulator
        .ok("CreateHyperParameterTuningJob", &tuning_body(held, 1))
        .await;
    let released = "released-tuning-job";
    emulator
        .ok("CreateHyperParameterTuningJob", &tuning_body(released, 1))
        .await;
    emulator
        .ok(
            "DeleteHyperParameterTuningJob",
            &json!({ "HyperParameterTuningJobName": released }),
        )
        .await;

    // Every row is a name inside `HyperParameterTuningJobName`'s modelled length and pattern,
    // so what is refused is the lookup and not the boundary validator.
    for case in [
        "no-such-tuning-job",
        "listed",
        "listed-tuning-job-suffix",
        released,
    ] {
        let (status, refused) = emulator
            .call(
                "ListTrainingJobsForHyperParameterTuningJob",
                &json!({ "HyperParameterTuningJobName": case }),
            )
            .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ResourceNotFound"),
            "case {case:?}: a name naming no job is the not-found every tuning-job lookup \
             states, got {status} with {refused}"
        );
        assert_eq!(
            message(&refused),
            service_com_amazonaws_sagemaker_sagemaker::state::tuning_job_not_found(case),
            "case {case:?}: the refusal names the job as the request spelled it, got {refused}"
        );
    }

    // "HyperParameterTuningJobName ... is not case sensitive", so a listing spelling the name
    // differently addresses the same job and reports its children.
    let folded = listed(
        &emulator,
        &json!({ "HyperParameterTuningJobName": held.to_ascii_uppercase() }),
    )
    .await;
    assert_eq!(
        folded.len(),
        1,
        "case {held:?}: a folded name addresses the same job, got {folded:?}"
    );
}

/// RULE: `SortBy`, `SortOrder` and `StatusEquals` each name exactly one member of their
/// modelled enum, so a value that is no member at all is refused 400 `ValidationException`
/// rather than ordered by another key or quietly matching nothing.
#[tokio::test]
async fn a_value_outside_a_modelled_enum_is_refused() {
    let emulator = Emulator::new();
    let name = "enum-checked-job";
    emulator
        .ok("CreateHyperParameterTuningJob", &tuning_body(name, 1))
        .await;

    // (case, the member, the value that is no member of its enum)
    let rows = [
        ("an unknown sort field", "SortBy", "Oldest"),
        ("a sort field of another listing", "SortBy", "FailureReason"),
        ("an unknown sort order", "SortOrder", "Reverse"),
        ("a lower-cased sort order", "SortOrder", "ascending"),
        ("an unknown status", "StatusEquals", "Done"),
        ("a status of another resource", "StatusEquals", "InService"),
    ];

    for (case, member, value) in rows {
        let mut request = json!({ "HyperParameterTuningJobName": name });
        request[member] = json!(value);
        let (status, refused) = emulator
            .call("ListTrainingJobsForHyperParameterTuningJob", &request)
            .await;
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case:?}: {member}={value:?} is refused, got {status} with {refused}"
        );
        // The refusal names the member it refused, in whichever casing the layer that
        // refused it spells members with.
        let text = message(&refused).to_ascii_lowercase();
        assert!(
            text.contains(&member.to_ascii_lowercase()),
            "case {case:?}: the refusal names the member it refused, got {refused}"
        );
    }
}
