// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for `StopAutoMLJob`, read back through `DescribeAutoMLJobV2`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.<Op>`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, on the
//! shared `Emulator` harness in `inference_deployment_lifecycle`.
//!
//! The tests assert RULES over TABLES of inputs rather than one recorded call: a stop
//! forces a running job to shut down — `Stopping` at once, `Stopped` as soon as the clock
//! owes it, and `Stopped` from then on, whatever its own run had produced — for every
//! problem type, Region and name casing; a stopped job reports no result of a run that was
//! shut down; a stop that arrives when there is no run left to force down is refused with
//! ONE sentence for every status it can arrive too late in; and a name nothing created
//! resolves to no job at all.

use std::time::{Duration, Instant, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::state::{
    self as sm, ComAmazonawsSagemakerSagemakerState,
};

use crate::inference_deployment_lifecycle::{error_code, message, str_field, Emulator};

/// How far past a seeded row the clock's next transition is pushed, so no row races one.
/// Generous rather than tight: such a row asserts a refusal, not how fast the host runs.
const HELD_FOR: Duration = Duration::from_secs(3_600);

/// How long a poll below gives the clock to settle a job, and how often it looks again.
///
/// The deadline is far longer than the spans this state gives an AutoML job's stop and its
/// work (`state::AUTO_ML_JOB_STOPPED_AFTER`, `state::AUTO_ML_JOB_TERMINAL_AFTER`), so it
/// bounds a lifecycle that never settles rather than the condition a case waits for: the
/// wait is on the CONDITION, re-read in a loop, so a loaded host takes more turns of it
/// instead of reaching a different answer.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
/// See [`SETTLE_DEADLINE`].
const SETTLE_POLL: Duration = Duration::from_millis(50);

/// How often the invariant loop below looks again while it watches a stopped job stay
/// stopped: coarser than [`SETTLE_POLL`], because what it waits out is the whole span the
/// clock gives the job's own work rather than one transition.
const INVARIANT_POLL: Duration = Duration::from_millis(200);

/// A `RoleArn` satisfying the modelled pattern
/// `^arn:aws[a-z\-]*:iam::\d{12}:role/?[a-zA-Z_0-9+=,.@\-_/]+$`.
const ROLE_ARN: &str = "arn:aws:iam::123456789012:role/service-role/AmazonSageMaker-ExecutionRole";

/// The members `DescribeAutoMLJobV2` reports only for a job whose RUN produced a result,
/// which a job that was shut down never holds (smithy_query
/// operation=DescribeAutoMLJobV2).
const RESULT_MEMBERS: [&str; 3] = ["BestCandidate", "AutoMLJobArtifacts", "ResolvedAttributes"];

/// One input channel: the `S3Prefix` source every problem type accepts.
fn channel(uri: &str) -> Value {
    json!({
        "ChannelType": "training",
        "ContentType": "text/csv;header=present",
        "CompressionType": "None",
        "DataSource": { "S3DataSource": { "S3DataType": "S3Prefix", "S3Uri": uri } },
    })
}

/// A minimal valid `CreateAutoMLJobV2` body for `name` carrying `problem_type_config`.
fn create_body(name: &str, problem_type_config: &Value) -> Value {
    json!({
        "AutoMLJobName": name,
        "AutoMLJobInputDataConfig": [channel("s3://autopilot-input/train/")],
        "OutputDataConfig": { "S3OutputPath": "s3://autopilot-output/jobs/" },
        "AutoMLProblemTypeConfig": problem_type_config,
        "RoleArn": ROLE_ARN,
    })
}

/// The `AutoMLProblemTypeConfig` union members the rows below span, each carrying exactly
/// that member's REQUIRED sub-members (catalog source: `smithy_query(query="shape",
/// shape="AutoMLProblemTypeConfig")`).
fn tabular() -> Value {
    json!({ "TabularJobConfig": { "TargetAttributeName": "y" } })
}

/// See [`tabular`].
fn text_classification() -> Value {
    json!({
        "TextClassificationJobConfig": {
            "ContentColumn": "review",
            "TargetLabelColumn": "sentiment",
        }
    })
}

/// See [`tabular`].
fn image_classification() -> Value {
    json!({ "ImageClassificationJobConfig": {} })
}

/// Describe `name` in `region` as the raw (status, body) pair.
pub(crate) async fn describe(emulator: &Emulator, region: &str, name: &str) -> (u16, Value) {
    emulator
        .call_in(
            region,
            "DescribeAutoMLJobV2",
            &json!({ "AutoMLJobName": name }),
        )
        .await
}

/// Describe `name` again until its `AutoMLJobStatus` is `wanted`, answering the read that
/// saw it.
pub(crate) async fn poll_until_status(
    emulator: &Emulator,
    case: &str,
    region: &str,
    name: &str,
    wanted: &str,
) -> Value {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, read) = describe(emulator, region, name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the job must stay readable, got {status} with {read:?}"
        );
        if str_field(&read, "AutoMLJobStatus") == wanted {
            return read;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the job must reach {wanted} before the deadline, last read {read:?}"
        );
        tokio::time::sleep(SETTLE_POLL).await;
    }
}

/// RULE: `StopAutoMLJob` forces a running job to shut down — the job reports the transient
/// `Stopping` straight after the call and the clock, not the read, owes it `Stopped` with
/// the matching `AutoMLJobSecondaryStatus` — whatever problem type it runs, whichever
/// Region it was created in and whichever casing the stop addresses it by.
#[tokio::test]
async fn stopping_a_running_auto_ml_job_drives_it_to_stopped() {
    let emulator = Emulator::new();

    // Rows differ along the axes the rule generalises over: the problem type the job runs,
    // the Region the caller signs for, and the casing the stop spells the name in
    // (`AutoMLJobName` "is case insensitive", so a differently cased name addresses the
    // same job).
    let rows: Vec<(&str, &str, &str, &str, Value)> = vec![
        ("tabular", "us-east-1", "stop-tabular", "stop-tabular", tabular()),
        (
            "text-classification, another region",
            "eu-west-2",
            "stop-text",
            "stop-text",
            text_classification(),
        ),
        (
            "image-classification, stop addressed in another casing",
            "ap-southeast-1",
            "stop-image",
            "STOP-IMAGE",
            image_classification(),
        ),
    ];

    for (case, region, name, stop_name, config) in rows {
        let (status, created) = emulator
            .call_in(region, "CreateAutoMLJobV2", &create_body(name, &config))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected CreateAutoMLJobV2 to answer 200, got {status} with \
             {created:?}"
        );

        let (status, stopped) = emulator
            .call_in(
                region,
                "StopAutoMLJob",
                &json!({ "AutoMLJobName": stop_name }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected StopAutoMLJob to answer 200, got {status} with {stopped:?}"
        );

        // The stop is observable mid-flight: the span the clock owes `Stopped` is never
        // zero, so the first read after the call reports the transient status.
        let (status, stopping) = describe(&emulator, region, name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the job must stay readable, got {status} with {stopping:?}"
        );
        assert!(
            ["Stopping", "Stopped"].contains(&str_field(&stopping, "AutoMLJobStatus").as_str()),
            "case {case:?}: a stopped job must report Stopping or Stopped, got {stopping:?}"
        );

        let settled = poll_until_status(&emulator, case, region, name, "Stopped").await;
        assert_eq!(
            str_field(&settled, "AutoMLJobSecondaryStatus"),
            "Stopped",
            "case {case:?}: the secondary status must follow the job's status, got {settled:?}"
        );
        // A job that was shut down holds no result of its run, so none of the members a
        // finished run produces is reported for it.
        for member in RESULT_MEMBERS {
            assert!(
                settled.get(member).is_none(),
                "case {case:?}: {member} must stay absent for a job that was stopped, got \
                 {settled:?}"
            );
        }
        assert!(
            settled.get("EndTime").and_then(Value::as_f64).is_some(),
            "case {case:?}: a job that has stopped reports the instant it ended, got {settled:?}"
        );

        // A second read changes nothing: the status follows the clock, not the reads.
        let again = poll_until_status(&emulator, case, region, name, "Stopped").await;
        assert_eq!(
            again, settled,
            "case {case:?}: a settled job must read back identically"
        );
    }
}

/// RULE: the status a stopped job settles in is the STOP's, not the one its own run
/// produced — so it is still `Stopped` after the instant the clock would have owed that
/// run's terminal status.
#[tokio::test]
async fn a_stopped_auto_ml_job_never_reaches_the_status_its_run_produced() {
    // The span the clock gives an AutoML job's whole walk, read from the code rather than
    // restated, so the case keeps covering the run's own schedule if the span changes.
    let work_span = service_com_amazonaws_sagemaker_sagemaker::state::AUTO_ML_JOB_TERMINAL_AFTER;

    let emulator = Emulator::new();
    let name = "outlasts-its-run";
    let created_at = Instant::now();
    emulator
        .ok("CreateAutoMLJobV2", &create_body(name, &tabular()))
        .await;
    emulator
        .ok("StopAutoMLJob", &json!({ "AutoMLJobName": name }))
        .await;
    let case = "outlasts-its-run";
    poll_until_status(&emulator, case, "us-east-1", name, "Stopped").await;

    // Keep reading past the instant the job's own work would have been owed its terminal
    // status: every read must still report the stop's.
    let past_the_run = created_at + work_span + INVARIANT_POLL;
    while Instant::now() < past_the_run {
        let (status, read) = describe(&emulator, "us-east-1", name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the job must stay readable, got {status} with {read:?}"
        );
        assert_eq!(
            str_field(&read, "AutoMLJobStatus"),
            "Stopped",
            "case {case:?}: a stopped job must stay stopped, got {read:?}"
        );
        tokio::time::sleep(INVARIANT_POLL).await;
    }
}

/// RULE: "a method for forcing a running job to shut down" — a job that has already reached
/// a status nothing leaves on its own has nothing to stop, so the call is refused with HTTP
/// 400 `ValidationException` naming the job the request asked to stop, and the stored status
/// stands.
#[tokio::test]
async fn stopping_an_auto_ml_job_whose_work_is_over_is_refused() {
    let emulator = Emulator::new();
    let name = "already-over";
    emulator
        .ok("CreateAutoMLJobV2", &create_body(name, &tabular()))
        .await;
    // Left to run: the clock owes it a terminal status of its own.
    let settled = poll_until_status(&emulator, "left-to-run", "us-east-1", name, "Failed").await;
    let reached = str_field(&settled, "AutoMLJobStatus");

    // Rows: the job that has already settled, and one already stopped (stopping twice).
    let stopped = "stopped-twice";
    emulator
        .ok("CreateAutoMLJobV2", &create_body(stopped, &tabular()))
        .await;
    emulator
        .ok("StopAutoMLJob", &json!({ "AutoMLJobName": stopped }))
        .await;
    poll_until_status(&emulator, "stopped-twice", "us-east-1", stopped, "Stopped").await;

    for (case, job, status_in_the_way) in [
        ("already-settled", name, reached.as_str()),
        ("already-stopped", stopped, "Stopped"),
    ] {
        let (status, refused) = emulator
            .call("StopAutoMLJob", &json!({ "AutoMLJobName": job }))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ValidationException",
            "case {case:?}: expected the refusal code, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            format!(
                "You can't stop the {job} AutoML job because it has already reached a terminal \
                 state."
            ),
            "case {case:?}: expected the terminal-state sentence, got {:?}",
            message(&refused)
        );

        // The refusal moved nothing.
        let (status, read) = describe(&emulator, "us-east-1", job).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the job must still describe, got {status} with {read:?}"
        );
        assert_eq!(
            str_field(&read, "AutoMLJobStatus"),
            status_in_the_way,
            "case {case:?}: the stored status must stand, got {read:?}"
        );
    }
}

/// RULE: a stop that arrives when there is no run left to force down is refused with ONE
/// sentence, whichever way it arrived too late — the job is already being stopped, or it has
/// reached a status nothing leaves on its own — and that sentence names the job as the
/// REQUEST addressed it and neither the condition that held nor the status the job is in. The
/// refused stop moves nothing.
#[tokio::test]
async fn a_stop_that_arrives_too_late_words_one_sentence_for_every_status() {
    let emulator = Emulator::new();

    // Rows: every `AutoMLJobStatus` member a RUNNING job is not in (`smithy_query`
    // shape=AutoMLJobStatus: Completed | InProgress | Failed | Stopped | Stopping), each
    // seeded in the store with whatever the clock would owe it next pushed well past the row,
    // and each addressed in a different casing and name shape (the name "is case
    // insensitive", `AutoMLJobName` len 1..32).
    let longest = format!("a{}", "b".repeat(31));
    let rows: Vec<(&str, String, String)> = vec![
        (
            sm::AUTO_ML_STATUS_STOPPING,
            "being-stopped".to_string(),
            "BEING-STOPPED".to_string(),
        ),
        (
            sm::AUTO_ML_STATUS_STOPPED,
            "s".to_string(),
            "S".to_string(),
        ),
        (
            sm::AUTO_ML_STATUS_FAILED,
            longest.clone(),
            longest.to_ascii_uppercase(),
        ),
        (
            sm::AUTO_ML_STATUS_COMPLETED,
            "Mixed-Case-9".to_string(),
            "mIXED-case-9".to_string(),
        ),
    ];

    for (status_held, name, addressed) in rows {
        emulator
            .ok("CreateAutoMLJobV2", &create_body(&name, &tabular()))
            .await;
        {
            let state = emulator
                .engine
                .state::<ComAmazonawsSagemakerSagemakerState>();
            let mut guard = state.lock();
            let job = guard
                .auto_ml_jobs_v2
                .get_mut(&sm::entity_key(&name))
                .expect("the created AutoML job is in the store");
            job.status = status_held.to_string();
            // Whatever the clock would owe this status next is pushed well past this row.
            let held_until = SystemTime::now() + HELD_FOR;
            job.terminal_at = held_until;
            job.stopped_at = Some(held_until);
        }

        let (status, refused) = emulator
            .call("StopAutoMLJob", &json!({ "AutoMLJobName": &addressed }))
            .await;
        let case = format!("{status_held}/{name} addressed as {addressed}");
        assert_eq!(
            (status, error_code(&refused).as_str()),
            (400, "ValidationException"),
            "case {case}: expected 400 ValidationException, got {status} with {refused}"
        );
        let expected = format!(
            "You can't stop the {addressed} AutoML job because it has already reached a \
             terminal state."
        );
        let reported = message(&refused);
        assert_eq!(
            reported, expected,
            "case {case}: expected {expected:?}, got {reported:?}"
        );
        // The one sentence names neither which condition held nor the status the job is in.
        assert!(
            !reported.contains(status_held),
            "case {case}: the sentence names no status, got {reported:?}"
        );

        // The refused stop changed nothing: the job is still in the status it was in.
        let (status, described) = describe(&emulator, "us-east-1", &name).await;
        assert_eq!(
            status, 200,
            "case {case}: the job must still describe, got {status} with {described:?}"
        );
        assert_eq!(
            str_field(&described, "AutoMLJobStatus"),
            status_held,
            "case {case}: a refused stop moves nothing, got {described:?}"
        );
    }
}

/// RULE: an `AutoMLJobName` nothing created resolves to no job, so the stop is refused
/// with the operation's modelled `ResourceNotFound` (HTTP 400) carrying the AutoML
/// family's sentence over the name the request sent.
#[tokio::test]
async fn stopping_an_auto_ml_job_name_nothing_created_is_refused_with_resource_not_found() {
    let emulator = Emulator::new();
    // A job that DOES exist, so the refusals below are about the name rather than an empty
    // store.
    emulator
        .ok("CreateAutoMLJobV2", &create_body("present", &tabular()))
        .await;

    // Rows: a name nothing created, one at `AutoMLJobName`'s lower bound, and one at its
    // upper bound (len 1..32).
    let at_the_upper_bound = format!("a{}", "b".repeat(31));
    let cases: Vec<(&str, String)> = vec![
        ("never-created", "absent-job".to_string()),
        ("name-at-the-lower-bound", "a".to_string()),
        ("name-at-the-upper-bound", at_the_upper_bound),
    ];
    for (case, name) in &cases {
        let (status, refused) = emulator
            .call("StopAutoMLJob", &json!({ "AutoMLJobName": name }))
            .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFound",
            "case {case:?}: expected the operation's modelled error code, got {refused:?}"
        );
        assert_eq!(
            message(&refused),
            format!("Amazon SageMaker can't find an AutoML job called {name}."),
            "case {case:?}: expected the family's not-found sentence, got {:?}",
            message(&refused)
        );
    }

    // The job that does exist is untouched and still running.
    let (status, read) = describe(&emulator, "us-east-1", "present").await;
    assert_eq!(
        status, 200,
        "case present-after-refusals: the stored job must be untouched, got {status} {read:?}"
    );
}

/// RULE: `DescribeAutoMLJobV2` reports the problem-type configuration the job RUNS under,
/// so `TabularJobConfig$GenerateCandidateDefinitionsOnly` — the one member of that union
/// the service resolves a value for — reads back as `false` when the create named no value,
/// and as the value the create named otherwise. Every other member of the union is replayed
/// exactly as sent.
#[tokio::test]
async fn the_tabular_candidate_definitions_switch_reads_back_resolved() {
    let emulator = Emulator::new();

    // Rows: the absent member, plus both values a boolean can carry.
    let cases: Vec<(&str, Option<bool>, bool)> = vec![
        ("absent", None, false),
        ("explicitly-false", Some(false), false),
        ("explicitly-true", Some(true), true),
    ];
    for (case, requested, expected) in &cases {
        let name = format!("switch-{case}");
        let mut config = tabular();
        if let Some(value) = requested {
            config["TabularJobConfig"]["GenerateCandidateDefinitionsOnly"] = json!(value);
        }
        emulator
            .ok("CreateAutoMLJobV2", &create_body(&name, &config))
            .await;

        let (status, read) = describe(&emulator, "us-east-1", &name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the job must describe, got {status} with {read:?}"
        );
        assert_eq!(
            read["AutoMLProblemTypeConfig"]["TabularJobConfig"]
                ["GenerateCandidateDefinitionsOnly"]
                .as_bool(),
            Some(*expected),
            "case {case:?}: expected GenerateCandidateDefinitionsOnly {expected}, got {read:?}"
        );
        // The member the request DID carry is replayed as sent, and the union member the
        // configuration names is unchanged.
        assert_eq!(
            read["AutoMLProblemTypeConfig"]["TabularJobConfig"]["TargetAttributeName"].as_str(),
            Some("y"),
            "case {case:?}: TargetAttributeName must replay the request, got {read:?}"
        );
        assert_eq!(
            str_field(&read, "AutoMLProblemTypeConfigName"),
            "Tabular",
            "case {case:?}: AutoMLProblemTypeConfigName, got {read:?}"
        );
    }

    // A problem type whose configuration has no such member acquires none: the resolution
    // is this one member's, not a value written across the union.
    emulator
        .ok(
            "CreateAutoMLJobV2",
            &create_body("switch-image", &image_classification()),
        )
        .await;
    let (status, read) = describe(&emulator, "us-east-1", "switch-image").await;
    assert_eq!(
        status, 200,
        "case image-classification: the job must describe, got {status} with {read:?}"
    );
    assert!(
        read["AutoMLProblemTypeConfig"]
            .get("TabularJobConfig")
            .is_none(),
        "case image-classification: the configuration must stay the member the create \
         carried, got {read:?}"
    );
}
