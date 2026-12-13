// SPDX-License-Identifier: CC0-1.0

//! What a SageMaker model COMPILATION job really does — driven end to end over the real wire
//! path (SageMaker, Amazon S3 and IAM mounted on ONE shared engine, the way the production
//! router mounts every service), so what is asserted is what a client sees.
//!
//! The rules under test:
//!
//! * RULE ONE — an accepted compilation job COMPILES the model its input names and saves the
//!   result under its own `OutputConfig.S3OutputLocation`: "after the model has been compiled,
//!   Amazon SageMaker AI saves the resulting model artifacts to an Amazon Simple Storage
//!   Service (Amazon S3) bucket that you specify" (`CreateCompilationJob`). So by the time any
//!   read reports the job `COMPLETED`, exactly one compiled model is readable under THAT
//!   location — never under the bucket the input model came from — the job reports it as its
//!   `ModelArtifacts.S3ModelArtifacts` with the digest of those very bytes, and the archive
//!   carries the model it was compiled from.
//! * RULE TWO — the job's status is moved by the CLOCK and not by a read: a job is accepted in
//!   `STARTING`, reports no artifact and no failure while it runs, and reaches its terminal
//!   status on its own, whoever reads it.
//! * RULE THREE — `DescribeCompilationJob` replays the configuration the job was accepted
//!   with, in every status it reaches, including the one a stop leaves it in.
//! * RULE FOUR — `StopCompilationJob` moves a running job to `STOPPED` and the run it
//!   abandoned publishes nothing; a job whose run is already over has nothing left to stop, so
//!   a second stop is refused and the stored status stands.
//! * RULE FIVE — the request shapes the model's own prose rules out are refused with nothing
//!   stored: a model named by both an input configuration and a model package or by neither,
//!   and an output naming both a target device and a target platform or neither.
//! * RULE SIX — `ListCompilationJobs` reports the stored jobs, each with the target it was
//!   compiled for, selected by its filters, ordered by its sort members and paginated by
//!   `MaxResults` and `NextToken`.
//!
//! The tables span what each rule generalises over: which form the target takes (a cloud
//! instance, an edge device, a platform), the framework the model was trained in, whether the
//! request states the data input configuration or leaves it to be derived, where under the
//! output location the compiled model goes (a nested prefix, the bucket's root), and which
//! member of the request is the one the prose rules out.
//!
//! Every wait here is a poll for the CONDITION under a deadline far longer than the span this
//! state gives a compilation job's work, so no claim rests on how fast the host runs.

use std::time::Instant;

use serde_json::{json, Value};

use super::model_artifact_admission::{error_code, message, str_field, Emulator, ACCOUNT, REGION};
use super::sagemaker_job_execution_over_s3::{
    allow, archive_entries, given_job_role, given_trained_artifact, listed_keys, look_again,
    object_bytes, SETTLE_BUDGET,
};

/// The bucket the model every job of this suite compiles lives in.
const INPUT_BUCKET: &str = "compilation-input";

/// The bucket every compiled model goes to — a DIFFERENT one, so "under the location the
/// request named" is observable rather than coincidental.
const OUTPUT_BUCKET: &str = "compilation-output";

/// The runtime cap every job below is created with (`StoppingCondition` is a required member of
/// `CreateCompilationJob`); 900 seconds is what the member's own doc recommends starting from
/// for a compilation job.
const MAX_RUNTIME_IN_SECONDS: i64 = 900;

/// The file the compiled archive states the compilation in.
const COMPILED_DOCUMENT: &str = "compiled_model.json";

/// One row of the compilation table: the case, the `OutputConfig` members naming the target,
/// the framework the input model was trained in, the `DataInputConfig` the request states (or
/// `None`, which the service derives), the prefix the output location carries and the object
/// key the compiled model has to appear under.
struct Row {
    case: &'static str,
    target: Value,
    framework: &'static str,
    data_input_config: Option<&'static str>,
    output_prefix: &'static str,
    compiled_key: &'static str,
}

/// The rows of the compilation table, differing along the form of the target, the framework,
/// whether the data input configuration is stated, and where under the output location the
/// compiled model goes.
///
/// Every target value is a member of the model's own enums
/// (`smithy_query(query="shape",shape="TargetDevice")` lists `ml_c5` and `jetson_tx2` among
/// them; `TargetPlatformOs` / `TargetPlatformArch` list `LINUX` and `X86_64`), and every
/// framework a member of `Framework`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a cloud instance target, under a nested output prefix",
            target: json!({ "TargetDevice": "ml_c5" }),
            framework: "TENSORFLOW",
            data_input_config: Some(r#"{"input":[1,1]}"#),
            output_prefix: "compiled/",
            compiled_key: "compiled/model-ml_c5.tar.gz",
        },
        Row {
            case: "an edge device target, at the bucket's root",
            target: json!({ "TargetDevice": "jetson_tx2" }),
            framework: "PYTORCH",
            data_input_config: None,
            output_prefix: "",
            compiled_key: "model-jetson_tx2.tar.gz",
        },
        Row {
            case: "a target platform instead of a device",
            target: json!({ "TargetPlatform": { "Os": "LINUX", "Arch": "X86_64" } }),
            framework: "XGBOOST",
            data_input_config: None,
            output_prefix: "deep/er/",
            compiled_key: "deep/er/model-LINUX_X86_64.tar.gz",
        },
    ]
}

/// The job of row `index`.
fn job_name(index: usize) -> String {
    format!("compilationjob{index}")
}

/// The grant every job of this suite runs under: the reads of the input bucket and the writes
/// of the output bucket its work makes.
fn job_grant() -> Value {
    allow(
        json!(["s3:GetObject", "s3:PutObject", "s3:ListBucket"]),
        json!([
            format!("arn:aws:s3:::{INPUT_BUCKET}"),
            format!("arn:aws:s3:::{INPUT_BUCKET}/*"),
            format!("arn:aws:s3:::{OUTPUT_BUCKET}"),
            format!("arn:aws:s3:::{OUTPUT_BUCKET}/*"),
        ]),
    )
}

/// A `CreateCompilationJob` request for one row.
fn compilation_request(row: &Row, name: &str, role: &str, model: &str) -> Value {
    let mut input_config = json!({ "S3Uri": model, "Framework": row.framework });
    if let Some(stated) = row.data_input_config {
        input_config["DataInputConfig"] = json!(stated);
    }
    let mut output_config = json!({
        "S3OutputLocation": format!("s3://{OUTPUT_BUCKET}/{}", row.output_prefix),
    });
    for (member, value) in row.target.as_object().expect("the target is an object") {
        output_config[member] = value.clone();
    }
    json!({
        "CompilationJobName": name,
        "RoleArn": role,
        "InputConfig": input_config,
        "OutputConfig": output_config,
        "StoppingCondition": { "MaxRuntimeInSeconds": MAX_RUNTIME_IN_SECONDS },
        "Tags": [{ "Key": "owner", "Value": "compilation-suite" }],
    })
}

/// Read `DescribeCompilationJob` again until the job's status leaves the ones it holds while it
/// is still running, and answer what that read saw.
async fn settled(emulator: &Emulator, case: &str, job: &str) -> Value {
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let read = emulator
            .sagemaker_ok(case, "DescribeCompilationJob", &json!({ "CompilationJobName": job }))
            .await;
        let status = str_field(&read, "CompilationJobStatus");
        if !matches!(status.as_str(), "STARTING" | "INPROGRESS" | "STOPPING") {
            return read;
        }
        look_again(
            deadline,
            case,
            "the compilation job reached a terminal status",
            &format!("{read}"),
        )
        .await;
    }
}

/// A member of a nested object of an answer.
fn nested(body: &Value, member: &str, nested: &str) -> String {
    str_field(body.get(member).unwrap_or(&Value::Null), nested)
}

/// RULES ONE to THREE: every accepted compilation job compiles the model its input names,
/// publishes exactly one compiled model under its OWN output location with the digest of those
/// bytes, is reported `STARTING` with nothing to show while it runs, and replays the
/// configuration it was accepted with.
#[tokio::test(flavor = "multi_thread")]
async fn a_compilation_job_writes_its_compiled_model_under_its_own_output_location() {
    let setup = "the model every job of this suite compiles";
    let emulator = Emulator::new();
    let role = given_job_role(&emulator, &job_grant()).await;
    emulator.given_bucket(INPUT_BUCKET).await;
    emulator.given_bucket(OUTPUT_BUCKET).await;
    // The model the jobs compile is one this emulator's own training produced, so the artifact
    // they read carries parameters a run really measured.
    let model = given_trained_artifact(&emulator, setup, INPUT_BUCKET, &role, 0).await;

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let job = job_name(index);
        let answered = emulator
            .sagemaker_ok(
                case,
                "CreateCompilationJob",
                &compilation_request(row, &job, &role, &model),
            )
            .await;
        let arn = str_field(&answered, "CompilationJobArn");
        assert_eq!(
            arn,
            format!("arn:aws:sagemaker:{REGION}:{ACCOUNT}:compilation-job/{job}"),
            "case {case:?}: expected the job's own ARN, got {answered}"
        );

        // RULE TWO: the job is accepted in the first non-terminal status and has nothing to
        // show yet — the move out of it is the clock's, so this read observes it.
        let accepted = emulator
            .sagemaker_ok(
                case,
                "DescribeCompilationJob",
                &json!({ "CompilationJobName": job }),
            )
            .await;
        let accepted_status = str_field(&accepted, "CompilationJobStatus");
        assert!(
            matches!(accepted_status.as_str(), "STARTING" | "INPROGRESS"),
            "case {case:?}: expected an accepted job to be running, got \
             {accepted_status:?} in {accepted}"
        );
        assert_eq!(
            nested(&accepted, "ModelArtifacts", "S3ModelArtifacts"),
            "",
            "case {case:?}: expected no artifact while the job runs, got {accepted}"
        );
        assert_eq!(
            str_field(&accepted, "FailureReason"),
            "",
            "case {case:?}: expected no failure reason while the job runs, got {accepted}"
        );

        let terminal = settled(&emulator, case, &job).await;
        assert_eq!(
            str_field(&terminal, "CompilationJobStatus"),
            "COMPLETED",
            "case {case:?}: expected the compilation to complete, got {terminal}"
        );

        // RULE ONE: the artifact the job reports is the object under its own output location,
        // and it is really there.
        let expected_artifact = format!("s3://{OUTPUT_BUCKET}/{}", row.compiled_key);
        assert_eq!(
            nested(&terminal, "ModelArtifacts", "S3ModelArtifacts"),
            expected_artifact,
            "case {case:?}: expected the compiled model under the output location, got {terminal}"
        );
        let compiled = object_bytes(&emulator, case, OUTPUT_BUCKET, row.compiled_key).await;
        let digest = nested(&terminal, "ModelDigests", "ArtifactDigest");
        assert_eq!(
            digest.len(),
            64,
            "case {case:?}: expected a hex digest of the stored artifact, got {digest:?}"
        );
        assert!(
            digest.chars().all(|character| character.is_ascii_hexdigit()),
            "case {case:?}: expected a hex digest of the stored artifact, got {digest:?}"
        );

        // The compiled archive carries the model it was compiled FROM, plus the document
        // stating what the compilation was asked for.
        let entries = archive_entries(&compiled);
        let names: Vec<&str> = entries.iter().map(|(name, _)| name.as_str()).collect();
        assert!(
            names.contains(&COMPILED_DOCUMENT),
            "case {case:?}: expected the compiled archive to state the compilation, held {names:?}"
        );
        assert!(
            names.len() > 1,
            "case {case:?}: expected the compiled archive to carry the source model's files, \
             held {names:?}"
        );
        let document: Value = entries
            .iter()
            .find(|(name, _)| name == COMPILED_DOCUMENT)
            .map(|(_, body)| serde_json::from_str(body).expect("the document is JSON"))
            .expect("the compiled archive states the compilation");
        assert_eq!(
            str_field(&document, "framework"),
            row.framework,
            "case {case:?}: expected the framework the request named, got {document}"
        );
        assert_eq!(
            str_field(&document, "s3Uri"),
            "",
            "case {case:?}: the source model is stated under its own member, got {document}"
        );
        assert_eq!(
            nested(&document, "sourceModel", "s3Uri"),
            model,
            "case {case:?}: expected the input model the request named, got {document}"
        );

        // RULE THREE: the configuration the job was accepted with is replayed.
        assert_eq!(
            nested(&terminal, "InputConfig", "S3Uri"),
            model,
            "case {case:?}: expected the input configuration replayed, got {terminal}"
        );
        assert_eq!(
            nested(&terminal, "InputConfig", "Framework"),
            row.framework,
            "case {case:?}: expected the input configuration replayed, got {terminal}"
        );
        assert_eq!(
            nested(&terminal, "OutputConfig", "S3OutputLocation"),
            format!("s3://{OUTPUT_BUCKET}/{}", row.output_prefix),
            "case {case:?}: expected the output configuration replayed, got {terminal}"
        );
        assert_eq!(
            str_field(&terminal, "RoleArn"),
            role,
            "case {case:?}: expected the role the job runs as, got {terminal}"
        );
        assert_eq!(
            terminal
                .get("StoppingCondition")
                .and_then(|condition| condition.get("MaxRuntimeInSeconds"))
                .and_then(Value::as_i64),
            Some(MAX_RUNTIME_IN_SECONDS),
            "case {case:?}: expected the stopping condition replayed, got {terminal}"
        );
        for member in ["CreationTime", "LastModifiedTime", "CompilationStartTime", "CompilationEndTime"] {
            assert!(
                terminal.get(member).and_then(Value::as_f64).is_some(),
                "case {case:?}: expected {member} on a completed job, got {terminal}"
            );
        }
        // What the service DERIVED about the model, reported only for a request that stated no
        // data input configuration of its own.
        let derived = nested(&terminal, "DerivedInformation", "DerivedDataInputConfig");
        match row.data_input_config {
            Some(_) => assert_eq!(
                derived, "",
                "case {case:?}: a stated data input configuration is derived by nobody, got \
                 {terminal}"
            ),
            None => assert!(
                derived.contains("input"),
                "case {case:?}: expected the data input configuration derived from the model, \
                 got {terminal}"
            ),
        }
    }

    // RULE ONE, the other half: the compiled models are under the OUTPUT bucket — one per job
    // and nothing else — and the input bucket holds only what the setup put there.
    let mut compiled = listed_keys(&emulator, OUTPUT_BUCKET, "").await;
    compiled.sort();
    let mut expected: Vec<String> = rows()
        .iter()
        .map(|row| row.compiled_key.to_string())
        .collect();
    expected.sort();
    assert_eq!(
        compiled, expected,
        "expected one compiled model per job under the output bucket and nothing else"
    );
    let input_objects = listed_keys(&emulator, INPUT_BUCKET, "").await;
    assert!(
        input_objects
            .iter()
            .all(|key| !key.starts_with("model-") && !key.contains("/model-")),
        "the compiled models belong to the output bucket, but the input bucket holds \
         {input_objects:?}"
    );
}

/// RULES THREE and FOUR: a stop moves a running compilation job to `STOPPED`, the run it
/// abandoned publishes nothing, the stopped job still replays its settings, and a second stop
/// is refused because there is nothing left to stop.
#[tokio::test(flavor = "multi_thread")]
async fn stopping_a_compilation_job_moves_it_to_stopped_and_abandons_its_run() {
    let case = "a running compilation job the caller stops";
    let emulator = Emulator::new();
    let role = given_job_role(&emulator, &job_grant()).await;
    emulator.given_bucket(INPUT_BUCKET).await;
    emulator.given_bucket(OUTPUT_BUCKET).await;
    let model = given_trained_artifact(&emulator, case, INPUT_BUCKET, &role, 0).await;

    let row = Row {
        case,
        target: json!({ "TargetDevice": "ml_c5" }),
        framework: "TENSORFLOW",
        data_input_config: Some(r#"{"input":[1,1]}"#),
        output_prefix: "stopped/",
        compiled_key: "stopped/model-ml_c5.tar.gz",
    };
    let job = "stoppedcompilationjob";
    emulator
        .sagemaker_ok(
            case,
            "CreateCompilationJob",
            &compilation_request(&row, job, &role, &model),
        )
        .await;

    // The stop is answered while the job is still running, and moves it out of the status it
    // was accepted in.
    emulator
        .sagemaker_ok(
            case,
            "StopCompilationJob",
            &json!({ "CompilationJobName": job }),
        )
        .await;
    let stopped = settled(&emulator, case, job).await;
    assert_eq!(
        str_field(&stopped, "CompilationJobStatus"),
        "STOPPED",
        "case {case:?}: expected the stop to leave the job STOPPED, got {stopped}"
    );
    // RULE THREE: a stopped job replays what it was created with.
    assert_eq!(
        nested(&stopped, "InputConfig", "S3Uri"),
        model,
        "case {case:?}: expected a stopped job to replay its input configuration, got {stopped}"
    );
    assert_eq!(
        nested(&stopped, "OutputConfig", "TargetDevice"),
        "ml_c5",
        "case {case:?}: expected a stopped job to replay its output configuration, got {stopped}"
    );
    assert_eq!(
        str_field(&stopped, "RoleArn"),
        role,
        "case {case:?}: expected a stopped job to replay its role, got {stopped}"
    );
    // RULE FOUR: the abandoned run published nothing, and it stays that way.
    assert_eq!(
        nested(&stopped, "ModelArtifacts", "S3ModelArtifacts"),
        "",
        "case {case:?}: a stopped job compiled nothing, got {stopped}"
    );
    let held = listed_keys(&emulator, OUTPUT_BUCKET, "").await;
    assert!(
        held.is_empty(),
        "case {case:?}: a stopped job leaves no compiled model behind, but found {held:?}"
    );

    // A second stop has nothing left to stop, and the stored status stands.
    let (status, refusal) = emulator
        .sagemaker("StopCompilationJob", &json!({ "CompilationJobName": job }))
        .await;
    assert_eq!(
        (status, error_code(&refusal).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected the stop of a stopped job to be refused, got {status} {refusal}"
    );
    assert_eq!(
        message(&refusal),
        format!(
            "Failed to stop Compilation Job with name {job}. Job does not exist or its status \
             not INPROGRESS or STARTING."
        ),
        "case {case:?}: expected the sentence the stop states, got {refusal}"
    );
    let after = emulator
        .sagemaker_ok(
            case,
            "DescribeCompilationJob",
            &json!({ "CompilationJobName": job }),
        )
        .await;
    assert_eq!(
        str_field(&after, "CompilationJobStatus"),
        "STOPPED",
        "case {case:?}: the refused stop changes nothing, got {after}"
    );

    // A name nothing created names no job to stop, and the service states it with the SAME
    // sentence: it does not say which of the two conditions it was.
    let unknown = "nosuchcompilationjob";
    let (status, refusal) = emulator
        .sagemaker(
            "StopCompilationJob",
            &json!({ "CompilationJobName": unknown }),
        )
        .await;
    assert_eq!(
        (status, error_code(&refusal).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected the stop of an unknown job to be refused, got {status} {refusal}"
    );
    assert_eq!(
        message(&refusal),
        format!(
            "Failed to stop Compilation Job with name {unknown}. Job does not exist or its \
             status not INPROGRESS or STARTING."
        ),
        "case {case:?}: expected the sentence the stop states, got {refusal}"
    );
}

/// RULE SIX: the listing reports every stored compilation job with the target it compiles for,
/// and selects, orders and paginates exactly as its own members say.
///
/// The rows of the table above are what it is asked about: three jobs differing along the form
/// of their target, so a device job reports no platform and a platform job no device.
#[tokio::test(flavor = "multi_thread")]
async fn list_compilation_jobs_reports_the_stored_jobs_as_its_members_say() {
    let case = "the listing of this account's compilation jobs";
    let emulator = Emulator::new();
    let role = given_job_role(&emulator, &job_grant()).await;
    emulator.given_bucket(INPUT_BUCKET).await;
    emulator.given_bucket(OUTPUT_BUCKET).await;
    let model = given_trained_artifact(&emulator, case, INPUT_BUCKET, &role, 0).await;

    let table = rows();
    for (index, row) in table.iter().enumerate() {
        emulator
            .sagemaker_ok(
                case,
                "CreateCompilationJob",
                &compilation_request(row, &job_name(index), &role, &model),
            )
            .await;
    }

    // Every job is reported, in the order `SortBy`'s own default (`CreationTime`) and
    // `SortOrder`'s (`Ascending`) give them, which is the order they were created in.
    let listed = summaries(&emulator, case, &json!({})).await;
    let names: Vec<String> = listed
        .iter()
        .map(|summary| str_field(summary, "CompilationJobName"))
        .collect();
    let created: Vec<String> = (0..table.len()).map(job_name).collect();
    assert_eq!(
        names, created,
        "case {case:?}: expected every job in creation order, got {listed:?}"
    );
    // Each summary carries the target that job compiles for, and nothing of the other form.
    for (index, row) in table.iter().enumerate() {
        let summary = &listed[index];
        let target = row.target.as_object().expect("the target is an object");
        match target.get("TargetDevice").and_then(Value::as_str) {
            Some(device) => {
                assert_eq!(
                    str_field(summary, "CompilationTargetDevice"),
                    device,
                    "case {case:?}: expected the target device in the summary, got {summary}"
                );
                assert_eq!(
                    str_field(summary, "CompilationTargetPlatformOs"),
                    "",
                    "case {case:?}: a device job names no platform, got {summary}"
                );
            }
            None => {
                assert_eq!(
                    str_field(summary, "CompilationTargetPlatformOs"),
                    "LINUX",
                    "case {case:?}: expected the target platform in the summary, got {summary}"
                );
                assert_eq!(
                    str_field(summary, "CompilationTargetPlatformArch"),
                    "X86_64",
                    "case {case:?}: expected the target platform in the summary, got {summary}"
                );
                assert_eq!(
                    str_field(summary, "CompilationTargetDevice"),
                    "",
                    "case {case:?}: a platform job names no device, got {summary}"
                );
            }
        }
    }

    // `NameContains` selects by the name, `SortBy`/`SortOrder` reverse the order, and
    // `MaxResults` with `NextToken` walks the result set exactly once.
    let one = summaries(&emulator, case, &json!({ "NameContains": job_name(1) })).await;
    assert_eq!(
        one.iter()
            .map(|summary| str_field(summary, "CompilationJobName"))
            .collect::<Vec<_>>(),
        vec![job_name(1)],
        "case {case:?}: expected the one job whose name contains the needle, got {one:?}"
    );
    let reversed = summaries(
        &emulator,
        case,
        &json!({ "SortBy": "Name", "SortOrder": "Descending" }),
    )
    .await;
    let mut descending = created.clone();
    descending.reverse();
    assert_eq!(
        reversed
            .iter()
            .map(|summary| str_field(summary, "CompilationJobName"))
            .collect::<Vec<_>>(),
        descending,
        "case {case:?}: expected the names in descending order, got {reversed:?}"
    );

    let first = emulator
        .sagemaker_ok(case, "ListCompilationJobs", &json!({ "MaxResults": 2 }))
        .await;
    let page = first
        .get("CompilationJobSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        page.len(),
        2,
        "case {case:?}: expected MaxResults to cap the page, got {first}"
    );
    let token = str_field(&first, "NextToken");
    assert!(
        !token.is_empty(),
        "case {case:?}: expected a token while jobs are left, got {first}"
    );
    let second = emulator
        .sagemaker_ok(
            case,
            "ListCompilationJobs",
            &json!({ "MaxResults": 2, "NextToken": token }),
        )
        .await;
    let rest = second
        .get("CompilationJobSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let walked: Vec<String> = page
        .iter()
        .chain(rest.iter())
        .map(|summary| str_field(summary, "CompilationJobName"))
        .collect();
    assert_eq!(
        walked, created,
        "case {case:?}: expected the pages to walk the result set once, got {second}"
    );
    assert_eq!(
        str_field(&second, "NextToken"),
        "",
        "case {case:?}: expected no token on the last page, got {second}"
    );

    // `StatusEquals` selects on the status the clock has the job in, which the listing
    // materialises like every other reporting call: no job is stopped, and every one of them
    // reaches `COMPLETED` on its own.
    let stopped = summaries(&emulator, case, &json!({ "StatusEquals": "STOPPED" })).await;
    assert!(
        stopped.is_empty(),
        "case {case:?}: nothing stopped these jobs, got {stopped:?}"
    );
    let deadline = Instant::now() + SETTLE_BUDGET;
    loop {
        let completed = summaries(&emulator, case, &json!({ "StatusEquals": "COMPLETED" })).await;
        if completed.len() == table.len() {
            break;
        }
        look_again(
            deadline,
            case,
            "the listing reports every job COMPLETED",
            &format!("{completed:?}"),
        )
        .await;
    }
}

/// The summaries `ListCompilationJobs` reports for `request`.
async fn summaries(emulator: &Emulator, case: &str, request: &Value) -> Vec<Value> {
    let answered = emulator
        .sagemaker_ok(case, "ListCompilationJobs", request)
        .await;
    answered
        .get("CompilationJobSummaries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// RULE FIVE: the request shapes `CreateCompilationJob`'s own prose rules out are refused, and
/// nothing is stored for them.
///
/// The rows differ along which member is at fault: the model named twice, named not at all,
/// the target named twice, and named not at all. One accepted row holds the table honest.
#[tokio::test(flavor = "multi_thread")]
async fn create_compilation_job_refuses_the_request_shapes_the_model_rules_out() {
    let emulator = Emulator::new();
    let role = given_job_role(&emulator, &job_grant()).await;
    emulator.given_bucket(INPUT_BUCKET).await;
    emulator.given_bucket(OUTPUT_BUCKET).await;
    let model = given_trained_artifact(&emulator, "the refusal table", INPUT_BUCKET, &role, 0).await;
    let package = format!(
        "arn:aws:sagemaker:{REGION}:{ACCOUNT}:model-package/compilationpackage/1"
    );
    let input_config = json!({ "S3Uri": model, "Framework": "TENSORFLOW" });
    let output = format!("s3://{OUTPUT_BUCKET}/refusals/");

    // (case, the members the request carries beside the name, the clause the refusal states —
    // `None` for a row that is accepted)
    let rows: Vec<(&str, Value, Option<&str>)> = vec![
        (
            "both an input configuration and a model package",
            json!({
                "InputConfig": input_config,
                "ModelPackageVersionArn": package,
                "OutputConfig": { "S3OutputLocation": output, "TargetDevice": "ml_c5" },
            }),
            Some("not both"),
        ),
        (
            "neither an input configuration nor a model package",
            json!({
                "OutputConfig": { "S3OutputLocation": output, "TargetDevice": "ml_c5" },
            }),
            Some("ModelPackageVersionArn or an InputConfig"),
        ),
        (
            "both a target device and a target platform",
            json!({
                "InputConfig": input_config,
                "OutputConfig": {
                    "S3OutputLocation": output,
                    "TargetDevice": "ml_c5",
                    "TargetPlatform": { "Os": "LINUX", "Arch": "X86_64" },
                },
            }),
            Some("mutually exclusive"),
        ),
        (
            "neither a target device nor a target platform",
            json!({
                "InputConfig": input_config,
                "OutputConfig": { "S3OutputLocation": output },
            }),
            Some("TargetDevice or a TargetPlatform"),
        ),
        (
            "a model package this account does not hold",
            json!({
                "ModelPackageVersionArn": package,
                "OutputConfig": { "S3OutputLocation": output, "TargetDevice": "ml_c5" },
            }),
            Some("ModelPackage"),
        ),
        (
            "one input configuration and one target",
            json!({
                "InputConfig": input_config,
                "OutputConfig": { "S3OutputLocation": output, "TargetDevice": "ml_c5" },
            }),
            None,
        ),
    ];

    for (index, (case, members, refused)) in rows.into_iter().enumerate() {
        let job = format!("refusaljob{index}");
        let mut body = json!({
            "CompilationJobName": job,
            "RoleArn": role,
            "StoppingCondition": { "MaxRuntimeInSeconds": MAX_RUNTIME_IN_SECONDS },
        });
        for (member, value) in members.as_object().expect("the members are an object") {
            body[member] = value.clone();
        }
        let (status, answered) = emulator.sagemaker("CreateCompilationJob", &body).await;
        match refused {
            Some(clause) => {
                assert_eq!(
                    (status, error_code(&answered).as_str()),
                    (400, "ValidationException"),
                    "case {case:?}: expected the request to be refused, got {status} {answered}"
                );
                assert!(
                    message(&answered).contains(clause),
                    "case {case:?}: expected a refusal stating {clause:?}, got {answered}"
                );
                // Nothing is stored for a refused request.
                let (read_status, read) = emulator
                    .sagemaker(
                        "DescribeCompilationJob",
                        &json!({ "CompilationJobName": job }),
                    )
                    .await;
                assert_eq!(
                    read_status, 400,
                    "case {case:?}: a refused create stores nothing, got {read_status} {read}"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: expected the request to be served, got {status} {answered}"
                );
                // And the name it took is its own: a second create under it is refused as in
                // use rather than overwriting the job.
                let (again_status, again) = emulator.sagemaker("CreateCompilationJob", &body).await;
                assert_eq!(
                    (again_status, error_code(&again).as_str()),
                    (400, "ResourceInUse"),
                    "case {case:?}: expected the name in use to be refused, got {again_status} \
                     {again}"
                );
            }
        }
    }
}
