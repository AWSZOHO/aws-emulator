// SPDX-License-Identifier: CC0-1.0

//! A write into an EventBridge-enabled bucket starts the pipeline an EventBridge rule
//! targets, on the version that write created.
//!
//! RULE: a rule whose target `Arn` names a CodePipeline pipeline and whose `RoleArn` grants
//! `codepipeline:StartPipelineExecution` on it starts ONE execution of that pipeline for every
//! event its `EventPattern` matches, and an execution a rule started is recorded with
//! `trigger.triggerType` `CloudWatchEvent` and `trigger.triggerDetail` naming the rule that
//! started it (`ExecutionTrigger$triggerDetail`, "detail related to the event that started a
//! pipeline execution"), sourcing the revision its sources hold at that instant — which for an
//! `AWS/S3` source over a versioned bucket is the object version the write created.
//!
//! Amazon S3, EventBridge, IAM and the token service are mounted beside this service on ONE
//! shared engine, exactly as `core/router` assembles them, because every hop of the chain is a
//! different service's: the event is Amazon S3's, the pattern match and the handover
//! EventBridge's, the role and its grant IAM's, and the execution, its trigger and its source
//! revision this service's. [`super::rule_started_execution_trigger`] pins the READING of who
//! started an execution on its own, over a table of recorded calls; this suite is the one that
//! drives the whole chain a client wires up.
//!
//! The rows differ along what the rule generalises over: WHICH key the pattern names and
//! whether the write lands on it, HOW MANY matching writes follow one another, whether those
//! writes carry bytes of their own, and whether they are made one at a time or in a burst —
//! each of which must start its own execution, while a write the pattern does not name starts
//! none. Every row also writes once more after the pipeline has been UPDATED from its own
//! `GetPipeline` output, because a rule's target is the pipeline rather than one version of its
//! declaration.

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix OPERATIONS.md records for this service.
const TARGET_PREFIX: &str = "CodePipeline_20150709";

/// The Region every request of this suite is signed for.
const REGION: &str = "us-east-1";

/// The access key id every request presents: the account's own published credential.
const ACCOUNT_KEY: &str = "AKIDEXAMPLE";

/// The `source` and `detail-type` of the event a write into an EventBridge-enabled bucket
/// publishes, spelled out here rather than imported from another crate, so a wrong constant in
/// the implementation cannot make this suite pass.
const S3_SOURCE: &str = "aws.s3";
const OBJECT_CREATED: &str = "Object Created";

/// The `ExecutionTrigger$triggerType` an execution an EventBridge rule started carries
/// (`com.amazonaws.codepipeline#TriggerType`).
const TRIGGER_CLOUDWATCH_EVENT: &str = "CloudWatchEvent";

/// The S3 document namespace a notification or versioning configuration is written in.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The output artifact the source action produces, and the source action's own name.
const ARTIFACT: &str = "Bundle";
const SOURCE_ACTION: &str = "Src";

/// How long a wait looks for the execution the chain owes, and how often it looks again.
/// Generous: no row measures a deadline, only the outcome.
const DEADLINE: Duration = Duration::from_secs(90);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// How long a row keeps looking before concluding that a write the rule's pattern does not
/// name started nothing: longer than any matched delivery above took to arrive.
const QUIET_SPAN: Duration = Duration::from_secs(3);

/// The trust policies the two roles carry.
const PIPELINE_TRUST: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"codepipeline.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;
const EVENTS_TRUST: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"events.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// One answer: the status, the response headers that matter and the body as text.
struct Answer {
    status: u16,
    version_id: Option<String>,
    body: String,
}

/// One emulator: this service, Amazon S3, EventBridge, IAM and the token service over ONE
/// shared engine, the way the router mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_codepipeline_codepipeline_20150709::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_s3_amazons3::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router.register_service(
        service_com_amazonaws_eventbridge_awsevents::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 credential scope naming [`ACCOUNT_KEY`] and `signing_name`.
///
/// Request authentication is switched off in the harness, so the signature is never verified;
/// the credential scope is the only place the signing key id appears on the wire.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=00"
    )
}

/// One request against the service whose signing name is `signing_name`, which is what routes
/// it.
async fn send(
    router: &MultiServiceRouter,
    signing_name: &str,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
    body: Vec<u8>,
) -> Answer {
    let host = format!("{signing_name}.{REGION}.amazonaws.com");
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{uri}"))
        .header("host", host)
        .header("authorization", authorization(signing_name));
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = builder
        .body(bytes::Bytes::from(body))
        .expect("the harness builds a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let version_id = response
        .headers()
        .get("x-amz-version-id")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    Answer {
        status,
        version_id,
        body: String::from_utf8_lossy(response.body()).into_owned(),
    }
}

/// One `X-Amz-Target` RPC operation that must answer 200.
async fn rpc_ok(
    router: &MultiServiceRouter,
    case: &str,
    signing_name: &str,
    prefix: &str,
    operation: &str,
    body: &Value,
) -> Value {
    let answer = send(
        router,
        signing_name,
        "POST",
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("x-amz-target", &format!("{prefix}.{operation}")),
        ],
        body.to_string().into_bytes(),
    )
    .await;
    let parsed: Value = serde_json::from_str(&answer.body).unwrap_or(Value::Null);
    assert_eq!(
        answer.status, 200,
        "case {case:?}: {signing_name} {operation} must answer 200, got {} with {}",
        answer.status, answer.body
    );
    parsed
}

/// One CodePipeline operation that has to succeed.
async fn cp(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    rpc_ok(router, case, "codepipeline", TARGET_PREFIX, operation, body).await
}

/// One EventBridge operation that has to succeed.
async fn events(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    rpc_ok(router, case, "events", "AWSEvents", operation, body).await
}

/// One awsQuery IAM action that has to succeed, answering the XML body.
async fn iam(
    router: &MultiServiceRouter,
    case: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in params {
        body.push('&');
        body.push_str(&crate::pipeline_lifecycle::form_encode(name));
        body.push('=');
        body.push_str(&crate::pipeline_lifecycle::form_encode(value));
    }
    let answer = send(
        router,
        "iam",
        "POST",
        "/",
        &[("content-type", "application/x-www-form-urlencoded")],
        body.into_bytes(),
    )
    .await;
    assert_eq!(
        answer.status, 200,
        "case {case:?}: IAM {action} must answer 200, got {} with {}",
        answer.status, answer.body
    );
    answer.body
}

/// The text of the single `<tag>` element an awsQuery response carries.
fn xml_element(body: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let start = body
        .find(&open)
        .unwrap_or_else(|| panic!("<{tag}> is absent from {body}"));
    let rest = &body[start + open.len()..];
    let end = rest
        .find(&close)
        .unwrap_or_else(|| panic!("<{tag}> is never closed in {body}"));
    rest[..end].to_string()
}

/// A string member of a response, or a panic naming the case and what came back.
fn string(case: &str, body: &Value, pointer: &str) -> String {
    body.pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: expected {pointer} in {body}"))
        .to_string()
}

/// A bucket whose versions are kept, and (when `published` is set) whose object events are
/// published onto the account's default event bus.
async fn bucket(router: &MultiServiceRouter, case: &str, bucket: &str, published: bool) {
    let created = send(router, "s3", "PUT", &format!("/{bucket}"), &[], Vec::new()).await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateBucket({bucket}) must answer 200, got {} with {}",
        created.status, created.body
    );
    let versioning = format!(
        "<VersioningConfiguration xmlns=\"{S3_XMLNS}\"><Status>Enabled</Status>\
         </VersioningConfiguration>"
    );
    let enabled = send(
        router,
        "s3",
        "PUT",
        &format!("/{bucket}?versioning"),
        &[],
        versioning.into_bytes(),
    )
    .await;
    assert_eq!(
        enabled.status, 200,
        "case {case:?}: enabling versioning on {bucket} must answer 200, got {} with {}",
        enabled.status, enabled.body
    );
    if published {
        let notification = format!(
            "<NotificationConfiguration xmlns=\"{S3_XMLNS}\">\
             <EventBridgeConfiguration></EventBridgeConfiguration>\
             </NotificationConfiguration>"
        );
        let stored = send(
            router,
            "s3",
            "PUT",
            &format!("/{bucket}?notification"),
            &[],
            notification.into_bytes(),
        )
        .await;
        assert_eq!(
            stored.status, 200,
            "case {case:?}: enabling EventBridge notifications on {bucket} must answer 200, got \
             {} with {}",
            stored.status, stored.body
        );
    }
}

/// Write one object and answer the version the write created.
async fn put_object(
    router: &MultiServiceRouter,
    case: &str,
    bucket: &str,
    key: &str,
    body: &[u8],
) -> String {
    let written = send(
        router,
        "s3",
        "PUT",
        &format!("/{bucket}/{key}"),
        &[],
        body.to_vec(),
    )
    .await;
    assert_eq!(
        written.status, 200,
        "case {case:?}: PutObject({bucket}/{key}) must answer 200, got {} with {}",
        written.status, written.body
    );
    written
        .version_id
        .unwrap_or_else(|| panic!("case {case:?}: PutObject({bucket}/{key}) reported no version"))
}

/// Every execution of `pipeline` an EventBridge rule started, as its id paired with the
/// `triggerDetail` and the first source revision the summary reports — newest first, which is
/// the order `ListPipelineExecutions` reports them in.
async fn rule_started(
    router: &MultiServiceRouter,
    case: &str,
    pipeline: &str,
) -> Vec<(String, String, String)> {
    let listed = cp(
        router,
        case,
        "ListPipelineExecutions",
        &json!({ "pipelineName": pipeline }),
    )
    .await;
    listed["pipelineExecutionSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|summary| summary["trigger"]["triggerType"] == json!(TRIGGER_CLOUDWATCH_EVENT))
        .map(|summary| {
            (
                summary["pipelineExecutionId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                summary["trigger"]["triggerDetail"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
                summary["sourceRevisions"][0]["revisionId"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            )
        })
        .collect()
}

/// Wait until `pipeline` holds at least `wanted` rule-started executions, and answer them.
async fn await_rule_started(
    router: &MultiServiceRouter,
    case: &str,
    pipeline: &str,
    wanted: usize,
) -> Vec<(String, String, String)> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let started = rule_started(router, case, pipeline).await;
        if started.len() >= wanted {
            return started;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {wanted} execution(s) of {pipeline} started by the rule, got \
             {started:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Wait until the source action of `execution` has reported an outcome, which is what puts that
/// run past the stage that READS the object and into the stage after it.
async fn await_source_reported(
    router: &MultiServiceRouter,
    case: &str,
    pipeline: &str,
    execution: &str,
) {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = cp(
            router,
            case,
            "ListActionExecutions",
            &json!({
                "pipelineName": pipeline,
                "filter": { "pipelineExecutionId": execution },
            }),
        )
        .await;
        let details = listed["actionExecutionDetails"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let reported = details.iter().any(|detail| {
            detail["actionName"] == json!(SOURCE_ACTION)
                && detail["status"]
                    .as_str()
                    .is_some_and(|status| status != "InProgress")
        });
        if reported {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the source action of {execution} never reported an outcome; last saw \
             {details:#?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// A pipeline reading one versioned S3 object, with an approval stage after the source so the
/// run is still in flight while a row reads it.
fn declaration(name: &str, role_arn: &str, artifacts: &str, bucket: &str, key: &str) -> Value {
    json!({
        "pipeline": {
            "name": name,
            "roleArn": role_arn,
            "pipelineType": "V2",
            "executionMode": "PARALLEL",
            "artifactStore": { "type": "S3", "location": artifacts },
            "stages": [
                {
                    "name": "Source",
                    "actions": [{
                        "name": SOURCE_ACTION,
                        "actionTypeId": {
                            "category": "Source", "owner": "AWS", "provider": "S3",
                            "version": "1",
                        },
                        "configuration": {
                            "S3Bucket": bucket,
                            "S3ObjectKey": key,
                            "PollForSourceChanges": "false",
                        },
                        "outputArtifacts": [{ "name": ARTIFACT }],
                        "runOrder": 1,
                    }],
                },
                {
                    "name": "Approve",
                    "actions": [{
                        "name": "Review",
                        "actionTypeId": {
                            "category": "Approval", "owner": "AWS", "provider": "Manual",
                            "version": "1",
                        },
                        "runOrder": 1,
                    }],
                },
            ],
        },
    })
}

/// What one row writes and what the rule's pattern names.
struct Row {
    case: &'static str,
    /// The key the pipeline sources and the rule's pattern names.
    key: &'static str,
    /// How many matching writes the row makes after the rule is wired.
    writes: usize,
    /// Whether each of those writes carries bytes of its own. `false` writes the SAME bytes
    /// every time, which is what a release pipeline re-uploading an unchanged bundle does: a
    /// write is a new version of the object whatever it carries, so it owes its own event and
    /// its own execution.
    distinct_bodies: bool,
    /// Whether the row makes every write BEFORE it waits for any execution. A burst is what a
    /// client uploading repeatedly without watching the pipeline produces, and every write of
    /// it still owes its own event and its own execution.
    burst: bool,
    /// A key the rule's pattern does NOT name, written last: it must start nothing.
    unmatched: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "one write of the source key after the rule is wired",
        key: "release/bundle.zip",
        writes: 1,
        distinct_bodies: true,
        burst: false,
        unmatched: "release/other.zip",
    },
    Row {
        case: "three writes of the source key, each its own version",
        key: "build/app.zip",
        writes: 3,
        distinct_bodies: true,
        burst: false,
        unmatched: "build/unwatched.zip",
    },
    Row {
        case: "two writes of the source key carrying the same bytes",
        key: "dist/unchanged.zip",
        writes: 2,
        distinct_bodies: false,
        burst: false,
        unmatched: "dist/elsewhere.zip",
    },
    Row {
        case: "five writes of the source key made one after another, unwatched",
        key: "burst/app.zip",
        writes: 5,
        distinct_bodies: true,
        burst: true,
        unmatched: "burst/unwatched.zip",
    },
];

/// RULE: every matched object event starts one execution of the rule's pipeline target, carried
/// on the version the write created and recorded as started by that rule.
#[tokio::test]
async fn every_matched_object_event_starts_the_rules_pipeline() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let router = emulator();
        let source = format!("s3-rule-source-{index}");
        let artifacts = format!("s3-rule-artifacts-{index}");
        let pipeline = format!("s3-rule-pipeline-{index}");
        let rule = format!("s3-rule-{index}");

        bucket(&router, case, &source, true).await;
        bucket(&router, case, &artifacts, false).await;
        put_object(&router, case, &source, row.key, b"the first bundle").await;

        let pipeline_role = xml_element(
            &iam(
                &router,
                case,
                "CreateRole",
                &[
                    ("RoleName", &format!("{pipeline}-role")),
                    ("AssumeRolePolicyDocument", PIPELINE_TRUST),
                ],
            )
            .await,
            "Arn",
        );
        cp(
            &router,
            case,
            "CreatePipeline",
            &declaration(&pipeline, &pipeline_role, &artifacts, &source, row.key),
        )
        .await;
        let read = cp(&router, case, "GetPipeline", &json!({ "name": &pipeline })).await;
        let pipeline_arn = string(case, &read, "/metadata/pipelineArn");

        // The role EventBridge makes the target's call as: trusted by the events service
        // principal and granting `codepipeline:StartPipelineExecution` on this pipeline.
        let events_role = xml_element(
            &iam(
                &router,
                case,
                "CreateRole",
                &[
                    ("RoleName", &format!("{rule}-role")),
                    ("AssumeRolePolicyDocument", EVENTS_TRUST),
                ],
            )
            .await,
            "Arn",
        );
        iam(
            &router,
            case,
            "PutRolePolicy",
            &[
                ("RoleName", &format!("{rule}-role")),
                ("PolicyName", "start-the-pipeline"),
                (
                    "PolicyDocument",
                    &json!({
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Action": "codepipeline:StartPipelineExecution",
                            "Resource": &pipeline_arn,
                        }],
                    })
                    .to_string(),
                ),
            ],
        )
        .await;

        let put = events(
            &router,
            case,
            "PutRule",
            &json!({
                "Name": &rule,
                "State": "ENABLED",
                "EventPattern": json!({
                    "source": [S3_SOURCE],
                    "detail-type": [OBJECT_CREATED],
                    "detail": {
                        "bucket": { "name": [&source] },
                        "object": { "key": [row.key] },
                    },
                }).to_string(),
            }),
        )
        .await;
        let rule_arn = string(case, &put, "/RuleArn");
        let targeted = events(
            &router,
            case,
            "PutTargets",
            &json!({
                "Rule": &rule,
                "Targets": [{
                    "Id": "pipeline",
                    "Arn": &pipeline_arn,
                    "RoleArn": &events_role,
                }],
            }),
        )
        .await;
        assert_eq!(
            targeted["FailedEntryCount"],
            json!(0),
            "case {case:?}: the pipeline target must be accepted, got {targeted}"
        );

        // Every matched write, each landing its own version of the same key. Unless the row is
        // a burst, the next write is made only once the run the previous one started has READ
        // its source and moved past that stage, which is where a client making a series of
        // uploads is.
        let mut written: Vec<String> = Vec::new();
        for attempt in 0..row.writes {
            let body = match row.distinct_bodies {
                true => format!("bundle {attempt}"),
                false => "the unchanged bundle".to_string(),
            };
            let version = put_object(&router, case, &source, row.key, body.as_bytes()).await;
            written.push(version);
            if !row.burst {
                let started = await_rule_started(&router, case, &pipeline, written.len()).await;
                if let Some((id, _, _)) = started.first() {
                    await_source_reported(&router, case, &pipeline, id).await;
                }
            }
        }

        let started = await_rule_started(&router, case, &pipeline, written.len()).await;
        assert_eq!(
            started.len(),
            written.len(),
            "case {case:?}: expected one rule-started execution per matched write, got {started:?}"
        );

        // Each one is its own execution, started by THIS rule, on a version the writes created.
        // An execution sources the version its source action holds when the execution STARTS, so
        // a row that waits for each run before writing again pins one execution per version,
        // while a BURST — whose writes land while earlier events are still being carried — pins
        // the runs it starts to the versions standing at their own starts, the newest of them to
        // the newest version.
        let revisions: Vec<String> = started
            .iter()
            .map(|(_, _, revision)| revision.clone())
            .collect();
        for revision in &revisions {
            assert!(
                written.contains(revision),
                "case {case:?}: every rule-started execution must source a version these writes \
                 created, got {revisions:?} for {written:?}"
            );
        }
        if row.burst {
            assert_eq!(
                revisions.first().map(String::as_str),
                written.last().map(String::as_str),
                "case {case:?}: the last run started must source the last version written, got \
                 {revisions:?} for {written:?}"
            );
        } else {
            let mut sourced = revisions.clone();
            sourced.sort();
            let mut expected = written.clone();
            expected.sort();
            assert_eq!(
                sourced, expected,
                "case {case:?}: expected the rule-started executions to source the versions the \
                 writes created, got {started:?}"
            );
        }
        let mut ids: Vec<String> = started.iter().map(|(id, _, _)| id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(
            ids.len(),
            started.len(),
            "case {case:?}: every matched write must start its OWN execution, got {started:?}"
        );
        for (id, detail, _) in &started {
            assert!(
                detail.contains(rule.as_str()) || detail == &rule_arn,
                "case {case:?}: execution {id} must name the rule that started it, got {detail:?}"
            );
        }

        // Each execution reports the artifact revision of its own source output.
        for (id, _, revision) in &started {
            let got = cp(
                &router,
                case,
                "GetPipelineExecution",
                &json!({ "pipelineName": &pipeline, "pipelineExecutionId": id }),
            )
            .await;
            let named: Vec<(String, String)> = got["pipelineExecution"]["artifactRevisions"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|entry| {
                    (
                        entry["name"].as_str().unwrap_or_default().to_string(),
                        entry["revisionId"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect();
            assert_eq!(
                named,
                vec![(ARTIFACT.to_string(), revision.clone())],
                "case {case:?}: execution {id} must report its source artifact at {revision}, got \
                 {got}"
            );
        }

        // The chain outlives a pipeline UPDATE: the declaration is written back exactly as
        // `GetPipeline` reports it, with the metadata that read adds stripped off, and the next
        // matched write still starts an execution of the updated pipeline.
        let read_back = cp(&router, case, "GetPipeline", &json!({ "name": &pipeline })).await;
        cp(
            &router,
            case,
            "UpdatePipeline",
            &json!({ "pipeline": read_back["pipeline"].clone() }),
        )
        .await;
        let after_update = put_object(
            &router,
            case,
            &source,
            row.key,
            match row.distinct_bodies {
                true => b"the bundle after the update".as_slice(),
                false => b"the unchanged bundle".as_slice(),
            },
        )
        .await;
        let updated = await_rule_started(&router, case, &pipeline, started.len() + 1).await;
        assert!(
            updated
                .iter()
                .any(|(_, _, revision)| revision == &after_update),
            "case {case:?}: the write made after the pipeline update must start an execution on \
             {after_update:?}, got {updated:?}"
        );

        // The negative half: a write the pattern does not name starts nothing at all. The
        // pipeline is looked at again and again over a window longer than any matched delivery
        // above took, so an execution that arrived late would still be caught.
        put_object(&router, case, &source, row.unmatched, b"an unwatched object").await;
        let quiet_until = Instant::now() + QUIET_SPAN;
        while Instant::now() < quiet_until {
            let after = rule_started(&router, case, &pipeline).await;
            assert_eq!(
                after.len(),
                updated.len(),
                "case {case:?}: a write of {:?} matches nothing, so it must start no execution, \
                 got {after:?}",
                row.unmatched
            );
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}
