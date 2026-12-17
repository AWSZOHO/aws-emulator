// SPDX-License-Identifier: CC0-1.0

//! WHICH trigger an execution started on an Amazon EventBridge rule's behalf carries, over
//! the wire this service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.StartPipelineExecution`).
//!
//! The rule under test: `ExecutionTrigger$triggerType` is "the type of change-detection
//! method, command, or user interaction that started a pipeline execution"
//! (`smithy_query query="shape" shape="ExecutionTrigger"`), and `CloudWatchEvent` is its
//! value for an execution an EventBridge RULE started — a rule whose target names a pipeline
//! starts it with `codepipeline:StartPipelineExecution` — with
//! `ExecutionTrigger$triggerDetail` ("detail related to the event that started a pipeline
//! execution") naming that rule. Every other start is a caller's own and keeps the
//! `StartPipelineExecution` type with the calling principal as its detail.
//!
//! WHICH credential the call presents is what says so, and nothing in the request is: the
//! calling service mints a credential for the one call and records under its access key id
//! the principal it is calling as and the resource it is calling for
//! (`service_common::service_principal_calls`, the one directory in the shared engine both
//! sides read). These rows write that record exactly as the calling service does, so what is
//! asserted is the reading this service makes of it.
//!
//! The rows differ along what the reading generalises over: whether a record is held at all,
//! which principal it names, and which resource of that principal's service it was made for
//! — a rule of the default bus, a rule of a named bus, an event bus, and a resource of
//! another service — so no single constant satisfies the table.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix OPERATIONS.md records for this service.
const TARGET_PREFIX: &str = "CodePipeline_20150709";

/// The Region every request of this suite is signed for.
const REGION: &str = "us-east-1";

/// The access key id every request of this suite presents — the id a delivery's record is
/// written under, so that record answers for these calls.
const PRESENTED_KEY_ID: &str = "AKIDEXAMPLE";

/// The service principal Amazon EventBridge invokes a rule's targets as.
const EVENTS_PRINCIPAL: &str = "events.amazonaws.com";

/// How long a record of one in-flight call stays readable — well past one in-process call,
/// as the calling service's own slack is.
const IN_FLIGHT_SLACK: Duration = Duration::from_secs(60);

/// The pipeline every row starts.
const PIPELINE: &str = "rule-started-trigger";

/// Its artifact store, the bucket its source action reads and the key in it.
const ARTIFACT_BUCKET: &str = "rule-started-trigger-artifacts";
const SOURCE_BUCKET: &str = "rule-started-trigger-source";
const SOURCE_KEY: &str = "bundle.zip";

/// The trust policy the pipeline's role carries.
const TRUST_POLICY: &str = r#"{"Version":"2012-10-17","Statement":[{"Effect":"Allow","Principal":{"Service":"codepipeline.amazonaws.com"},"Action":"sts:AssumeRole"}]}"#;

/// One emulator: this service, Amazon S3, IAM and STS over ONE shared engine, the way the
/// router mounts them — with the engine kept, because the directory the reading consults
/// lives in it.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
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
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    (router, engine)
}

/// A SigV4 credential scope naming [`PRESENTED_KEY_ID`] and `signing_name`.
///
/// Request authentication is switched off in the harness, so the signature is never
/// verified; the credential scope is the only place the signing key id appears on the wire,
/// and it is what the service reads the call's identity and its record from.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={PRESENTED_KEY_ID}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=00"
    )
}

/// Call one operation of this service and require a success.
async fn cp_ok(router: &MultiServiceRouter, case: &str, operation: &str, body: &Value) -> Value {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("codepipeline.{REGION}.amazonaws.com"))
        .header("authorization", authorization("codepipeline"))
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header("content-type", "application/x-amz-json-1.1")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the harness builds a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let answer: Value = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or(Value::Null)
    };
    assert_eq!(
        status, 200,
        "case {case:?}: {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// One path-style Amazon S3 request, answering its status.
async fn s3(router: &MultiServiceRouter, method: &str, uri: &str, body: &[u8]) -> u16 {
    let request = ::http::Request::builder()
        .method(method)
        .uri(format!("https://s3.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("s3.{REGION}.amazonaws.com"))
        .header("authorization", authorization("s3"))
        .body(bytes::Bytes::copy_from_slice(body))
        .expect("the harness builds a well-formed request");
    router.dispatch(request).await.status().as_u16()
}

/// One awsQuery call against the IAM service mounted beside this one.
async fn iam(router: &MultiServiceRouter, action: &str, params: &[(&str, &str)]) -> u16 {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in params {
        body.push('&');
        body.push_str(&crate::pipeline_lifecycle::form_encode(name));
        body.push('=');
        body.push_str(&crate::pipeline_lifecycle::form_encode(value));
    }
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "iam.amazonaws.com")
        .header("authorization", authorization("iam"))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(body))
        .expect("the harness builds a well-formed request");
    router.dispatch(request).await.status().as_u16()
}

/// Record that the request signed with [`PRESENTED_KEY_ID`] is `principal`'s own call on
/// behalf of `source_arn` — exactly what a calling service records for a call it makes
/// itself, under the credential it minted for it.
fn calling_for(engine: &Arc<engine::InMemoryEngine>, principal: &str, source_arn: &str) {
    let now = SystemTime::now();
    engine
        .state::<service_common::service_principal_calls::ServicePrincipalCalls>()
        .lock()
        .remember(
            PRESENTED_KEY_ID,
            service_common::service_principal_calls::ServicePrincipalCall {
                principal: principal.to_string(),
                source_arn: source_arn.to_string(),
                source_account: engine::emulator_account_id().to_string(),
                expires_at: now + IN_FLIGHT_SLACK,
            },
            now,
        );
}

/// Forget that record, as the calling service does as soon as its call returns: the same
/// request is then a client's own.
fn done_calling(engine: &Arc<engine::InMemoryEngine>) {
    engine
        .state::<service_common::service_principal_calls::ServicePrincipalCalls>()
        .lock()
        .forget(PRESENTED_KEY_ID);
}

/// The ARN of an IAM identity of this account.
fn identity_arn(kind: &str, name: &str) -> String {
    format!("arn:aws:iam::{}:{kind}/{name}", engine::emulator_account_id())
}

/// The declaration every row starts: one Amazon S3 source action over the object written
/// below, which is what gives a started execution a source revision to report.
fn declaration() -> Value {
    json!({
        "pipeline": {
            "name": PIPELINE,
            "roleArn": identity_arn("role", "rule-started-trigger-role"),
            "pipelineType": "V2",
            "executionMode": "PARALLEL",
            "artifactStore": {"type": "S3", "location": ARTIFACT_BUCKET},
            "stages": [
                {
                    "name": "Source",
                    "actions": [{
                        "name": "Src",
                        "actionTypeId": {
                            "category": "Source",
                            "owner": "AWS",
                            "provider": "S3",
                            "version": "1",
                        },
                        "configuration": {
                            "S3Bucket": SOURCE_BUCKET,
                            "S3ObjectKey": SOURCE_KEY,
                            "PollForSourceChanges": "false",
                        },
                        "outputArtifacts": [{"name": "Bundle"}],
                    }],
                },
                {
                    "name": "Approve",
                    "actions": [{
                        "name": "Review",
                        "actionTypeId": {
                            "category": "Approval",
                            "owner": "AWS",
                            "provider": "Manual",
                            "version": "1",
                        },
                    }],
                },
            ],
        }
    })
}

/// The `trigger` the summary of `execution` reports.
async fn trigger_of(router: &MultiServiceRouter, case: &str, execution: &str) -> Value {
    let listed = cp_ok(
        router,
        case,
        "ListPipelineExecutions",
        &json!({"pipelineName": PIPELINE}),
    )
    .await;
    listed["pipelineExecutionSummaries"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .find(|summary| summary["pipelineExecutionId"] == json!(execution))
        .map(|summary| summary["trigger"].clone())
        .unwrap_or_else(|| panic!("case {case:?}: {execution} is not among the listed executions"))
}

/// What the call presents, and the trigger the execution it starts must carry.
struct Row {
    case: &'static str,
    /// The record held for this call, as `(principal, source ARN)`; `None` holds none, which
    /// is a client's own call.
    calling_as: Option<(&'static str, &'static str)>,
    /// The `triggerDetail` the started execution must report, or `None` where the detail is
    /// the calling principal rather than a resource this row names.
    rule_arn: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "an EventBridge rule's own target invocation",
        calling_as: Some((
            EVENTS_PRINCIPAL,
            "arn:aws:events:us-east-1:000000000000:rule/deploy-on-write",
        )),
        rule_arn: Some("arn:aws:events:us-east-1:000000000000:rule/deploy-on-write"),
    },
    Row {
        case: "a rule of a bus other than the default one",
        calling_as: Some((
            EVENTS_PRINCIPAL,
            "arn:aws:events:us-east-1:000000000000:rule/releases/on-bundle-write",
        )),
        rule_arn: Some("arn:aws:events:us-east-1:000000000000:rule/releases/on-bundle-write"),
    },
    Row {
        case: "the EventBridge principal calling for a bus rather than a rule",
        calling_as: Some((
            EVENTS_PRINCIPAL,
            "arn:aws:events:us-east-1:000000000000:event-bus/default",
        )),
        rule_arn: None,
    },
    Row {
        case: "another service's own call for a rule-shaped resource",
        calling_as: Some((
            "codestar-notifications.amazonaws.com",
            "arn:aws:events:us-east-1:000000000000:rule/deploy-on-write",
        )),
        rule_arn: None,
    },
    Row {
        case: "a client's own call, for which no record is held",
        calling_as: None,
        rule_arn: None,
    },
];

/// RULE: an execution an EventBridge rule's target invocation started reports
/// `CloudWatchEvent` and names that rule; every other start reports
/// `StartPipelineExecution` and names the calling principal.
#[tokio::test]
async fn a_rule_started_execution_reports_the_rule_that_started_it() {
    let (router, engine) = emulator();

    assert_eq!(
        iam(
            &router,
            "CreateRole",
            &[
                ("RoleName", "rule-started-trigger-role"),
                ("AssumeRolePolicyDocument", TRUST_POLICY),
            ],
        )
        .await,
        200,
        "setup: the pipeline's role must be created"
    );
    for bucket in [SOURCE_BUCKET, ARTIFACT_BUCKET] {
        assert_eq!(
            s3(&router, "PUT", &format!("/{bucket}"), b"").await,
            200,
            "setup: CreateBucket({bucket}) must succeed"
        );
    }
    assert_eq!(
        s3(
            &router,
            "PUT",
            &format!("/{SOURCE_BUCKET}?versioning"),
            b"<VersioningConfiguration xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
              <Status>Enabled</Status></VersioningConfiguration>",
        )
        .await,
        200,
        "setup: the source bucket's versions must be kept"
    );
    assert_eq!(
        s3(
            &router,
            "PUT",
            &format!("/{SOURCE_BUCKET}/{SOURCE_KEY}"),
            b"the bundle",
        )
        .await,
        200,
        "setup: the source object must be written"
    );
    cp_ok(&router, "setup", "CreatePipeline", &declaration()).await;

    for row in ROWS {
        let case = row.case;
        match row.calling_as {
            Some((principal, source_arn)) => calling_for(&engine, principal, source_arn),
            None => done_calling(&engine),
        }
        let started = cp_ok(
            &router,
            case,
            "StartPipelineExecution",
            &json!({"name": PIPELINE}),
        )
        .await;
        done_calling(&engine);
        let execution = started["pipelineExecutionId"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: the start reports no id: {started}"))
            .to_string();

        let trigger = trigger_of(&router, case, &execution).await;
        let trigger_type = trigger["triggerType"].as_str().unwrap_or_default();
        let detail = trigger["triggerDetail"].as_str().unwrap_or_default();
        match row.rule_arn {
            Some(rule_arn) => {
                assert_eq!(
                    trigger_type, "CloudWatchEvent",
                    "case {case:?}: expected the rule-started trigger type, got {trigger}"
                );
                assert_eq!(
                    detail, rule_arn,
                    "case {case:?}: expected the rule to be named as the detail, got {trigger}"
                );
            }
            None => {
                assert_eq!(
                    trigger_type, "StartPipelineExecution",
                    "case {case:?}: expected a caller's own start, got {trigger}"
                );
                assert!(
                    detail.starts_with("arn:aws:iam::") || detail.starts_with("arn:aws:sts::"),
                    "case {case:?}: expected the calling principal as the detail, got {trigger}"
                );
            }
        }
    }
}
