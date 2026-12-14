// SPDX-License-Identifier: CC0-1.0

//! What a CONSUMER of an EventBridge target queue observes of a Glue job run, through the
//! long-poll `ReceiveMessage` a client watches a queue with, on the whole assembled emulator
//! with request authentication ON.
//!
//! The RULE under test: **a job run comes to rest in a terminal `JobRunState` and is reported
//! there by `GetJobRun` with its own completion stamps and no `ErrorMessage` when its script
//! exited cleanly; the state change it published is then handed over ONCE to each SQS target
//! of the matching rule whose own policy admits `events.amazonaws.com` the send, and never to
//! one whose policy does not — so a consumer that drains those queues with a long poll reads
//! exactly one matching event from each admitted queue and nothing at all from a withheld
//! one, at every wait span and on every further round of its window.** Sources:
//! `JobRunState` (terminal: `STOPPED`, `SUCCEEDED`, `FAILED`, `TIMEOUT`, `ERROR`),
//! `JobRun$ErrorMessage` ("an error message associated with this job run"),
//! `JobRun$StartedOn`/`$CompletedOn`/`$ExecutionTime`, `PutTargets` ("for Lambda functions,
//! Amazon SNS topics and Amazon SQS queues, EventBridge relies on resource-based policies")
//! and `ReceiveMessage$WaitTimeSeconds` ("the duration (in seconds) for which the call waits
//! for a message to arrive in the queue before returning. If a message is available, the call
//! returns sooner than `WaitTimeSeconds`").
//!
//! The rows are the policy FORM each target queue carries — the one thing the delivery half of
//! the rule turns on — and each round of the window reads them at a different wait span. The
//! recorded case is two of these rows (a grant scoped by `aws:SourceArn` to the invoking rule,
//! and a sibling queue with no resource policy at all); the unconditioned grant widens the
//! class. All three are targets of one rule, judged over ONE job run, so a delivery that
//! reached the wrong queue is visible as such.
//!
//! What only this suite reaches: the CONSUMER's own access pattern. The sibling
//! `glue_job_state_change_delivery_per_queue_policy.rs` spans a wider table of policy forms
//! but reads every queue with a no-wait receive; nothing else pins that a LONG POLL answers
//! the delivery, that a second round of polls answers nothing more (no second copy of one
//! run's state change), or that the run reports `StartedOn`, `CompletedOn` and
//! `ExecutionTime` beside its terminal state — which is the whole of what a client waiting on
//! a job run through a queue reads.
//!
//! Nothing here waits on the clock: the run is polled until it has come to rest and the
//! deliveries until they have arrived, each against a generous deadline, the absence window is
//! counted in ROUNDS of polls rather than in seconds, and no assertion reads elapsed time or
//! depends on how fast a read lands beside a transition the clock owes.
//!
//! Assembling the whole router costs stack (see `boot_serve.rs`), so it is built — and the
//! requests driven — on an explicitly sized thread.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::query_wire::element;

/// Keep this at or above the size `boot_serve.rs` uses: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every call is signed for and addressed in.
const REGION: &str = "us-west-2";

/// The XML namespace Amazon S3's own model declares, which a client's payload carries.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The `source` and `detail-type` a Glue job run's terminal state is published under, spelled
/// out here rather than imported, so a wrong constant in the implementation cannot make this
/// suite pass.
const SOURCE: &str = "aws.glue";
const DETAIL_TYPE: &str = "Glue Job State Change";

/// The state a run whose script exited cleanly comes to rest in.
const SUCCEEDED: &str = "SUCCEEDED";

/// The service principal EventBridge delivers to an SQS target as, which the queue's own
/// policy has to allow the send for, and the action such a delivery performs.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";
const SEND_MESSAGE: &str = "sqs:SendMessage";

/// The bucket the job's script lives in, and the key it is staged under.
const BUCKET: &str = "xsvc-glue-state-change-long-poll";
const SCRIPT_KEY: &str = "scripts/job.py";

/// The script the job runs: it prints and exits cleanly, which is what a succeeding
/// pythonshell job does.
const SCRIPT: &str = "print(\"ok\")\n";

/// The trust document a Glue job's role carries: Glue assumes it to perform the run. It
/// carries none of the characters that are significant in a form body, so it travels as
/// written once encoded.
const GLUE_TRUST: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","#,
    r#""Principal":{"Service":"glue.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#
);

/// The grants the run's role needs to read its script: the object read, and the bucket listing
/// that decides WHICH refusal a missing object earns.
const SCRIPT_ACCESS: &str = concat!(
    r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","#,
    r#""Action":["s3:GetObject","s3:ListBucket"],"Resource":["#,
    r#""arn:aws:s3:::xsvc-glue-state-change-long-poll","#,
    r#""arn:aws:s3:::xsvc-glue-state-change-long-poll/*"]}]}"#
);

/// The policy AWS publishes for a Glue job's role, which the recorded case attaches beside the
/// inline grants above.
const GLUE_SERVICE_ROLE_POLICY: &str = "arn:aws:iam::aws:policy/service-role/AWSGlueServiceRole";

/// The `JobRunState` values a run never leaves again: of the modelled enum
/// (`smithy_query(query="shape",shape="JobRunState",model_path="services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json")`
/// — `STARTING | RUNNING | STOPPING | STOPPED | SUCCEEDED | FAILED | TIMEOUT | ERROR | WAITING
/// | EXPIRED`), the ones that name a finished run; the other four each still owe a further
/// state. The six a run is waited on at rest are the shared harness's
/// (`glue_failed_job_run_event_target_policy`), which is where that wait lives.
///
/// How long the deliveries are waited for, and how often each round looks again. Generous:
/// what is asserted is that each one happens at all, never how fast the host runs.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(120);
const LOOK_INTERVAL: Duration = Duration::from_millis(100);

/// How many messages one receive asks for, as the recorded consumer asks for them.
const MAX_MESSAGES: i64 = 5;

/// The wait spans the rounds of the ABSENCE window read each queue at, in seconds: a receive
/// that waits for nothing, and the long poll the recorded consumer uses. Both are inside the
/// range `ReceiveMessage$WaitTimeSeconds` admits (0..20, the range of the queue attribute
/// `ReceiveMessageWaitTimeSeconds` that carries the same meaning).
const ABSENCE_WAIT_SPANS: [i64; 2] = [0, 2];

/// The wait span the ARRIVAL rounds use: the recorded consumer's long poll, so a round waits
/// for the delivery rather than spinning on the store.
const ARRIVAL_WAIT_SPAN: i64 = 2;

/// The harness this suite drives the signed router through — [`Answer`] and [`Emulator`], with
/// the signer behind them — is the ONE copy the Glue job-state-change suites of this target
/// share (`glue_failed_job_run_event_target_policy`); only the helpers this suite's own rows
/// need are added to it below.
use crate::glue_failed_job_run_event_target_policy::Emulator;

impl Emulator {
    /// ONE long-poll receive of the queue at `url`, waiting `wait` seconds for a message, and
    /// the parsed body of everything it handed over.
    ///
    /// Each message received is DELETED, so a message this answered with cannot come back when
    /// its visibility timeout lapses and be read as a second delivery of the same event.
    async fn long_poll(&self, case: &str, url: &str, wait: i64) -> Vec<Value> {
        let received = self
            .sqs(
                case,
                "ReceiveMessage",
                &json!({
                    "QueueUrl": url,
                    "MaxNumberOfMessages": MAX_MESSAGES,
                    "WaitTimeSeconds": wait,
                }),
            )
            .await;
        let messages = received["Messages"].as_array().cloned().unwrap_or_default();
        let mut bodies = Vec::with_capacity(messages.len());
        for message in &messages {
            if let Some(handle) = message["ReceiptHandle"].as_str() {
                self.sqs(
                    case,
                    "DeleteMessage",
                    &json!({ "QueueUrl": url, "ReceiptHandle": handle }),
                )
                .await;
            }
            bodies.push(
                serde_json::from_str::<Value>(message["Body"].as_str().unwrap_or_default())
                    .unwrap_or(Value::Null),
            );
        }
        bodies
    }

    /// `GetJobRun` as a client polling it reads it.
    async fn job_run(&self, case: &str, job: &str, run_id: &str) -> Value {
        self.glue(
            case,
            "GetJobRun",
            &json!({ "JobName": job, "RunId": run_id }),
        )
        .await["JobRun"]
            .clone()
    }
}

/// One statement granting the events principal the send on `resource`.
fn statement(resource: &str, condition: Option<Value>) -> Value {
    let mut built = json!({
        "Effect": "Allow",
        "Principal": { "Service": EVENTS_PRINCIPAL },
        "Action": SEND_MESSAGE,
        "Resource": resource,
    });
    if let Some(condition) = condition {
        built["Condition"] = condition;
    }
    built
}

/// A whole policy document over `statements`.
fn policy(statements: Vec<Value>) -> Value {
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// One row: the policy form one target queue carries, and whether the delivery happens.
struct Row {
    /// What every assertion of the row reports, and the name of its queue.
    case: &'static str,
    /// The queue's own `Policy`, built from the ARN of the queue and the ARN of the invoking
    /// rule — or `None` for a queue that carries no resource policy at all.
    policy: fn(&str, &str) -> Option<Value>,
    /// Whether the event must reach this queue.
    delivered: bool,
}

/// The rows: the policy form each target queue carries. The first and the last are the
/// recorded pair; the middle one widens the class to a grant that names no condition at all.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "arn-equals-the-invoking-rule",
            policy: |queue_arn, rule_arn| {
                Some(policy(vec![statement(
                    queue_arn,
                    Some(json!({ "ArnEquals": { "aws:SourceArn": rule_arn } })),
                )]))
            },
            delivered: true,
        },
        Row {
            case: "an-unconditioned-grant",
            policy: |queue_arn, _| Some(policy(vec![statement(queue_arn, None)])),
            delivered: true,
        },
        Row {
            case: "no-policy-at-all",
            policy: |_, _| None,
            delivered: false,
        },
    ]
}

/// RULE: a job run that exits cleanly is reported at rest in `SUCCEEDED` with its completion
/// stamps and no `ErrorMessage`, and a consumer draining the rule's target queues with a long
/// poll reads exactly one copy of that run's state change from every queue whose own policy
/// admits the delivery and nothing at all from one whose policy does not.
#[test]
fn a_long_poll_consumer_reads_one_state_change_from_each_admitted_queue() {
    std::thread::Builder::new()
        .name("glue-state-change-long-poll".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .worker_threads(2)
                .build()
                .expect("a multi-thread runtime");
            runtime.block_on(drive());
        })
        .expect("spawn the sized thread")
        .join()
        .expect("the suite thread runs to completion");
}

/// The whole observation: one job run, one rule, one queue per row.
async fn drive() {
    let emulator = Emulator::start();
    let rows = rows();

    // The script the run executes, staged through Amazon S3's own operations.
    emulator
        .s3(
            "the bucket",
            "PUT",
            &format!("/{BUCKET}"),
            &format!(
                "<CreateBucketConfiguration xmlns=\"{S3_XMLNS}\">\
                 <LocationConstraint>{REGION}</LocationConstraint>\
                 </CreateBucketConfiguration>"
            ),
        )
        .await;
    emulator
        .s3("the script", "PUT", &format!("/{BUCKET}/{SCRIPT_KEY}"), SCRIPT)
        .await;

    // The role the run is performed as, created and granted through IAM's own operations.
    let role_name = "glue-state-change-long-poll-role";
    let created = emulator
        .iam(
            "the role",
            "CreateRole",
            &[
                ("RoleName", role_name),
                ("AssumeRolePolicyDocument", GLUE_TRUST),
            ],
        )
        .await;
    let role_arn = element(&created.body, "Arn");
    assert!(
        !role_arn.is_empty(),
        "setup: CreateRole must answer the role's ARN, got {}",
        created.body
    );
    emulator
        .iam(
            "the role's grants",
            "PutRolePolicy",
            &[
                ("RoleName", role_name),
                ("PolicyName", "read-the-script"),
                ("PolicyDocument", SCRIPT_ACCESS),
            ],
        )
        .await;
    emulator
        .iam(
            "the role's attachment",
            "AttachRolePolicy",
            &[("RoleName", role_name), ("PolicyArn", GLUE_SERVICE_ROLE_POLICY)],
        )
        .await;

    // One queue per row, and the rule whose targets they are.
    let mut queues: Vec<(String, String)> = Vec::with_capacity(rows.len());
    for row in &rows {
        queues.push(emulator.given_queue(row.case, row.case).await);
    }

    let job_name = "glue_state_change_long_poll";
    let rule_name = "glue-state-change-long-poll-rule";
    let put = emulator
        .events(
            "the rule",
            "PutRule",
            &json!({
                "Name": rule_name,
                "State": "ENABLED",
                "EventPattern": json!({
                    "source": [SOURCE],
                    "detail-type": [DETAIL_TYPE],
                    "detail": { "jobName": [job_name], "state": [SUCCEEDED] },
                })
                .to_string(),
            }),
        )
        .await;
    let rule_arn = put["RuleArn"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: PutRule must answer the rule's ARN, got {put}"))
        .to_string();

    for (index, row) in rows.iter().enumerate() {
        let (url, queue_arn) = &queues[index];
        if let Some(document) = (row.policy)(queue_arn, &rule_arn) {
            emulator.set_policy(row.case, url, &document).await;
        }
    }
    // The targets go in with the withheld one FIRST, as the recorded case names them: the
    // verdict for one target is that target's own, so a delivery a preceding refusal stopped
    // would show here.
    let mut ordered: Vec<usize> = (0..rows.len()).collect();
    ordered.sort_by_key(|index| rows[*index].delivered);
    let targets: Vec<Value> = ordered
        .iter()
        .map(|index| json!({ "Id": rows[*index].case, "Arn": &queues[*index].1 }))
        .collect();
    let targeted = emulator
        .events(
            "the targets",
            "PutTargets",
            &json!({ "Rule": rule_name, "Targets": targets }),
        )
        .await;
    assert_eq!(
        targeted["FailedEntryCount"],
        json!(0),
        "setup: every queue target must be accepted, got {targeted}"
    );

    // The job the run belongs to: a pythonshell job of the smallest capacity, as the recorded
    // case creates it.
    emulator
        .glue(
            "the job",
            "CreateJob",
            &json!({
                "Name": job_name,
                "Role": role_arn,
                "Command": {
                    "Name": "pythonshell",
                    "PythonVersion": "3.9",
                    "ScriptLocation": format!("s3://{BUCKET}/{SCRIPT_KEY}"),
                },
                "MaxCapacity": 0.0625,
                "Timeout": 5,
            }),
        )
        .await;
    let started = emulator
        .glue("the run", "StartJobRun", &json!({ "JobName": job_name }))
        .await;
    let run_id = started["JobRunId"]
        .as_str()
        .unwrap_or_else(|| panic!("setup: StartJobRun must answer a JobRunId, got {started}"))
        .to_string();

    // A run the start has only just recorded is readable, whatever state it is in: which
    // state that is belongs to the clock, so it is the lifecycle the sibling suites pin and
    // nothing this one asserts a verdict on.
    let reported = emulator.job_run("in flight", job_name, &run_id).await;
    assert!(
        reported["JobRunState"].is_string(),
        "case \"in flight\": a read straight after the start reports the run's own state, \
         got {reported}"
    );

    let run = emulator.run_at_rest("at rest", job_name, &run_id).await;
    assert_eq!(
        run["JobRunState"].as_str(),
        Some(SUCCEEDED),
        "case \"at rest\": the run of a script that exits cleanly comes to rest in \
         {SUCCEEDED}, got {run}"
    );
    assert_eq!(
        run["ErrorMessage"], Value::Null,
        "case \"at rest\": a run that failed at nothing carries no ErrorMessage, got {run}"
    );
    for member in ["StartedOn", "CompletedOn"] {
        assert!(
            run[member].is_number(),
            "case \"at rest\": the run reports {member}, got {run}"
        );
    }
    // `ExecutionTime` is "the amount of time (in seconds) that the job run consumed resources",
    // so it is the run's OWN span and not a stamp: it has to agree with the two stamps beside
    // it, in whole seconds and so one short of their difference at most. A run is owed a span
    // per transition, which is why that difference is a second or more.
    let started_on = run["StartedOn"].as_f64().unwrap_or_default();
    let completed_on = run["CompletedOn"].as_f64().unwrap_or_default();
    let spanned = completed_on - started_on;
    let execution_time = run["ExecutionTime"]
        .as_f64()
        .unwrap_or_else(|| panic!("case \"at rest\": the run reports an ExecutionTime, got {run}"));
    assert!(
        execution_time >= 1.0 && execution_time <= spanned && execution_time > spanned - 2.0,
        "case \"at rest\": the ExecutionTime must be the span between the run's own stamps \
         ({spanned} s), got {execution_time} in {run}"
    );

    // The ARRIVAL rounds: every queue is drained with the consumer's own long poll until each
    // admitted one has answered the delivery, against a generous deadline.
    let mut held: Vec<Vec<Value>> = vec![Vec::new(); rows.len()];
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    loop {
        for (index, (url, _)) in queues.iter().enumerate() {
            let read = emulator
                .long_poll(rows[index].case, url, ARRIVAL_WAIT_SPAN)
                .await;
            held[index].extend(read);
        }
        let outstanding: Vec<&str> = rows
            .iter()
            .enumerate()
            .filter(|(index, row)| row.delivered && held[*index].is_empty())
            .map(|(_, row)| row.case)
            .collect();
        if outstanding.is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "no event reached the queue of {outstanding:?} before the deadline, while the \
             queues hold {held:?}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }

    // The ABSENCE window, counted in ROUNDS rather than in seconds: every queue is read again
    // at each wait span, and nothing more may be handed over to any of them — the withheld
    // queues were never sent the event, and one run's state change is delivered once.
    for wait in ABSENCE_WAIT_SPANS {
        for (index, (url, _)) in queues.iter().enumerate() {
            let case = rows[index].case;
            let read = emulator.long_poll(case, url, wait).await;
            assert!(
                read.is_empty(),
                "case {case:?}: a further receive waiting {wait}s must hand nothing over, \
                 got {read:?}"
            );
        }
    }

    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let received = &held[index];
        if !row.delivered {
            assert!(
                received.is_empty(),
                "case {case:?}: a queue whose policy does not admit the delivery receives \
                 nothing, got {received:?}"
            );
            continue;
        }
        assert_eq!(
            received.len(),
            1,
            "case {case:?}: expected exactly one delivered event, got {received:?}"
        );
        let envelope = &received[0];
        for (pointer, expected) in [
            ("/source", json!(SOURCE)),
            ("/detail-type", json!(DETAIL_TYPE)),
            ("/region", json!(REGION)),
            ("/account", json!(engine::EMULATOR_ACCOUNT_ID)),
            ("/detail/jobName", json!(job_name)),
            ("/detail/jobRunId", json!(&run_id)),
            ("/detail/state", json!(SUCCEEDED)),
        ] {
            let actual = envelope.pointer(pointer).cloned().unwrap_or(Value::Null);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {pointer} to be {expected}, got {actual} in {envelope}"
            );
        }
    }
}
