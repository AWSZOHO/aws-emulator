// SPDX-License-Identifier: CC0-1.0

//! The LISTING of the bulk thing provisioning tasks an account holds, and the role a start
//! reads its input file under, end to end over HTTP.
//!
//! Every case drives the real wire path — `MultiServiceRouter::dispatch` over requests signed
//! for the `iot`, `s3` and `iam` signing names against ONE shared engine — so what is asserted
//! is what an AWS SDK client would see, not an internal function's return value.
//!
//! Two rules are under test:
//!
//! * `ListThingRegistrationTasks` "lists bulk thing provisioning tasks": it reports the task
//!   ids the account holds, in the store's own order, one page at a time, narrowed to the
//!   tasks in one `status` when the request names one — and a `nextToken` it never issued is
//!   refused with the modelled `InvalidRequestException` (HTTP 400,
//!   `smithy_query(query="operation",operation="ListThingRegistrationTasks")`) rather than
//!   resuming another listing from the middle. The listing is a READ: what it reports is
//!   derived from the records the starts wrote and the clock, and nothing about a task moves
//!   because it was listed.
//! * `StartThingRegistrationTask` reads the ROLE it runs under before the request's own
//!   members: a `roleArn` that is not a well-formed IAM role ARN — a request carrying none
//!   included — is refused `InvalidRequestException` with the fixed sentence that names the
//!   member, and no task is recorded. A well-formed role ARN passes that reading whatever
//!   account it names, which is what the started tasks below show.
//!
//! The rows differ along what each rule generalises over rather than reproducing one request:
//! the listing is read unfiltered, one page at a time and under each status a task of this
//! suite reaches, with three shapes of foreign token; and the role is sent absent, as a value
//! that is no ARN, as another vendor's ARN, as an IAM ARN of another resource type and as a
//! role with no name.

use std::sync::Arc;
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_iot_awsiotservice::state::SERVICE_PRINCIPAL;
use service_com_amazonaws_iot_awsiotservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::topic_rule_kinesis_action::{form_encode, xml_text};

/// The Region every request in this suite is signed for. Nothing here is regional — the one
/// Region-shaped requirement is the bucket the input files live in, which AWS S3 creates
/// without a location constraint only in `us-east-1`.
const REGION: &str = "us-east-1";

/// `InvalidRequestException` as AWS IoT names it in `x-amzn-errortype`: the shape name, a `:`,
/// and the service's API doc namespace.
const QUALIFIED_INVALID_REQUEST: &str =
    "InvalidRequestException:http://iot.amazonaws.com/doc/2015-10-02/";

/// The sentence a start whose `roleArn` names no IAM role is refused with: written out here
/// rather than taken from the code under test.
const INVALID_ROLE_ARN: &str = "RoleArn is not a valid ARN.";

/// The bucket the input files of this suite are staged in.
const BUCKET: &str = "iot-task-listing";

/// How long a status the CLOCK owes is polled for before a case fails: far longer than the
/// span this emulator owes it in, so a loaded machine does not fail a case.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often that status is looked at again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// One response, reduced to what a client branches on.
#[derive(Debug)]
struct Reply {
    status: u16,
    error_code: Option<String>,
    body: Value,
}

impl Reply {
    /// The `message` the body carries, or `""` when it carries none.
    fn message(&self) -> String {
        self.body
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }

    /// A string member of the body, or `None` when it is absent or not a string.
    fn text(&self, name: &str) -> Option<String> {
        self.body
            .get(name)
            .and_then(Value::as_str)
            .map(str::to_string)
    }

    /// The `taskIds` a listing reported, or an empty list when it reported none.
    fn task_ids(&self) -> Vec<String> {
        self.body
            .get("taskIds")
            .and_then(Value::as_array)
            .map(|ids| {
                ids.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The emulator: the IoT control plane, Amazon S3 and IAM on ONE shared engine — a start reads
/// its input file from that S3 and its role from that IAM.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        Self { router }
    }

    /// One request through the real router, claimed by the service its credential scope names.
    async fn send(
        &self,
        method: &str,
        path: &str,
        signing_name: &str,
        content_type: &str,
        body: Vec<u8>,
    ) -> Reply {
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://{signing_name}.{REGION}.amazonaws.com{path}"))
            .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDTESTIOT/20260101/{REGION}/{signing_name}/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .header("content-type", content_type)
            .body(bytes::Bytes::from(body))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let error_code = response
            .headers()
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string);
        let raw = response.into_body();
        let body = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw).unwrap_or(Value::Null)
        };
        Reply {
            status,
            error_code,
            body,
        }
    }

    /// One IoT control-plane call: restJson1, the body carrying the operation's members.
    async fn iot(&self, method: &str, path: &str, body: Option<&Value>) -> Reply {
        let payload = body.map_or_else(Vec::new, |value| {
            serde_json::to_vec(value).expect("a request body serializes")
        });
        self.send(method, path, "iot", "application/json", payload)
            .await
    }

    /// `PUT /<bucket>` and `PUT /<bucket>/<key>`: the input file every start below reads.
    async fn given_input_file(&self, key: &str, contents: &str) {
        let bucket = self
            .send("PUT", &format!("/{BUCKET}"), "s3", "application/octet-stream", Vec::new())
            .await;
        assert!(
            bucket.status == 200 || bucket.status == 409,
            "setup: the bucket must exist, got {bucket:?}"
        );
        let object = self
            .send(
                "PUT",
                &format!("/{BUCKET}/{key}"),
                "s3",
                "application/octet-stream",
                contents.as_bytes().to_vec(),
            )
            .await;
        assert_eq!(
            object.status, 200,
            "setup: the input file must be staged, got {object:?}"
        );
    }

    /// A role trusting the IoT service principal, answered with the ARN IAM persisted.
    async fn given_role(&self, name: &str) -> String {
        let trust = json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "Service": SERVICE_PRINCIPAL },
                "Action": "sts:AssumeRole",
            }],
        })
        .to_string();
        let body = format!(
            "Action=CreateRole&Version=2010-05-08&RoleName={}&AssumeRolePolicyDocument={}",
            form_encode(name),
            form_encode(&trust)
        );
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://iam.{REGION}.amazonaws.com/"))
            .header("host", format!("iam.{REGION}.amazonaws.com"))
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 \
                     Credential=AKIDTESTIOT/20260101/{REGION}/iam/aws4_request, \
                     SignedHeaders=host, Signature=0000"
                ),
            )
            .header("content-type", "application/x-www-form-urlencoded")
            .body(bytes::Bytes::from(body.into_bytes()))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(&response.into_body()).to_string();
        assert_eq!(status, 200, "setup: CreateRole answered {status}: {text}");
        xml_text(&text, "Arn").unwrap_or_else(|| panic!("setup: CreateRole reported no Arn: {text}"))
    }

    /// `POST /thing-registration-tasks` — `StartThingRegistrationTask`.
    async fn start_task(&self, body: &Value) -> Reply {
        self.iot("POST", "/thing-registration-tasks", Some(body))
            .await
    }

    /// `GET /thing-registration-tasks/{taskId}` — `DescribeThingRegistrationTask`.
    async fn describe_task(&self, task_id: &str) -> Reply {
        self.iot("GET", &format!("/thing-registration-tasks/{task_id}"), None)
            .await
    }

    /// `GET /thing-registration-tasks` — `ListThingRegistrationTasks`, with `query` appended.
    async fn list_tasks(&self, query: &str) -> Reply {
        let path = if query.is_empty() {
            "/thing-registration-tasks".to_string()
        } else {
            format!("/thing-registration-tasks?{query}")
        };
        self.iot("GET", &path, None).await
    }

    /// The task's `status`, read through the reader of one task.
    async fn status_of(&self, task_id: &str) -> String {
        self.describe_task(task_id)
            .await
            .text("status")
            .unwrap_or_default()
    }

    /// Look at `task_id` until it reports `status`, or fail once [`DEADLINE`] has passed: the
    /// move out of the status a start answers in is one the CLOCK owes, so the case waits for
    /// the condition rather than for a span.
    async fn await_status(&self, task_id: &str, status: &str) {
        let deadline = ::tokio::time::Instant::now() + DEADLINE;
        loop {
            let reported = self.status_of(task_id).await;
            if reported == status {
                return;
            }
            assert!(
                ::tokio::time::Instant::now() < deadline,
                "task {task_id} never reported {status:?}; it reports {reported:?}"
            );
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// A provisioning template whose one resource provisions the thing a line names.
fn template_body() -> String {
    json!({
        "Parameters": { "SerialNumber": { "Type": "String" } },
        "Resources": {
            "thing": {
                "Type": "AWS::IoT::Thing",
                "Properties": { "ThingName": { "Ref": "SerialNumber" } },
            },
        },
    })
    .to_string()
}

/// One line of an input file: the parameters one thing is provisioned from.
fn input_file(serials: &[&str]) -> String {
    serials
        .iter()
        .map(|serial| json!({ "SerialNumber": serial }).to_string())
        .collect::<Vec<String>>()
        .join("\n")
}

/// An emulator holding two started tasks, with the ids they were started under.
async fn emulator_with_two_tasks() -> (Emulator, Vec<String>) {
    let emulator = Emulator::new();
    let role = emulator.given_role("iot-task-listing").await;
    let mut task_ids = Vec::new();
    for (key, serials) in [
        ("things/first.json", ["listing-a-1", "listing-a-2"]),
        ("things/second.json", ["listing-b-1", "listing-b-2"]),
    ] {
        emulator.given_input_file(key, &input_file(&serials)).await;
        let started = emulator
            .start_task(&json!({
                "inputFileBucket": BUCKET,
                "inputFileKey": key,
                "roleArn": role,
                "templateBody": template_body(),
            }))
            .await;
        assert_eq!(
            started.status, 200,
            "setup: the start of {key} must be served, got {started:?}"
        );
        task_ids.push(
            started
                .text("taskId")
                .unwrap_or_else(|| panic!("setup: the start of {key} reported no taskId")),
        );
    }
    task_ids.sort();
    (emulator, task_ids)
}

/// RULE: the listing reports the task ids the account holds, pages them, and narrows to the
/// tasks in the status a request names.
#[tokio::test]
async fn the_listing_reports_the_tasks_the_account_holds() {
    let (emulator, task_ids) = emulator_with_two_tasks().await;

    // Unfiltered: both tasks, whatever status the clock has them in.
    let all = emulator.list_tasks("").await;
    assert_eq!(all.status, 200, "the listing must be served, got {all:?}");
    let mut reported = all.task_ids();
    reported.sort();
    assert_eq!(
        reported, task_ids,
        "expected the listing to report both tasks, got {:?}",
        all.body
    );
    assert_eq!(
        all.text("nextToken"),
        None,
        "a listing that reported every task carries no continuation token, got {:?}",
        all.body
    );

    // One row at a time: the page carries one id and a token, and the token resumes the
    // listing at the other.
    let first = emulator.list_tasks("maxResults=1").await;
    assert_eq!(
        first.task_ids().len(),
        1,
        "expected one row on the first page, got {:?}",
        first.body
    );
    let token = first
        .text("nextToken")
        .expect("the first page of two must carry a token");
    let second = emulator
        .list_tasks(&format!("maxResults=1&nextToken={token}"))
        .await;
    assert_eq!(
        second.status, 200,
        "the token this listing issued must resume it, got {second:?}"
    );
    let mut paged = first.task_ids();
    paged.extend(second.task_ids());
    paged.sort();
    assert_eq!(
        paged, task_ids,
        "expected the two pages to carry the two tasks, got {paged:?}"
    );

    // Each task's run completes at an instant the clock already owes, so the status filter is
    // read once both tasks have got there — the condition, not a span.
    for task_id in &task_ids {
        emulator.await_status(task_id, "Completed").await;
    }
    // (case, the status asked for, the ids it must report) — the five values of the modelled
    // `Status` enum (`smithy_query(query="shape",shape="Status")`), of which only the status
    // these two tasks reached reports anything.
    let rows = [
        ("Completed", task_ids.clone()),
        ("InProgress", Vec::new()),
        ("Cancelling", Vec::new()),
        ("Cancelled", Vec::new()),
        ("Failed", Vec::new()),
    ];
    for (status, expected) in rows {
        let filtered = emulator.list_tasks(&format!("status={status}")).await;
        assert_eq!(
            filtered.status, 200,
            "case {status}: the listing must be served, got {filtered:?}"
        );
        let mut reported = filtered.task_ids();
        reported.sort();
        assert_eq!(
            reported, expected,
            "case {status}: expected {expected:?}, got {:?}",
            filtered.body
        );
    }
}

/// RULE: a `nextToken` this listing never issued is refused `InvalidRequestException` (400),
/// whichever way it fails to be one of its own.
#[tokio::test]
async fn a_token_this_listing_did_not_issue_is_refused() {
    let (emulator, task_ids) = emulator_with_two_tasks().await;

    // The rows span the ways a token fails to be one of this listing's: not an encoded
    // position at all, an encoded value carrying no position, and a position issued under
    // another listing's scope.
    let cases = [
        ("a value that is no encoded position", "zzzz".to_string()),
        (
            "an encoded value carrying no position",
            ::hex::encode("thing-registration-tasks"),
        ),
        (
            "a position another listing issued",
            ::hex::encode("things\u{1f}listing-a-1"),
        ),
    ];
    for (case, token) in cases {
        let refused = emulator.list_tasks(&format!("nextToken={token}")).await;
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (400, Some(QUALIFIED_INVALID_REQUEST)),
            "case {case:?}: expected 400 {QUALIFIED_INVALID_REQUEST}, got {refused:?}"
        );
    }

    // The refused reads changed nothing: the account still holds the two tasks.
    let mut reported = emulator.list_tasks("").await.task_ids();
    reported.sort();
    assert_eq!(
        reported, task_ids,
        "a refused listing must leave the account's tasks as they were, got {reported:?}"
    );
}

/// RULE: a start whose `roleArn` is not a well-formed IAM role ARN is refused with the fixed
/// sentence naming that member, and records no task.
#[tokio::test]
async fn a_start_whose_role_is_no_iam_role_arn_is_refused() {
    let emulator = Emulator::new();
    emulator
        .given_input_file("things/refused.json", &input_file(&["refused-1"]))
        .await;

    // (case, the value the start carries for `roleArn`, or `None` for a start that omits it)
    let rows: [(&str, Option<&str>); 5] = [
        ("no roleArn at all", None),
        ("a value that is no ARN", Some("iot-task-listing")),
        (
            "another vendor's ARN",
            Some("arn:aws:iot:us-east-1:000000000000:role/iot-task-listing"),
        ),
        (
            "another IAM resource type",
            Some("arn:aws:iam::000000000000:user/iot-task-listing"),
        ),
        ("a role with no name", Some("arn:aws:iam::000000000000:role/")),
    ];
    for (case, role_arn) in rows {
        let mut body = serde_json::Map::new();
        body.insert("inputFileBucket".to_string(), json!(BUCKET));
        body.insert("inputFileKey".to_string(), json!("things/refused.json"));
        body.insert("templateBody".to_string(), json!(template_body()));
        if let Some(role_arn) = role_arn {
            body.insert("roleArn".to_string(), json!(role_arn));
        }
        let refused = emulator.start_task(&Value::Object(body)).await;
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (400, Some(QUALIFIED_INVALID_REQUEST)),
            "case {case:?}: expected 400 {QUALIFIED_INVALID_REQUEST}, got {refused:?}"
        );
        assert_eq!(
            refused.message(),
            INVALID_ROLE_ARN,
            "case {case:?}: expected {INVALID_ROLE_ARN:?}, got {:?}",
            refused.message()
        );
        assert_eq!(
            refused.text("taskId"),
            None,
            "case {case:?}: a refused start reports no task, got {:?}",
            refused.body
        );
        assert!(
            emulator.list_tasks("").await.task_ids().is_empty(),
            "case {case:?}: a refused start must record no task"
        );
    }

    // The other side: a WELL-FORMED role ARN passes that reading — the account it names is the
    // handler's question, not this one's — so the start is served and the task is recorded.
    let role = emulator.given_role("iot-task-listing-served").await;
    let served = emulator
        .start_task(&json!({
            "inputFileBucket": BUCKET,
            "inputFileKey": "things/refused.json",
            "roleArn": role,
            "templateBody": template_body(),
        }))
        .await;
    assert_eq!(
        served.status, 200,
        "a start naming a well-formed role ARN must be served, got {served:?}"
    );
    assert_eq!(
        emulator.list_tasks("").await.task_ids().len(),
        1,
        "the served start must record exactly one task"
    );
}
