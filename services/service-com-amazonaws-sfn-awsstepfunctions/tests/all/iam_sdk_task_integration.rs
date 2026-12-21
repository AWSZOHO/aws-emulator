// SPDX-License-Identifier: CC0-1.0

//! A `Task` state's AWS SDK integration with AWS Identity and Access Management, driven
//! both through `TestState` — which runs ONE state of a definition and reports what it
//! produced — and through a whole execution, over this service's own wire protocol with
//! Step Functions and IAM mounted on ONE engine.
//!
//! The rule under test: `arn:aws:states:::aws-sdk:<sdk name>:<action>` names ONE API
//! operation of the service whose SDK id is that token, and the state PERFORMS it — the
//! document the state built IS that operation's request, wherever that service's protocol
//! puts each member, and the operation's own response document IS the state's result. It
//! holds for every service whose wire facts this emulator states
//! (`state::integration::APIS` beside `state::integration::AWS_SDK_APIS`), whatever
//! `inspectionLevel` the request asks for, and for a service whose protocol is a FORM one
//! it holds for every operation that service models, because such a request names the
//! operation in a field rather than in a per-operation binding.
//!
//! The rows below span that class for this service: the entity reads the recorded case
//! names, a listing, and a WRITE whose far end is read back through IAM's own API — each
//! at a different inspection level — beside the refusal a role that may not make the call
//! reaches the state as, which a `Catch` catches and which names the next state.
//!
//! The awsQuery readers (`form_encode`, `xml_element`) and the trust document a Step
//! Functions execution role carries are the suites' own: `tests/all/main.rs` is this
//! binary's crate root, so they are reached through `crate::execution_data_encryption`
//! and `crate::task_execution_role` rather than copied.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_sfn_awsstepfunctions::EmulatedService;

use crate::execution_data_encryption::{form_encode, xml_element};
use crate::state_machine_lifecycle::{string, REGION};
use crate::task_execution_role::trust_document;

/// How long a test waits for an execution to leave `RUNNING`, and how long it waits
/// between two looks: generous, so a loaded host cannot decide the outcome.
const PATIENCE: Duration = Duration::from_secs(60);
/// See [`PATIENCE`].
const POLL: Duration = Duration::from_millis(25);

/// The `Resource` the recorded case names: the AWS SDK integration family's own form,
/// naming IAM by the token the SDKs give it and the operation in the lowerCamelCase that
/// family writes.
const IAM_GET_ROLE: &str = "arn:aws:states:::aws-sdk:iam:getRole";
/// See [`IAM_GET_ROLE`].
const IAM_GET_USER: &str = "arn:aws:states:::aws-sdk:iam:getUser";
/// See [`IAM_GET_ROLE`].
const IAM_LIST_ROLES: &str = "arn:aws:states:::aws-sdk:iam:listRoles";
/// See [`IAM_GET_ROLE`].
const IAM_CREATE_ROLE: &str = "arn:aws:states:::aws-sdk:iam:createRole";

/// The IAM action a read of one role is taken under, which that service publishes under
/// the operation's own name.
const GET_ROLE_ACTION: &str = "iam:GetRole";

/// The error name a task reports for a call IAM refused: IAM as the AWS SDK names the
/// service, and the class that SDK resolves the answer to — its BASE exception, because the
/// code IAM's front door answers an unauthorized call with (`AccessDenied`) names no error
/// shape of IAM's own model.
const DENIED_ERROR: &str = "Iam.IamException";

/// The API version every awsQuery request to IAM names beside the action
/// (`smithy_query(query="service_info")`: version `2010-05-08`).
const IAM_API_VERSION: &str = "2010-05-08";

/// Step Functions and IAM, over ONE engine — the shape `core/router/src/lib.rs` mounts
/// them in, so every assertion is over what IAM's own handlers really stored.
struct Chain {
    router: MultiServiceRouter,
}

impl Chain {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(Arc::clone(&engine)));
        router.register_service(
            service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(engine),
        );
        Self { router }
    }

    /// One Step Functions RPC call, requiring a 200.
    async fn sfn(&self, operation: &str, body: &Value) -> Value {
        let host = format!("states.{REGION}.amazonaws.com");
        let authorization = format!(
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/states/aws4_request, \
             SignedHeaders=host;x-amz-target, Signature=0123456789abcdef"
        );
        let request = http::Request::builder()
            .method("POST")
            .uri(format!("https://{host}/"))
            .header("host", &host)
            .header("content-type", "application/x-amz-json-1.0")
            .header("x-amz-target", format!("AWSStepFunctions.{operation}"))
            .header("authorization", authorization)
            .body(Bytes::from(
                serde_json::to_vec(body).expect("the request body serializes"),
            ))
            .expect("a well-formed request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed: Value = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "expected a JSON body, got {error} for {:?}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        assert_eq!(
            status, 200,
            "case {operation:?}: expected 200, got {status} with body {parsed}"
        );
        parsed
    }

    /// One awsQuery call to IAM, requiring a 200; answers the XML body as it stands.
    async fn iam(&self, action: &str, params: &[(&str, String)]) -> String {
        let mut body = format!("Action={action}&Version={IAM_API_VERSION}");
        for (name, value) in params {
            body.push('&');
            body.push_str(name);
            body.push('=');
            body.push_str(&form_encode(value));
        }
        let request = http::Request::builder()
            .method("POST")
            .uri("/")
            .header("host", "iam.amazonaws.com")
            .header("content-type", "application/x-www-form-urlencoded")
            .header(
                "authorization",
                format!(
                    "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/iam/aws4_request, \
                     SignedHeaders=host, Signature=0123456789abcdef"
                ),
            )
            .body(Bytes::from(body))
            .expect("a well-formed awsQuery request");
        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let text = String::from_utf8_lossy(&response.into_body()).to_string();
        assert_eq!(
            status, 200,
            "case {action:?}: expected 200 from IAM, got {status} with {text}"
        );
        text
    }

    /// An IAM role trusted by this service and carrying `policy` as its inline policy, by
    /// its own ARN.
    async fn role(&self, name: &str, policy: &Value) -> String {
        let created = self
            .iam(
                "CreateRole",
                &[
                    ("RoleName", name.to_string()),
                    ("AssumeRolePolicyDocument", trust_document().to_string()),
                ],
            )
            .await;
        let arn = xml_element(&created, "Arn")
            .unwrap_or_else(|| panic!("CreateRole answers the role Arn, got {created}"));
        self.iam(
            "PutRolePolicy",
            &[
                ("RoleName", name.to_string()),
                ("PolicyName", "inline".to_string()),
                ("PolicyDocument", policy.to_string()),
            ],
        )
        .await;
        arn
    }

    /// An IAM user of this account, by name.
    async fn user(&self, name: &str) -> String {
        let created = self.iam("CreateUser", &[("UserName", name.to_string())]).await;
        xml_element(&created, "Arn")
            .unwrap_or_else(|| panic!("CreateUser answers the user Arn, got {created}"))
    }

    /// `TestState` on a one-state definition whose `Task` calls `resource` with
    /// `parameters`, as `role_arn`, at `level`.
    async fn tested(
        &self,
        resource: &str,
        parameters: &Value,
        role_arn: &str,
        level: &str,
    ) -> Value {
        let definition = json!({
            "Type": "Task",
            "Resource": resource,
            "Parameters": parameters,
            "End": true,
        })
        .to_string();
        self.sfn(
            "TestState",
            &json!({
                "definition": definition,
                "input": "{}",
                "roleArn": role_arn,
                "inspectionLevel": level,
            }),
        )
        .await
    }

    /// Create a state machine whose one `Task` state calls `resource` with `parameters`,
    /// run one execution of it, and report what it ended as — looking again until it has
    /// left `RUNNING` rather than waiting a fixed time for it.
    async fn ran_task(
        &self,
        name: &str,
        resource: &str,
        parameters: &Value,
        role_arn: &str,
        case: &str,
    ) -> Value {
        let definition = json!({
            "StartAt": "Work",
            "States": {
                "Work": {
                    "Type": "Task",
                    "Resource": resource,
                    "Parameters": parameters,
                    "End": true,
                }
            }
        })
        .to_string();
        let created = self
            .sfn(
                "CreateStateMachine",
                &json!({ "name": name, "definition": definition, "roleArn": role_arn }),
            )
            .await;
        let machine_arn = string(&created, "stateMachineArn");
        let started = self
            .sfn(
                "StartExecution",
                &json!({ "stateMachineArn": machine_arn, "name": "once" }),
            )
            .await;
        let execution_arn = string(&started, "executionArn");
        let began = Instant::now();
        loop {
            let described = self
                .sfn("DescribeExecution", &json!({ "executionArn": execution_arn }))
                .await;
            if described.get("status").and_then(Value::as_str) != Some("RUNNING") {
                return described;
            }
            assert!(
                began.elapsed() < PATIENCE,
                "case {case:?}: expected a terminal status within {PATIENCE:?}, got {described}"
            );
            ::tokio::time::sleep(POLL).await;
        }
    }
}

/// A policy granting every action of this service, over every resource — enough for each
/// row's call, so the only thing a row varies is the operation it names.
fn every_iam_action() -> Value {
    json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": "iam:*", "Resource": "*" }]
    })
}

/// The output document a state that SUCCEEDED produced.
fn succeeded(answered: &Value, case: &str) -> Value {
    assert_eq!(
        answered.get("status").and_then(Value::as_str),
        Some("SUCCEEDED"),
        "case {case:?}: expected SUCCEEDED, got {answered}"
    );
    serde_json::from_str(&string(answered, "output"))
        .unwrap_or_else(|error| panic!("case {case:?}: the output is JSON, got {error}: {answered}"))
}

/// One row of the integration table: the call the state makes, and the member the invoked
/// operation's own output carries.
struct Row {
    case: &'static str,
    resource: &'static str,
    /// The request the state's `Parameters` build, written in the PascalCase a `Task`
    /// state's integration parameters are written in.
    parameters: Value,
    /// The inspection level the request asks for — "determines the values to return when a
    /// state is tested" — which decides what is REPORTED and never whether the call is
    /// made.
    level: &'static str,
    /// The member of the operation's own output document the result must carry.
    reports: &'static str,
}

/// `TestState` on a `Task` state whose `Resource` names an IAM operation through the AWS
/// SDK integration family PERFORMS that operation and reports its answer, at every
/// inspection level.
///
/// The rows differ along the operation named — a read of a role, a read of another kind of
/// entity, a listing, and a write — and along the inspection level the request asks for.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn test_state_performs_the_iam_operation_the_sdk_integration_names() {
    let chain = Chain::new();
    let role_arn = chain.role("TestedRole", &every_iam_action()).await;
    chain.user("tested-user").await;

    let rows = vec![
        Row {
            case: "the recorded case: a read of one role at INFO",
            resource: IAM_GET_ROLE,
            parameters: json!({ "RoleName": "TestedRole" }),
            level: "INFO",
            reports: "Role",
        },
        Row {
            case: "the same read at DEBUG, which reports the data flow beside it",
            resource: IAM_GET_ROLE,
            parameters: json!({ "RoleName": "TestedRole" }),
            level: "DEBUG",
            reports: "Role",
        },
        Row {
            case: "a read of another kind of entity of the same service, at TRACE",
            resource: IAM_GET_USER,
            parameters: json!({ "UserName": "tested-user" }),
            level: "TRACE",
            reports: "User",
        },
        Row {
            case: "a listing, whose request carries no member at all",
            resource: IAM_LIST_ROLES,
            parameters: json!({}),
            level: "INFO",
            reports: "Roles",
        },
        Row {
            case: "a write, whose request carries a document member",
            resource: IAM_CREATE_ROLE,
            parameters: json!({
                "RoleName": "MadeByATestedState",
                "AssumeRolePolicyDocument": trust_document().to_string(),
            }),
            level: "DEBUG",
            reports: "Role",
        },
    ];

    for row in rows {
        let Row {
            case,
            resource,
            parameters,
            level,
            reports,
        } = row;
        let answered = chain.tested(resource, &parameters, &role_arn, level).await;
        let reported = succeeded(&answered, case);
        assert!(
            reported.get(reports).is_some(),
            "case {case:?}: expected the result to carry {reports:?}, got {reported}"
        );
    }

    // The read of one role reports that role as IAM holds it, not a stand-in for one.
    let case = "the role the read reported";
    let answered = chain
        .tested(IAM_GET_ROLE, &json!({ "RoleName": "TestedRole" }), &role_arn, "INFO")
        .await;
    let reported = succeeded(&answered, case);
    let role = reported
        .get("Role")
        .unwrap_or_else(|| panic!("case {case:?}: expected a Role in {reported}"));
    assert_eq!(
        role.get("RoleName").and_then(Value::as_str),
        Some("TestedRole"),
        "case {case:?}: expected the role the request named, got {role}"
    );
    assert_eq!(
        role.get("Arn").and_then(Value::as_str),
        Some(role_arn.as_str()),
        "case {case:?}: expected the ARN IAM minted for it, got {role}"
    );

    // And the far end of the write: the role a tested state created is IAM's own record,
    // readable through IAM's own API.
    let read_back = chain
        .iam("GetRole", &[("RoleName", "MadeByATestedState".to_string())])
        .await;
    assert_eq!(
        xml_element(&read_back, "RoleName").as_deref(),
        Some("MadeByATestedState"),
        "the role a tested state created must be IAM's own record, got {read_back}"
    );
}

/// The same dispatch serves a whole EXECUTION: a `Task` state of a running state machine
/// whose `Resource` names an IAM operation performs it, so a definition that reads IAM is
/// not refused at the state.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_execution_performs_the_iam_operation_its_task_state_names() {
    let chain = Chain::new();
    let role_arn = chain.role("RanRole", &every_iam_action()).await;
    let case = "a one-Task execution reading the role it runs as";
    let described = chain
        .ran_task(
            "iam-read",
            IAM_GET_ROLE,
            &json!({ "RoleName": "RanRole" }),
            &role_arn,
            case,
        )
        .await;
    let reported = succeeded(&described, case);
    assert_eq!(
        reported
            .get("Role")
            .and_then(|role| role.get("Arn"))
            .and_then(Value::as_str),
        Some(role_arn.as_str()),
        "case {case:?}: expected the role IAM holds, got {reported}"
    );
}

/// A call the role may not make is refused by IAM itself, and a `Catch` on the state under
/// test catches it: the state reports `CAUGHT_ERROR`, the catcher's own `Next` as the next
/// state, and an error naming IAM as the AWS SDK names it — at every inspection level,
/// since the level decides what is reported and not what is run.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_denied_iam_call_is_caught_and_names_the_next_state_at_every_level() {
    let chain = Chain::new();
    // A role that may read a USER but not a role, so the only thing withheld is the action
    // the call below is taken under.
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": "iam:GetUser", "Resource": "*" }]
    });
    let role_arn = chain.role("DeniedRole", &policy).await;
    let definition = json!({
        "Type": "Task",
        "Resource": IAM_GET_ROLE,
        "Parameters": { "RoleName": "DeniedRole" },
        "Catch": [{ "ErrorEquals": ["States.ALL"], "Next": "Handled" }],
        "End": true,
    })
    .to_string();

    for level in ["INFO", "DEBUG", "TRACE"] {
        let case = format!("a withheld read of a role at {level}");
        let answered = chain
            .sfn(
                "TestState",
                &json!({
                    "definition": definition,
                    "input": "{}",
                    "roleArn": role_arn,
                    "inspectionLevel": level,
                }),
            )
            .await;
        assert_eq!(
            answered.get("status").and_then(Value::as_str),
            Some("CAUGHT_ERROR"),
            "case {case:?}: expected the catcher to handle the refusal, got {answered}"
        );
        assert_eq!(
            answered.get("nextState").and_then(Value::as_str),
            Some("Handled"),
            "case {case:?}: expected the catcher's own Next, got {answered}"
        );
        let error = string(&answered, "error");
        assert_eq!(
            error, DENIED_ERROR,
            "case {case:?}: expected the class IAM's own client resolves its refusal to, got \
             {error:?}"
        );
        let cause = string(&answered, "cause");
        assert!(
            cause.contains(GET_ROLE_ACTION),
            "case {case:?}: expected the cause to name {GET_ROLE_ACTION:?}, got {cause:?}"
        );
        // The refusal is IAM's own, not an emulator-authored report of work nothing ran.
        assert!(
            !cause.contains("this emulator"),
            "case {case:?}: expected the invoked service's own refusal, got {cause:?}"
        );
    }

    // The positive control: the same state under a role that grants the action is run.
    let granted = chain.role("GrantedRole", &every_iam_action()).await;
    let case = "the same read under a role that grants it";
    let answered = chain
        .tested(IAM_GET_ROLE, &json!({ "RoleName": "GrantedRole" }), &granted, "INFO")
        .await;
    let reported = succeeded(&answered, case);
    assert!(
        reported.get("Role").is_some(),
        "case {case:?}: expected the role the read answered, got {reported}"
    );
}
