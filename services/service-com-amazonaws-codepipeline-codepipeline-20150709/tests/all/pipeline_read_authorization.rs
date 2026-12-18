// SPDX-License-Identifier: CC0-1.0

//! Who may READ a pipeline: every call that reports a named pipeline's definition, its
//! state or its execution history is the action `codepipeline:<OperationName>` on THAT
//! pipeline's ARN, so the identity-based policies in force on the calling principal decide
//! it — end to end over the wire this service speaks (`awsJson1_1`, `POST /` with
//! `X-Amz-Target: CodePipeline_20150709.<Operation>`), with IAM and the token service
//! mounted beside it on ONE engine, the way `core/router` assembles them.
//!
//! * [`every_read_that_addresses_a_pipeline_is_authorized_on_that_pipeline`] — the rows
//!   vary the OPERATION (every read that names one pipeline) and the STATEMENT in force
//!   (no grant for this service at all, a grant on the pipeline the call names, a grant on
//!   a SIBLING pipeline only, a wildcard over the account's pipelines, a wildcard over the
//!   service's actions, and an explicit deny beside a full grant). A call no readable
//!   document allows is refused with `AccessDeniedException` (HTTP 400) and reports nothing
//!   of the pipeline.
//! * [`a_read_is_decided_before_the_pipeline_is_resolved`] — IAM decides before the service
//!   resolves what the request names, so a caller holding no grant reads the same refusal
//!   whether or not that pipeline exists, while the account's own credential is told it
//!   does not.
//!
//! The identity is created and assumed through IAM's and the token service's OWN wire paths
//! (`CreateRole`, `PutRolePolicy`, `AssumeRole`), so the documents the decision reads are
//! the ones a client would have written, and the principal a refusal names is the one
//! `sts:GetCallerIdentity` reports for the session.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix OPERATIONS.md records for this service.
const TARGET_PREFIX: &str = "CodePipeline_20150709";

/// The Region every call of this suite is signed for, and so the Region of the ARN a
/// decision is taken about.
const REGION: &str = "us-west-2";

/// The access key id the account's own administrative calls present: neither IAM nor the
/// token service holds a record of it, so it resolves to the account's own published
/// credential, which no identity-based policy constrains.
const ACCOUNT_KEY: &str = "AKIDEXAMPLE";

/// The pipeline every row addresses, and the SIBLING pipeline a scoped statement names
/// instead — the two pipelines of one account a least-privilege policy tells apart.
const PIPELINE: &str = "orders-release";
const SIBLING: &str = "payments-release";

/// A pipeline name no call of this suite creates.
const ABSENT: &str = "never-created";

/// The role every accepted declaration names.
const EXECUTION_ROLE: &str = "cp-execution-role";

/// The role the caller's policies are attached to, the session it is assumed under, and the
/// name of its inline policy.
const CALLER_ROLE: &str = "pipeline-reader";
const SESSION_NAME: &str = "probe";
const POLICY_NAME: &str = "scoped";

/// The wire error code of an authorization refusal.
const ACCESS_DENIED: &str = "AccessDeniedException";

/// This service, IAM and the token service over ONE shared engine.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // Nothing is signed: the `Authorization` header carries only the credential scope,
    // which is where a service reads the Region and the caller's access key id.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_codepipeline_codepipeline_20150709::EmulatedService::new(Arc::clone(
            &engine,
        )),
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

/// The emulator's account id, which every ARN below carries.
fn account() -> String {
    ::engine::emulator_account_id().to_string()
}

/// The ARN of the pipeline `name`, the form this service mints and reports as
/// `PipelineMetadata$pipelineArn`.
fn pipeline_arn(name: &str) -> String {
    format!("arn:aws:codepipeline:{REGION}:{}:{name}", account())
}

/// The ARN of the IAM role `name`.
fn role_arn(name: &str) -> String {
    format!("arn:aws:iam::{}:role/{name}", account())
}

/// A SigV4 credential scope naming `access_key_id` and `signing_name`, in [`REGION`].
fn authorization(access_key_id: &str, signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host;x-amz-date, Signature=00"
    )
}

/// One call of this service, presented as signed by `access_key_id`.
async fn call_signed_by(
    router: &MultiServiceRouter,
    access_key_id: &str,
    operation: &str,
    body: &Value,
) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("codepipeline.{REGION}.amazonaws.com"))
        .header("authorization", authorization(access_key_id, "codepipeline"))
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header("content-type", "application/x-amz-json-1.1")
        .body(bytes::Bytes::from(body.to_string()))
        .expect("the harness builds a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload).unwrap_or_else(|error| {
            panic!("{operation}: response body is not JSON ({error}): {payload:?}")
        })
    };
    (status, parsed)
}

/// One call the account's own credential makes, which must be served.
async fn ok(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let (status, answer) = call_signed_by(router, ACCOUNT_KEY, operation, body).await;
    assert_eq!(
        status, 200,
        "{operation} by the account's own credential: expected HTTP 200, got {status} with \
         {answer}"
    );
    answer
}

/// One awsQuery call against the service whose signing name is `signing_name`, as its
/// status and raw body.
async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    parameters: &[(&str, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in parameters {
        body.push('&');
        body.push_str(name);
        body.push('=');
        // The one form encoder this test binary owns, rather than a second copy.
        body.push_str(&crate::pipeline_lifecycle::form_encode(value));
    }
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.amazonaws.com"))
        .header("authorization", authorization(ACCOUNT_KEY, signing_name))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(bytes::Bytes::from(body))
        .expect("the harness builds a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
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

/// A trust policy admitting `principal`, stated as a trust document names one — all
/// `CreateRole` asks of one.
fn trust_policy(principal: Value) -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": principal,
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string()
}

/// Create the IAM role `name`, trusting `principal`.
async fn create_role(router: &MultiServiceRouter, name: &str, principal: Value) {
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", trust_policy(principal)),
        ],
    )
    .await;
    assert_eq!(status, 200, "CreateRole {name} answered {status} {body}");
}

/// Create the role a pipeline declaration names, which this service has to be able to
/// assume, and the role the caller's policies hang on, which the ACCOUNT assumes.
async fn create_roles(router: &MultiServiceRouter) {
    create_role(
        router,
        EXECUTION_ROLE,
        json!({ "Service": "codepipeline.amazonaws.com" }),
    )
    .await;
    create_role(
        router,
        CALLER_ROLE,
        json!({ "AWS": format!("arn:aws:iam::{}:root", account()) }),
    )
    .await;
}

/// Assume [`CALLER_ROLE`] through the token service, answering `(access key id, the
/// principal ARN the session speaks for)` — the identity a refusal names.
async fn assume_caller_role(router: &MultiServiceRouter) -> (String, String) {
    let (status, body) = query(
        router,
        "sts",
        "2011-06-15",
        "AssumeRole",
        &[
            ("RoleArn", role_arn(CALLER_ROLE)),
            ("RoleSessionName", SESSION_NAME.to_string()),
        ],
    )
    .await;
    assert_eq!(status, 200, "AssumeRole answered {status} {body}");
    (
        xml_element(&body, "AccessKeyId"),
        xml_element(&body, "Arn"),
    )
}

/// Make `policy` the caller role's whole inline policy from now on.
async fn put_caller_policy(router: &MultiServiceRouter, case: &str, policy: &Value) {
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", CALLER_ROLE.to_string()),
            ("PolicyName", POLICY_NAME.to_string()),
            ("PolicyDocument", policy.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy answered {status} {body}"
    );
}

/// An identity-based document holding `statements`.
fn document(statements: Vec<Value>) -> Value {
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// One identity-based statement: `effect` on `action` over `resource`.
fn statement(effect: &str, action: &str, resource: &str) -> Value {
    json!({ "Effect": effect, "Action": action, "Resource": resource })
}

/// The declaration of the pipeline `name`: three stages, every action `Custom`-owned so no
/// action's work runs while a case is asserting about a read.
fn declaration(name: &str) -> Value {
    json!({
        "name": name,
        "roleArn": role_arn(EXECUTION_ROLE),
        "artifactStore": {"type": "S3", "location": "my-bucket"},
        "stages": [
            {
                "name": "Source",
                "actions": [{
                    "name": "Src",
                    "actionTypeId": {
                        "category": "Source", "owner": "Custom",
                        "provider": "MySource", "version": "1",
                    },
                    "outputArtifacts": [{"name": "SourceOut"}],
                }],
            },
            {
                "name": "Build",
                "actions": [{
                    "name": "Compile",
                    "actionTypeId": {
                        "category": "Build", "owner": "Custom",
                        "provider": "MyBuilder", "version": "1",
                    },
                    "inputArtifacts": [{"name": "SourceOut"}],
                }],
            },
            {
                "name": "Deploy",
                "actions": [{
                    "name": "Ship",
                    "actionTypeId": {
                        "category": "Deploy", "owner": "Custom",
                        "provider": "MyDeployer", "version": "1",
                    },
                    "inputArtifacts": [{"name": "SourceOut"}],
                }],
            },
        ],
    })
}

/// The wire error code of a failure body (`__type` on awsJson), without its namespace.
fn error_code(body: &Value) -> &str {
    body.get("__type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .rsplit('#')
        .next()
        .unwrap_or_default()
}

/// The message a failure body carries.
fn message(body: &Value) -> &str {
    body.get("message")
        .or_else(|| body.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// What the policies in force make of one call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// The call is served.
    Served,
    /// Nothing readable in force allowed it.
    NoGrant,
    /// An explicit deny in the caller's identity-based policy refused it.
    ExplicitDeny,
}

impl Outcome {
    /// The sentence this outcome carries for `principal` asking for `action` on `resource`,
    /// composed here rather than imported from the implementation.
    fn message(self, principal: &str, action: &str, resource: &str) -> String {
        let reason = match self {
            Self::Served => return String::new(),
            Self::NoGrant => {
                format!("because no identity-based policy allows the {action} action")
            }
            Self::ExplicitDeny => "with an explicit deny in an identity-based policy".to_string(),
        };
        format!(
            "User: {principal} is not authorized to perform: {action} on resource: {resource} \
             {reason}"
        )
    }
}

/// Assert `answered` is exactly the refusal `outcome` states for `action` on `resource`.
fn assert_refused(
    case: &str,
    status: u16,
    answered: &Value,
    outcome: Outcome,
    principal: &str,
    action: &str,
    resource: &str,
) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected the call to be refused, got {status} with {answered}"
    );
    let code = error_code(answered);
    assert_eq!(
        code, ACCESS_DENIED,
        "case {case:?}: expected the code {ACCESS_DENIED}, got {code:?} in {answered}"
    );
    let expected = outcome.message(principal, action, resource);
    let reported = message(answered);
    assert_eq!(
        reported, expected,
        "case {case:?}: expected {expected:?}, got {reported:?}"
    );
}

/// Which statement a row puts in force. The resource each one names is filled in per row,
/// so one description covers every operation the row is run for.
enum Statements {
    /// Grants naming ANOTHER service's actions only — the least-privilege role of a caller
    /// given log permissions and nothing else.
    LogsOnly,
    /// An `Allow` for the call's own action on the named resource.
    AllowOn(fn(&str) -> String),
    /// An `Allow` for every action of this service on the named resource.
    AllowEveryActionOn(fn(&str) -> String),
    /// An `Allow` for the call's own action on every resource, plus an explicit `Deny` for
    /// it on the pipeline the call names.
    AllowAndDeny,
}

/// The statements a row puts in force, given the pipeline the CALL addresses and the
/// action it performs.
fn statements_of(statements: &Statements, addressed: &str, action: &str) -> Vec<Value> {
    match statements {
        Statements::LogsOnly => vec![statement("Allow", "logs:PutLogEvents", "*")],
        Statements::AllowOn(named) => vec![statement("Allow", action, &named(addressed))],
        Statements::AllowEveryActionOn(named) => {
            vec![statement("Allow", "codepipeline:*", &named(addressed))]
        }
        Statements::AllowAndDeny => vec![
            statement("Allow", "codepipeline:*", "*"),
            statement("Deny", action, &pipeline_arn(addressed)),
        ],
    }
}

/// RULE: a call that reports a named pipeline's definition, state or execution history is
/// the action `codepipeline:<OperationName>` on THAT pipeline's ARN, so the identity-based
/// policies in force on the calling principal decide it; one no readable document allows is
/// refused with `AccessDeniedException` naming the principal, the action and the pipeline,
/// and reports nothing of the pipeline.
#[tokio::test]
async fn every_read_that_addresses_a_pipeline_is_authorized_on_that_pipeline() {
    let router = emulator();
    create_roles(&router).await;
    for name in [PIPELINE, SIBLING] {
        ok(&router, "CreatePipeline", &json!({"pipeline": declaration(name)})).await;
    }
    // An execution of each pipeline, so the execution reads of a SERVED row address one
    // that exists rather than one nothing minted.
    let executions: Vec<(&str, String)> = {
        let mut found = Vec::new();
        for name in [PIPELINE, SIBLING] {
            let listed = ok(
                &router,
                "ListPipelineExecutions",
                &json!({"pipelineName": name}),
            )
            .await;
            let id = listed["pipelineExecutionSummaries"][0]["pipelineExecutionId"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!("the creation of {name} started a run to read back, got {listed}")
                })
                .to_string();
            found.push((name, id));
        }
        found
    };
    let (session_key, principal) = assume_caller_role(&router).await;

    // (case, the statements in force, the outcome). The rows span what the rule generalises
    // over: whether the principal holds a grant for this service at all, whether the grant
    // names the pipeline the call addresses or only its SIBLING, how widely the resource is
    // spelled, whether the action is the call's own or a wildcard, and an explicit deny.
    let rows: Vec<(&str, Statements, Outcome)> = vec![
        (
            "a role granting only another service",
            Statements::LogsOnly,
            Outcome::NoGrant,
        ),
        (
            "a grant for this call on the pipeline it addresses",
            Statements::AllowOn(pipeline_arn),
            Outcome::Served,
        ),
        (
            "a grant for this call on the SIBLING pipeline only",
            Statements::AllowOn(sibling_of),
            Outcome::NoGrant,
        ),
        (
            "a grant for this call on every pipeline of the account",
            Statements::AllowOn(|_| format!("arn:aws:codepipeline:{REGION}:{}:*", account())),
            Outcome::Served,
        ),
        (
            "a grant for every action of this service on the pipeline",
            Statements::AllowEveryActionOn(pipeline_arn),
            Outcome::Served,
        ),
        (
            "a grant for every action of this service on the SIBLING only",
            Statements::AllowEveryActionOn(sibling_of),
            Outcome::NoGrant,
        ),
        (
            "an explicit deny beside a full grant",
            Statements::AllowAndDeny,
            Outcome::ExplicitDeny,
        ),
    ];

    for (pipeline, execution) in &executions {
        // Every read that names ONE pipeline, each addressing this row's pipeline.
        let calls: Vec<(&str, Value)> = vec![
            ("GetPipeline", json!({"name": pipeline})),
            ("GetPipelineState", json!({"name": pipeline})),
            (
                "GetPipelineExecution",
                json!({"pipelineName": pipeline, "pipelineExecutionId": execution}),
            ),
            (
                "ListPipelineExecutions",
                json!({"pipelineName": pipeline}),
            ),
            ("ListActionExecutions", json!({"pipelineName": pipeline})),
            ("ListRuleExecutions", json!({"pipelineName": pipeline})),
        ];
        for (operation, body) in &calls {
            let action = format!("codepipeline:{operation}");
            let resource = pipeline_arn(pipeline);
            for (row, statements, outcome) in &rows {
                let case = format!("{operation} on {pipeline}: {row}");
                put_caller_policy(
                    &router,
                    &case,
                    &document(statements_of(statements, pipeline, &action)),
                )
                .await;
                let (status, answered) =
                    call_signed_by(&router, &session_key, operation, body).await;
                if *outcome == Outcome::Served {
                    assert_eq!(
                        status, 200,
                        "case {case:?}: expected the call to be served, got {status} with \
                         {answered}"
                    );
                    continue;
                }
                assert_refused(
                    &case,
                    status,
                    &answered,
                    *outcome,
                    &principal,
                    &action,
                    &resource,
                );
                // Nothing of the pipeline travels with a refusal: a caller that may not
                // read it learns neither its definition nor its state or history.
                for member in [
                    "pipeline",
                    "metadata",
                    "stageStates",
                    "pipelineExecution",
                    "pipelineExecutionSummaries",
                    "actionExecutionDetails",
                    "ruleExecutionDetails",
                ] {
                    assert!(
                        answered.get(member).is_none(),
                        "case {case:?}: a refusal reports no {member}, got {answered}"
                    );
                }
            }
        }
    }

    // The refused reads changed nothing: the account's own credential still reads both
    // pipelines back, with the ARN a decision was taken on.
    for (pipeline, _) in &executions {
        let answered = ok(&router, "GetPipeline", &json!({"name": pipeline})).await;
        assert_eq!(
            answered["metadata"]["pipelineArn"].as_str(),
            Some(pipeline_arn(pipeline).as_str()),
            "{pipeline} still reports the ARN the decision was taken on, got {answered}"
        );
    }
}

/// The ARN of the pipeline that is NOT `addressed`, so a row can grant exactly the sibling
/// of whatever pipeline the call names.
fn sibling_of(addressed: &str) -> String {
    pipeline_arn(if addressed == PIPELINE {
        SIBLING
    } else {
        PIPELINE
    })
}

/// RULE: the decision is taken before the service resolves what the request names, so a
/// caller holding no grant is refused identically whether or not the pipeline exists —
/// while the account's own credential, which no policy constrains, is told it does not.
#[tokio::test]
async fn a_read_is_decided_before_the_pipeline_is_resolved() {
    let router = emulator();
    create_roles(&router).await;
    ok(
        &router,
        "CreatePipeline",
        &json!({"pipeline": declaration(PIPELINE)}),
    )
    .await;
    let (session_key, principal) = assume_caller_role(&router).await;
    // A grant for another service only: nothing readable allows any read of this service.
    put_caller_policy(
        &router,
        "no grant",
        &document(vec![statement("Allow", "logs:PutLogEvents", "*")]),
    )
    .await;

    // The rows differ along whether the pipeline the read names exists at all.
    for pipeline in [PIPELINE, ABSENT] {
        let case = format!("a caller holding no grant reads {pipeline}");
        let (status, answered) =
            call_signed_by(&router, &session_key, "GetPipeline", &json!({"name": pipeline})).await;
        assert_refused(
            &case,
            status,
            &answered,
            Outcome::NoGrant,
            &principal,
            "codepipeline:GetPipeline",
            &pipeline_arn(pipeline),
        );
    }

    // The control: the account's own credential IS told which of the two the store holds.
    ok(&router, "GetPipeline", &json!({"name": PIPELINE})).await;
    let (status, answered) =
        call_signed_by(&router, ACCOUNT_KEY, "GetPipeline", &json!({"name": ABSENT})).await;
    let code = error_code(&answered);
    assert_eq!(
        (status, code),
        (400, "PipelineNotFoundException"),
        "an unconstrained caller reading an absent pipeline is told so, got {status} with \
         {answered}"
    );
}
