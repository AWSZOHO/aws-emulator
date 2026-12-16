// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `DeleteProcessingJob`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, and
//! every delete is proven by reading the job back through `DescribeProcessingJob` and by
//! re-creating it under the same name.
//!
//! The tests assert the RULE over a TABLE of inputs rather than one recorded call: a
//! delete of a terminal job releases the record, so every reader of the name answers as it
//! did before the job existed and the name is free for another create — whatever the job's
//! name shape, the Region it was created in, which terminal status it reached and which
//! optional members the create carried. A job that is not terminal is refused with the
//! operation's modelled `ResourceInUse` and survives untouched, and a name nothing created
//! resolves to no delete target.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

// The crate's wire-test harness, exposed `pub(crate)` by the suite that introduced it so
// every sibling module in this one test binary shares one emulator, one request builder
// and one set of body accessors.
use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator};

/// How long a poll below gives the clock to settle a job, and how often it looks again.
///
/// The deadline is far longer than the spans this state gives a processing job's run and
/// its stop (`state::PROCESSING_JOB_ENDS_AFTER`, `state::PROCESSING_JOB_STOPS_AFTER`), so
/// it bounds a lifecycle that never settles rather than the condition a case waits for:
/// the wait is on the CONDITION, re-read in a loop, so a loaded host takes more turns of
/// it instead of reaching a different answer.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
/// See [`SETTLE_DEADLINE`].
const SETTLE_POLL: Duration = Duration::from_millis(50);

/// A `RoleArn` matching the modelled pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`
/// (smithy_query operation=CreateProcessingJob).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/SageMakerProcessingRole";

/// `ProcessingJobStatus`'s terminal members (smithy_query shape=ProcessingJobStatus:
/// InProgress | Completed | Stopping | Stopped | Failed), i.e. the statuses the delete's
/// documented precondition names: "you can delete only processing jobs that are in a
/// terminal state (Stopped, Failed, or Completed)".
const TERMINAL_STATUSES: [&str; 3] = ["Completed", "Stopped", "Failed"];

/// How the job gets to a terminal status before the delete.
#[derive(Clone, Copy)]
enum Settle {
    /// Left to run to the end of its own work.
    LeftToRun,
    /// Asked to stop first, so the job settles in `Stopped` instead.
    Stopped,
}

/// One row of the delete table: a case name, the job's name and Region, how it reaches a
/// terminal status, and whatever the create carries beyond the required members.
struct Row {
    case: &'static str,
    name: &'static str,
    region: &'static str,
    settle: Settle,
    members: Value,
}

/// The delete table. Rows differ along the axes the rule generalises over: the shape of
/// the job's name (`ProcessingJobName` is `len 1..63` with pattern
/// `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$` — smithy_query operation=DeleteProcessingJob — so
/// the rows sit on both published bounds and in between), the Region the caller signs for,
/// WHICH terminal status the job reached, and which optional members the create carried:
/// none of them has any bearing on a delete of a terminal job.
fn delete_rows() -> Vec<Row> {
    vec![
        Row {
            case: "required members only, shortest name, completed",
            // `ProcessingJobName`'s minimum length of 1.
            name: "d",
            region: "us-east-1",
            settle: Settle::LeftToRun,
            members: json!({}),
        },
        Row {
            case: "hyphenated name, another region, stopped before the delete",
            name: "nightly-feature-engineering-job",
            region: "eu-west-2",
            settle: Settle::Stopped,
            members: json!({
                "Environment": { "MODE": "batch" },
                "StoppingCondition": { "MaxRuntimeInSeconds": 3600 },
            }),
        },
        Row {
            case: "longest name, every optional block, completed",
            // `ProcessingJobName`'s maximum length of 63.
            name: "a234567890123456789012345678901234567890123456789012345678901b",
            region: "ap-southeast-1",
            settle: Settle::LeftToRun,
            members: json!({
                "NetworkConfig": { "EnableNetworkIsolation": true },
                "ExperimentConfig": { "ExperimentName": "delete-experiment" },
                "Tags": [{ "Key": "team", "Value": "data" }],
            }),
        },
    ]
}

/// A `CreateProcessingJob` body: the job name, the required members and whatever the row
/// adds on top of them.
fn create_body(name: &str, members: &Value) -> Value {
    let mut body = json!({
        "ProcessingJobName": name,
        "RoleArn": ROLE_ARN,
        "AppSpecification": { "ImageUri": "000000000000.dkr.ecr.us-east-1.amazonaws.com/proc:1" },
        "ProcessingResources": {
            "ClusterConfig": {
                "InstanceCount": 1,
                // A member of `ProcessingInstanceType` (smithy_query shape
                // ProcessingClusterConfig -> ProcessingInstanceType).
                "InstanceType": "ml.m5.large",
                "VolumeSizeInGB": 30,
            },
        },
    });
    let object = body.as_object_mut().expect("the body is a JSON object");
    for (member, value) in members.as_object().expect("the row is a JSON object") {
        object.insert(member.clone(), value.clone());
    }
    body
}

/// Create one job and answer the ARN the create minted.
async fn create_job(emulator: &Emulator, case: &str, region: &str, body: &Value) -> String {
    let (status, created) = emulator
        .call_in(region, "CreateProcessingJob", body)
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected CreateProcessingJob to answer 200, got {status} with {created:?}"
    );
    str_field(&created, "ProcessingJobArn")
}

/// Describe `name` in `region` as the raw (status, body) pair, so a case can assert on a
/// refusal as well as on a reported job.
async fn describe(emulator: &Emulator, region: &str, name: &str) -> (u16, Value) {
    emulator
        .call_in(
            region,
            "DescribeProcessingJob",
            &json!({ "ProcessingJobName": name }),
        )
        .await
}

/// Describe `name` again until the job reports a terminal status, answering the read that
/// saw it.
async fn poll_until_terminal(emulator: &Emulator, case: &str, region: &str, name: &str) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, read) = describe(emulator, region, name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the job must stay readable while it settles, got {status} {read:?}"
        );
        let reported = str_field(&read, "ProcessingJobStatus");
        if TERMINAL_STATUSES.contains(&reported.as_str()) {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the job must reach a terminal status before the deadline, last \
             read {read:?}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// RULE: once a processing job is in a terminal state, `DeleteProcessingJob` releases its
/// record — every reader of the name then answers as it did before the job existed, and
/// the name is free for another create that answers its own `ProcessingJobArn`.
#[tokio::test]
async fn deleting_a_terminal_processing_job_releases_its_name_and_its_record() {
    let emulator = Emulator::new();

    for row in delete_rows() {
        let case = row.case;
        let first_arn = create_job(
            &emulator,
            case,
            row.region,
            &create_body(row.name, &row.members),
        )
        .await;

        if matches!(row.settle, Settle::Stopped) {
            let (status, stopped) = emulator
                .call_in(
                    row.region,
                    "StopProcessingJob",
                    &json!({ "ProcessingJobName": row.name }),
                )
                .await;
            // The stop is accepted while the job is still running; a job whose own run had
            // already ended by the time this call landed has nothing left to stop and is
            // refused, which leaves the row settling in its run's terminal status instead.
            // Either way the delete below is taken against a terminal job, which is what
            // this rule is about, so the row does not depend on how fast the host is.
            assert!(
                status == 200 || status == 400,
                "case {case:?}: StopProcessingJob must either accept the stop or refuse a job \
                 whose run is over, got {status} with {stopped:?}"
            );
        }
        let settled = poll_until_terminal(&emulator, case, row.region, row.name).await;
        let terminal_status = str_field(&settled, "ProcessingJobStatus");

        let (status, deleted) = emulator
            .call_in(
                row.region,
                "DeleteProcessingJob",
                &json!({ "ProcessingJobName": row.name }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a delete of a {terminal_status} job must answer 200, got {status} \
             with {deleted:?}"
        );

        // The record is gone: the reader answers the refusal it answers for a name nothing
        // ever created, with the sentence that reader words a missing job with.
        let (status, refused) = describe(&emulator, row.region, row.name).await;
        assert_eq!(
            status, 400,
            "case {case:?}: a deleted job must no longer describe, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected the reader's refusal code, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            format!("Could not find requested job with name: {}", row.name),
            "case {case:?}: expected the reader's missing-job sentence, got {:?}",
            message(&refused)
        );

        // And the name is free: the same create goes through again and mints its own ARN.
        let second_arn = create_job(
            &emulator,
            case,
            row.region,
            &create_body(row.name, &row.members),
        )
        .await;
        assert_eq!(
            second_arn, first_arn,
            "case {case:?}: a processing job's ARN is derived from its name and Region, so a \
             re-created job carries the same one, got {second_arn:?} after {first_arn:?}"
        );
        let (status, recreated) = describe(&emulator, row.region, row.name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the re-created job must describe, got {status} with {recreated:?}"
        );
    }
}

/// RULE: "you cannot delete a job that is in the InProgress or Stopping state" — such a
/// delete is refused with the operation's modelled `ResourceInUse` (HTTP 400) naming the
/// status in the way, and the job survives it untouched.
#[tokio::test]
async fn deleting_a_processing_job_that_is_not_terminal_is_refused_and_changes_nothing() {
    let emulator = Emulator::new();
    let name = "still-running";
    create_job(
        &emulator,
        "in-progress",
        "us-east-1",
        &create_body(name, &json!({})),
    )
    .await;

    // The delete is the very next call after the create, so the job is still inside the
    // span the clock owes its run.
    let (status, refused) = emulator
        .call("DeleteProcessingJob", &json!({ "ProcessingJobName": name }))
        .await;
    assert_eq!(
        status, 400,
        "case in-progress: a delete of a running job must be refused, got {status} with \
         {refused:?}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceInUse",
        "case in-progress: expected the operation's modelled in-use error, got {refused:?}"
    );
    assert!(
        message(&refused).contains("terminal state") && message(&refused).contains(name),
        "case in-progress: the refusal must state the precondition and name the job, got {:?}",
        message(&refused)
    );

    // The job survived: it is still readable, and it still settles on its own.
    let settled = poll_until_terminal(&emulator, "in-progress", "us-east-1", name).await;
    assert!(
        TERMINAL_STATUSES.contains(&str_field(&settled, "ProcessingJobStatus").as_str()),
        "case in-progress: the refused job must still settle, got {settled:?}"
    );
    // And once it has settled, the same delete goes through.
    let (status, deleted) = emulator
        .call("DeleteProcessingJob", &json!({ "ProcessingJobName": name }))
        .await;
    assert_eq!(
        status, 200,
        "case in-progress-then-terminal: the delete must go through once the job is \
         terminal, got {status} with {deleted:?}"
    );
}

/// RULE: a `ProcessingJobName` nothing created resolves to no job, so the call is refused
/// with HTTP 400 `ValidationException` carrying the sentence this family words a job it
/// could not find with — and no other job is touched.
#[tokio::test]
async fn deleting_a_processing_job_name_nothing_created_is_refused_and_touches_no_other_job() {
    let emulator = Emulator::new();
    // A job that DOES exist, so the refusals below are about the name rather than an
    // empty store, and a witness that the delete releases only the record it names.
    let kept = "kept-job";
    create_job(
        &emulator,
        "kept",
        "us-east-1",
        &create_body(kept, &json!({})),
    )
    .await;
    poll_until_terminal(&emulator, "kept", "us-east-1", kept).await;

    // Rows: an empty name space's shape, a name differing from a stored one only in case
    // (`ProcessingJobName` is matched as sent), and a name at the member's upper bound
    // (`len 1..63`). A processing job is addressed by NAME within the account, so the
    // Region the caller signs for is no part of resolving it.
    let at_the_upper_bound = format!("a{}", "b".repeat(62));
    let cases: Vec<(&str, &str)> = vec![
        ("never-created", "absent-job"),
        ("another-casing", "KEPT-JOB"),
        ("name-at-the-upper-bound", at_the_upper_bound.as_str()),
    ];
    for (case, name) in cases {
        let (status, refused) = emulator
            .call_in(
                "us-east-1",
                "DeleteProcessingJob",
                &json!({ "ProcessingJobName": name }),
            )
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected the family's refusal code, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            format!("Could not find requested job with name: {name}"),
            "case {case:?}: expected the family's sentence for a job it could not find, got \
             {:?}",
            message(&refused)
        );
    }

    // Nothing above touched the job that does exist.
    let (status, read) = describe(&emulator, "us-east-1", kept).await;
    assert_eq!(
        status, 200,
        "case kept-after-refusals: the stored job must be untouched, got {status} with {read:?}"
    );
    assert_eq!(
        str_field(&read, "ProcessingJobName"),
        kept,
        "case kept-after-refusals: ProcessingJobName, got {read:?}"
    );
}
