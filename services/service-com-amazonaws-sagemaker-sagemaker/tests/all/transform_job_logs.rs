// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for the CloudWatch Logs GROUP and STREAM a batch transform job's
//! model container writes to.
//!
//! THE RULE UNDER TEST: a SageMaker job whose container SageMaker runs on the account's behalf
//! has that container's output published to CloudWatch Logs, in the group SageMaker publishes
//! that KIND of job's logs in, as one stream per container that ran — named
//! `[job-name]/algo-[container]-[epoch timestamp]` — holding the lines that container printed
//! and nothing else. For a batch transform job that group is `/aws/sagemaker/TransformJobs`.
//! So a client enumerates the streams of a job that has run (`DescribeLogStreams` answering
//! 200), reads one (`GetLogEvents`) and gets an empty page for a prefix no stream matches,
//! while `ResourceNotFoundException` is left for a group nobody published.
//!
//! SageMaker, Amazon S3 and CloudWatch Logs are mounted on ONE shared engine, the way
//! `core/router` mounts every service, and every call goes over the real wire through
//! `MultiServiceRouter::dispatch` (`awsJson1_1` with `X-Amz-Target` for SageMaker and
//! CloudWatch Logs, path-style requests for Amazon S3), so what is asserted is what an SDK
//! client sees. IAM is deliberately NOT mounted: what an execution role may do is another
//! suite's subject, and nothing is withheld from a role this emulator was never told about.
//!
//! The table spans what the rule generalises over: the FORM of the transform job's name (one
//! character, the timestamped name an SDK mints, a mixed-case name at the ceiling
//! `TransformJobName`'s own pattern states), how many input objects the job's dataset holds,
//! and how many lines the model's container prints while it serves them (none, one per object,
//! several per object).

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

/// The bucket every case stages its artifact and its dataset in.
const BUCKET: &str = "sagemaker-transform-job-logs";

/// The log group SageMaker publishes a batch transform job's container logs in, read from the
/// state's own constant so the suite and the service cannot disagree about it.
const LOG_GROUP: &str = service_com_amazonaws_sagemaker_sagemaker::state::TRANSFORM_JOB_LOG_GROUP;

/// The execution role every case's model assumes. No IAM is mounted, so nothing is withheld
/// from it (see this module's header).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/sagemaker-transform-job-logs";

/// A SigV4 credential scope naming `service`: it is what routes a request to that service.
/// The key id and signature are not credentials — this harness turns request authentication
/// off, so nothing is verified.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=not-verified"
    )
}

/// SageMaker, Amazon S3 and CloudWatch Logs on ONE shared engine.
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
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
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

    /// One raw path-style request to the emulator's own Amazon S3 front door.
    async fn s3(&self, method: &str, path: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://s3.{REGION}.amazonaws.com{path}"))
            .header("host", format!("s3.{REGION}.amazonaws.com"))
            .header("authorization", authorization("s3"))
            .body(bytes::Bytes::copy_from_slice(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        (response.status().as_u16(), response.body().to_vec())
    }

    /// `PUT /<bucket>` — `CreateBucket`.
    async fn given_bucket(&self, bucket: &str) {
        let (status, body) = self.s3("PUT", &format!("/{bucket}"), &[]).await;
        assert_eq!(
            status,
            200,
            "the bucket {bucket} must be created, got {status} {}",
            String::from_utf8_lossy(&body)
        );
    }

    /// `PUT /<bucket>/<key>` — `PutObject`, storing `body` as the object's own bytes.
    async fn given_object(&self, bucket: &str, key: &str, body: &[u8]) {
        let (status, answered) = self.s3("PUT", &format!("/{bucket}/{key}"), body).await;
        assert_eq!(
            status,
            200,
            "the object {key} must be stored, got {status} {}",
            String::from_utf8_lossy(&answered)
        );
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

/// The container image a model of this suite declares: an image of this account's own
/// registry, which is the form a framework inference container is referenced by.
fn image() -> String {
    format!("{ACCOUNT}.dkr.ecr.{REGION}.amazonaws.com/sagemaker-scikit-learn:1.2-1")
}

/// The artifact a framework inference container is deployed with: the handler script `source`,
/// in the `code` directory the container takes its entry point out of, written as the
/// `model.tar.gz` Amazon S3 holds.
fn scripted_artifact(source: &str) -> Vec<u8> {
    let entries = vec![("code/inference.py".to_string(), source.as_bytes().to_vec())];
    service_com_amazonaws_sagemaker_sagemaker::state::model_archive(&entries)
        .expect("the artifact archive is built")
}

/// A handler script that scores every record and prints `lines` lines before answering — the
/// output of the model's container, which is what its log stream holds.
fn handler_printing(lines: &[&str]) -> String {
    let printed: String = lines
        .iter()
        .map(|line| format!("    print({line:?})\n"))
        .collect();
    format!(
        r#"
def model_fn(model_dir):
    return 2.0


def input_fn(input_data, content_type):
    rows = []
    for line in input_data.decode("utf-8").splitlines():
        if line.strip():
            rows.append([float(value) for value in line.split(",")])
    return rows


def predict_fn(rows, model):
{printed}    return [sum(row) * model for row in rows]


def output_fn(predictions, accept):
    return "\n".join(str(prediction) for prediction in predictions) + "\n"
"#
    )
}

/// One row of the table: the form of the job's name, how many input objects its dataset holds,
/// and the lines its model's container prints for each of them.
struct Row {
    case: &'static str,
    job_name: &'static str,
    /// The model the job applies, named apart per row so each row's artifact is its own.
    model_name: &'static str,
    /// The keys of the dataset's objects, under this row's own input prefix.
    objects: Vec<String>,
    /// What the container prints while it serves ONE object.
    printed_per_object: Vec<&'static str>,
}

impl Row {
    /// The prefix this row's dataset lives under.
    fn input_prefix(&self) -> String {
        format!("{}/in/", self.job_name)
    }

    /// Every line this row's container prints, in the order it prints them: what it printed
    /// for one object, once per object of the dataset.
    fn printed(&self) -> Vec<String> {
        self.objects
            .iter()
            .flat_map(|_| self.printed_per_object.iter().map(ToString::to_string))
            .collect()
    }
}

/// The rows: one per form a `TransformJobName` takes, per size of dataset, and per amount the
/// model's container prints while it serves one object.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a one-character name, one object, one printed line",
            job_name: "t",
            model_name: "onecharmodel",
            objects: vec!["t/in/records.csv".to_string()],
            printed_per_object: vec!["scoring one object"],
        },
        Row {
            case: "the timestamped name an SDK mints, two objects, two printed lines each",
            job_name: "sagemaker-xgboost-2026-11-09-12-37-45-123",
            model_name: "timestampedmodel",
            objects: vec![
                "sagemaker-xgboost-2026-11-09-12-37-45-123/in/one.csv".to_string(),
                "sagemaker-xgboost-2026-11-09-12-37-45-123/in/two.csv".to_string(),
            ],
            printed_per_object: vec!["loading the model", "scored the batch"],
        },
        Row {
            // 63 characters, the ceiling `TransformJobName`'s own pattern states
            // (`^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`), in both letter cases and with the one
            // punctuation character that pattern admits.
            case: "a mixed-case name at the 63-character ceiling, printing nothing",
            job_name: "Aa0123456789-0123456789-0123456789-0123456789-0123456789-012345",
            model_name: "ceilingmodel",
            objects: vec![
                "Aa0123456789-0123456789-0123456789-0123456789-0123456789-012345/in/records.csv"
                    .to_string(),
            ],
            printed_per_object: Vec::new(),
        },
    ]
}

/// Stage `row`'s model and dataset and submit its transform job, which runs before
/// `CreateTransformJob` answers.
async fn given_transform_job(emulator: &Emulator, row: &Row) {
    emulator
        .given_object(
            BUCKET,
            &format!("{}/model/model.tar.gz", row.job_name),
            &scripted_artifact(&handler_printing(&row.printed_per_object)),
        )
        .await;
    for key in &row.objects {
        emulator.given_object(BUCKET, key, b"1,2\n3,4\n").await;
    }
    emulator
        .sagemaker_ok(
            row.case,
            "CreateModel",
            &json!({
                "ModelName": row.model_name,
                "ExecutionRoleArn": ROLE_ARN,
                "PrimaryContainer": {
                    "Image": image(),
                    "ModelDataUrl": format!(
                        "s3://{BUCKET}/{}/model/model.tar.gz",
                        row.job_name
                    ),
                    "Environment": { "SAGEMAKER_PROGRAM": "inference.py" },
                },
            }),
        )
        .await;
    emulator
        .sagemaker_ok(
            row.case,
            "CreateTransformJob",
            &json!({
                "TransformJobName": row.job_name,
                "ModelName": row.model_name,
                "TransformInput": {
                    "DataSource": {
                        "S3DataSource": {
                            "S3DataType": "S3Prefix",
                            "S3Uri": format!("s3://{BUCKET}/{}", row.input_prefix()),
                        },
                    },
                    "ContentType": "text/csv",
                    "SplitType": "Line",
                },
                "TransformOutput": {
                    "S3OutputPath": format!("s3://{BUCKET}/{}/out/", row.job_name),
                },
                "TransformResources": { "InstanceType": "ml.m5.large", "InstanceCount": 1 },
            }),
        )
        .await;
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

/// Every batch transform job whose container RAN publishes the stream that container wrote to,
/// in the ONE group SageMaker publishes transform-job logs in, holding exactly the lines it
/// printed.
#[tokio::test]
async fn a_transform_job_publishes_what_its_container_printed() {
    for row in rows() {
        let emulator = Emulator::new();
        emulator.given_bucket(BUCKET).await;
        given_transform_job(&emulator, &row).await;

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
        let expected = row.printed();
        let messages = emulator.stream_messages(row.case, &stream).await;
        assert_eq!(
            messages, expected,
            "case {:?}: expected the stream to hold the lines the container printed \
             {expected:?}, got {messages:?}",
            row.case
        );
    }
}

/// ONE group holds every transform job's stream, and a prefix no stream matches is an empty
/// page rather than a refusal — the empty-list answer a client reads for a group it holds.
#[tokio::test]
async fn one_group_holds_every_transform_job_and_an_unmatched_prefix_is_an_empty_page() {
    let emulator = Emulator::new();
    emulator.given_bucket(BUCKET).await;

    // Nothing has run yet, so CloudWatch Logs holds no such group at all — which is the one
    // case `ResourceNotFoundException` is for.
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

    let mut expected: Vec<String> = Vec::new();
    for row in rows() {
        given_transform_job(&emulator, &row).await;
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
        "t/algo-2-".to_string(),
        "t/algo-1-00".to_string(),
    ] {
        let names = emulator.stream_names(&prefix, Some(&prefix)).await;
        assert!(
            names.is_empty(),
            "case {prefix:?}: expected an empty page for a prefix no stream matches, got \
             {names:?}"
        );
    }
}
