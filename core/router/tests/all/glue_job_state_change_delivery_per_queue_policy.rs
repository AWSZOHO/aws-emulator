// SPDX-License-Identifier: CC0-1.0

//! A Glue job run's terminal `Glue Job State Change` event reaches each SQS target of its
//! EventBridge rule exactly when THAT queue's own resource policy admits the delivery, on a
//! router that VERIFIES request signatures — the configuration the emulator serves traffic in.
//!
//! The RULE under test: **EventBridge invokes an SQS target as its own service principal
//! (`events.amazonaws.com`) and "relies on resource-based policies" (`PutTargets`), so the
//! queue's own `Policy` alone decides that delivery, per target and independently of every
//! other target of the same rule — a queue whose policy allows that principal
//! `sqs:SendMessage` for the invoking rule receives the event, and one that allows it nothing,
//! denies it, or allows it only for conditions this invocation does not satisfy receives
//! nothing, while the rest of the rule's targets are unaffected.** The condition keys such a
//! grant is scoped by are the ones a cross-service call carries: `aws:SourceArn`, "the ARN of
//! the rule", and `aws:SourceAccount`, the account that rule belongs to.
//!
//! The rows are the POLICY FORMS a queue target carries, which is what the rule generalises
//! over: an unconditioned grant, grants scoped by each of those two condition keys (holding
//! and not holding), no policy at all, and an explicit deny beside a grant. The recorded case
//! — one permissioned queue and one sibling queue with no policy at all, under a rule matching
//! `source` `aws.glue` / `detail-type` `Glue Job State Change` / `detail.state` `SUCCEEDED` —
//! is two of these rows; all of them are targets of rules matching that one event and are
//! judged over ONE job run, so a delivery that reached the wrong queue is visible as such.
//!
//! What only this suite reaches: the whole assembled emulator with request authentication ON,
//! where the job's role is IAM's own, the script is fetched from Amazon S3, the run's
//! publication travels the emulator's own callback into EventBridge, and the deliveries are
//! real `SendMessage` calls on real queues — every one of them signature-verified. The Glue
//! crate's `job_run_state_change_events.rs` pins the publication itself over four terminal
//! states with authentication off and a hand-written role ARN.
//!
//! Nothing here waits on the clock: the run is polled until it has come to rest, the delivery
//! until it has arrived, each against a generous deadline, and no assertion reads elapsed time.
//!
//! Assembling the whole router costs stack (see `boot_serve.rs`), so it is built — and the
//! requests driven — on an explicitly sized thread.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::glue_failed_job_run_event_target_policy::Emulator;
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

/// The service principal EventBridge delivers to an SQS target as, which the queue's own
/// policy has to allow the send for.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";

/// The action such a delivery performs on the queue.
const SEND_MESSAGE: &str = "sqs:SendMessage";

/// The bucket the job's script lives in, and the key it is staged under.
const BUCKET: &str = "xsvc-glue-job-state-change";
const SCRIPT_KEY: &str = "scripts/job.py";

/// The script the job runs: it exits cleanly, which is what a succeeding job does.
const SCRIPT: &str = "print(\"ran\")\n";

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
    r#""arn:aws:s3:::xsvc-glue-job-state-change","#,
    r#""arn:aws:s3:::xsvc-glue-job-state-change/*"]}]}"#
);

/// The policy AWS publishes for a Glue job's role, which the recorded case attaches beside the
/// inline grants above.
const GLUE_SERVICE_ROLE_POLICY: &str = "arn:aws:iam::aws:policy/service-role/AWSGlueServiceRole";

/// The `JobRunState` a run that executed its script cleanly comes to rest in
/// (`smithy_query(query="shape",shape="JobRunState",model_path="services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json")`).
/// Every state a run never leaves again is the shared harness's
/// (`glue_failed_job_run_event_target_policy`), which is where a run is waited for.
const SUCCEEDED: &str = "SUCCEEDED";

/// How long a delivery is waited for, and how often it is
/// looked at. Generous: what is asserted is that each one happens at all, never how fast the
/// host runs.
const DELIVERY_DEADLINE: Duration = Duration::from_secs(90);
const LOOK_INTERVAL: Duration = Duration::from_millis(100);

/// How long the withheld queues keep being looked at after every admitted delivery has
/// arrived, before concluding that nothing is coming. A bound on an ABSENCE, so it is the one
/// span a slow host may spend without changing the verdict.
const WITHHELD_WINDOW: Duration = Duration::from_secs(5);

/// How many targets one rule carries: "each rule can have up to five (5) targets associated
/// with it at one time" (`PutTargets`), so the rows are spread over as many rules as that
/// takes.
const TARGETS_PER_RULE: usize = 5;

/// One statement of a queue's policy.
fn statement(effect: &str, resource: &str, condition: Option<Value>) -> Value {
    let mut built = json!({
        "Effect": effect,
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
    /// The case name every assertion of the row reports, which is also its queue's name.
    case: &'static str,
    /// The queue's own `Policy`, built from the ARN of the queue and the ARN of the invoking
    /// rule — or `None` for a queue that carries no resource policy at all.
    policy: fn(&str, &str) -> Option<Value>,
    /// Whether the event must reach this queue.
    delivered: bool,
}

/// The rows: every policy form a queue target carries, spanning what the rule turns on.
///
/// The ARN of a rule of this account that is NOT the invoking one is built by naming another
/// rule in the invoking rule's own ARN, so the row differs from the one above it in the one
/// value its condition compares.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "an unconditioned grant to the events principal",
            policy: |queue_arn, _| Some(policy(vec![statement("Allow", queue_arn, None)])),
            delivered: true,
        },
        Row {
            case: "a grant scoped by ArnEquals to the invoking rule",
            policy: |queue_arn, rule_arn| {
                Some(policy(vec![statement(
                    "Allow",
                    queue_arn,
                    Some(json!({ "ArnEquals": { "aws:SourceArn": rule_arn } })),
                )]))
            },
            delivered: true,
        },
        Row {
            case: "a grant scoped by ArnLike to every rule of this account",
            policy: |queue_arn, rule_arn| {
                let every_rule = rule_arn
                    .rsplit_once(':')
                    .map_or_else(String::new, |(account, _)| format!("{account}:rule/*"));
                Some(policy(vec![statement(
                    "Allow",
                    queue_arn,
                    Some(json!({ "ArnLike": { "aws:SourceArn": every_rule } })),
                )]))
            },
            delivered: true,
        },
        Row {
            case: "a grant scoped by StringEquals to the account the rule belongs to",
            policy: |queue_arn, _| {
                Some(policy(vec![statement(
                    "Allow",
                    queue_arn,
                    Some(json!({
                        "StringEquals": { "aws:SourceAccount": engine::EMULATOR_ACCOUNT_ID },
                    })),
                )]))
            },
            delivered: true,
        },
        Row {
            case: "no resource policy at all",
            policy: |_, _| None,
            delivered: false,
        },
        Row {
            case: "a grant scoped by ArnEquals to another rule",
            policy: |queue_arn, rule_arn| {
                let another = format!("{rule_arn}-elsewhere");
                Some(policy(vec![statement(
                    "Allow",
                    queue_arn,
                    Some(json!({ "ArnEquals": { "aws:SourceArn": another } })),
                )]))
            },
            delivered: false,
        },
        Row {
            case: "an explicit deny beside an unconditioned grant",
            policy: |queue_arn, _| {
                Some(policy(vec![
                    statement("Allow", queue_arn, None),
                    statement("Deny", queue_arn, None),
                ]))
            },
            delivered: false,
        },
        Row {
            case: "a grant of another action only",
            policy: |queue_arn, _| {
                Some(policy(vec![json!({
                    "Effect": "Allow",
                    "Principal": { "Service": EVENTS_PRINCIPAL },
                    "Action": "sqs:ReceiveMessage",
                    "Resource": queue_arn,
                })]))
            },
            delivered: false,
        },
    ]
}

/// RULE: the `Glue Job State Change` event a job run publishes when it comes to rest reaches
/// each SQS target of its rule exactly when that queue's own resource policy admits
/// `events.amazonaws.com` the send for the invoking rule, and the verdict for one target does
/// not change the verdict for any other.
#[test]
fn a_queue_targets_own_policy_decides_whether_it_receives_the_job_state_change() {
    std::thread::Builder::new()
        .name("glue-job-state-change-delivery".to_string())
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

/// Every row, as a target of a rule matching one job run's publication.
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
        .s3(
            "the script",
            "PUT",
            &format!("/{BUCKET}/{SCRIPT_KEY}"),
            SCRIPT,
        )
        .await;

    // The role the run is performed as, created and granted through IAM's own operations.
    let role_name = "glue-job-state-change-role";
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
    // The managed policy AWS publishes for a Glue job's role, attached as the recorded case
    // attaches it: the grants in force on the role are its inline ones AND its attachments.
    emulator
        .iam(
            "the role's attachment",
            "AttachRolePolicy",
            &[("RoleName", role_name), ("PolicyArn", GLUE_SERVICE_ROLE_POLICY)],
        )
        .await;

    // The queues, one per row, and the rules that target them. "A rule can have up to five
    // (5) targets associated with it at one time" (`PutTargets`), so the rows are spread over
    // as many rules as that takes, each matching the same event — and each row's policy is
    // written against the ARN of the rule whose target it is, so a grant scoped to the
    // invoking rule is scoped to the one that invokes it.
    let mut queues: Vec<(String, String)> = Vec::with_capacity(rows.len());
    for row in &rows {
        queues.push(
            emulator
                .given_queue(row.case, row.case.replace(' ', "-").as_str())
                .await,
        );
    }

    let job_name = "glue_job_state_change";
    for (group, indices) in (0..rows.len())
        .collect::<Vec<usize>>()
        .chunks(TARGETS_PER_RULE)
        .enumerate()
    {
        let rule_name = format!("glue-job-state-change-rule-{group}");
        let put = emulator
            .events(
                "the rule",
                "PutRule",
                &json!({
                    "Name": &rule_name,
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

        for index in indices {
            let (url, queue_arn) = &queues[*index];
            if let Some(document) = (rows[*index].policy)(queue_arn, &rule_arn) {
                emulator.set_policy(rows[*index].case, url, &document).await;
            }
        }
        // The targets go in with the ones whose policy WITHHOLDS the delivery first, and each
        // is named as the recorded case names them: the verdict for one target is the
        // target's own, so a delivery that a preceding refusal stopped would show here.
        let mut ordered: Vec<usize> = indices.to_vec();
        ordered.sort_by_key(|index| rows[*index].delivered);
        let targets: Vec<Value> = ordered
            .iter()
            .map(|index| {
                let id = if rows[*index].delivered { "ok" } else { "broken" };
                json!({ "Id": format!("{id}-{index}"), "Arn": &queues[*index].1 })
            })
            .collect();
        let targeted = emulator
            .events(
                "the targets",
                "PutTargets",
                &json!({ "Rule": &rule_name, "Targets": targets }),
            )
            .await;
        assert_eq!(
            targeted["FailedEntryCount"],
            json!(0),
            "setup: every queue target must be accepted, got {targeted}"
        );
    }

    // One job, one run: the publication every row is judged over.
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
    let run = emulator.run_at_rest("the run", job_name, &run_id).await;
    assert_eq!(
        run["JobRunState"].as_str(),
        Some(SUCCEEDED),
        "the run of a script that exits cleanly must come to rest in {SUCCEEDED}, got {run}"
    );

    // Each admitted delivery is waited for until it is there; the withheld ones are looked at
    // throughout and for a further window afterwards.
    let mut held: Vec<Vec<Value>> = vec![Vec::new(); rows.len()];
    let deadline = Instant::now() + DELIVERY_DEADLINE;
    loop {
        for (index, (url, _)) in queues.iter().enumerate() {
            let drained = emulator.drain(rows[index].case, url).await;
            held[index].extend(drained);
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
    let watching = Instant::now();
    while watching.elapsed() < WITHHELD_WINDOW {
        for (index, (url, _)) in queues.iter().enumerate() {
            let drained = emulator.drain(rows[index].case, url).await;
            held[index].extend(drained);
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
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
