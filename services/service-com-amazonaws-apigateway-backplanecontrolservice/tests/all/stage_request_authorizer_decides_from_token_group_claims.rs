// SPDX-License-Identifier: CC0-1.0

//! What a `REQUEST`-authorized method of a deployed stage answers when its authorizer's decision
//! is an authorization service's verdict on the identity token the request presented.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > A request to a deployed method whose `authorizationType` is `CUSTOM` behind a `REQUEST`
//! > authorizer is decided by invoking that authorizer's function with the METHOD REQUEST itself —
//! > its verb, the resource TEMPLATE the request matched, its headers and its path parameters — and
//! > evaluating the policy document that function returned against the ARN of the method addressed:
//! > an `Allow` of it hands the request to the method's integration, which renders its response
//! > template with the `context` the authorizer published, and a `Deny` is refused `403` with the
//! > gateway's own explicit-deny sentence. So where that function asks another service about the
//! > token, the verdict that service computes from the token's own claims — and nothing the gateway
//! > carries over, nor anything of the request's shape — is what the client is answered with.
//!
//! What grounds the clause: `Authorizer$authorizerUri` is "a well-formed Lambda function URI", so
//! the decision is a function's RETURN VALUE; a `REQUEST` authorizer "receives the caller's
//! identity in a request context" (`AuthorizerType`), which is the method request this plane
//! describes an `AWS_PROXY` event with, so `resource` is the template matched rather than the path
//! requested; and the `context` map it returns is published under `$context.authorizer`, which is
//! what the integration's own template reads the verdict back out by. The refusal is entirely
//! fixed text — the document is the function's return value and the caller is whoever its
//! `principalId` says — which is what tells this `403` class from every other one.
//!
//! The rows differ along what the rule generalises over:
//!
//! * WHICH route of the stage the request addresses, so the action the function derives differs
//!   per row: one a policy permits, one whose policy names the member's group by its BARE name
//!   (which is not the entity a user pool's group reaches the authorization service as) and one no
//!   policy mentions at all;
//! * whether the route's resource is a literal path part or a path PARAMETER, so a row proves the
//!   action is built from the resource template (`/orders/{orderId}`) and not from the path the
//!   client typed (`/orders/o-17`);
//! * WHICH token the request presents — the one minted while the user was in the group and the one
//!   reissued after the membership was removed — so a row is decided by the claims the presented
//!   token carries rather than by the pool's current state.
//!
//! Nothing is HELD between requests (`authorizerResultTtlInSeconds` of 0, "if it equals 0,
//! authorization caching is disabled"), so every row is decided by its own run of the function.
//!
//! Only a cross-service suite can pin this: the api, the authorizer record, the methods and the
//! stage are API Gateway's, the authorizer's function and the grant admitting its invocation are
//! AWS Lambda's, the token is a user pool's and the verdict is Verified Permissions' — all on ONE
//! engine, as `core/router/src/lib.rs` mounts them.

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every request below is signed for and every ARN names.
const REGION: &str = "us-east-1";

/// The stage the api is deployed to.
const STAGE: &str = "prod";

/// The function the authorizer names, and the handler its package declares.
const FUNCTION: &str = "avp-request-authorizer";
const HANDLER: &str = "lambda_function.lambda_handler";

/// The role the created function names: a role of ANOTHER account, which this emulator's IAM is
/// not the one to answer about, so Lambda's own create serves it rather than a record this suite
/// would have to provision.
const ROLE: &str = "arn:aws:iam::123456789012:role/lambda-exec";

/// The header the authorizer declares as its `identitySource`, and the scheme a client presents a
/// bearer token under — which the handler strips, because an `identityToken` is one JWT and
/// nothing else.
const TOKEN_HEADER: &str = "authorization";
const BEARER: &str = "Bearer ";

/// The Cedar entity types the policy store's identity source and its policies are written over:
/// the type the pool's users are generated as, the type its GROUPS are mapped to
/// (`CognitoGroupConfiguration$groupEntityType`), the type of the actions the policies name and
/// the type of the one resource every decision is asked about.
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

/// The environment the function is told which store and which entity types to ask about by, so
/// none of them is written into its source.
const STORE_VARIABLE: &str = "POLICY_STORE_ID";
const ACTION_TYPE_VARIABLE: &str = "ACTION_TYPE";
const RESOURCE_TYPE_VARIABLE: &str = "RESOURCE_TYPE";
const RESOURCE_ID_VARIABLE: &str = "RESOURCE_ID";

/// How long this suite waits for another service's own clock-owed work to become observable (a
/// created function becoming `Active`), and how often it looks. Generous: the wait is on the
/// CONDITION, and nothing here is graded on how fast the host runs.
const WAIT: Duration = Duration::from_secs(120);
const LOOK: Duration = Duration::from_millis(50);

/// The status API Gateway refuses an authorized-but-not-admitted call at.
const REFUSED_STATUS: u16 = 403;

/// The member an authorization refusal states its sentence under, and the members the admitted
/// routes' response template renders the authorizer's published context under.
const MESSAGE_MEMBER: &str = "Message";
const ACTION_MEMBER: &str = "action";
const DECISION_MEMBER: &str = "decision";
const PRINCIPAL_MEMBER: &str = "principal";

/// The decision the authorization service answers an admitted call with.
const ALLOW: &str = "ALLOW";

/// The WHOLE sentence a call the returned policy explicitly DENIES is refused with: the gateway's
/// own sentence for the class, closed by the clause naming the identity-based class of the
/// document the authorizer returned.
const EXPLICIT_DENY: &str = "User is not authorized to access this resource with an explicit deny \
                             in an identity-based policy";

/// The authorizer's function: it reads the token off the header the authorizer declares as its
/// identity source, derives the action from the verb and the RESOURCE TEMPLATE the event names,
/// asks Verified Permissions what that token may do, and returns the document that verdict names —
/// plus the verdict and the action it asked about in its `context`, so what the integration renders
/// is what the store decided. Every resource it names is built from the event's own `methodArn`,
/// so no row carries an id of this run.
const AUTHORIZER_SOURCE: &str = r#"
import os

import boto3

AUTHORIZATION = boto3.client("verifiedpermissions")
STORE = os.environ["POLICY_STORE_ID"]
ACTION_TYPE = os.environ["ACTION_TYPE"]
RESOURCE_TYPE = os.environ["RESOURCE_TYPE"]
RESOURCE_ID = os.environ["RESOURCE_ID"]
BEARER = "Bearer "


def _presented(event):
    for name, value in (event.get("headers") or {}).items():
        if name.lower() == "authorization":
            return value
    return ""


def lambda_handler(event, context):
    presented = _presented(event)
    token = presented[len(BEARER):] if presented.startswith(BEARER) else presented
    action_id = event["httpMethod"].lower() + " " + event["resource"]
    answered = AUTHORIZATION.is_authorized_with_token(
        policyStoreId=STORE,
        identityToken=token,
        action={"actionType": ACTION_TYPE, "actionId": action_id},
        resource={"entityType": RESOURCE_TYPE, "entityId": RESOURCE_ID},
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
                    "Resource": event["methodArn"],
                }
            ],
        },
        "context": {"decision": decision, "action": action_id},
    }
"#;

/// One route of the deployed api: the resource TEMPLATE its methods live at, the path a client
/// addresses it by, and how the store's policies name the group in the permit covering its action
/// (if any).
struct Route {
    /// The template the resource tree spells this route as, which is what the authorizer's event
    /// reports as `resource`.
    template: &'static str,
    /// The path a request to it carries under the stage.
    path: &'static str,
    /// The path part this route's own resource is created as, under [`Route::parent`].
    part: &'static str,
    /// The template of the resource this one is created under, empty for the api's root.
    parent: &'static str,
    /// The path parameter this route's resource declares, if it is one.
    parameter: Option<&'static str>,
    /// How the permit covering this route's action names the member's group.
    permit: Permit,
}

/// How a route's permit names the group the signed-in user is a member of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Permit {
    /// By the entity id the identity source maps a pool group to: `<user pool id>|<group>`.
    PoolGroupId,
    /// By the group's BARE name, which is not an entity any member of that pool is in.
    BareGroupName,
    /// No policy of the store mentions this route's action at all.
    None,
}

/// The routes the api is deployed with: one a permit covers, one whose resource is a path
/// PARAMETER and whose permit names the template rather than any path, one whose permit names the
/// group by its bare name, and one no policy mentions.
const ROUTES: &[Route] = &[
    Route {
        template: "/orders",
        path: "/orders",
        part: "orders",
        parent: "",
        parameter: None,
        permit: Permit::PoolGroupId,
    },
    Route {
        template: "/orders/{orderId}",
        path: "/orders/o-17",
        part: "{orderId}",
        parent: "/orders",
        parameter: Some("orderId"),
        permit: Permit::PoolGroupId,
    },
    Route {
        template: "/stock",
        path: "/stock",
        part: "stock",
        parent: "",
        parameter: None,
        permit: Permit::BareGroupName,
    },
    Route {
        template: "/ledger",
        path: "/ledger",
        part: "ledger",
        parent: "",
        parameter: None,
        permit: Permit::None,
    },
];

/// Which token a row presents at the identity source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token {
    /// The token the pool minted while the user was in the group.
    Minted,
    /// The token the pool reissued after the membership was removed.
    Reissued,
}

/// One request to the deployed stage: which token it presents, which route it addresses, and
/// whether the policy the function returns for it admits the method.
struct Row {
    case: &'static str,
    token: Token,
    /// The route addressed, by its resource template.
    route: &'static str,
    admitted: bool,
}

/// One beat of the membership's life: whether it opens by removing the user from the group, and
/// the requests made while that holds.
struct Beat {
    case: &'static str,
    /// Whether the beat opens with `AdminRemoveUserFromGroup` and a fresh sign-in.
    removes_membership: bool,
    rows: &'static [Row],
}

const BEATS: &[Beat] = &[
    Beat {
        case: "while the user is in the group",
        removes_membership: false,
        rows: &[
            Row {
                case: "the route a permit over the group's entity covers",
                token: Token::Minted,
                route: "/orders",
                admitted: true,
            },
            Row {
                case: "the route whose permit names its resource TEMPLATE, addressed by a path",
                token: Token::Minted,
                route: "/orders/{orderId}",
                admitted: true,
            },
            Row {
                case: "the route whose permit names the group by its bare name",
                token: Token::Minted,
                route: "/stock",
                admitted: false,
            },
            Row {
                case: "the route no policy of the store mentions",
                token: Token::Minted,
                route: "/ledger",
                admitted: false,
            },
        ],
    },
    Beat {
        case: "once the membership is removed",
        removes_membership: true,
        rows: &[
            Row {
                case: "the token minted before the removal, on the permitted route",
                token: Token::Minted,
                route: "/orders",
                admitted: true,
            },
            Row {
                case: "the token minted before the removal, on the templated route",
                token: Token::Minted,
                route: "/orders/{orderId}",
                admitted: true,
            },
            Row {
                case: "the token reissued after the removal, on the permitted route",
                token: Token::Reissued,
                route: "/orders",
                admitted: false,
            },
            Row {
                case: "the token reissued after the removal, on the templated route",
                token: Token::Reissued,
                route: "/orders/{orderId}",
                admitted: false,
            },
            Row {
                case: "the token reissued after the removal, on the bare-name route",
                token: Token::Reissued,
                route: "/stock",
                admitted: false,
            },
        ],
    },
];

/// One answered request: its status and its body verbatim.
struct Answered {
    status: u16,
    body: Bytes,
}

impl Answered {
    /// The body as text.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    /// The body as JSON, `Null` when it is not JSON at all.
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }
}

/// The four services this rule spans, over ONE engine, as `core/router/src/lib.rs` mounts them.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: the control-plane calls carry a credential
    // scope so the router can name the target service, and the invokes carry no credential at
    // all, as a client of a published invoke URL sends none.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apigateway_backplanecontrolservice::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_verifiedpermissions_verifiedpermissions::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` whose credential scope names `signing_name`, which is what routes the
/// request. The signature itself is never checked here.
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
        body,
    }
}

/// One API Gateway control-plane call that has to be accepted with `expected`.
async fn apigw(
    router: &MultiServiceRouter,
    case: &str,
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
        "setup {case:?}: expected HTTP {expected} from {method} {path}, got {} with {:?}",
        answered.status,
        answered.text()
    );
    answered.json()
}

/// One AWS Lambda call over its `restJson1` wire, answering its status and parsed body.
async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let answered = dispatch(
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
    .await;
    (answered.status, answered.json())
}

/// One Amazon Cognito user-pool call over its `awsJson1_1` wire that has to be accepted — the same
/// wire a client mints and reissues a token over, so every token presented below is one the pool
/// ITSELF signed.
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
        "setup {operation}: expected HTTP 200, got {} with {:?}",
        answered.status,
        answered.text()
    );
    answered.json()
}

/// One Verified Permissions call over its `awsJson1_0` wire that has to be accepted — the same
/// wire the authorizer's function asks for a decision over, so every policy the rows turn on is
/// one that service really holds.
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
        "setup {operation}: expected HTTP 200, got {} with {:?}",
        answered.status,
        answered.text()
    );
    answered.json()
}

/// A required non-empty string member of a response body.
fn member(case: &str, body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| panic!("setup {case:?}: must carry a non-empty {name:?}, got {body}"))
}

/// A .zip deployment package holding `source` as the module the handler names, written in memory
/// the way a caller uploads one.
fn package(source: &str) -> Vec<u8> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut buffer);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        writer
            .write_all(source.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    buffer.into_inner()
}

/// The user pool the token comes from: its id, its ARN, the app client the sign-in goes through
/// and the subject the pool holds for the created user.
struct Pool {
    id: String,
    arn: String,
    client_id: String,
    subject: String,
}

impl Pool {
    /// The entity id the identity source generates for the signed-in user: `<pool id>|<sub>`.
    fn principal_entity_id(&self) -> String {
        format!("{}|{}", self.id, self.subject)
    }

    /// The entity id a pool GROUP reaches the policy store as: `<pool id>|<group>`.
    fn group_entity_id(&self) -> String {
        format!("{}|{GROUP}", self.id)
    }
}

/// Mint the pool, its app client, the group and the member of it, so the identity the rows present
/// is one the pool holds and the token is one it signed.
async fn pool_with_a_member(router: &MultiServiceRouter) -> Pool {
    let created = cognito(
        router,
        "CreateUserPool",
        json!({ "PoolName": "avp-request-authorizer-pool" }),
    )
    .await;
    let id = member("CreateUserPool", &created["UserPool"], "Id");
    let arn = member("CreateUserPool", &created["UserPool"], "Arn");
    let client = cognito(
        router,
        "CreateUserPoolClient",
        json!({
            "UserPoolId": id,
            "ClientName": "avp-request-authorizer-client",
            // The flow the sign-in below uses, plus the refresh flow AWS requires beside any
            // other `ALLOW_` flow.
            "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = member("CreateUserPoolClient", &client["UserPoolClient"], "ClientId");
    let user = cognito(
        router,
        "AdminCreateUser",
        json!({ "UserPoolId": id, "Username": USERNAME }),
    )
    .await;
    let subject = user["User"]["Attributes"]
        .as_array()
        .expect("the stored user attributes")
        .iter()
        .find(|attribute| attribute.get("Name").and_then(Value::as_str) == Some("sub"))
        .map(|attribute| member("AdminCreateUser", attribute, "Value"))
        .expect("the created user's own subject attribute");
    cognito(
        router,
        "AdminSetUserPassword",
        json!({
            "UserPoolId": id,
            "Username": USERNAME,
            "Password": PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    cognito(
        router,
        "CreateGroup",
        json!({ "UserPoolId": id, "GroupName": GROUP }),
    )
    .await;
    cognito(
        router,
        "AdminAddUserToGroup",
        json!({ "UserPoolId": id, "Username": USERNAME, "GroupName": GROUP }),
    )
    .await;
    Pool {
        id,
        arn,
        client_id,
        subject,
    }
}

/// Sign the member in and answer the identity token the pool issues for that sign-in.
async fn issued_token(router: &MultiServiceRouter, pool: &Pool) -> String {
    let authenticated = cognito(
        router,
        "AdminInitiateAuth",
        json!({
            "UserPoolId": pool.id,
            "ClientId": pool.client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": USERNAME, "PASSWORD": PASSWORD },
        }),
    )
    .await;
    member(
        "AdminInitiateAuth",
        &authenticated["AuthenticationResult"],
        "IdToken",
    )
}

/// The policy store the decisions are taken in: a store whose identity source is the pool, mapping
/// its groups to [`GROUP_TYPE`], and one static `permit` per route that has one. Answers the
/// store's id.
async fn policy_store(router: &MultiServiceRouter, pool: &Pool) -> String {
    let created = avp(
        router,
        "CreatePolicyStore",
        json!({ "validationSettings": { "mode": "OFF" } }),
    )
    .await;
    let store = member("CreatePolicyStore", &created, "policyStoreId");
    avp(
        router,
        "CreateIdentitySource",
        json!({
            "policyStoreId": store,
            "principalEntityType": PRINCIPAL_TYPE,
            "configuration": {
                "cognitoUserPoolConfiguration": {
                    "userPoolArn": pool.arn,
                    "clientIds": [pool.client_id],
                    "groupConfiguration": { "groupEntityType": GROUP_TYPE },
                },
            },
        }),
    )
    .await;
    for route in ROUTES {
        let named = match route.permit {
            Permit::PoolGroupId => pool.group_entity_id(),
            Permit::BareGroupName => GROUP.to_string(),
            Permit::None => continue,
        };
        let statement = format!(
            "permit(principal in {GROUP_TYPE}::\"{named}\", \
             action == {ACTION_TYPE}::\"{action}\", \
             resource == {RESOURCE_TYPE}::\"{RESOURCE_ID}\");",
            action = action_of(route.template),
        );
        avp(
            router,
            "CreatePolicy",
            json!({
                "policyStoreId": store,
                "definition": { "static": { "statement": statement } },
            }),
        )
        .await;
    }
    store
}

/// The action id the authorizer's function derives for `template`: the verb it was addressed with,
/// lower-cased, and the resource template the request matched.
fn action_of(template: &str) -> String {
    format!("get {template}")
}

/// Create the authorizer's function, with the store it asks handed to it as its own environment,
/// and answer its ARN once Lambda reports it `Active`.
async fn created_function(router: &MultiServiceRouter, store: &str) -> String {
    let (status, created) = lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Environment": {
                "Variables": {
                    STORE_VARIABLE: store,
                    ACTION_TYPE_VARIABLE: ACTION_TYPE,
                    RESOURCE_TYPE_VARIABLE: RESOURCE_TYPE,
                    RESOURCE_ID_VARIABLE: RESOURCE_ID,
                },
            },
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(AUTHORIZER_SOURCE)),
            },
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup CreateFunction: expected HTTP 201, got {status} with {created}"
    );
    let arn = member("CreateFunction", &created, "FunctionArn");
    let deadline = Instant::now() + WAIT;
    loop {
        let (_, configuration) = lambda(
            router,
            "GET",
            &format!("/2015-03-31/functions/{FUNCTION}/configuration"),
            None,
        )
        .await;
        if configuration.get("State").and_then(Value::as_str) == Some("Active") {
            return arn;
        }
        assert!(
            Instant::now() < deadline,
            "setup CreateFunction: the function never became Active, last read {configuration}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// Stand the api up: one `REQUEST` authorizer over the function, one `CUSTOM`-authorized `GET`
/// per route behind a `MOCK` integration whose response template renders what the authorizer
/// published, and a deployment to [`STAGE`]. Answers the api's id.
async fn deployed(router: &MultiServiceRouter, function_arn: &str) -> String {
    let api = apigw(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({
            "name": "avp-gated-request-authorizer",
            "endpointConfiguration": { "types": ["REGIONAL"] },
        })),
        201,
    )
    .await;
    let api = member("CreateRestApi", &api, "id");
    let resources = apigw(
        router,
        "GetResources",
        "GET",
        &format!("/restapis/{api}/resources"),
        None,
        200,
    )
    .await;
    let root = resources
        .get("item")
        .and_then(Value::as_array)
        .and_then(|items| items.first())
        .map(|item| member("GetResources", item, "id"))
        .expect("the api's root resource");

    let authorizer = apigw(
        router,
        "CreateAuthorizer",
        "POST",
        &format!("/restapis/{api}/authorizers"),
        Some(json!({
            "name": "avp-authorizer",
            "type": "REQUEST",
            "authorizerUri": format!(
                "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/{function_arn}/\
                 invocations"
            ),
            "identitySource": format!("method.request.header.{TOKEN_HEADER}"),
            // Nothing is HELD, so each row's own invocation decides it: the rows differ in the
            // token presented and in the route addressed, not in what a cache kept.
            "authorizerResultTtlInSeconds": 0,
        })),
        201,
    )
    .await;
    let authorizer = member("CreateAuthorizer", &authorizer, "id");
    // "Grants a principal permission to use a function", scoped to the authorizer whose function
    // is invoked — without it the gateway obtains no decision at all.
    let (status, granted) = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{FUNCTION}/policy"),
        Some(json!({
            "StatementId": "apigateway-invoke-the-authorizer",
            "Action": "lambda:InvokeFunction",
            "Principal": "apigateway.amazonaws.com",
            "SourceArn": format!(
                "arn:aws:execute-api:{REGION}:{account}:{api}/authorizers/{authorizer}",
                account = engine::emulator_account_id(),
            ),
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup AddPermission: expected HTTP 201, got {status} with {granted}"
    );

    // The resource tree, parents before children, so a path parameter is created under the
    // literal part it hangs off.
    let mut created: std::collections::BTreeMap<&str, String> = std::collections::BTreeMap::new();
    for route in ROUTES {
        let parent = if route.parent.is_empty() {
            root.clone()
        } else {
            created
                .get(route.parent)
                .unwrap_or_else(|| panic!("setup CreateResource: {} comes first", route.parent))
                .clone()
        };
        let resource = apigw(
            router,
            "CreateResource",
            "POST",
            &format!("/restapis/{api}/resources/{parent}"),
            Some(json!({ "pathPart": route.part })),
            201,
        )
        .await;
        let resource = member("CreateResource", &resource, "id");
        let mut method = json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer });
        if let Some(parameter) = route.parameter {
            let source = format!("method.request.path.{parameter}");
            method["requestParameters"] = json!({ source: true });
        }
        apigw(
            router,
            "PutMethod",
            "PUT",
            &format!("/restapis/{api}/resources/{resource}/methods/GET"),
            Some(method),
            201,
        )
        .await;
        // A `MOCK` integration, so what an ADMITTED call is answered with is the api's own records
        // and the authorizer's published context, and nothing else.
        apigw(
            router,
            "PutIntegration",
            "PUT",
            &format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
            Some(json!({
                "type": "MOCK",
                "requestTemplates": { "application/json": r#"{"statusCode": 200}"# },
            })),
            201,
        )
        .await;
        apigw(
            router,
            "PutMethodResponse",
            "PUT",
            &format!("/restapis/{api}/resources/{resource}/methods/GET/responses/200"),
            Some(json!({})),
            201,
        )
        .await;
        apigw(
            router,
            "PutIntegrationResponse",
            "PUT",
            &format!("/restapis/{api}/resources/{resource}/methods/GET/integration/responses/200"),
            Some(json!({
                "responseTemplates": { "application/json": RESPONSE_TEMPLATE },
            })),
            201,
        )
        .await;
        created.insert(route.template, resource);
    }

    let deployment = apigw(
        router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "description": "the snapshot the stage serves" })),
        201,
    )
    .await;
    let deployment = member("CreateDeployment", &deployment, "id");
    apigw(
        router,
        "CreateStage",
        "POST",
        &format!("/restapis/{api}/stages"),
        Some(json!({ "stageName": STAGE, "deploymentId": deployment })),
        201,
    )
    .await;
    api
}

/// The response template every admitted route renders: the action the authorizer derived, the
/// verdict the store computed and the principal it resolved the token to, each read back out of
/// the `context` the authorizer published.
const RESPONSE_TEMPLATE: &str = concat!(
    r#"{"action":"$context.authorizer.action","#,
    r#""decision":"$context.authorizer.decision","#,
    r#""principal":"$context.authorizer.principalId"}"#,
);

/// One request to the api's own invoke endpoint, presenting `token` as a bearer credential at the
/// authorizer's identity source and no SigV4 credential, as a client of a custom-authorized method
/// sends none.
async fn invoke(router: &MultiServiceRouter, api: &str, path: &str, token: &str) -> Answered {
    dispatch(
        router,
        "GET",
        &format!("{api}.execute-api.{REGION}.amazonaws.com"),
        &format!("/{STAGE}{path}"),
        &[(TOKEN_HEADER, &format!("{BEARER}{token}"))],
        Bytes::new(),
    )
    .await
}

/// The route a row addresses, by its resource template.
fn route_of(template: &str) -> &'static Route {
    ROUTES
        .iter()
        .find(|route| route.template == template)
        .unwrap_or_else(|| panic!("{template:?} is one of this suite's routes"))
}

/// RULE: a `CUSTOM`-authorized method behind a `REQUEST` authorizer is decided by the policy that
/// authorizer's function returned for THIS request — built from the verb and the resource template
/// the request matched, and from the verdict the authorization service computed on the token's own
/// claims — so an admitted call is served the method's integration with the authorizer's context
/// rendered, and a denied one is refused `403` with the gateway's explicit-deny sentence in full.
#[tokio::test]
async fn a_request_authorizers_token_verdict_decides_its_gated_stage() {
    let router = emulator();
    let pool = pool_with_a_member(&router).await;
    let store = policy_store(&router, &pool).await;
    let function_arn = created_function(&router, &store).await;
    let api = deployed(&router, &function_arn).await;
    let refused_body = json!({ MESSAGE_MEMBER: EXPLICIT_DENY });

    // The token the pool minted while the user was in the group, and — from the beat that removes
    // the membership on — the one it reissued afterwards.
    let minted = issued_token(&router, &pool).await;
    let mut reissued = String::new();
    for beat in BEATS {
        if beat.removes_membership {
            cognito(
                &router,
                "AdminRemoveUserFromGroup",
                json!({ "UserPoolId": pool.id, "Username": USERNAME, "GroupName": GROUP }),
            )
            .await;
            reissued = issued_token(&router, &pool).await;
            assert_ne!(
                reissued, minted,
                "case {:?}: the pool must issue a NEW token to carry the new claims",
                beat.case
            );
        }
        for row in beat.rows {
            let case = format!("{} / {}", beat.case, row.case);
            let route = route_of(row.route);
            let token = match row.token {
                Token::Minted => &minted,
                Token::Reissued => &reissued,
            };
            let answered = invoke(&router, &api, route.path, token).await;
            let expected_status = if row.admitted { 200 } else { REFUSED_STATUS };
            assert_eq!(
                answered.status,
                expected_status,
                "case {case:?}: expected HTTP {expected_status} at {:?}, got {} with {:?}",
                route.path,
                answered.status,
                answered.text()
            );
            if !row.admitted {
                assert_eq!(
                    answered.json(),
                    refused_body,
                    "case {case:?}: expected the refusal body {refused_body} exactly, got {:?}",
                    answered.text()
                );
                continue;
            }
            let expected = json!({
                ACTION_MEMBER: action_of(route.template),
                DECISION_MEMBER: ALLOW,
                PRINCIPAL_MEMBER: pool.principal_entity_id(),
            });
            assert_eq!(
                answered.json(),
                expected,
                "case {case:?}: expected the integration to render {expected}, got {:?}",
                answered.text()
            );
        }
    }
}
