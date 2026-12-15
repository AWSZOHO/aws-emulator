// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the CloudWatch Logs GROUP and STREAM a processing job's
//! container writes to.
//!
//! THE RULE UNDER TEST: a SageMaker job whose container SageMaker runs on the account's
//! behalf has that container's output published to CloudWatch Logs, in the group SageMaker
//! publishes that KIND of job's logs in, as one stream per container that ran — named
//! `[job-name]/algo-[container]-[epoch timestamp]` — holding the lines the container printed.
//! For a processing job that group is `/aws/sagemaker/ProcessingJobs`. So a client enumerates
//! the streams of a job that has run (`DescribeLogStreams` answering 200), reads one
//! (`GetLogEvents`) and gets an empty page for a prefix no stream matches, while
//! `ResourceNotFoundException` is left for a group nobody published — which is what a job
//! whose container never started leaves behind.
//!
//! SageMaker and CloudWatch Logs are mounted on ONE shared engine, the way `core/router`
//! mounts every service, and every call goes over the real wire through
//! `MultiServiceRouter::dispatch` (`awsJson1_1` with `X-Amz-Target`), so what is asserted is
//! what an SDK client sees. IAM is deliberately NOT mounted: what an execution role may do is
//! another suite's subject, and nothing is withheld from a role this emulator was never told
//! about.
//!
//! The table spans what the rule generalises over: the FORM of the processing job's name, the
//! ENGINE its declared program runs in (the shell the entrypoint names, the Python interpreter
//! a SageMaker image provides), how many lines that program prints and on which standard
//! stream, and whether it exits zero at all.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The `__type` reading an awsJson error body carries, already shared across this crate's
// suites — one reading of it rather than a second copy here.
use crate::model_package_registry::error_code;

/// The region every call is signed for.
const REGION: &str = "us-east-1";

/// The account every ARN of this suite belongs to.
const ACCOUNT: &str = "000000000000";

/// The log group SageMaker publishes a processing job's container logs in, read from the
/// state's own constant so the suite and the service cannot disagree about it.
const LOG_GROUP: &str = service_com_amazonaws_sagemaker_sagemaker::state::PROCESSING_JOB_LOG_GROUP;

/// The execution role every case's job runs as. No IAM is mounted, so nothing is withheld
/// from it (see this module's header).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/sagemaker-processing-job-logs";

/// A SigV4 credential scope naming `service`: it is what routes a request to that service.
/// The key id and signature are not credentials — this harness turns request authentication
/// off, so nothing is verified.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// SageMaker and CloudWatch Logs on ONE shared engine.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_sagemaker_sagemaker::EmulatedService::new(Arc::clone(&engine)),
        );
        router.register_service(
            service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// One `awsJson1_1` call to the service `target_prefix` names.
    async fn call(
        &self,
        target_prefix: &str,
        service: &str,
        target: &str,
        body: &Value,
    ) -> (u16, Value) {
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("content-type", "application/x-amz-json-1.1")
            .header("x-amz-target", format!("{target_prefix}.{target}"))
            .header("authorization", authorization(service))
            .body(bytes::Bytes::from(body.to_string()))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let parsed = if response.body().is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(response.body()).unwrap_or(Value::Null)
        };
        (status, parsed)
    }

    /// One SageMaker call, as a client makes it.
    async fn sagemaker(&self, target: &str, body: &Value) -> (u16, Value) {
        self.call("SageMaker", "sagemaker", target, body).await
    }

    /// One SageMaker call that must be served.
    async fn sagemaker_ok(&self, case: &str, target: &str, body: &Value) -> Value {
        let (status, answered) = self.sagemaker(target, body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected {target} to answer HTTP 200, got {status} with {answered}"
        );
        answered
    }

    /// One CloudWatch Logs call, as a client makes it.
    async fn logs(&self, target: &str, body: &Value) -> (u16, Value) {
        self.call("Logs_20140328", "logs", target, body).await
    }

    /// `DescribeLogStreams` over [`LOG_GROUP`], optionally narrowed by `prefix`.
    async fn describe_log_streams(&self, prefix: Option<&str>) -> (u16, Value) {
        let mut body = json!({ "logGroupName": LOG_GROUP });
        if let Some(prefix) = prefix {
            body["logStreamNamePrefix"] = json!(prefix);
        }
        self.logs("DescribeLogStreams", &body).await
    }

    /// The names of the streams `DescribeLogStreams` reports for `prefix`, asserting the read
    /// itself is served.
    async fn stream_names(&self, case: &str, prefix: Option<&str>) -> Vec<String> {
        let (status, answered) = self.describe_log_streams(prefix).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeLogStreams for prefix {prefix:?} to answer HTTP \
             200, got {status} with {answered}"
        );
        answered
            .get("logStreams")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!("case {case:?}: DescribeLogStreams reports logStreams, got {answered}")
            })
            .iter()
            .map(|stream| {
                stream
                    .get("logStreamName")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a log stream carries logStreamName, got {stream}")
                    })
                    .to_string()
            })
            .collect()
    }

    /// The messages the stream `stream` of [`LOG_GROUP`] holds, in the order `GetLogEvents`
    /// reports them.
    async fn stream_messages(&self, case: &str, stream: &str) -> Vec<String> {
        let (status, answered) = self
            .logs(
                "GetLogEvents",
                &json!({ "logGroupName": LOG_GROUP, "logStreamName": stream }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected GetLogEvents on {stream} to answer HTTP 200, got {status} \
             with {answered}"
        );
        answered
            .get("events")
            .and_then(Value::as_array)
            .unwrap_or_else(|| {
                panic!("case {case:?}: GetLogEvents reports events, got {answered}")
            })
            .iter()
            .map(|event| {
                event
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_else(|| {
                        panic!("case {case:?}: a log event carries message, got {event}")
                    })
                    .to_string()
            })
            .collect()
    }
}

/// A `CreateProcessingJob` body whose `AppSpecification` declares `entrypoint`, with no input
/// and no output of its own: what the job's container PRINTS is this suite's subject, and the
/// data movement around it is `processing_job_output_upload.rs`'s.
fn processing_request(name: &str, entrypoint: &[&str]) -> Value {
    json!({
        "ProcessingJobName": name,
        "AppSpecification": {
            "ImageUri": format!("{ACCOUNT}.dkr.ecr.{REGION}.amazonaws.com/my-processor:1"),
            "ContainerEntrypoint": entrypoint,
        },
        "ProcessingResources": {
            "ClusterConfig": {
                "InstanceType": "ml.m5.large",
                "InstanceCount": 1,
                "VolumeSizeInGB": 10,
            },
        },
        "RoleArn": ROLE_ARN,
    })
}

/// The one stream `names` holds for the first container of `job`, asserting its shape: the
/// job's own name, the container, and the epoch second the container started at.
fn container_stream(case: &str, names: &[String], job: &str) -> String {
    let prefix = format!("{job}/algo-1-");
    let found: Vec<&String> = names
        .iter()
        .filter(|name| name.starts_with(&prefix))
        .collect();
    assert_eq!(
        found.len(),
        1,
        "case {case:?}: expected exactly one stream named {prefix:?}<epoch second>, got {names:?}"
    );
    let name = found[0].clone();
    let stamp = name
        .strip_prefix(&prefix)
        .unwrap_or_else(|| panic!("case {case:?}: {name:?} starts with {prefix:?}"));
    assert!(
        !stamp.is_empty() && stamp.chars().all(|digit| digit.is_ascii_digit()),
        "case {case:?}: expected {name:?} to end in the epoch second the container started at, \
         got {stamp:?}"
    );
    name
}

/// One row of the table: a job name's FORM, the program its container declares, and the lines
/// that program prints.
struct Row {
    case: &'static str,
    job_name: &'static str,
    /// `ContainerEntrypoint`, as the request declares it.
    entrypoint: Vec<String>,
    /// The messages the container's stream has to hold, in order.
    printed: Vec<String>,
}

/// The rows: one per engine the declared program runs in, per stream it prints on, and per
/// form a `ProcessingJobName` takes.
fn rows() -> Vec<Row> {
    let shell = |program: &str| {
        vec![
            "/bin/sh".to_string(),
            "-c".to_string(),
            program.to_string(),
        ]
    };
    let python = |source: &str| {
        vec![
            "python3".to_string(),
            "-c".to_string(),
            source.to_string(),
        ]
    };
    vec![
        Row {
            case: "a shell program printing two lines on standard output",
            job_name: "p",
            entrypoint: shell("echo first; echo second"),
            printed: vec!["first".to_string(), "second".to_string()],
        },
        Row {
            case: "the timestamped name an SDK mints, printing one line",
            job_name: "sagemaker-processing-2026-11-09-12-37-45-123",
            entrypoint: shell("echo 'the script ran'"),
            printed: vec!["the script ran".to_string()],
        },
        Row {
            // 63 characters, which is the ceiling `ProcessingJobName`'s own pattern states
            // (`[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}`), in both letter cases and with the one
            // punctuation character that pattern admits.
            case: "a mixed-case name at the 63-character ceiling",
            job_name: "Aa0123456789-0123456789-0123456789-0123456789-0123456789-012345",
            entrypoint: python("print('from the interpreter')"),
            printed: vec!["from the interpreter".to_string()],
        },
        Row {
            case: "a program printing on BOTH standard streams and exiting non-zero",
            job_name: "diagnostic-job",
            entrypoint: shell("echo working; echo 'it did not work' >&2; exit 3"),
            printed: vec!["working".to_string(), "it did not work".to_string()],
        },
        Row {
            case: "a program that printed nothing at all",
            job_name: "silent-job",
            entrypoint: shell("true"),
            printed: Vec::new(),
        },
    ]
}

/// Every job whose container RAN publishes the stream that container wrote to, in the ONE
/// group SageMaker publishes processing-job logs in, holding exactly the lines it printed.
#[tokio::test]
async fn a_processing_job_publishes_what_its_container_printed() {
    for row in rows() {
        let emulator = Emulator::new();
        let declared: Vec<&str> = row.entrypoint.iter().map(String::as_str).collect();
        emulator
            .sagemaker_ok(
                row.case,
                "CreateProcessingJob",
                &processing_request(row.job_name, &declared),
            )
            .await;

        // The group itself is CloudWatch Logs', so that service reports it.
        let (status, groups) = emulator
            .logs(
                "DescribeLogGroups",
                &json!({ "logGroupNamePrefix": LOG_GROUP }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: DescribeLogGroups, got {status} with {groups}",
            row.case
        );
        let held: Vec<String> = groups
            .get("logGroups")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|group| group.get("logGroupName").and_then(Value::as_str))
            .map(ToString::to_string)
            .collect();
        assert!(
            held.iter().any(|name| name == LOG_GROUP),
            "case {:?}: expected CloudWatch Logs to hold {LOG_GROUP}, got {held:?}",
            row.case
        );

        let names = emulator
            .stream_names(row.case, Some(&format!("{}/", row.job_name)))
            .await;
        let stream = container_stream(row.case, &names, row.job_name);

        // What the stream HOLDS is what the container printed, and nothing else.
        let messages = emulator.stream_messages(row.case, &stream).await;
        assert_eq!(
            messages, row.printed,
            "case {:?}: expected the stream to hold the lines the container printed {:?}, got \
             {messages:?}",
            row.case, row.printed
        );
    }
}

/// ONE group holds every job's stream, and a prefix no stream matches is an empty page rather
/// than a refusal — the empty-list answer a client reads for a group it holds.
#[tokio::test]
async fn one_group_holds_every_job_and_an_unmatched_prefix_is_an_empty_page() {
    let emulator = Emulator::new();
    let mut expected: Vec<String> = Vec::new();
    for row in rows() {
        let declared: Vec<&str> = row.entrypoint.iter().map(String::as_str).collect();
        emulator
            .sagemaker_ok(
                row.case,
                "CreateProcessingJob",
                &processing_request(row.job_name, &declared),
            )
            .await;
        let names = emulator
            .stream_names(row.case, Some(&format!("{}/", row.job_name)))
            .await;
        expected.push(container_stream(row.case, &names, row.job_name));
    }

    let every = emulator.stream_names("every job", None).await;
    for stream in &expected {
        assert!(
            every.contains(stream),
            "every job: expected {LOG_GROUP} to hold {stream:?}, got {every:?}"
        );
    }

    for prefix in [
        "no-such-job/".to_string(),
        // The containers of a cluster this emulator ran none of, and a stamp no stream
        // carries: each is a prefix inside a group that EXISTS, so each is an empty page.
        "p/algo-2-".to_string(),
        "p/algo-1-00".to_string(),
    ] {
        let names = emulator.stream_names(&prefix, Some(&prefix)).await;
        assert!(
            names.is_empty(),
            "case {prefix:?}: expected an empty page for a prefix no stream matches, got \
             {names:?}"
        );
    }
}

/// A job whose container never started publishes no stream, and a group nobody published is
/// the only `ResourceNotFoundException`: the refusal is for a name CloudWatch Logs holds
/// nothing under, never for a group a job that ran should have brought into existence.
#[tokio::test]
async fn a_job_whose_container_never_started_publishes_no_stream() {
    let emulator = Emulator::new();

    // Nothing has run yet, so CloudWatch Logs holds no such group at all — which is the one
    // case the refusal is for.
    let (status, refused) = emulator.describe_log_streams(None).await;
    assert_eq!(
        status, 400,
        "a group nobody published: expected HTTP 400, got {status} with {refused}"
    );
    assert_eq!(
        error_code(&refused),
        "ResourceNotFoundException",
        "a group nobody published: expected ResourceNotFoundException, got {refused}"
    );

    // A declared program this emulator performs NOTHING for starts no container, so the job
    // fails with the reason naming what was not performed and publishes no stream for it.
    let unperformed = "unperformed-job";
    emulator
        .sagemaker_ok(
            "a program nothing performed",
            "CreateProcessingJob",
            &processing_request(unperformed, &["/opt/ml/code/run-me.bin"]),
        )
        .await;
    let (status, still_refused) = emulator.describe_log_streams(None).await;
    assert_eq!(
        status, 400,
        "a job whose container never started: expected the group to stay absent, got {status} \
         with {still_refused}"
    );

    // A job that DID run publishes its own stream, and the one that never started still has
    // none.
    emulator
        .sagemaker_ok(
            "a program that ran",
            "CreateProcessingJob",
            &processing_request("ran-job", &["/bin/sh", "-c", "echo ran"]),
        )
        .await;
    let names = emulator.stream_names("after one job ran", None).await;
    container_stream("after one job ran", &names, "ran-job");
    assert!(
        !names.iter().any(|name| name.starts_with(unperformed)),
        "expected no stream for a job whose container never started, got {names:?}"
    );
}
