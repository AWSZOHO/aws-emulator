// SPDX-License-Identifier: CC0-1.0

//! The modelled LISTS a described service job reports, end to end over the wire.
//!
//! The RULES under test:
//!
//! * `DescribeServiceJobResponse$attempts` ("a list of job attempts associated with the
//!   service job") is a modelled LIST, so a job no dispatch has started an attempt for
//!   reports it PRESENT and EMPTY rather than missing — the same rule the rest of this
//!   service's reads answer collections by (`described_empty_collections.rs`): "absent" and
//!   "empty" are different answers to a client counting attempts.
//! * `DescribeServiceJobResponse$capacityUsage` is "the configured capacity for the service
//!   job, such as the number of instances. The number of instances should be the same value
//!   as the `serviceRequestPayload.InstanceCount` field"
//!   (`smithy_query(query="shape", shape="DescribeServiceJobResponse")`) — the capacity the
//!   job's OWN REQUEST configured, one entry per instance type it asks for
//!   (`ServiceJobCapacityUsageDetail$capacityUnit`: "for service jobs, this is the instance
//!   type") — so it is reported for every job this service holds, at every point of the
//!   job's life, and is the empty list for a request that configured none.
//! * `ListServiceJobs` reports that same capacity for the same record, so the two readers of
//!   one service job cannot disagree about it.
//!
//! The rows differ along what the rule generalises over: whether the request states one
//! `ResourceConfig` or several `InstanceGroups`, how many groups and of which instance type,
//! whether two groups name the SAME type (one entry, the quantities summed), whether the
//! request names an instance type at all (the unit is then `NUM_INSTANCES`, which
//! `CapacityLimit$capacityUnit` documents for instances whatever their type), and whether it
//! states a `ResourceConfig` at all. Each row is read at three points of the job's life: at
//! the submit, once the clock has moved it on, and after a `TerminateServiceJob` ended it.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::job_lifecycle::Batch;
use crate::service_job_capacity_placement::{environment_and_queue, submit};

/// An instance type a `ResourceConfig` can ask for: the example the `capacityUnit` doc
/// itself names.
const SMALL_INSTANCE_TYPE: &str = "ml.m5.large";

/// A second instance type, so a request naming two groups of different types is covered.
/// Named in the `ResourceConfig` doc's instance-type list.
const LARGE_INSTANCE_TYPE: &str = "ml.p4d.24xlarge";

/// How long the poll below gives the clock: far longer than the spans this service gives a
/// service job's moves, so a loaded host still settles well inside it.
const SETTLE_DEADLINE: Duration = Duration::from_secs(60);

/// How often that poll looks again. Only the loop's condition decides when it stops.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// `DescribeServiceJob`, requiring the 200.
async fn described(batch: &Batch, case: &str, job_id: &str) -> Value {
    let (status, body) = batch
        .call("/v1/describeservicejob", json!({"jobId": job_id}))
        .await;
    assert_eq!(
        status, 200,
        "case {case}: expected DescribeServiceJob to answer 200, got {status} {body}"
    );
    body
}

/// Look again until `job_id` reports `status`, answering the read that saw it.
async fn polled_until(batch: &Batch, case: &str, job_id: &str, status: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let detail = described(batch, case, job_id).await;
        if detail["status"].as_str() == Some(status) {
            return detail;
        }
        assert!(
            Instant::now() < deadline,
            "case {case}: expected the status {status:?}, last read {detail}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The `capacityUsage` of a described job or of a listed summary, as (unit, quantity) pairs
/// in the order the answer carried them.
fn capacity(reported: &Value) -> Vec<(String, f64)> {
    reported["capacityUsage"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                entry["capacityUnit"].as_str().unwrap_or("<none>").to_string(),
                entry["quantity"].as_f64().unwrap_or(f64::NAN),
            )
        })
        .collect()
}

/// One row: what the request configures, and the capacity every reader must report for it.
struct Row {
    /// What this row varies; named in every assertion.
    case: &'static str,
    /// The suffix the row's job is named with.
    suffix: &'static str,
    payload: String,
    /// The entries expected, ordered by capacity unit.
    expected: Vec<(String, f64)>,
}

/// The table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "one ResourceConfig naming an instance type",
            suffix: "one-type",
            payload: json!({
                "TrainingJobName": "t-one-type",
                "ResourceConfig": {"InstanceType": SMALL_INSTANCE_TYPE, "InstanceCount": 2},
            })
            .to_string(),
            expected: vec![(SMALL_INSTANCE_TYPE.to_string(), 2.0)],
        },
        Row {
            case: "a ResourceConfig stating a count and no instance type",
            suffix: "no-instance-type",
            payload: json!({"ResourceConfig": {"InstanceCount": 3}}).to_string(),
            expected: vec![(state::CAPACITY_UNIT_NUM_INSTANCES.to_string(), 3.0)],
        },
        Row {
            case: "two instance groups of different types",
            suffix: "two-groups",
            payload: json!({
                "ResourceConfig": {
                    "InstanceGroups": [
                        {"InstanceType": LARGE_INSTANCE_TYPE, "InstanceCount": 2},
                        {"InstanceType": SMALL_INSTANCE_TYPE, "InstanceCount": 1},
                    ],
                },
            })
            .to_string(),
            // One entry per unit, ordered by unit, whichever order the request listed them.
            expected: vec![
                (SMALL_INSTANCE_TYPE.to_string(), 1.0),
                (LARGE_INSTANCE_TYPE.to_string(), 2.0),
            ],
        },
        Row {
            case: "two instance groups of the same type",
            suffix: "same-type",
            payload: json!({
                "ResourceConfig": {
                    "InstanceGroups": [
                        {"InstanceType": SMALL_INSTANCE_TYPE, "InstanceCount": 1},
                        {"InstanceType": SMALL_INSTANCE_TYPE, "InstanceCount": 4},
                    ],
                },
            })
            .to_string(),
            expected: vec![(SMALL_INSTANCE_TYPE.to_string(), 5.0)],
        },
        Row {
            case: "a request that states no ResourceConfig at all",
            suffix: "no-config",
            payload: json!({"TrainingJobName": "t-no-config"}).to_string(),
            expected: Vec::new(),
        },
        Row {
            case: "a payload that is not a JSON object",
            suffix: "bare-string",
            payload: "\"a bare JSON string\"".to_string(),
            expected: Vec::new(),
        },
    ]
}

/// Assert both lists of one answer: no attempt has been started, and the capacity is the one
/// the row's request configured.
fn assert_lists(case: &str, detail: &Value, expected: &[(String, f64)]) {
    assert_eq!(
        detail["attempts"],
        json!([]),
        "case {case}: nothing has attempted this job, so attempts is the EMPTY list, got \
         {detail}"
    );
    let actual = capacity(detail);
    assert_eq!(
        actual, expected,
        "case {case}: expected the configured capacity {expected:?}, got {actual:?} in \
         {detail}"
    );
}

/// RULE: a described service job reports `attempts` present and empty until something has
/// attempted it, and `capacityUsage` as the capacity its own request configured — at every
/// point of the job's life, and as `ListServiceJobs` reports it for the same record.
#[tokio::test]
async fn a_described_service_job_reports_its_attempts_and_its_configured_capacity() {
    let batch = Batch::new();
    // An environment that publishes no capacity limit publishes no bound, so every row is
    // placeable and what differs between them is only what the request configured.
    let queue = environment_and_queue(&batch, "sj-lists", json!([])).await;

    let rows = rows();
    let mut submitted: Vec<(&Row, String)> = Vec::new();
    for row in &rows {
        let job_id = submit(&batch, row.suffix, &queue, &row.payload).await;
        // At the submit: the record is fresh and nothing has moved it yet.
        let fresh = described(&batch, row.case, &job_id).await;
        assert_lists(
            &format!("{} , at the submit", row.case),
            &fresh,
            &row.expected,
        );
        submitted.push((row, job_id));
    }

    for (row, job_id) in &submitted {
        // Once the clock has moved it on: nothing beside this emulator serves the dispatch
        // of a service job's work, so the job waits in RUNNABLE with no attempt of its own.
        let waiting = polled_until(
            &batch,
            row.case,
            job_id,
            state::SERVICE_JOB_RUNNABLE,
        )
        .await;
        assert_lists(
            &format!("{}, waiting in RUNNABLE", row.case),
            &waiting,
            &row.expected,
        );

        // The other reader of the same record answers the same capacity.
        let listed = batch
            .ok(
                "/v1/listservicejobs",
                json!({"jobQueue": &queue, "jobStatus": state::SERVICE_JOB_RUNNABLE}),
            )
            .await;
        let summary = listed["jobSummaryList"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .find(|summary| summary["jobId"].as_str() == Some(job_id.as_str()))
            .unwrap_or_else(|| {
                panic!("case {}: the listing must report the job, got {listed}", row.case)
            });
        let summarised = capacity(&summary);
        assert_eq!(
            summarised, row.expected,
            "case {}: the summary reports the same capacity, expected {:?}, got \
             {summarised:?} in {summary}",
            row.case, row.expected
        );

        // And a job a terminate ended still reports what its request configured: the member
        // is the CONFIGURED capacity, not what the job holds.
        batch
            .ok(
                "/v1/terminateservicejob",
                json!({"jobId": job_id, "reason": "the test ends it"}),
            )
            .await;
        let ended = described(&batch, row.case, job_id).await;
        assert_eq!(
            ended["status"].as_str(),
            Some(state::SERVICE_JOB_FAILED),
            "case {}: a terminate ends the job FAILED, got {ended}",
            row.case
        );
        assert_lists(
            &format!("{}, after the terminate", row.case),
            &ended,
            &row.expected,
        );
    }
}
