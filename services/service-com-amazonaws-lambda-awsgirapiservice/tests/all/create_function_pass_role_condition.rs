// SPDX-License-Identifier: CC0-1.0

//! The `iam:PassRole` decision a request that HANDS THIS SERVICE an execution role is settled
//! by, over the restJson1 wire.
//!
//! RULE under test: configuring a function with an execution role asks Lambda to ACT AS that
//! role, which is the IAM action `iam:PassRole` performed on the ROLE — separate from the
//! permission to make the call itself ("to pass a role to a service, a user must have
//! permission to pass the role to the service"). So a caller allowed `lambda:CreateFunction`
//! but holding no readable grant of `iam:PassRole` for the role it names is refused with the
//! AWS common `AccessDeniedException` (HTTP 403) carrying the one sentence IAM words an
//! authorization failure with — naming the action and the ROLE's ARN — and nothing is created.
//! The decision carries the condition key `iam:PassedToService`, whose value is the service
//! principal the role is handed to, so a grant written over that key authorizes passing the
//! role to THIS service alone.
//!
//! The decision is the real one: the caller's role and its inline policy are made with IAM's
//! and STS's OWN operations over the same engine (`CreateRole`, `PutRolePolicy`, `AssumeRole`),
//! so the documents the gate reads are the ones those calls wrote and the caller signs with the
//! access key id `AssumeRole` answered. Whether a create landed is read back through
//! `GetFunction`, so a refusal that nonetheless stored a function fails here.
//!
//! The rows differ along what the rule generalises over: whether the caller is granted the
//! action at all, the RESOURCE the grant is written at (every resource, exactly the role it
//! passes, another role of the account), the CONDITION the grant is held under (an equality on
//! the service the role is passed to, an equality naming another service, the `IfExists`
//! spelling, a negated equality, and no condition at all), an explicit `Deny` beside an allow —
//! and the OPERATION that hands the role over (the create, and the configuration update that
//! replaces an execution role).

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use base64::Engine as _;
use serde_json::{json, Value};
use service_com_amazonaws_lambda_awsgirapiservice::state::ComAmazonawsLambdaAwsgirapiserviceState;
use service_com_amazonaws_lambda_awsgirapiservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::capacity_provider_authorization::xml_element;
use crate::event_source_mapping_role_access::form_encode;

/// Where `CreateFunction` is bound (`smithy_query(query="operation",
/// operation="CreateFunction")`: `POST /2015-03-31/functions`).
const FUNCTIONS_URI: &str = "/2015-03-31/functions";

/// The Region every request below signs for and addresses.
const REGION: &str = "us-east-1";

/// The access key id standing for the account's own published credential, which the fixtures
/// are built with.
const ACCOUNT_KEY_ID: &str = "AKIDTESTONLYACCOUNT2";

/// The inline policy `PutRolePolicy` REPLACES row by row, so one caller role is re-judged.
const POLICY_NAME: &str = "inline";

/// The session name the caller's role is assumed under.
const SESSION: &str = "passer";

/// The role every row signs as, the role it hands over, and a second role of the account a
/// grant can be scoped to instead.
const CALLER_ROLE: &str = "passer-role";
const EXECUTION_ROLE: &str = "lambda-exec-passed";
const OTHER_ROLE: &str = "lambda-exec-other";

/// The service principal a function's execution role is handed TO, which is also the principal
/// its trust policy admits.
const LAMBDA_PRINCIPAL: &str = "lambda.amazonaws.com";

/// Another service principal, so a grant can be scoped to a service this call is not.
const OTHER_PRINCIPAL: &str = "ec2.amazonaws.com";

/// The action a hand-over is performed under, and the condition key it is decided with — IAM's
/// own, not this service's, because the resource is the ROLE.
const PASS_ROLE_ACTION: &str = "iam:PassRole";
const PASSED_TO_SERVICE_KEY: &str = "iam:PassedToService";

/// The wire name and status of the refusal, which no operation of this service models.
const ACCESS_DENIED: &str = "AccessDeniedException";
const ACCESS_DENIED_STATUS: u16 = 403;

/// The account id every ARN of this emulator carries.
fn account() -> &'static str {
    ::engine::emulator_account_id()
}

/// The ARN the account holds the role `role` under.
fn role_arn(role: &str) -> String {
    format!("arn:aws:iam::{}:role/{role}", account())
}

/// The principal ARN the session assumed from `role` speaks for — what a refusal must name.
fn session_arn(role: &str) -> String {
    format!("arn:aws:sts::{}:assumed-role/{role}/{SESSION}", account())
}

/// What a dispatched request answered.
struct Answer {
    status: u16,
    body: bytes::Bytes,
    error_type: Option<String>,
}

impl Answer {
    fn json(&self) -> Value {
        if self.body.is_empty() {
            return Value::Null;
        }
        serde_json::from_slice(&self.body).unwrap_or(Value::Null)
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).to_string()
    }

    fn error_code(&self) -> String {
        self.error_type
            .clone()
            .or_else(|| {
                self.json()
                    .get("__type")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            })
            .unwrap_or_else(|| self.text())
    }

    /// The `Message` an error body carries — this service spells the member with a capital.
    fn message(&self) -> String {
        let document = self.json();
        document
            .get("Message")
            .or_else(|| document.get("message"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

/// Lambda beside the IAM and STS services over ONE shared engine, which is what `core/router`
/// assembles.
fn router_with_identity() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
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

/// Move every stored function's activation instant into the past, so the next call sees the
/// `Pending` -> `Active` transition the clock owes. This is what waiting would do, without
/// waiting.
fn make_activation_due(engine: &Arc<engine::InMemoryEngine>) {
    let state = engine.state::<ComAmazonawsLambdaAwsgirapiserviceState>();
    let mut store = state.lock();
    let past = SystemTime::now() - Duration::from_secs(1);
    for function in store.functions.values_mut() {
        function.active_due = past;
    }
}

/// One Lambda request signed with `access_key_id`.
async fn lambda(
    router: &MultiServiceRouter,
    access_key_id: &str,
    method: &str,
    uri: &str,
    body: &Value,
) -> Answer {
    let payload = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(body).expect("the test request body must serialize")
    };
    let request = http::Request::builder()
        .method(method)
        .uri(format!("http://lambda.{REGION}.amazonaws.com{uri}"))
        .header("host", format!("lambda.{REGION}.amazonaws.com"))
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={access_key_id}/20260101/{REGION}/lambda/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(payload))
        .expect("the test request must build");
    let response = router.dispatch(request).await;
    let (parts, body) = response.into_parts();
    Answer {
        status: parts.status.as_u16(),
        error_type: parts
            .headers
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .map(str::to_string),
        body,
    }
}

/// One `awsQuery` call to IAM or STS, signed with the account's own credential.
async fn query(
    router: &MultiServiceRouter,
    signing_name: &str,
    version: &str,
    action: &str,
    params: &[(&str, String)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri(format!("https://{signing_name}.amazonaws.com/"))
        .header("host", format!("{signing_name}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential={ACCOUNT_KEY_ID}/20260101/{REGION}/{signing_name}/\
                 aws4_request, SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("a well-formed awsQuery request");
    let response = router.dispatch(request).await;
    (
        response.status().as_u16(),
        String::from_utf8_lossy(response.body()).to_string(),
    )
}

/// Create `role` with a trust policy admitting the service principal `principal`.
async fn given_service_role(router: &MultiServiceRouter, role: &str, principal: &str) {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": principal },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", role.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateRole {role:?} must succeed, got {status} {body}"
    );
}

/// Put `document` on `role` as its inline policy, REPLACING the policy of that name.
async fn given_role_policy(router: &MultiServiceRouter, case: &str, role: &str, document: &Value) {
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "PutRolePolicy",
        &[
            ("RoleName", role.to_string()),
            ("PolicyName", POLICY_NAME.to_string()),
            ("PolicyDocument", document.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy must succeed, got {status} {body}"
    );
}

/// Create `role` with a trust policy this account satisfies and assume it: the answer is the
/// access key id of the session every row signs with.
async fn given_assumed_role(router: &MultiServiceRouter, role: &str) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "AWS": format!("arn:aws:iam::{}:root", account()) },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, body) = query(
        router,
        "iam",
        "2010-05-08",
        "CreateRole",
        &[
            ("RoleName", role.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateRole {role:?} must succeed, got {status} {body}"
    );
    let (status, body) = query(
        router,
        "sts",
        "2011-06-15",
        "AssumeRole",
        &[
            ("RoleArn", role_arn(role)),
            ("RoleSessionName", SESSION.to_string()),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: AssumeRole on {role:?} must succeed, got {status} {body}"
    );
    xml_element(&body, "AccessKeyId")
        .unwrap_or_else(|| panic!("setup: AssumeRole must answer an AccessKeyId, got {body}"))
}

/// The `CreateFunction` body for `name`, handing over `role`.
fn create_body(name: &str, role: &str) -> Value {
    let package: Vec<u8> = (0..64u16)
        .map(|byte| u8::try_from(byte % 251).unwrap_or(0))
        .collect();
    json!({
        "FunctionName": name,
        "Role": role,
        "Runtime": "python3.12",
        "Handler": "index.handler",
        "Code": { "ZipFile": base64::engine::general_purpose::STANDARD.encode(&package) },
    })
}

/// Whether the account holds a function under `name`, read with the account's own credential.
async fn function_is_held(router: &MultiServiceRouter, name: &str) -> bool {
    let read = lambda(
        router,
        ACCOUNT_KEY_ID,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}"),
        &Value::Null,
    )
    .await;
    read.status == 200
}

/// The execution role `GetFunction` reports for `name`.
async fn reported_role(router: &MultiServiceRouter, name: &str) -> String {
    let read = lambda(
        router,
        ACCOUNT_KEY_ID,
        "GET",
        &format!("{FUNCTIONS_URI}/{name}"),
        &Value::Null,
    )
    .await;
    assert_eq!(
        read.status,
        200,
        "GetFunction {name:?} must be served, got {} {}",
        read.status,
        read.text()
    );
    read.json()["Configuration"]["Role"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// The document in force on the caller: the service grant every row needs to reach the handler
/// at all, plus whatever the row says about `iam:PassRole`.
fn caller_document(pass_role: &[Value]) -> Value {
    let mut statements = vec![json!({
        "Effect": "Allow",
        "Action": ["lambda:CreateFunction", "lambda:UpdateFunctionConfiguration"],
        "Resource": "*",
    })];
    statements.extend(pass_role.iter().cloned());
    json!({ "Version": "2012-10-17", "Statement": statements })
}

/// One `iam:PassRole` statement at `resource`, held under `condition` where the row states one.
fn pass_role_statement(effect: &str, resource: &str, condition: Value) -> Value {
    let mut statement = json!({
        "Effect": effect,
        "Action": PASS_ROLE_ACTION,
        "Resource": resource,
    });
    if !condition.is_null() {
        statement["Condition"] = condition;
    }
    statement
}

/// The sentence IAM refuses a call no readable identity-based document allows with.
fn default_deny_message(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         because no identity-based policy allows the {action} action"
    )
}

/// The sentence IAM refuses a call an explicit `Deny` covers with.
fn explicit_deny_message(principal: &str, action: &str, resource: &str) -> String {
    format!(
        "User: {principal} is not authorized to perform: {action} on resource: {resource} \
         with an explicit deny in an identity-based policy"
    )
}

/// One row: what the caller's policies say about `iam:PassRole`, whether the hand-over is
/// served, and — when it is not — the sentence the refusal carries.
struct Row {
    case: &'static str,
    pass_role: Vec<Value>,
    served: bool,
    explicit_deny: bool,
}

/// The documents the rule is asserted over.
fn rows() -> Vec<Row> {
    let passed = role_arn(EXECUTION_ROLE);
    let other = role_arn(OTHER_ROLE);
    vec![
        Row {
            case: "no statement about the action at all",
            pass_role: Vec::new(),
            served: false,
            explicit_deny: false,
        },
        Row {
            case: "the action on every resource, under no condition",
            pass_role: vec![pass_role_statement("Allow", "*", Value::Null)],
            served: true,
            explicit_deny: false,
        },
        Row {
            case: "the action on exactly the role it passes",
            pass_role: vec![pass_role_statement("Allow", &passed, Value::Null)],
            served: true,
            explicit_deny: false,
        },
        Row {
            case: "the action on another role of the account only",
            pass_role: vec![pass_role_statement("Allow", &other, Value::Null)],
            served: false,
            explicit_deny: false,
        },
        Row {
            case: "the action conditioned on the service the role is passed to",
            pass_role: vec![pass_role_statement(
                "Allow",
                "*",
                json!({ "StringEquals": { PASSED_TO_SERVICE_KEY: LAMBDA_PRINCIPAL } }),
            )],
            served: true,
            explicit_deny: false,
        },
        Row {
            case: "the action conditioned on another service entirely",
            pass_role: vec![pass_role_statement(
                "Allow",
                "*",
                json!({ "StringEquals": { PASSED_TO_SERVICE_KEY: OTHER_PRINCIPAL } }),
            )],
            served: false,
            explicit_deny: false,
        },
        Row {
            case: "the IfExists spelling of that equality, naming another service",
            pass_role: vec![pass_role_statement(
                "Allow",
                "*",
                json!({ "StringEqualsIfExists": { PASSED_TO_SERVICE_KEY: OTHER_PRINCIPAL } }),
            )],
            served: false,
            explicit_deny: false,
        },
        Row {
            case: "the action conditioned on the service NOT being this one",
            pass_role: vec![pass_role_statement(
                "Allow",
                "*",
                json!({ "StringNotEquals": { PASSED_TO_SERVICE_KEY: LAMBDA_PRINCIPAL } }),
            )],
            served: false,
            explicit_deny: false,
        },
        Row {
            case: "the action conditioned on the service NOT being another one",
            pass_role: vec![pass_role_statement(
                "Allow",
                "*",
                json!({ "StringNotEquals": { PASSED_TO_SERVICE_KEY: OTHER_PRINCIPAL } }),
            )],
            served: true,
            explicit_deny: false,
        },
        Row {
            case: "the action allowed everywhere and denied on the role it passes",
            pass_role: vec![
                pass_role_statement("Allow", "*", Value::Null),
                pass_role_statement("Deny", &passed, Value::Null),
            ],
            served: false,
            explicit_deny: true,
        },
        Row {
            case: "the whole IAM namespace on every resource",
            pass_role: vec![json!({
                "Effect": "Allow",
                "Action": "iam:*",
                "Resource": "*",
            })],
            served: true,
            explicit_deny: false,
        },
    ]
}

/// RULE: `CreateFunction` hands Lambda the execution role it names, so it is authorized as
/// `iam:PassRole` on that ROLE under the `iam:PassedToService` value this service fixes — and a
/// caller whose documents do not allow that is refused `AccessDeniedException` with nothing
/// created.
#[tokio::test]
async fn creating_a_function_needs_the_callers_pass_role_for_its_execution_role() {
    let (router, _engine) = router_with_identity();
    given_service_role(&router, EXECUTION_ROLE, LAMBDA_PRINCIPAL).await;
    given_service_role(&router, OTHER_ROLE, LAMBDA_PRINCIPAL).await;
    let caller_key = given_assumed_role(&router, CALLER_ROLE).await;
    let passed = role_arn(EXECUTION_ROLE);

    for (index, row) in rows().into_iter().enumerate() {
        given_role_policy(&router, row.case, CALLER_ROLE, &caller_document(&row.pass_role)).await;
        let name = format!("passed-{index:02}");
        let answered = lambda(
            &router,
            &caller_key,
            "POST",
            FUNCTIONS_URI,
            &create_body(&name, &passed),
        )
        .await;

        if row.served {
            assert_eq!(
                answered.status,
                201,
                "case {:?}: the hand-over is granted, so the create must be served, got {} {}",
                row.case,
                answered.status,
                answered.text()
            );
            assert_eq!(
                reported_role(&router, &name).await,
                passed,
                "case {:?}: the stored function must carry the role it was handed",
                row.case
            );
            continue;
        }

        assert_eq!(
            answered.status,
            ACCESS_DENIED_STATUS,
            "case {:?}: the hand-over is withheld, so the create must be refused, got {} {}",
            row.case,
            answered.status,
            answered.text()
        );
        assert_eq!(
            answered.error_code(),
            ACCESS_DENIED,
            "case {:?}: expected {ACCESS_DENIED}, got {}",
            row.case,
            answered.text()
        );
        let expected = if row.explicit_deny {
            explicit_deny_message(&session_arn(CALLER_ROLE), PASS_ROLE_ACTION, &passed)
        } else {
            default_deny_message(&session_arn(CALLER_ROLE), PASS_ROLE_ACTION, &passed)
        };
        assert_eq!(
            answered.message(),
            expected,
            "case {:?}: expected IAM's refusal naming the role, got {:?}",
            row.case,
            answered.message()
        );
        assert!(
            !function_is_held(&router, &name).await,
            "case {:?}: a refused create must leave nothing a later caller can read",
            row.case
        );
    }
}

/// RULE: the same decision is taken wherever a role is handed over — a configuration update
/// that REPLACES the execution role is refused for a role the caller may not pass, and the
/// function keeps the role it had; the identical update is served once the grant covers it.
#[tokio::test]
async fn replacing_an_execution_role_needs_the_callers_pass_role_for_the_new_role() {
    let (router, engine) = router_with_identity();
    given_service_role(&router, EXECUTION_ROLE, LAMBDA_PRINCIPAL).await;
    given_service_role(&router, OTHER_ROLE, LAMBDA_PRINCIPAL).await;
    let caller_key = given_assumed_role(&router, CALLER_ROLE).await;
    let passed = role_arn(EXECUTION_ROLE);
    let other = role_arn(OTHER_ROLE);
    let name = "replaced";

    let created = lambda(
        &router,
        ACCOUNT_KEY_ID,
        "POST",
        FUNCTIONS_URI,
        &create_body(name, &passed),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup: CreateFunction as the account must succeed, got {} {}",
        created.status,
        created.text()
    );
    // A configuration update addresses the function as a whole, which a function still coming
    // up is not ready to take: the transition the clock owes is made due rather than waited for.
    make_activation_due(&engine);

    // The caller may pass the role the function already carries, and nothing else.
    let case = "a grant scoped to the role the function already carries";
    given_role_policy(
        &router,
        case,
        CALLER_ROLE,
        &caller_document(&[pass_role_statement("Allow", &passed, Value::Null)]),
    )
    .await;
    let refused = lambda(
        &router,
        &caller_key,
        "PUT",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &json!({ "Role": other }),
    )
    .await;
    assert_eq!(
        refused.status,
        ACCESS_DENIED_STATUS,
        "case {case:?}: replacing with a role the caller may not pass must be refused, got {} {}",
        refused.status,
        refused.text()
    );
    assert_eq!(
        refused.message(),
        default_deny_message(&session_arn(CALLER_ROLE), PASS_ROLE_ACTION, &other),
        "case {case:?}: expected IAM's refusal naming the new role, got {:?}",
        refused.message()
    );
    assert_eq!(
        reported_role(&router, name).await,
        passed,
        "case {case:?}: a refused update must leave the function's role as it was"
    );

    // Widened to the role it is replacing with: the identical update is then served.
    let case = "the grant widened to the new role";
    given_role_policy(
        &router,
        case,
        CALLER_ROLE,
        &caller_document(&[pass_role_statement("Allow", "*", Value::Null)]),
    )
    .await;
    let served = lambda(
        &router,
        &caller_key,
        "PUT",
        &format!("{FUNCTIONS_URI}/{name}/configuration"),
        &json!({ "Role": other }),
    )
    .await;
    assert_eq!(
        served.status,
        200,
        "case {case:?}: the identical update must be served once the grant covers it, got {} {}",
        served.status,
        served.text()
    );
    assert_eq!(
        reported_role(&router, name).await,
        other,
        "case {case:?}: the function must carry the role the update handed over"
    );
}
