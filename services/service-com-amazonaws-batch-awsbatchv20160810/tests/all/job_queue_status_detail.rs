// SPDX-License-Identifier: CC0-1.0

//! The `statusReason` a described job queue reports, end to end over the wire.
//!
//! RULE under test: **`statusReason` is the documented COMPANION of `status`, so a reader
//! that reports the status reports the detail the service publishes for it — a queue in the
//! settled, healthy status is described with the fixed text AWS Batch words for that state,
//! and a queue the clock still owes a move has no published detail, so none is invented.**
//! `JobQueueDetail$statusReason` is "a short, human-readable string to provide additional
//! details for the current status of the job queue"
//! (`smithy_query(query="shape", shape="JobQueueDetail")`), which is nothing a client can
//! surface while the member is missing: a healthy queue then reads exactly like one whose
//! reason the service has not published.
//!
//! The rows differ along what the rule generalises over: which kind of environment the queue
//! orders (compute or service), which `JQState` it is in (`ENABLED` and `DISABLED`, a member
//! of its own that says nothing about the status), at which point of its life it is read (the
//! transient status a create leaves, the settled one the clock reaches, and the transient one
//! an update leaves before it settles again), and which read answers it (by name, by ARN, and
//! the unfiltered read of every queue).

use std::time::Duration;

use serde_json::{json, Value};

use service_com_amazonaws_batch_awsbatchv20160810::state;

use crate::job_lifecycle::{compute_environment, job_queue, Batch};

/// The only `ServiceEnvironmentType`/`JobQueueType` for service jobs the model declares
/// (`smithy_query(query="shape", shape="ServiceEnvironmentType")`).
const SAGEMAKER_TRAINING: &str = "SAGEMAKER_TRAINING";

/// How many times a poll below looks again, and how long it waits between looks: a deadline
/// far longer than the span the clock owes a queue's move, so a loaded host still settles
/// well inside it.
const POLL_ATTEMPTS: usize = 600;
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// The one record `DescribeJobQueues` reports for `reference` (a queue name or ARN).
async fn describe_queue(batch: &Batch, case: &str, reference: &str) -> Value {
    let body = batch
        .ok("/v1/describejobqueues", json!({"jobQueues": [reference]}))
        .await;
    let queues = body["jobQueues"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        queues.len(),
        1,
        "case {case}: expected exactly one JobQueueDetail for {reference}, got {body}"
    );
    queues[0].clone()
}

/// A queue over the service environment `environment`; answers its ARN.
async fn service_job_queue(batch: &Batch, name: &str, environment: &str) -> String {
    let body = batch
        .ok(
            "/v1/createjobqueue",
            json!({
                "jobQueueName": name,
                "priority": 1,
                "jobQueueType": SAGEMAKER_TRAINING,
                "serviceEnvironmentOrder": [{"order": 1, "serviceEnvironment": environment}],
            }),
        )
        .await;
    body["jobQueueArn"].as_str().unwrap_or_default().to_string()
}

/// A service environment called `name`; answers its ARN.
async fn service_environment(batch: &Batch, name: &str) -> String {
    let body = batch
        .ok(
            "/v1/createserviceenvironment",
            json!({
                "serviceEnvironmentName": name,
                "serviceEnvironmentType": SAGEMAKER_TRAINING,
                "capacityLimits": [{"maxCapacity": 2, "capacityUnit": "NUM_INSTANCES"}],
            }),
        )
        .await;
    body["serviceEnvironmentArn"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The invariant every read of a queue must satisfy, whatever status the read caught it in:
/// the published detail accompanies the settled, healthy status and no other.
fn assert_reason_follows_status(case: &str, described: &Value) {
    let status = described["status"].as_str().unwrap_or("<no status>");
    let reason = described["statusReason"].as_str();
    let expected = match status {
        // The detail each status publishes, spelled out rather than recomputed from the rule
        // under test: only the settled, healthy status has one, and its wording is AWS Batch's
        // own fixed text.
        "VALID" => Some("JobQueue Healthy"),
        _ => None,
    };
    assert_eq!(
        reason, expected,
        "case {case}: a queue in {status:?} reports {expected:?} as its statusReason, got \
         {reason:?} in {described}"
    );
}

/// `DescribeJobQueues` for `reference`, polled until the queue reports `VALID`; every read
/// on the way is held to the invariant. Waits for the CONDITION, with a deadline far longer
/// than the span the clock owes.
async fn settled_queue(batch: &Batch, case: &str, reference: &str) -> Value {
    for _ in 0..POLL_ATTEMPTS {
        let described = describe_queue(batch, case, reference).await;
        assert_reason_follows_status(case, &described);
        if described["status"].as_str() == Some(state::STATUS_VALID) {
            return described;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    panic!("case {case}: the job queue {reference} never reached {}", state::STATUS_VALID);
}

/// RULE: a job queue in the settled, healthy status is described with the detail the service
/// publishes for that status, through every read and at every point of the queue's life;
/// nothing is published for a status the clock still owes a move out of.
#[tokio::test]
async fn a_described_job_queue_reports_the_detail_of_its_status() {
    let batch = Batch::new();
    let environment = compute_environment(&batch, "ce-queue-status").await;
    let service = service_environment(&batch, "se-queue-status").await;

    // Rows: the kind of environment the queue orders, which is what decides its type and
    // nothing about the detail its status publishes.
    let compute_queue = "jq-status-compute";
    let compute_arn = job_queue(&batch, compute_queue, &environment).await;
    let service_queue = "jq-status-service";
    let service_arn = service_job_queue(&batch, service_queue, &service).await;
    let rows: Vec<(&str, &str, String)> = vec![
        ("a queue over a compute environment", compute_queue, compute_arn),
        ("a queue over a service environment", service_queue, service_arn),
    ];

    for (case, name, queue_arn) in &rows {
        // The read a client makes straight after the create catches the queue in whichever
        // status the clock has reached, and the detail follows that status either way.
        let fresh = describe_queue(&batch, case, name).await;
        assert_reason_follows_status(&format!("{case}, straight after the create"), &fresh);

        // Settled: the published detail for the healthy state, by name and by ARN. The text is
        // spelled out here, word for word as AWS Batch publishes it, so the WORDING is under
        // test and not just the presence of whatever the implementation holds.
        let by_name = settled_queue(&batch, case, name).await;
        assert_eq!(
            by_name["statusReason"].as_str(),
            Some("JobQueue Healthy"),
            "case {case}, read by name: expected the published detail, got {by_name}"
        );
        assert_eq!(
            state::JOB_QUEUE_HEALTHY_REASON, "JobQueue Healthy",
            "case {case}: the detail this service publishes is that fixed text"
        );
        let by_arn = describe_queue(&batch, case, queue_arn).await;
        assert_eq!(
            by_arn["statusReason"].as_str(),
            by_name["statusReason"].as_str(),
            "case {case}: the same record, read by ARN, reports the same detail, got {by_arn}"
        );

        // An update leaves the queue in a transient status again, and the detail follows it
        // back to the settled one. The update names only the priority, which is nothing the
        // status detail is derived from.
        batch
            .ok(
                "/v1/updatejobqueue",
                json!({"jobQueue": *name, "priority": 5}),
            )
            .await;
        let updated = settled_queue(&batch, &format!("{case}, after an update"), name).await;
        assert_eq!(
            updated["statusReason"].as_str(),
            Some(state::JOB_QUEUE_HEALTHY_REASON),
            "case {case}: a settled queue reports the published detail after an update too, \
             got {updated}"
        );

        // `JQState` is a member of its own: a queue that accepts no new work is still in the
        // healthy STATUS, so it still publishes that status's detail.
        batch
            .ok(
                "/v1/updatejobqueue",
                json!({"jobQueue": *name, "state": state::STATE_DISABLED}),
            )
            .await;
        let disabled = settled_queue(&batch, &format!("{case}, disabled"), name).await;
        assert_eq!(
            disabled["state"].as_str(),
            Some(state::STATE_DISABLED),
            "case {case}: expected the update's state, got {disabled}"
        );
        assert_eq!(
            disabled["statusReason"].as_str(),
            Some(state::JOB_QUEUE_HEALTHY_REASON),
            "case {case}: a DISABLED queue in the healthy status still publishes its detail, \
             got {disabled}"
        );
    }

    // The unfiltered read walks every queue through the same projection.
    let body = batch.ok("/v1/describejobqueues", json!({})).await;
    let listed = body["jobQueues"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        listed.len(),
        rows.len(),
        "case the unfiltered read: expected every queue, got {body}"
    );
    for described in &listed {
        let name = described["jobQueueName"].as_str().unwrap_or("<no name>");
        assert_reason_follows_status(&format!("the unfiltered read of {name}"), described);
    }
}
