// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `DeleteHyperParameterTuningJob`.
//!
//! Every case goes over the wire through the same router the production binary builds,
//! reusing the harness in `inference_deployment_lifecycle` (`Emulator`) and the one valid
//! create body in `hyperparameter_tuning_job`, so what these tests exercise is what a real
//! SDK client gets.
//!
//! The suites assert the RULE over a TABLE of inputs rather than one recorded call:
//!
//! * a delete releases the one tuning-job ENTRY the create made — whatever status that job
//!   is in when the delete arrives, and in whichever casing of its name the delete
//!   addresses it — so the reader and the listing answer as they did before the job
//!   existed and the name is free for another create;
//! * the training jobs the tuning job LAUNCHED survive the delete and keep reporting the
//!   deleted job's ARN, because the entry is all the delete releases;
//! * a name this account holds no tuning job under names nothing to release, so the delete
//!   is answered 200 with an empty body — the operation models no error at all — and
//!   releases nothing else;
//! * the delete CHANGES state, so it leaves one structured audit record, while a delete
//!   that found nothing to release leaves none.

use std::time::Duration;

use serde_json::{json, Value};

use crate::hyperparameter_tuning_job::valid_body;
// One capture of this service's audit records serves the whole test binary: `tracing`
// allows a single global subscriber, so this suite SHARES the sibling suite's capture
// rather than installing a second one that would silently see nothing.
use crate::hyperpod_cluster_audit_record::audit_capture;
use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator};

/// How long a poll for a tuning job's own terminal status may take before the test gives
/// up.
///
/// A tuning job is over only once the training jobs it launched are, so the wait is for
/// that CONDITION rather than for a fixed time; this deadline is generous against the span
/// those jobs take so the test does not depend on how fast the host runs.
const TERMINAL_DEADLINE: Duration = Duration::from_secs(60);

/// How long the poll below waits between reads.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// A create body whose search launches ONE training job: enough to prove that the children
/// of a deleted tuning job survive it, without running a search this suite's table would
/// pay for on every row.
fn one_child_body(name: &str) -> Value {
    let mut body = valid_body(name);
    body["HyperParameterTuningJobConfig"]["ResourceLimits"] = json!({
        "MaxNumberOfTrainingJobs": 1,
        "MaxParallelTrainingJobs": 1,
    });
    body
}

/// Describe the tuning job until it has left `InProgress`, and answer the status read.
///
/// Waits for the condition, not for a duration: the job's own terminal status falls due
/// only once the training jobs it launched are over.
async fn poll_until_terminal(emulator: &Emulator, name: &str, case: &str) -> String {
    let describe = json!({ "HyperParameterTuningJobName": name });
    let deadline = ::std::time::Instant::now() + TERMINAL_DEADLINE;
    loop {
        let described = emulator
            .ok("DescribeHyperParameterTuningJob", &describe)
            .await;
        let status = str_field(&described, "HyperParameterTuningJobStatus");
        if status != "InProgress" {
            return status;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: the tuning job's status never settled, last read {described}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The tuning job names `ListHyperParameterTuningJobs` reports for `needle`.
async fn listed_names(emulator: &Emulator, needle: &str) -> Vec<String> {
    let listed = emulator
        .ok(
            "ListHyperParameterTuningJobs",
            &json!({ "NameContains": needle }),
        )
        .await;
    listed
        .get("HyperParameterTuningJobSummaries")
        .and_then(Value::as_array)
        .map(|summaries| {
            summaries
                .iter()
                .map(|summary| str_field(summary, "HyperParameterTuningJobName"))
                .collect()
        })
        .unwrap_or_default()
}

/// Every training job this emulator holds, by name.
async fn training_job_names(emulator: &Emulator) -> Vec<String> {
    let listed = emulator.ok("ListTrainingJobs", &json!({})).await;
    listed
        .get("TrainingJobSummaries")
        .and_then(Value::as_array)
        .map(|summaries| {
            summaries
                .iter()
                .map(|summary| str_field(summary, "TrainingJobName"))
                .collect()
        })
        .unwrap_or_default()
}

/// The status of the tuning job `name`, read through `Describe`.
async fn described_status(emulator: &Emulator, name: &str) -> String {
    let described = emulator
        .ok(
            "DescribeHyperParameterTuningJob",
            &json!({ "HyperParameterTuningJobName": name }),
        )
        .await;
    str_field(&described, "HyperParameterTuningJobStatus")
}

/// What a row of the table below does to the job between the create and the delete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Prepare {
    /// Nothing: the delete arrives while the job is still running.
    Nothing,
    /// A stop, so the delete arrives while the job is on its way to `Stopped`.
    Stop,
    /// A wait for the job's own terminal status, so the delete arrives after its work.
    Settle,
}

/// RULE: `DeleteHyperParameterTuningJob` releases the one tuning-job entry the create made,
/// addressed by its case-insensitive name and whatever status the job is in, so every reader
/// of that job afterwards answers as it did before the job existed and the name is free for
/// another create; the training jobs the tuning job launched are not the entry, so they
/// survive it.
///
/// The rows differ in the status the job is in when the delete arrives (running, on its way
/// to stopped, over) and in the casing the delete addresses it by.
#[tokio::test]
async fn a_delete_releases_the_entry_whatever_status_the_job_is_in() {
    // (case, the job's name, what happens before the delete, whether the delete addresses
    // the job by another casing of its name)
    let cases = [
        ("running", "delete-running-job", Prepare::Nothing, false),
        ("stopping", "delete-stopping-job", Prepare::Stop, false),
        ("over", "delete-settled-job", Prepare::Settle, false),
        ("folded-name", "delete-folded-job", Prepare::Nothing, true),
    ];

    for (case, name, prepare, folded) in cases {
        // One store per row, so the training jobs this row reads back are the children of
        // the one tuning job it created.
        let emulator = Emulator::new();
        let created = emulator
            .ok("CreateHyperParameterTuningJob", &one_child_body(name))
            .await;
        let arn = str_field(&created, "HyperParameterTuningJobArn");

        // The children the search launched: real training jobs of this account, which the
        // delete must leave alone.
        let children = training_job_names(&emulator).await;
        assert!(
            !children.is_empty(),
            "case {case:?}: the tuning job launches training jobs of its own, got {children:?}"
        );

        match prepare {
            Prepare::Nothing => {}
            Prepare::Stop => {
                emulator
                    .ok(
                        "StopHyperParameterTuningJob",
                        &json!({ "HyperParameterTuningJobName": name }),
                    )
                    .await;
            }
            Prepare::Settle => {
                poll_until_terminal(&emulator, name, case).await;
            }
        }
        // The status the delete really arrives at, read off the service rather than
        // assumed: a row that stopped the job sees it leaving, and a row that waited sees
        // it over.
        let status = described_status(&emulator, name).await;
        if prepare == Prepare::Nothing {
            assert_eq!(
                status, "InProgress",
                "case {case:?}: the delete must arrive while the job is still running, got \
                 {status:?}"
            );
        }

        // "HyperParameterTuningJobName ... is not case sensitive", so a delete spelling the
        // name differently addresses the same job.
        let addressed = if folded {
            name.to_ascii_uppercase()
        } else {
            name.to_string()
        };
        let (deleted, answer) = emulator
            .call(
                "DeleteHyperParameterTuningJob",
                &json!({ "HyperParameterTuningJobName": addressed }),
            )
            .await;
        assert_eq!(
            deleted, 200,
            "case {case:?}: a delete of a {status} job is accepted, got {deleted} with {answer}"
        );

        // The entry is gone: the reader answers the tuning-job family's not-found.
        let (read, answer) = emulator
            .call(
                "DescribeHyperParameterTuningJob",
                &json!({ "HyperParameterTuningJobName": name }),
            )
            .await;
        assert_eq!(
            read, 400,
            "case {case:?}: the deleted job is no longer readable, got {read} with {answer}"
        );
        assert_eq!(
            error_code(&answer),
            "ResourceNotFound",
            "case {case:?}: the reader states the not-found it models, got {answer}"
        );
        assert_eq!(
            message(&answer),
            service_com_amazonaws_sagemaker_sagemaker::state::tuning_job_not_found(name),
            "case {case:?}: the reader words the fact the way this family words it, got {answer}"
        );
        // ... and so does the listing.
        let listed = listed_names(&emulator, name).await;
        assert!(
            listed.is_empty(),
            "case {case:?}: the listing no longer reports the deleted job, got {listed:?}"
        );

        // A second delete has nothing left to release, so the entry this call asks to be
        // gone is already gone: it succeeds with the same empty body as the first.
        let (again, answer) = emulator
            .call(
                "DeleteHyperParameterTuningJob",
                &json!({ "HyperParameterTuningJobName": addressed }),
            )
            .await;
        assert_eq!(
            again, 200,
            "case {case:?}: a repeat delete has nothing left to release and succeeds, got \
             {again} with {answer}"
        );
        assert_eq!(
            answer,
            json!({}),
            "case {case:?}: the repeat delete answers the modelled empty output, got {answer}"
        );

        // "It does not delete training jobs, artifacts, or the IAM role": every child is
        // still a training job of this account, still carrying the deleted job's ARN.
        let surviving = training_job_names(&emulator).await;
        assert_eq!(
            surviving, children,
            "case {case:?}: the training jobs the tuning job launched survive the delete, got \
             {surviving:?}"
        );
        for child in &children {
            let described = emulator
                .ok("DescribeTrainingJob", &json!({ "TrainingJobName": child }))
                .await;
            assert_eq!(
                str_field(&described, "TuningJobArn"),
                arn,
                "case {case:?}/{child}: the launched job still reports the tuning job that \
                 launched it, got {described}"
            );
        }

        // The name the entry held is free: a create under it is accepted, and mints the
        // same ARN, because the ARN is the name in the signed Region.
        let recreated = emulator
            .ok("CreateHyperParameterTuningJob", &one_child_body(name))
            .await;
        assert_eq!(
            str_field(&recreated, "HyperParameterTuningJobArn"),
            arn,
            "case {case:?}: the released name is free for another create, got {recreated}"
        );
        assert_eq!(
            described_status(&emulator, name).await,
            "InProgress",
            "case {case:?}: the create under the released name stores a job of its own"
        );
    }
}

/// RULE: releasing the tuning-job entry is IDEMPOTENT — a name this account holds no tuning
/// job under names nothing to release, so the state the call asks for already holds and it
/// is answered 200 with the modelled empty body, releasing nothing else; the operation
/// declares no error, so no not-found fact is stated for it, while the readers beside it
/// (`Describe`, `Stop`, `ListTrainingJobsForHyperParameterTuningJob`), which the model does
/// declare `ResourceNotFound` on, still refuse that same name.
///
/// The rows differ in WHY the name resolves to nothing: never created, a prefix and a suffix
/// of a name the account does hold, a name whose job an earlier delete already released, and
/// the shortest and longest names the member's `@length 1..32` admits.
#[tokio::test]
async fn an_unknown_name_names_nothing_to_release() {
    let emulator = Emulator::new();
    let held = "kept-tuning-job";
    emulator
        .ok("CreateHyperParameterTuningJob", &one_child_body(held))
        .await;
    let released = "released-tuning-job";
    emulator
        .ok("CreateHyperParameterTuningJob", &one_child_body(released))
        .await;
    emulator
        .ok(
            "DeleteHyperParameterTuningJob",
            &json!({ "HyperParameterTuningJobName": released }),
        )
        .await;

    // Every row is a name inside `HyperParameterTuningJobName`'s modelled bounds (len 1..32,
    // pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,31}$ — `smithy_query(query="operation",
    // operation="DeleteHyperParameterTuningJob")`), so what each row exercises is the lookup
    // and not the boundary validator: the two bounds of that length are rows of their own.
    let cases = [
        "no-such-tuning-job",
        "kept",
        "kept-tuning-job-suffix",
        released,
        "a",
        "a2345678901234567890123456789012",
    ];
    for case in cases {
        let (status, answer) = emulator
            .call(
                "DeleteHyperParameterTuningJob",
                &json!({ "HyperParameterTuningJobName": case }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: a name naming no job has nothing to release and succeeds, got \
             {status} with {answer}"
        );
        assert_eq!(
            answer,
            json!({}),
            "case {case:?}: the delete answers the modelled empty output, got {answer}"
        );

        // The operations the model DOES declare `ResourceNotFound` on still state that fact
        // about the very same name, so the delete's 200 is this operation's contract and not
        // a name the service resolves.
        for reader in [
            "DescribeHyperParameterTuningJob",
            "StopHyperParameterTuningJob",
        ] {
            let (status, answer) = emulator
                .call(reader, &json!({ "HyperParameterTuningJobName": case }))
                .await;
            assert_eq!(
                status, 400,
                "case {case:?}/{reader}: the operations that resolve the job refuse the name, \
                 got {status} with {answer}"
            );
            assert_eq!(
                error_code(&answer),
                "ResourceNotFound",
                "case {case:?}/{reader}: the refusal is the not-found those operations model, \
                 got {answer}"
            );
            assert_eq!(
                message(&answer),
                format!(
                    "Amazon SageMaker can't find a tuning job called {case}. Type another name."
                ),
                "case {case:?}/{reader}: the refusal is worded as SageMaker words this fact, \
                 with the name the request spelled, got {answer}"
            );
        }
    }

    // The job the account does hold is still readable, so no delete of an unresolved name
    // released anything.
    assert_eq!(
        described_status(&emulator, held).await,
        "InProgress",
        "case {held:?}: a delete that found nothing leaves the jobs this account holds alone"
    );
    assert_eq!(
        listed_names(&emulator, "tuning-job").await,
        vec![held.to_string()],
        "case {held:?}: the listing reports exactly the job that was not deleted"
    );
}

/// RULE: a call that CHANGES this service's state leaves one structured audit record naming
/// the operation, the ARN of the resource it changed and the access key id the REQUEST
/// presented; a call that changes nothing leaves none, so the record means the entry really
/// was released.
#[tokio::test]
async fn the_delete_leaves_one_audit_record() {
    let capture = audit_capture();
    let emulator = Emulator::new();
    let name = "audited-delete-job";
    let created = emulator
        .ok("CreateHyperParameterTuningJob", &one_child_body(name))
        .await;
    let arn = str_field(&created, "HyperParameterTuningJobArn");
    // The capture serves every suite in this binary and they run concurrently, so every
    // lookup filters on the ARN of the job THIS test created.
    let own = [arn.clone()];

    // A delete that finds nothing to release changes nothing, so it accounts for nothing —
    // even though it succeeds.
    let (status, answer) = emulator
        .call(
            "DeleteHyperParameterTuningJob",
            &json!({ "HyperParameterTuningJobName": "audited-missing-job" }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {name:?}: the unresolved name has nothing to release, got {status} with {answer}"
    );
    let records = capture.records_for("DeleteHyperParameterTuningJob", &own);
    assert!(
        records.is_empty(),
        "case {name:?}: a delete that released nothing leaves no record, captured {records:?}"
    );

    emulator
        .ok(
            "DeleteHyperParameterTuningJob",
            &json!({ "HyperParameterTuningJobName": name }),
        )
        .await;
    let records = capture.records_for("DeleteHyperParameterTuningJob", &own);
    assert_eq!(
        records.len(),
        1,
        "case {name:?}: the delete must leave one audit record, captured {records:?}"
    );
    // The harness signs with `Credential=AKIDEXAMPLE/...`, so that is the id the record
    // attributes the call to — never the emulator's own credentials.
    assert_eq!(
        records[0].field("access_key_id"),
        Some("AKIDEXAMPLE"),
        "case {name:?}: the record attributes the call to the presented access key id, got \
         {records:?}"
    );
}
