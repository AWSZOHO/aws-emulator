// SPDX-License-Identifier: CC0-1.0

//! What a run BATCH and a RUN report about themselves as the lifecycle moves them.
//!
//! Every case drives the real wire path — the production `MultiServiceRouter`, restJson1
//! serialization, the modelled-constraint walk and the handlers — so what is asserted is what
//! a signed AWS SDK request observes. CloudWatch Logs is mounted BESIDE this service on the
//! same engine wherever a run's `logLocation` is asserted, so the streams a run names are
//! enumerated through the service that owns them and not through this one.
//!
//! The RULES under test:
//!
//! 1. A newly submitted batch is taken in `PENDING` — the first `BatchStatus` the cancel
//!    documents ("Cancel is only allowed on batches in PENDING, SUBMITTING, or INPROGRESS
//!    state") — so a cancel of a batch nothing has stopped yet is ACCEPTED: HTTP 202 with an
//!    empty body, after which the batch settles `CANCELLED`.
//! 2. `GetBatch` reports EVERY count of its two summary structures. A kind of submission the
//!    batch has not made, and a run status none of its runs is in, is reported as 0 rather
//!    than left out, and each count is read off what the batch's submissions ARE: one
//!    submission per run setting the batch acted on, counted under the status that submission
//!    holds — the very `SubmissionStatus` `ListRunsInBatch` reports for it, so a run counted as
//!    a successful start is counted under its cancel or its delete once one is submitted for
//!    it — a run setting nothing was ever submitted for is counted nowhere, and the run counts
//!    add up to the runs the batch really started.
//! 3. `GetBatch`'s `defaultRunSetting` reports that shared configuration as RESOLVED: a
//!    member the request left to the service carries the value the service applied
//!    (`networkingMode` `RESTRICTED`, `requesterPaysEnabled` `false`), one the request named
//!    is echoed, and `workflowOwnerId` names the account that owns the workflow.
//! 4. A run reports the networking mode it will use — the one the request named, else
//!    `RESTRICTED` — from the start's own answer onwards, and `GetRun` reports who started it,
//!    the account that owns its workflow, its workflow's `digest` in the algorithm-prefixed
//!    form, and WHERE its logs live: its own event log from the moment the run exists, and the
//!    engine's account of carrying it out and the manifest of what it came to once a run that
//!    RAN has stopped — each of them a stream CloudWatch Logs holds by then.
//!
//! The rows differ along what the rules generalise over: how many runs one batch carries,
//! which members of the shared configuration the request names and which it leaves to the
//! service, the networking mode a run asks for, and whether a run ran or was stopped before
//! it started.

use std::sync::Arc;
use std::time::Instant;

use serde_json::{json, Map, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::private_workflow_runs::{
    assert_members, created_id, expected_digest, ACCOUNT,
};
use crate::run_output_objects::{definition_zip, POLL_DEADLINE, POLL_PAUSE, WORKFLOW_NAME};

/// The Region every call of this suite is signed for.
const REGION: &str = "us-east-1";

/// A role ARN satisfying the modelled `RunRoleArn` (len 1..128, `^arn:.+$`).
const ROLE_ARN: &str = "arn:aws:iam::000000000000:role/OmicsWorkflowRole";

/// Where the runs and batches of this suite send their outputs.
const OUTPUT_URI: &str = "s3://omics-emulator-bucket/lifecycle";

/// The log group HealthOmics publishes a run's logs in.
const LOG_GROUP: &str = "/aws/omics/WorkflowLog";

/// The principal this emulator's published long-term credential speaks for, which is the
/// identity `sts:GetCallerIdentity` answers with here — so this is who started a run.
const CALLER_PRINCIPAL: &str = "arn:aws:iam::000000000000:user/emulator";

/// The algorithm prefix a `WorkflowDigest` carries before the digest's hex.
const DIGEST_PREFIX: &str = "sha256:";

/// The `BatchStatus` a start answers with.
const PENDING: &str = "PENDING";

/// The `BatchStatus` a cancelled batch rests in.
const CANCELLED: &str = "CANCELLED";

/// The `BatchStatus` values a runs-delete leaves a batch in: "RUNS_DELETED (runs deleted)" and
/// "RUNS_DELETE_FAILED (run deletion failed for some or all runs)".
/// Source: `smithy_query(query="shape",shape="BatchStatus")` and the `DeleteRunBatch` docs.
const RUNS_DELETE_STATUSES: &[&str] = &["RUNS_DELETED", "RUNS_DELETE_FAILED"];

/// Every count member the modelled `SubmissionSummary` declares, each paired with the
/// `SubmissionStatus` whose submissions it counts — `None` for the one counting submissions
/// not made yet.
/// Source: `smithy_query(query="shape",shape="SubmissionSummary")` and
/// `smithy_query(query="shape",shape="SubmissionStatus")` -> SUCCESS | FAILED |
/// CANCEL_SUCCESS | CANCEL_FAILED | DELETE_SUCCESS | DELETE_FAILED.
const SUBMISSION_COUNTS: &[(&str, Option<&str>)] = &[
    ("successfulStartSubmissionCount", Some("SUCCESS")),
    ("failedStartSubmissionCount", Some("FAILED")),
    ("pendingStartSubmissionCount", None),
    ("successfulCancelSubmissionCount", Some("CANCEL_SUCCESS")),
    ("failedCancelSubmissionCount", Some("CANCEL_FAILED")),
    ("successfulDeleteSubmissionCount", Some("DELETE_SUCCESS")),
    ("failedDeleteSubmissionCount", Some("DELETE_FAILED")),
];

/// Every count member the modelled `RunSummary` declares.
/// Source: `smithy_query(query="shape",shape="RunSummary")`.
const RUN_COUNTS: &[&str] = &[
    "pendingRunCount",
    "startingRunCount",
    "runningRunCount",
    "stoppingRunCount",
    "completedRunCount",
    "deletedRunCount",
    "failedRunCount",
    "cancelledRunCount",
];

/// A WDL document whose run has work to carry out, so the run reaches `COMPLETED` and the
/// engine has an account of it.
fn document() -> String {
    format!(
        "version 1.1\n\nworkflow {WORKFLOW_NAME} {{\n  \
         output {{\n    Int total = 1 + 1\n  }}\n}}\n"
    )
}

/// One emulator with this service and CloudWatch Logs mounted on the SAME engine, exactly as
/// the assembled router mounts them.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(service_com_amazonaws_omics_omics::EmulatedService::new(
            Arc::clone(&engine),
        ));
        router.register_service(
            service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        Self { router }
    }

    /// One restJson1 call against this service.
    async fn call(&self, method: &str, path: &str, body: Option<&Value>) -> (u16, Value) {
        self.dispatch("omics", method, path, &[], body).await
    }

    /// One awsJson1_1 call against CloudWatch Logs.
    async fn logs(&self, operation: &str, body: &Value) -> (u16, Value) {
        self.dispatch(
            "logs",
            "POST",
            "/",
            &[
                ("content-type", "application/x-amz-json-1.1"),
                ("x-amz-target", &format!("Logs_20140328.{operation}")),
            ],
            Some(body),
        )
        .await
    }

    async fn dispatch(
        &self,
        signing_name: &str,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Option<&Value>,
    ) -> (u16, Value) {
        let host = format!("{signing_name}.{REGION}.amazonaws.com");
        let credential = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDOMICSTEST/20260101/{REGION}/{signing_name}/\
             aws4_request, SignedHeaders=host, Signature=0000"
        );
        let payload = body
            .map(|body| serde_json::to_vec(body).expect("a serializable body"))
            .unwrap_or_default();
        let mut builder = http::Request::builder()
            .method(method)
            .uri(path)
            .header("host", host)
            .header("content-type", "application/json")
            .header("authorization", credential);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        let request = builder
            .body(bytes::Bytes::from(payload))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let raw = response.into_body();
        let parsed = if raw.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&raw)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).to_string()))
        };
        (status, parsed)
    }

    /// Create a workflow whose definition is [`document`], and answer `(id, the definition
    /// archive's bytes as the request carried them)`.
    async fn workflow(&self, case: &str) -> (String, Vec<u8>) {
        let zip = definition_zip(&document());
        let (status, created) = self
            .call(
                "POST",
                "/workflow",
                Some(&json!({
                    "requestId": format!("wf-{case}"),
                    "name": format!("wf-{case}"),
                    "engine": "WDL",
                    "definitionZip": zip,
                })),
            )
            .await;
        let id = created_id(case, status, &created);
        (
            id,
            ::aws_smithy_types::base64::decode(&zip).expect("the archive is base64"),
        )
    }

    /// `GET /run/{id}`, asserting the read succeeded.
    async fn run(&self, case: &str, run_id: &str) -> Value {
        let (status, body) = self.call("GET", &format!("/run/{run_id}"), None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetRun, got {body:?}"
        );
        body
    }

    /// `GET /runBatch/{id}`, asserting the read succeeded.
    async fn batch(&self, case: &str, batch_id: &str) -> Value {
        let (status, body) = self
            .call("GET", &format!("/runBatch/{batch_id}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetBatch, got {body:?}"
        );
        body
    }

    /// Read the batch until its status is one of `wanted`, and answer that reading. Waits for
    /// the CONDITION rather than for a span, with a deadline generous enough that only a batch
    /// that never gets there fails the case.
    async fn batch_in(&self, case: &str, batch_id: &str, wanted: &[&str]) -> Value {
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let body = self.batch(case, batch_id).await;
            let status = body.get("status").and_then(Value::as_str).unwrap_or_default();
            if wanted.contains(&status) {
                return body;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the batch to reach one of {wanted:?} within \
                 {POLL_DEADLINE:?}, last read {body:?}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }

    /// Read the run until its status is `wanted`, and answer that reading.
    async fn run_in(&self, case: &str, run_id: &str, wanted: &str) -> Value {
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let body = self.run(case, run_id).await;
            if body.get("status").and_then(Value::as_str) == Some(wanted) {
                return body;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the run to reach {wanted:?} within {POLL_DEADLINE:?}, \
                 last read {body:?}"
            );
            tokio::time::sleep(POLL_PAUSE).await;
        }
    }

    /// The runs of the batch, as `ListRunsInBatch` reports them.
    async fn runs_in_batch(&self, case: &str, batch_id: &str) -> Vec<Value> {
        let (status, body) = self
            .call("GET", &format!("/runBatch/{batch_id}/run"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from ListRunsInBatch, got {body:?}"
        );
        body.get("runs")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    /// Every stream of [`LOG_GROUP`] whose name starts with `prefix`, as `(name, arn)` pairs.
    async fn streams(&self, case: &str, prefix: &str) -> Vec<(String, String)> {
        let (status, body) = self
            .logs(
                "DescribeLogStreams",
                &json!({ "logGroupName": LOG_GROUP, "logStreamNamePrefix": prefix }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from DescribeLogStreams for {prefix:?}, got {body:?}"
        );
        body.get("logStreams")
            .and_then(Value::as_array)
            .map(|streams| {
                streams
                    .iter()
                    .map(|stream| {
                        (
                            string_of(stream, "logStreamName"),
                            string_of(stream, "arn"),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// A string member of a response, or the empty string when it carries none.
fn string_of(body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// A `StartRunBatch` body naming `count` runs, with `shared` merged into its
/// `defaultRunSetting`.
fn batch_body(workflow_id: &str, request_id: &str, count: usize, shared: &Value) -> Value {
    let mut configuration = Map::new();
    configuration.insert("workflowId".to_string(), json!(workflow_id));
    configuration.insert("roleArn".to_string(), json!(ROLE_ARN));
    configuration.insert("outputUri".to_string(), json!(OUTPUT_URI));
    for (member, value) in shared.as_object().expect("the shared members are an object") {
        configuration.insert(member.clone(), value.clone());
    }
    let settings: Vec<Value> = (0..count)
        .map(|index| json!({ "runSettingId": format!("setting-{index}") }))
        .collect();
    json!({
        "requestId": request_id,
        "defaultRunSetting": Value::Object(configuration),
        "batchRunSettings": { "inlineSettings": settings },
    })
}

/// The value of `member` as a count: present, an integer, and never negative.
fn count_of(case: &str, summary: &Value, member: &str) -> i64 {
    let value = summary.get(member).unwrap_or_else(|| {
        panic!("case {case:?}: expected the count {member} to be reported, got {summary:?}")
    });
    let count = value.as_i64().unwrap_or_else(|| {
        panic!("case {case:?}: expected {member} to be an integer, got {value:?}")
    });
    assert!(
        count >= 0,
        "case {case:?}: expected {member} to be a count, got {count}"
    );
    count
}

/// A structure member of a response.
fn structure_of(case: &str, body: &Value, member: &str) -> Value {
    body.get(member)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member}, got {body:?}"))
}

#[tokio::test]
async fn a_batch_is_taken_in_pending_and_the_cancel_of_it_is_admitted_and_counted() {
    let emulator = Emulator::new();

    // The rows differ along how many runs one batch carries and which members of the shared
    // configuration the request names rather than leaving to the service.
    let rows: Vec<(&str, usize, Value, &str, bool)> = vec![
        ("one run, every default left to the service", 1, json!({}), "RESTRICTED", false),
        (
            "three runs under VPC networking, requester pays on",
            3,
            json!({ "networkingMode": "VPC", "requesterPaysEnabled": true }),
            "VPC",
            true,
        ),
        (
            "two runs naming the service's own defaults",
            2,
            json!({ "networkingMode": "RESTRICTED", "requesterPaysEnabled": false }),
            "RESTRICTED",
            false,
        ),
    ];

    for (case, count, shared, networking_mode, requester_pays) in rows {
        let (workflow_id, _) = emulator.workflow(case).await;
        let request_id = case.replace(' ', "-").replace(',', "");
        let body = batch_body(&workflow_id, &request_id, count, &shared);
        let (status, started) = emulator.call("POST", "/runBatch", Some(&body)).await;
        let batch_id = created_id(case, status, &started);

        // Rule 1: the batch is TAKEN, in the first state its cancel admits.
        assert_members(case, "StartRunBatch", &json!({ "status": PENDING }), &started);

        // Rule 3: the shared configuration is reported as resolved — the members the request
        // named echoed, the ones it left to the service carrying the service's own values, and
        // the owner of the workflow every run of the batch runs.
        let stored = emulator.batch(case, &batch_id).await;
        assert_members(
            case,
            "GetBatch defaultRunSetting",
            &json!({
                "workflowId": workflow_id,
                "networkingMode": networking_mode,
                "requesterPaysEnabled": requester_pays,
                "workflowOwnerId": ACCOUNT,
            }),
            &structure_of(case, &stored, "defaultRunSetting"),
        );
        assert_members(
            case,
            "GetBatch",
            &json!({ "totalRuns": count }),
            &stored,
        );

        // Rule 1: a cancel of a batch nothing has stopped yet is accepted, with the empty body
        // the operation models.
        let (status, body) = emulator
            .call("POST", "/runBatch/cancel", Some(&json!({ "batchId": batch_id })))
            .await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected the modelled 202 from CancelRunBatch, got {body:?}"
        );
        assert_eq!(
            body,
            json!({}),
            "case {case:?}: CancelRunBatch models no output member, got {body:?}"
        );

        let cancelled = emulator.batch_in(case, &batch_id, &[CANCELLED]).await;

        // Rule 2: every count is reported, and each one counts the submissions that hold its
        // status — the very submissions `ListRunsInBatch` reports.
        let listed = assert_counts_follow_the_submissions(
            &emulator, case, &batch_id, &cancelled,
        )
        .await;
        let submissions = structure_of(case, &cancelled, "submissionSummary");
        assert_eq!(
            count_of(case, &submissions, "pendingStartSubmissionCount"),
            0,
            "case {case:?}: a cancelled batch submits nothing further, got {submissions:?}"
        );
        // A batch cancelled before its runs were submitted started none of them, so every
        // count is zero; one the cancel caught later reports the cancels it submitted. Which
        // of the two this row is comes from the reading itself, so the case does not depend on
        // how fast the host took the cancel.
        let started = listed.iter().filter(|item| item.get("runId").is_some()).count();
        assert_eq!(
            count_of(case, &submissions, "successfulCancelSubmissionCount")
                + count_of(case, &submissions, "failedCancelSubmissionCount"),
            i64::try_from(started).expect("a row's started count fits"),
            "case {case:?}: one cancel submission is made per run the batch started, \
             got {submissions:?} over {listed:?}"
        );

        // Rule 2 again, over the runs-delete: the delete counts are read off the deletes the
        // batch submitted, and a run whose delete was taken is counted as deleted.
        let (status, body) = emulator
            .call("POST", "/runBatch/delete", Some(&json!({ "batchId": batch_id })))
            .await;
        assert_eq!(
            status, 202,
            "case {case:?}: expected the modelled 202 from DeleteRunBatch, got {body:?}"
        );
        let deleted = emulator.batch_in(case, &batch_id, RUNS_DELETE_STATUSES).await;
        let listed =
            assert_counts_follow_the_submissions(&emulator, case, &batch_id, &deleted).await;
        let submissions = structure_of(case, &deleted, "submissionSummary");
        let runs = structure_of(case, &deleted, "runSummary");
        assert_eq!(
            count_of(case, &submissions, "successfulDeleteSubmissionCount")
                + count_of(case, &submissions, "failedDeleteSubmissionCount"),
            i64::try_from(started).expect("a row's started count fits"),
            "case {case:?}: one delete submission is made per run the batch started, \
             got {submissions:?} over {listed:?}"
        );
        assert_eq!(
            count_of(case, &runs, "deletedRunCount"),
            count_of(case, &submissions, "successfulDeleteSubmissionCount"),
            "case {case:?}: a run whose delete was taken is counted as deleted, got {runs:?} \
             against {submissions:?}"
        );
    }
}

/// Assert rule 2 over one reading of the batch, and answer the runs the batch reports.
///
/// Every count of both summaries is reported; each submission count is the number of the
/// batch's submissions holding that count's own `SubmissionStatus`, as `ListRunsInBatch`
/// reports them, so the two readers cannot disagree about what the batch submitted; the batch
/// reports as many runs as `totalRuns` says; and every run the batch really started is counted
/// in exactly one run status.
async fn assert_counts_follow_the_submissions(
    emulator: &Emulator,
    case: &str,
    batch_id: &str,
    batch: &Value,
) -> Vec<Value> {
    let listed = emulator.runs_in_batch(case, batch_id).await;
    let submissions = structure_of(case, batch, "submissionSummary");
    let runs = structure_of(case, batch, "runSummary");
    assert_eq!(
        count_of(case, batch, "totalRuns"),
        i64::try_from(listed.len()).expect("a batch's run count fits"),
        "case {case:?}: the batch must report as many runs as it says it has, got {listed:?} \
         against {batch:?}"
    );
    for (member, status) in SUBMISSION_COUNTS {
        let count = count_of(case, &submissions, member);
        let Some(status) = status else {
            continue;
        };
        let holding = listed
            .iter()
            .filter(|item| string_of(item, "submissionStatus") == *status)
            .count();
        assert_eq!(
            count,
            i64::try_from(holding).expect("a batch's submission count fits"),
            "case {case:?}: {member} must count the batch's {status} submissions, \
             got {submissions:?} over {listed:?}"
        );
    }
    let started = listed.iter().filter(|item| item.get("runId").is_some()).count();
    let counted: i64 = RUN_COUNTS
        .iter()
        .map(|member| count_of(case, &runs, member))
        .sum();
    assert_eq!(
        counted,
        i64::try_from(started).expect("a batch's started count fits"),
        "case {case:?}: every run the batch started is counted in exactly one run status, \
         got {runs:?} over {listed:?}"
    );
    listed
}

#[tokio::test]
async fn a_run_reports_the_mode_it_runs_under_who_started_it_its_owner_and_its_streams() {
    let emulator = Emulator::new();

    // The rows differ along the networking mode the request asks for: none at all, each value
    // the modelled enum admits.
    // Source: `smithy_query(query="shape",shape="NetworkingMode")` -> RESTRICTED | VPC.
    let rows: Vec<(&str, Option<&str>, &str)> = vec![
        ("no networkingMode asked for", None, "RESTRICTED"),
        ("RESTRICTED asked for", Some("RESTRICTED"), "RESTRICTED"),
        ("VPC asked for", Some("VPC"), "VPC"),
    ];

    for (case, requested, expected_mode) in rows {
        let (workflow_id, zip) = emulator.workflow(case).await;
        let mut request = json!({
            "workflowId": workflow_id,
            "requestId": case.replace(' ', "-"),
            "roleArn": ROLE_ARN,
            "outputUri": OUTPUT_URI,
        });
        if let Some(mode) = requested {
            request["networkingMode"] = json!(mode);
        }
        let (status, started) = emulator.call("POST", "/run", Some(&request)).await;
        let run_id = created_id(case, status, &started);

        // Rule 4: the start's own answer names the mode the run will use, resolved or echoed.
        assert_members(
            case,
            "StartRun",
            &json!({ "networkingMode": expected_mode }),
            &started,
        );

        // Rule 4: and so does every read of the run, beside who started it, the account that
        // owns its workflow and the digest of the definition it runs.
        let read = emulator.run(case, &run_id).await;
        assert_members(
            case,
            "GetRun",
            &json!({
                "networkingMode": expected_mode,
                "startedBy": CALLER_PRINCIPAL,
                "workflowOwnerId": ACCOUNT,
                "digest": expected_digest(&zip),
            }),
            &read,
        );
        let digest = string_of(&read, "digest");
        assert!(
            digest.starts_with(DIGEST_PREFIX),
            "case {case:?}: a digest must name the hash that produced it, got {digest:?}"
        );

        // The run's own stream exists from the instant the run was accepted, so it is reported
        // before anything of the run's work has finished — and the ARN reported for it is the
        // ARN the service that HOLDS the stream reports.
        let own_stream = format!("run/{run_id}");
        let reported = poll_for_stream(&emulator, case, &run_id, "runLogStream").await;
        let held = emulator.streams(case, &own_stream).await;
        assert_eq!(
            held.iter()
                .find(|(name, _)| *name == own_stream)
                .map(|(_, arn)| arn.clone()),
            Some(reported.clone()),
            "case {case:?}: expected CloudWatch Logs to hold {own_stream:?} under the ARN the \
             run reports ({reported:?}), got {held:?}"
        );

        // Once the run has RUN and stopped, the engine's account and the manifest of what it
        // and its tasks came to are there too, each named by the ARN that service reports.
        let settled = emulator.run_in(case, &run_id, "COMPLETED").await;
        let location = structure_of(case, &settled, "logLocation");
        let run_uuid = string_of(&settled, "uuid");
        for (member, stream) in [
            ("runLogStream", own_stream.clone()),
            ("engineLogStream", format!("run/{run_id}/engine")),
            (
                "manifestLogStream",
                format!("manifest/run/{run_id}/{run_uuid}"),
            ),
        ] {
            let reported = string_of(&location, member);
            let held = emulator.streams(case, &stream).await;
            assert_eq!(
                held.iter()
                    .find(|(name, _)| *name == stream)
                    .map(|(_, arn)| arn.clone()),
                Some(reported.clone()),
                "case {case:?}: expected {member} to name the stream {stream:?} CloudWatch Logs \
                 holds, got {reported:?} against {held:?}"
            );
        }
    }
}

/// Read the run until its `logLocation` reports `member`, and answer that ARN.
async fn poll_for_stream(
    emulator: &Emulator,
    case: &str,
    run_id: &str,
    member: &str,
) -> String {
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        let body = emulator.run(case, run_id).await;
        let reported = body
            .get("logLocation")
            .and_then(|location| location.get(member))
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some(reported) = reported {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected logLocation to name {member} within {POLL_DEADLINE:?}, \
             last read {body:?}"
        );
        tokio::time::sleep(POLL_PAUSE).await;
    }
}

#[tokio::test]
async fn a_run_names_its_own_log_from_the_moment_it_exists_and_its_work_once_that_has_happened() {
    let emulator = Emulator::new();
    let case = "cancelled after it was accepted";
    let (workflow_id, _) = emulator.workflow(case).await;
    let (status, started) = emulator
        .call(
            "POST",
            "/run",
            Some(&json!({
                "workflowId": workflow_id,
                "requestId": "cancel-before-run",
                "roleArn": ROLE_ARN,
                "outputUri": OUTPUT_URI,
            })),
        )
        .await;
    let run_id = created_id(case, status, &started);
    let own_stream = format!("run/{run_id}");

    // The run's own event log is addressed from the moment the run exists, and the stream is
    // already there carrying the record that the run was accepted — while nothing of the run's
    // WORK is addressed, because none of it has happened. A read that caught the run after it
    // had already stopped says so itself, so the case does not depend on how fast the host
    // carried the run out.
    let in_flight = emulator.run(case, &run_id).await;
    if in_flight.get("stopTime").is_none() {
        let location = structure_of(case, &in_flight, "logLocation");
        let reported = string_of(&location, "runLogStream");
        assert!(
            reported.ends_with(&format!(":log-group:{LOG_GROUP}:log-stream:{own_stream}")),
            "case {case:?}: expected runLogStream to address {own_stream:?} in {LOG_GROUP}, \
             got {reported:?}"
        );
        let held = emulator.streams(case, &own_stream).await;
        assert_eq!(
            held.iter()
                .find(|(name, _)| *name == own_stream)
                .map(|(_, arn)| arn.clone()),
            Some(reported.clone()),
            "case {case:?}: a run that has not stopped must already have the stream its own \
             events go in, got {held:?}"
        );
        for member in ["engineLogStream", "manifestLogStream"] {
            assert!(
                location.get(member).is_none_or(Value::is_null),
                "case {case:?}: nothing of a run's work is addressed before it has run, \
                 got {member} in {location:?}"
            );
        }
    }

    let (status, body) = emulator
        .call("POST", &format!("/run/{run_id}/cancel"), None)
        .await;
    assert_eq!(
        status, 202,
        "case {case:?}: expected the modelled 202 from CancelRun, got {body:?}"
    );
    let stopped = emulator.run_in(case, &run_id, "CANCELLED").await;
    let location = structure_of(case, &stopped, "logLocation");
    let run_uuid = string_of(&stopped, "uuid");

    // The stopped run still addresses its own event log, and the streams CloudWatch Logs holds
    // for it are the ones it names. Whether the engine ever carried this run out decides
    // whether there is an account of the work to address at all, and the reading says which
    // run this is.
    let work = [
        ("engineLogStream", format!("run/{run_id}/engine")),
        (
            "manifestLogStream",
            format!("manifest/run/{run_id}/{run_uuid}"),
        ),
    ];
    for (member, stream) in [("runLogStream", own_stream.clone())]
        .iter()
        .chain(work.iter().filter(|_| stopped.get("startTime").is_some()))
    {
        let reported = string_of(&location, member);
        let held = emulator.streams(case, stream).await;
        assert_eq!(
            held.iter()
                .find(|(name, _)| name == stream)
                .map(|(_, arn)| arn.clone()),
            Some(reported.clone()),
            "case {case:?}: expected {member} to name the stream {stream:?} CloudWatch Logs \
             holds, got {reported:?} against {held:?}"
        );
    }
    if stopped.get("startTime").is_none() {
        for (member, _) in &work {
            assert!(
                location.get(member).is_none_or(Value::is_null),
                "case {case:?}: a run nothing carried out addresses no log of work, \
                 got {member} in {location:?}"
            );
        }
    }
}
