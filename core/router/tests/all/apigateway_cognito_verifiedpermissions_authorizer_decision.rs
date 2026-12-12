// SPDX-License-Identifier: CC0-1.0

//! A Lambda function that asks Amazon Verified Permissions for an authorization decision — as
//! the authorizer of a deployed REST stage, and directly — and what the stage then answers.
//!
//! RULE, one level above the recorded case: **a running function's AWS SDK call to Verified
//! Permissions is dispatched to this emulator's own Verified Permissions and answered by it,
//! whichever of that service's operations the handler calls, so a `CUSTOM`-gated method whose
//! TOKEN authorizer returns `Allow` on an `ALLOW` decision and `Deny` otherwise is served the
//! integration's own `200` for a call the policy store permits and refused `403` with API
//! Gateway's explicit-deny sentence for one it does not.** A service the SDK can name is
//! reached on the wire its own model declares, and a refusal of such a call is raised as the
//! exception class that model declares for it.
//!
//! The decision is never guessed at either end: the policy store's own `permit` is what makes
//! one route's call `ALLOW` and another's `DENY`, the function's return value is what the gate
//! evaluates (`Authorizer$authorizerUri` is "a well-formed Lambda function URI", so the
//! decision is a function's RETURN VALUE), and the `decision` the handler read off the service
//! is carried through the authorizer's `context` into the integration's own response template —
//! so the body the client reads names the verdict the policy store computed.
//!
//! The rows differ along what the rule generalises over:
//!
//! * which OPERATION of the service the handler calls (`GetPolicyStore`, `IsAuthorized`,
//!   `IsAuthorizedWithToken`) and whether the record it names exists at all, so the refusal's
//!   own class is read too;
//! * which ACTION the decision is asked about — one a policy permits, one no policy mentions,
//!   and the same action id in another case, which is a different action id — so a row is
//!   `ALLOW` or `DENY` because of the store's policies rather than because of the call's shape;
//! * which ROUTE of the deployed stage the client addresses, each with its own integration
//!   body, so the admitted and the refused leg are two routes of one api.
//!
//! Four services have to agree for that to hold — Amazon Cognito mints and signs the identity
//! token, Verified Permissions decides it against the identity source and the policies, Lambda
//! runs the handler that asks, and API Gateway resolves the stage, evaluates the returned
//! policy and performs (or does not perform) the integration — so the suite lives here rather
//! than in any one of them. CloudFormation archives the inline handlers into deployment
//! packages this emulator can run, which is how a function written here comes to exist.
//!
//! Assembling the router costs stack, so it runs on an explicitly sized thread for the same
//! reason the sibling suites do.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::apigateway_token_authorizer_gate_over_narrowed_invoke_grants::EXPLICIT_DENY;
use crate::cloudformation_firehose_stream_stabilisation::wait_for_stack_status;
use crate::query_wire::{form_encode, physical_ids_of};

/// Keep this at or above the size the sibling router suites use.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The Region every request here is signed for, and so the Region of the pool, the store, the
/// functions and the ARNs the grants name.
const REGION: &str = "us-east-1";

/// The account this emulator serves, which the grant's `SourceArn` carries.
const ACCOUNT: &str = ::engine::EMULATOR_ACCOUNT_ID;

/// The stack holding the two functions, and the status the setup waits for.
const STACK: &str = "avp-gated-authorizer";
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// The logical ids the template declares, which the physical names are read back by.
const GATE_RESOURCE: &str = "Gate";
const PROBE_RESOURCE: &str = "Probe";

/// The stage the api is deployed to, and the verb its gated methods are put under.
const STAGE: &str = "prod";
const VERB: &str = "GET";

/// The header the authorizer declares as its identity source, and the scheme a client presents
/// a bearer token under — which the handler strips before the token is presented to the
/// authorization service, whose `identityToken` is one JWT and nothing else.
const TOKEN_HEADER: &str = "authorization";
const BEARER: &str = "Bearer ";

/// The Cedar entity types the policy store's identity source and policies are written over: the
/// type the pool's users are generated as, the type its GROUPS are mapped to, the type of the
/// actions the policies name and the type of the one resource every decision is asked about.
const PRINCIPAL_TYPE: &str = "MyApi::User";
const GROUP_TYPE: &str = "MyApi::UserGroup";
const ACTION_TYPE: &str = "MyApi::Action";
const RESOURCE_TYPE: &str = "MyApi::Application";
const RESOURCE_ID: &str = "MyApi";

/// The pool group the store's permits are written over, the user that is in it, and a password
/// satisfying a default user pool's password policy.
const GROUP: &str = "readers";
const USERNAME: &str = "member";
const PASSWORD: &str = "Passw0rd!2024";

/// How long one invocation of either function is given, as its own `Timeout`: well past what a
/// run needs on any host, because what is under test is the decision, not how fast an
/// interpreter gets through a handler.
const FUNCTION_TIMEOUT: u64 = 120;

/// How long to wait for work another service owes — a stack reaching `CREATE_COMPLETE`, a
/// function reaching `Active` — and how long between two looks. Generous on purpose:
/// everything waited for happens in this process, so a loaded host does not decide the outcome.
const BUDGET: Duration = Duration::from_secs(120);
const LOOK_AGAIN: Duration = Duration::from_millis(50);

/// How long ONE request to the deployed stage is given to be answered at all. Long enough that
/// a loaded host never decides the outcome, and short enough that a stage that has stopped
/// answering is reported as the calling row failing rather than as a hang.
const ANSWER_DEADLINE: Duration = Duration::from_secs(60);

/// The member an authorization refusal states its sentence under.
const MESSAGE_MEMBER: &str = "Message";

/// The member the integration's response template renders the verdict under, and the decisions
/// the authorization service answers with.
const DECISION_MEMBER: &str = "decision";
const ALLOW: &str = "ALLOW";
const DENY: &str = "DENY";

/// The exception class the authorization service's model declares for a call naming a policy
/// store it holds no record of, which is the class the SDK this runtime supplies raises such a
/// refusal as (`smithy_query(query="operation", operation="GetPolicyStore")` lists
/// `ResourceNotFoundException`).
const NOT_FOUND_CLASS: &str = "ResourceNotFoundException";

/// A policy store id no store was ever created under, so the row asking for it is refused.
const ABSENT_STORE: &str = "ABSENTPOLICYSTOREID";

/// The authorizer's function: it reads the ACTION the call addresses off the method ARN it was
/// handed, asks Verified Permissions what the caller's identity token may do, and returns the
/// policy document that decision names — `Allow` for `ALLOW` and `Deny` for anything else — plus
/// the decision itself in the `context` map, so what the integration renders is the verdict the
/// store computed.
const AUTHORIZER_HANDLER: &str = r#"
import os

import boto3


def handler(event, context):
    presented = event.get("authorizationToken") or ""
    token = presented[len("Bearer "):] if presented.startswith("Bearer ") else presented
    arn = event["methodArn"]
    parts = arn.split("/")
    action_id = parts[-2] + " /" + parts[-1]
    answered = boto3.client("verifiedpermissions").is_authorized_with_token(
        policyStoreId=os.environ["STORE"],
        identityToken=token,
        action={"actionType": os.environ["ACTION_TYPE"], "actionId": action_id},
        resource={
            "entityType": os.environ["RESOURCE_TYPE"],
            "entityId": os.environ["RESOURCE_ID"],
        },
    )
    decision = answered["decision"]
    principal = answered.get("principal") or {}
    return {
        "principalId": principal.get("entityId") or "unknown",
        "policyDocument": {
            "Version": "2012-10-17",
            "Statement": [
                {
                    "Action": "execute-api:Invoke",
                    "Effect": "Allow" if decision == "ALLOW" else "Deny",
                    "Resource": arn,
                }
            ],
        },
        "context": {"decision": decision},
    }
"#;

/// The probe function: it calls three of the authorization service's operations in one run —
/// the read of the store, the entity-based decision for the action the event names, and a read
/// of a store that exists nowhere — and answers what each one came back with, so the rows
/// asking it see the service's own records, its own verdict and the class of its own refusal.
const PROBE_HANDLER: &str = r#"
import boto3


def handler(event, context):
    client = boto3.client("verifiedpermissions")
    described = client.get_policy_store(policyStoreId=event["store"])
    decided = client.is_authorized(
        policyStoreId=event["store"],
        principal={"entityType": event["groupType"], "entityId": event["group"]},
        action={"actionType": event["actionType"], "actionId": event["actionId"]},
        resource={"entityType": event["resourceType"], "entityId": event["resourceId"]},
    )
    try:
        client.get_policy_store(policyStoreId=event["absent"])
        refusal = "none"
    except Exception as refused:
        refusal = type(refused).__name__
    return {
        "id": described["policyStoreId"],
        "arn": described["arn"],
        "decision": decided["decision"],
        "refusal": refusal,
    }
"#;

/// One answered request: its status, its headers and its body verbatim.
struct Answered {
    status: u16,
    headers: http::HeaderMap,
    body: Bytes,
}

impl Answered {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn header(&self, name: &str) -> Option<String> {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    }

    fn summary(&self) -> String {
        format!("{} {}", self.status, self.text())
    }
}

/// The emulator as it is ASSEMBLED, on one engine: the pool that signs the token, the store that
/// decides it, the Lambda that runs the handler asking and the api that gates on the answer are
/// all mounted here.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<::engine::InMemoryEngine> = Arc::new(::engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(engine);
    // Signature verification belongs to the emulator, not to this check: the credential scope is
    // what routes an SDK request, and an invoke of the deployed stage carries none at all, as a
    // client of that URL sends none.
    router.set_request_authentication(false);
    router
}

/// A SigV4 `Authorization` whose credential scope names `signing_name`. The signature itself is
/// never checked here.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{signing_name}/\
         aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// Dispatch one request as it arrives on the wire.
async fn dispatch(
    router: &MultiServiceRouter,
    method: &str,
    host: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Bytes,
) -> Answered {
    let mut builder = http::Request::builder()
        .method(method)
        .uri(format!("https://{host}{path}"))
        .header("host", host);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let response = router
        .dispatch(builder.body(body).expect("a well-formed request"))
        .await;
    let (parts, body) = response.into_parts();
    Answered {
        status: parts.status.as_u16(),
        headers: parts.headers,
        body,
    }
}

/// One CloudFormation call over its awsQuery wire, which has to be accepted, and its body.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> String {
    let mut body = format!("Action={action}&Version=2010-05-15");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let answered = dispatch(
        router,
        "POST",
        &format!("cloudformation.{REGION}.amazonaws.com"),
        "/",
        &[
            ("content-type", "application/x-www-form-urlencoded"),
            ("authorization", &authorization("cloudformation")),
        ],
        Bytes::from(body),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "setup: CloudFormation {action} must answer 200, got {}",
        answered.summary()
    );
    answered.text()
}

/// One AWS Lambda call over its `restJson1` wire.
async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Answered {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    dispatch(
        router,
        method,
        &format!("lambda.{REGION}.amazonaws.com"),
        path,
        &[
            ("content-type", "application/json"),
            ("authorization", &authorization("lambda")),
        ],
        Bytes::from(payload),
    )
    .await
}

/// One Amazon Cognito user-pool call over its `awsJson1_1` wire, which has to be accepted.
async fn cognito(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    let answered = dispatch(
        router,
        "POST",
        &format!("cognito-idp.{REGION}.amazonaws.com"),
        "/",
        &[
            ("content-type", "application/x-amz-json-1.1"),
            ("authorization", &authorization("cognito-idp")),
            (
                "x-amz-target",
                &format!("AWSCognitoIdentityProviderService.{operation}"),
            ),
        ],
        Bytes::from(body.to_string()),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "setup: Amazon Cognito {operation} must answer 200, got {}",
        answered.summary()
    );
    answered.json()
}

/// One Verified Permissions call over its `awsJson1_0` wire, which has to be accepted.
async fn avp(router: &MultiServiceRouter, operation: &str, body: Value) -> Value {
    let answered = dispatch(
        router,
        "POST",
        &format!("verifiedpermissions.{REGION}.amazonaws.com"),
        "/",
        &[
            ("content-type", "application/x-amz-json-1.0"),
            ("authorization", &authorization("verifiedpermissions")),
            ("x-amz-target", &format!("VerifiedPermissions.{operation}")),
        ],
        Bytes::from(body.to_string()),
    )
    .await;
    assert_eq!(
        answered.status,
        200,
        "setup: Verified Permissions {operation} must answer 200, got {}",
        answered.summary()
    );
    answered.json()
}

/// One API Gateway control-plane call that has to answer `expected`.
async fn apigw(
    router: &MultiServiceRouter,
    what: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    expected: u16,
) -> Value {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let answered = dispatch(
        router,
        method,
        &format!("apigateway.{REGION}.amazonaws.com"),
        path,
        &[
            ("content-type", "application/json"),
            ("authorization", &authorization("apigateway")),
        ],
        Bytes::from(payload),
    )
    .await;
    assert_eq!(
        answered.status,
        expected,
        "setup {what:?}: must answer HTTP {expected}, got {}",
        answered.summary()
    );
    answered.json()
}

/// A required string member of a response body.
fn as_str(what: &str, body: &Value, member: &str) -> String {
    body.get(member)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| panic!("setup {what:?}: must carry a non-empty {member:?}, got {body}"))
}

/// The template the suite deploys: the two handlers, archived into deployment packages by
/// CloudFormation, each running as a role whose inline document grants it only the authorization
/// calls its own handler makes.
fn template(store_arn: &str) -> String {
    let granted = |actions: Value| {
        json!([{
            "Version": "2012-10-17",
            "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": store_arn }],
        }])
    };
    let function = |source: &str, environment: Value, policies: Value| {
        json!({
            "Type": "AWS::Serverless::Function",
            "Properties": {
                "Runtime": "python3.12",
                "Handler": "index.handler",
                "Timeout": FUNCTION_TIMEOUT,
                "InlineCode": source,
                "Environment": environment,
                "Policies": policies,
            },
        })
    };
    json!({
        "Transform": "AWS::Serverless-2016-10-31",
        "Resources": {
            GATE_RESOURCE: function(
                AUTHORIZER_HANDLER,
                json!({ "Variables": {
                    "STORE": store_arn.rsplit('/').next().unwrap_or_default(),
                    "ACTION_TYPE": ACTION_TYPE,
                    "RESOURCE_TYPE": RESOURCE_TYPE,
                    "RESOURCE_ID": RESOURCE_ID,
                } }),
                granted(json!("verifiedpermissions:IsAuthorizedWithToken")),
            ),
            PROBE_RESOURCE: function(
                PROBE_HANDLER,
                json!({}),
                granted(json!([
                    "verifiedpermissions:GetPolicyStore",
                    "verifiedpermissions:IsAuthorized",
                ])),
            ),
        },
    })
    .to_string()
}

/// The ARN Lambda reports for `name`, once it reports it `Active` — a transition that service
/// owes, so this looks until it reports it rather than sleeping a span on its behalf.
async fn active_function_arn(router: &MultiServiceRouter, name: &str) -> String {
    let deadline = Instant::now() + BUDGET;
    let configuration = loop {
        let reported = lambda(
            router,
            "GET",
            &format!("/2015-03-31/functions/{name}/configuration"),
            None,
        )
        .await
        .json();
        if reported.get("State").and_then(Value::as_str) == Some("Active")
            || Instant::now() >= deadline
        {
            break reported;
        }
        tokio::time::sleep(LOOK_AGAIN).await;
    };
    assert_eq!(
        configuration.get("State").and_then(Value::as_str),
        Some("Active"),
        "setup: Lambda must report {name:?} Active, got {configuration}"
    );
    as_str("GetFunctionConfiguration", &configuration, "FunctionArn")
}

/// Grant `apigateway.amazonaws.com` the invocation of `name`, scoped to `source_arn` — the
/// `aws:SourceArn` such a grant is narrowed by.
async fn grant(router: &MultiServiceRouter, name: &str, statement: &str, source_arn: &str) {
    let granted = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{name}/policy"),
        Some(json!({
            "StatementId": statement,
            "Action": "lambda:InvokeFunction",
            "Principal": "apigateway.amazonaws.com",
            "SourceArn": source_arn,
        })),
    )
    .await;
    assert_eq!(
        granted.status,
        201,
        "setup: AddPermission({name:?}, {source_arn:?}) must answer 201, got {}",
        granted.summary()
    );
}

/// One route of the api: the path part it sits on, whether the policy store permits the action
/// its method ARN names, and the body its own integration renders.
struct Route {
    case: &'static str,
    path: &'static str,
    permitted: bool,
}

/// The routes the stage serves. Two are permitted by a `permit` of their own and one is named by
/// no policy at all, so an admitted and a refused leg are two routes of ONE api, each with its
/// own integration body.
const ROUTES: &[Route] = &[
    Route {
        case: "a route the store's first permit names",
        path: "items",
        permitted: true,
    },
    Route {
        case: "a route no policy of the store names",
        path: "users",
        permitted: false,
    },
    Route {
        case: "a second route, named by a permit of its own",
        path: "reports",
        permitted: true,
    },
];

/// One row asked of the probe function: the action id its entity-based decision is asked about,
/// and the verdict the store's policies owe it.
struct Asked {
    case: &'static str,
    action_id: &'static str,
    decision: &'static str,
}

/// The rows the probe is driven over: an action a permit names, one no policy names, and the
/// permitted id in another case — a different action id, because an entity id is text.
const ASKED: &[Asked] = &[
    Asked {
        case: "the action a permit of the store names",
        action_id: "GET /items",
        decision: ALLOW,
    },
    Asked {
        case: "an action no policy of the store names",
        action_id: "GET /users",
        decision: DENY,
    },
    Asked {
        case: "the permitted action id in another case",
        action_id: "get /items",
        decision: DENY,
    },
];

/// RULE: a handler's SDK call to Verified Permissions is answered by this emulator's own
/// Verified Permissions — whichever of its operations is called — so the authorizer of a
/// `CUSTOM`-gated stage decides each request on the store's own verdict, and the stage serves
/// the integration for the call the store permits and API Gateway's explicit-deny refusal for
/// the one it does not.
#[test]
fn a_handlers_authorization_decision_decides_its_gated_stage() {
    std::thread::Builder::new()
        .name("apigateway-avp-authorizer".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            // The MULTI-THREADED flavour the emulator serves on (`core/router/src/main.rs`),
            // because one invoke here drives two nested in-process calls on it — the
            // authorizer's invocation and the handler's own call to the deciding service.
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(4)
                // The IO and TIME drivers a service's background work needs.
                .enable_all()
                .build()
                .expect("build a multi-thread runtime");
            runtime.block_on(suite());
        })
        .expect("spawn the sized thread")
        .join()
        .expect("the suite thread must not panic");
}

async fn suite() {
    let router = emulator();

    // 1. The identity: a user pool, an app client admin password sign-in is enabled for, the
    //    group the store's permits are written over, and the member that is in it.
    let pool = as_str(
        "CreateUserPool",
        &cognito(&router, "CreateUserPool", json!({ "PoolName": "avp-gate-pool" })).await
            ["UserPool"],
        "Id",
    );
    let client = as_str(
        "CreateUserPoolClient",
        &cognito(
            &router,
            "CreateUserPoolClient",
            json!({
                "UserPoolId": pool,
                "ClientName": "avp-gate-client",
                "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
                "GenerateSecret": false,
            }),
        )
        .await["UserPoolClient"],
        "ClientId",
    );
    cognito(
        &router,
        "CreateGroup",
        json!({ "UserPoolId": pool, "GroupName": GROUP }),
    )
    .await;
    cognito(
        &router,
        "AdminCreateUser",
        json!({ "UserPoolId": pool, "Username": USERNAME, "UserAttributes": [] }),
    )
    .await;
    cognito(
        &router,
        "AdminSetUserPassword",
        json!({
            "UserPoolId": pool,
            "Username": USERNAME,
            "Password": PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    cognito(
        &router,
        "AdminAddUserToGroup",
        json!({ "UserPoolId": pool, "Username": USERNAME, "GroupName": GROUP }),
    )
    .await;

    // 2. The policy store: an identity source for that pool, whose group configuration maps the
    //    pool's groups onto the group entity type, and one permit per PERMITTED route.
    let store_record = avp(
        &router,
        "CreatePolicyStore",
        json!({ "validationSettings": { "mode": "OFF" } }),
    )
    .await;
    let store = as_str("CreatePolicyStore", &store_record, "policyStoreId");
    let store_arn = as_str("CreatePolicyStore", &store_record, "arn");
    avp(
        &router,
        "CreateIdentitySource",
        json!({
            "policyStoreId": store,
            "principalEntityType": PRINCIPAL_TYPE,
            "configuration": { "cognitoUserPoolConfiguration": {
                "userPoolArn": format!(
                    "arn:aws:cognito-idp:{REGION}:{ACCOUNT}:userpool/{pool}"
                ),
                "clientIds": [client],
                "groupConfiguration": { "groupEntityType": GROUP_TYPE },
            } },
        }),
    )
    .await;
    let group_entity_id = format!("{pool}|{GROUP}");
    for route in ROUTES.iter().filter(|route| route.permitted) {
        avp(
            &router,
            "CreatePolicy",
            json!({
                "policyStoreId": store,
                "definition": { "static": { "statement": format!(
                    "permit(principal in {GROUP_TYPE}::\"{group_entity_id}\", \
                     action in [{ACTION_TYPE}::\"{VERB} /{}\"], resource);",
                    route.path
                ) } },
            }),
        )
        .await;
    }

    // 3. The functions, archived from the sources above by CloudFormation.
    let body = template(&store_arn);
    let _created = cloudformation(
        &router,
        "CreateStack",
        &[
            ("StackName", STACK),
            ("TemplateBody", &body),
            // A template declaring a macro is acknowledged with CAPABILITY_AUTO_EXPAND, and the
            // role the transform synthesizes for each function with CAPABILITY_IAM.
            ("Capabilities.member.1", "CAPABILITY_IAM"),
            ("Capabilities.member.2", "CAPABILITY_AUTO_EXPAND"),
        ],
    )
    .await;
    let (reached, described) = wait_for_stack_status(&router, STACK, CREATE_COMPLETE).await;
    assert_eq!(
        reached, CREATE_COMPLETE,
        "setup: the stack must reach {CREATE_COMPLETE}, got {described}"
    );
    let described_resources =
        cloudformation(&router, "DescribeStackResources", &[("StackName", STACK)]).await;
    let resources: BTreeMap<String, String> = physical_ids_of(&described_resources);
    let named = |logical: &str| {
        resources
            .get(logical)
            .cloned()
            .unwrap_or_else(|| panic!("setup: no physical id for {logical:?}, got {resources:?}"))
    };
    let gate = named(GATE_RESOURCE);
    let probe = named(PROBE_RESOURCE);
    let gate_arn = active_function_arn(&router, &gate).await;
    active_function_arn(&router, &probe).await;

    // 4. The probe rows: three of the service's operations reached from a running handler, and
    //    the verdict its own policies owe each action the rows ask about.
    for asked in ASKED {
        let case = asked.case;
        let answered = lambda(
            &router,
            "POST",
            &format!("/2015-03-31/functions/{probe}/invocations"),
            Some(json!({
                "store": store,
                "absent": ABSENT_STORE,
                "groupType": GROUP_TYPE,
                "group": group_entity_id,
                "actionType": ACTION_TYPE,
                "actionId": asked.action_id,
                "resourceType": RESOURCE_TYPE,
                "resourceId": RESOURCE_ID,
            })),
        )
        .await;
        assert_eq!(
            answered.status,
            200,
            "case {case:?}: the probe's invocation must answer 200, got {}",
            answered.summary()
        );
        let reported = answered.json();
        assert_eq!(
            answered.header("x-amz-function-error"),
            None,
            "case {case:?}: the handler's own calls must have been answered, got {}",
            answered.summary()
        );
        assert_eq!(
            reported.get("id").and_then(Value::as_str),
            Some(store.as_str()),
            "case {case:?}: expected the handler to read back the store {store:?}, got {reported}"
        );
        assert_eq!(
            reported.get("arn").and_then(Value::as_str),
            Some(store_arn.as_str()),
            "case {case:?}: expected the store's own ARN {store_arn:?}, got {reported}"
        );
        assert_eq!(
            reported.get(DECISION_MEMBER).and_then(Value::as_str),
            Some(asked.decision),
            "case {case:?}: expected the decision {:?} for {:?}, got {reported}",
            asked.decision,
            asked.action_id
        );
        assert_eq!(
            reported.get("refusal").and_then(Value::as_str),
            Some(NOT_FOUND_CLASS),
            "case {case:?}: expected a read of {ABSENT_STORE:?} to be refused as \
             {NOT_FOUND_CLASS:?}, got {reported}"
        );
    }

    // 5. The api, as a deployment script builds one: the TOKEN authorizer naming the gate's
    //    function, one `CUSTOM` method per route with a `MOCK` integration of its own, and the
    //    deployment that mints the stage.
    let api_record = apigw(
        &router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({
            "name": "avp-gated-api",
            "endpointConfiguration": { "types": ["REGIONAL"] },
        })),
        201,
    )
    .await;
    let api = as_str("CreateRestApi", &api_record, "id");
    let root = as_str("CreateRestApi", &api_record, "rootResourceId");
    let authorizer = apigw(
        &router,
        "CreateAuthorizer",
        "POST",
        &format!("/restapis/{api}/authorizers"),
        Some(json!({
            "name": "avp-gate",
            "type": "TOKEN",
            "identitySource": format!("method.request.header.{TOKEN_HEADER}"),
            "authorizerUri": format!(
                "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/{gate_arn}/\
                 invocations"
            ),
            // Nothing is HELD, so each row's own invocation decides it.
            "authorizerResultTtlInSeconds": 0,
        })),
        201,
    )
    .await;
    let authorizer_id = as_str("CreateAuthorizer", &authorizer, "id");
    // Every authorizer of this api, which is the scope a deployment script writes when the api
    // has more than one and the ids are not known until they are created.
    grant(
        &router,
        &gate,
        "apigw-authorizer",
        &format!("arn:aws:execute-api:{REGION}:{ACCOUNT}:{api}/authorizers/*"),
    )
    .await;
    for route in ROUTES {
        let resource = apigw(
            &router,
            "CreateResource",
            "POST",
            &format!("/restapis/{api}/resources/{root}"),
            Some(json!({ "pathPart": route.path })),
            201,
        )
        .await;
        let resource_id = as_str("CreateResource", &resource, "id");
        let method = format!("/restapis/{api}/resources/{resource_id}/methods/{VERB}");
        apigw(
            &router,
            "PutMethod",
            "PUT",
            &method,
            Some(json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer_id })),
            201,
        )
        .await;
        apigw(
            &router,
            "PutIntegration",
            "PUT",
            &format!("{method}/integration"),
            Some(json!({
                "type": "MOCK",
                "requestTemplates": { "application/json": "{\"statusCode\": 200}" },
            })),
            201,
        )
        .await;
        apigw(
            &router,
            "PutMethodResponse",
            "PUT",
            &format!("{method}/responses/200"),
            Some(json!({})),
            201,
        )
        .await;
        apigw(
            &router,
            "PutIntegrationResponse",
            "PUT",
            &format!("{method}/integration/responses/200"),
            Some(json!({
                "statusCode": "200",
                "selectionPattern": "",
                // The route's own path and the decision the authorizer published, so the body a
                // client reads names which method answered and the verdict it was admitted by.
                "responseTemplates": { "application/json": format!(
                    "{{\"path\": \"{}\", \"{DECISION_MEMBER}\": \
                     \"$context.authorizer.{DECISION_MEMBER}\"}}",
                    route.path
                ) },
            })),
            201,
        )
        .await;
    }
    apigw(
        &router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    // 6. The stage rows: the signed-in user's IDENTITY token presented at the identity source of
    //    each route, and what the gate answers for it.
    let signed_in = cognito(
        &router,
        "AdminInitiateAuth",
        json!({
            "UserPoolId": pool,
            "ClientId": client,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": PASSWORD },
        }),
    )
    .await;
    let id_token = as_str(
        "AdminInitiateAuth",
        &signed_in["AuthenticationResult"],
        "IdToken",
    );
    let presented = format!("{BEARER}{id_token}");
    for route in ROUTES {
        let case = route.case;
        let answered = invoke(&router, &api, route.path, &presented).await;
        match route.permitted {
            true => {
                assert_eq!(
                    answered.status,
                    200,
                    "case {case:?}: expected the integration's own 200 from /{}, got {}",
                    route.path,
                    answered.summary()
                );
                assert_eq!(
                    answered.json(),
                    json!({ "path": route.path, DECISION_MEMBER: ALLOW }),
                    "case {case:?}: expected the integration's body naming the store's verdict, \
                     got {}",
                    answered.summary()
                );
            }
            false => {
                assert_eq!(
                    answered.status,
                    403,
                    "case {case:?}: expected a terminal 403 from /{}, got {}",
                    route.path,
                    answered.summary()
                );
                assert_eq!(
                    answered.json().get(MESSAGE_MEMBER).and_then(Value::as_str),
                    Some(EXPLICIT_DENY),
                    "case {case:?}: expected {MESSAGE_MEMBER:?} to state {EXPLICIT_DENY:?}, got {}",
                    answered.summary()
                );
            }
        }
    }
}

/// One request to the deployed stage, over the `/_aws/execute-api/{api-id}/{stage}/{path}`
/// address this emulator answers for a client that cannot resolve
/// `{api-id}.execute-api.{region}.amazonaws.com`.
///
/// EVERY request earns a terminal answer, so a request that never terminates is the calling row
/// FAILING with its own case named rather than the suite hanging.
async fn invoke(router: &MultiServiceRouter, api: &str, path: &str, token: &str) -> Answered {
    tokio::time::timeout(
        ANSWER_DEADLINE,
        dispatch(
            router,
            VERB,
            &format!("apigateway.{REGION}.amazonaws.com"),
            &format!("/_aws/execute-api/{api}/{STAGE}/{path}"),
            &[(TOKEN_HEADER, token)],
            Bytes::new(),
        ),
    )
    .await
    .unwrap_or_else(|_elapsed| panic!("route {path:?}: the stage never answered the request at all"))
}
