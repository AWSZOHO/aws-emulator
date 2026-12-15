// SPDX-License-Identifier: CC0-1.0

//! The CREDENTIAL a `REQUEST` (Lambda) authorizer of a deployed HTTP api stage is invoked
//! under: a session of the role its `AuthorizerCredentialsArn` names.
//!
//! The rule these cases assert, one level above the recorded case (one api with a trusted and
//! an untrusted credentials role over one function):
//!
//! > **"Specifies the required credentials as an IAM role for API Gateway to invoke the
//! > authorizer" (`Authorizer$AuthorizerCredentialsArn`), so the invocation of that
//! > authorizer's function is made as a SESSION of that role — which exists only where the
//! > role's own trust policy lets the API Gateway service principal perform `sts:AssumeRole`,
//! > and which AWS Lambda then judges on the policies in force on that role. An authorizer
//! > whose role the gateway cannot assume, or whose role may not invoke the function, reaches
//! > no decision at all: the request is answered the gateway's own `500`
//! > `{"message":"Internal Server Error"}`, while an authorizer naming no role — or one this
//! > emulator holds no record of — is invoked as the gateway itself and decides the request as
//! > before. A sibling route of the same stage whose `AuthorizationType` is `NONE` needs no
//! > decision, so it keeps answering from the same integration either way.**
//!
//! Nothing asserted here is a value this emulator fills in: every role is the record
//! `iam:CreateRole` and `iam:PutRolePolicy` wrote, the decision is the answer of a function
//! AWS Lambda holds and runs, and the admitted body is that function's own output — which is
//! why this service, AWS Lambda, IAM and the token service are mounted on ONE engine.
//! The authorizer's function ALWAYS authorizes what it is asked about, so a refused row is a
//! row whose invocation was never made rather than one the function decided.
//!
//! The rows span what the rule generalises over: whether the authorizer names a credentials
//! role at all, whether this emulator's IAM holds the one it names, which service principal
//! that role's trust policy admits, the effect it states, the wildcard the assume action may
//! be named under, and whether the role's own identity policy allows the invocation of the
//! function. The recorded case is the first two rows.
//!
//! The second case walks the SAME rule along time rather than across configurations: every
//! call resolves the role's grants from what IAM holds at that moment, so a standing api whose
//! credentials role loses the invoke grant refuses the next call and one whose role is granted
//! it again admits one — the trusted and the untrusted cell of one api, which is what the
//! recorded steps do.
//!
//! What this suite does NOT own: the identity-source precondition in front of the invocation
//! (`http_api_request_authorizer.rs`), the two decision formats and the cache
//! (`http_api_backend_dispatch.rs`, `http_api_request_authorizer_cache_keying.rs`), and the
//! grant that admits the invocation of an `AWS_PROXY` route's own function
//! (`http_api_lambda_invoke_permission.rs`).

use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::http_api_backend_dispatch::{
    control, gateway_may_invoke, given_ungranted_function, lambda, lambda_integration,
};
use crate::query_form::form_encode;
use crate::websocket_handshake_data_plane::{message, send, Answer};

/// The Region every call below is signed for — the one the function and the api live in, so
/// the ARNs here name the Region of those records.
const REGION: &str = "us-east-1";

/// The service principal API Gateway assumes a credentials role as, and the action a trust
/// policy has to admit for it ("the trust relationship policy document that grants an entity
/// permission to assume the role", `CreateRole$AssumeRolePolicyDocument`).
const GATEWAY_PRINCIPAL: &str = "apigateway.amazonaws.com";
const ASSUME_ROLE_ACTION: &str = "sts:AssumeRole";

/// The action an invocation of a function performs, which the credentials role has to hold for
/// the authorizer to run ("`Invoke` … requires permission for the `lambda:InvokeFunction`
/// action"), and another action of the same service, which grants no invocation.
const INVOKE_FUNCTION_ACTION: &str = "lambda:InvokeFunction";
const OTHER_LAMBDA_ACTION: &str = "lambda:GetFunction";

/// The name the inline grant on a row's credentials role is written under, which is also the
/// name the second case takes away and writes again while the api stands
/// (`PutRolePolicy$PolicyName`).
const INVOKE_POLICY: &str = "invoke-the-authorizer";

/// The three routes every row's api serves: the ungated sibling, and the gated route whose
/// authorizer carries the row's credentials role.
const OPEN_ROUTE: (&str, &str) = ("GET /open", "/open");
const GATED_ROUTE: (&str, &str) = ("GET /gated", "/gated");

/// The stage that serves the api's root, which every row deploys with auto-deploy on.
const STAGE: &str = "$default";

/// The header the authorizer declares as its one identity source, and the value every request
/// below presents for it — so no row is refused by the precondition in front of the
/// invocation.
const CALLER_HEADER: &str = "x-caller";
const CALLER_VALUE: &str = "probe";

/// The status and body the route's integration answers with when it runs.
const SERVED: u16 = 200;
const SERVED_BODY: &str = "admitted";

/// The status and sentence the gateway answers for a request whose authorizer reached no
/// decision at all.
const NO_DECISION: u16 = 500;
const NO_DECISION_MESSAGE: &str = "Internal Server Error";

/// ONE function in BOTH roles a row needs — the route's `REQUEST` authorizer and the route's
/// own `AWS_PROXY` integration — told apart by the member an authorizer event carries and a
/// proxy event does not (`type`, "REQUEST"). As the authorizer it ALWAYS authorizes, so a
/// refused row is one whose invocation never happened.
const GATE_AND_BACKEND: &str = r#"def lambda_handler(event, context):
    if event.get("type") == "REQUEST":
        return {"isAuthorized": True}
    return {"statusCode": 200, "headers": {"content-type": "text/plain"}, "body": "admitted"}
"#;

/// How long a row waits for an answer that is not the gateway's own `500`, and how often it
/// looks.
///
/// A function's FIRST invocation starts that function's runtime, and on a loaded host that
/// start can overrun the deadline the gateway gives it — a transient refusal the next request
/// does not get. Generous on purpose: the wait is for a DECISION, a condition, and no row
/// asserts on the clock.
const DECISION_WAIT: Duration = Duration::from_secs(120);
const LOOK_INTERVAL: Duration = Duration::from_millis(50);

/// What a row's authorizer names for `AuthorizerCredentialsArn`.
#[derive(Debug, Clone, Copy)]
enum Credentials {
    /// Nothing at all: the authorizer carries no credentials role.
    Absent,
    /// A role this emulator's IAM HOLDS, whose trust policy states `(effect, action,
    /// principal)` and whose inline identity policy allows `allows` on the function.
    Held {
        effect: &'static str,
        action: &'static str,
        principal: &'static str,
        allows: &'static str,
    },
    /// A well-formed role ARN this account's IAM holds no role under.
    Unheld,
}

/// One row: what the gated route's authorizer names, and whether its function is invoked.
struct Row {
    case: &'static str,
    credentials: Credentials,
    /// Whether the authorizer reaches a decision at all, which is what the gated route's
    /// answer says.
    decides: bool,
}

/// A role held by this emulator's IAM that API Gateway may assume and that may invoke the
/// function.
const ASSUMABLE: Credentials = Credentials::Held {
    effect: "Allow",
    action: ASSUME_ROLE_ACTION,
    principal: GATEWAY_PRINCIPAL,
    allows: INVOKE_FUNCTION_ACTION,
};

const ROWS: &[Row] = &[
    Row {
        // The recorded trusted cell.
        case: "a role trusting this gateway with the assume, allowed to invoke the function",
        credentials: ASSUMABLE,
        decides: true,
    },
    Row {
        // The recorded untrusted cell: the trust policy names another service's principal.
        case: "a role trusting only another service's principal",
        credentials: Credentials::Held {
            effect: "Allow",
            action: ASSUME_ROLE_ACTION,
            principal: "lambda.amazonaws.com",
            allows: INVOKE_FUNCTION_ACTION,
        },
        decides: false,
    },
    Row {
        case: "a role explicitly denying this gateway the assume",
        credentials: Credentials::Held {
            effect: "Deny",
            action: ASSUME_ROLE_ACTION,
            principal: GATEWAY_PRINCIPAL,
            allows: INVOKE_FUNCTION_ACTION,
        },
        decides: false,
    },
    Row {
        case: "the same grant written under a service wildcard for the action",
        credentials: Credentials::Held {
            effect: "Allow",
            action: "sts:*",
            principal: GATEWAY_PRINCIPAL,
            allows: INVOKE_FUNCTION_ACTION,
        },
        decides: true,
    },
    Row {
        case: "an assumable role whose own policies allow another action of Lambda, not the \
               invocation",
        credentials: Credentials::Held {
            effect: "Allow",
            action: ASSUME_ROLE_ACTION,
            principal: GATEWAY_PRINCIPAL,
            allows: OTHER_LAMBDA_ACTION,
        },
        decides: false,
    },
    Row {
        case: "a role ARN this account's IAM holds no role under, about which nothing can be \
               shown",
        credentials: Credentials::Unheld,
        decides: true,
    },
    Row {
        case: "an authorizer naming no credentials role at all",
        credentials: Credentials::Absent,
        decides: true,
    },
];

/// This service, AWS Lambda, IAM and the token service on ONE engine: the decision belongs to
/// a function Lambda runs, the credentials role is a record IAM holds, and the session of it is
/// minted by the token service.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_apigatewayv2_apigatewayv2::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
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

/// One awsQuery call to IAM as the account's own credential, which must be served.
async fn iam(emulator: &MultiServiceRouter, case: &str, action: &str, params: &[(&str, String)]) {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("https://iam.amazonaws.com/")
        .header("content-type", "application/x-www-form-urlencoded")
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEMULATOR/20260101/{REGION}/iam/aws4_request, \
                 SignedHeaders=host, Signature=not-verified"
            ),
        )
        .body(bytes::Bytes::from(body))
        .expect("the request builds");
    let response = emulator.dispatch(request).await;
    let status = response.status().as_u16();
    let answered = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: IAM {action} must succeed, got {status} {answered}"
    );
}

/// The EXECUTION role of the function every row creates, as the shared helper that creates it
/// names it (`http_api_backend_dispatch`'s `ROLE`,
/// `arn:aws:iam::<account>:role/service-role/lambda-exec`): the path IAM holds it under and the
/// name it holds it by.
///
/// A function RUNS AS that role and Lambda ASSUMES it to run the function, so a create whose
/// role this account's IAM holds nothing under — or holds without Lambda's own principal in its
/// trust policy — is refused. Every row of this suite mounts IAM, so the role has to be a record
/// IAM holds before the function is created ([`given_execution_role`]); the suites that mount no
/// IAM leave Lambda nobody to ask and need none.
const EXECUTION_ROLE_PATH: &str = "/service-role/";
const EXECUTION_ROLE_NAME: &str = "lambda-exec";

/// The principal a function's execution role has to let assume it, which is Lambda's own.
const EXECUTION_ROLE_PRINCIPAL: &str = "lambda.amazonaws.com";

/// Write the function's execution role into this emulator's IAM, so the create of the row's
/// function resolves it ([`EXECUTION_ROLE_NAME`]).
async fn given_execution_role(emulator: &MultiServiceRouter, case: &str) {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": {"Service": EXECUTION_ROLE_PRINCIPAL},
            "Action": ASSUME_ROLE_ACTION,
        }],
    })
    .to_string();
    iam(
        emulator,
        case,
        "CreateRole",
        &[
            ("RoleName", EXECUTION_ROLE_NAME.to_string()),
            ("Path", EXECUTION_ROLE_PATH.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
    )
    .await;
}

/// The ARN of the role named `name` in the account this emulator serves.
fn role_arn(name: &str) -> String {
    format!(
        "arn:aws:iam::{}:role/{name}",
        ::engine::emulator_account_id()
    )
}

/// The `AuthorizerCredentialsArn` a row's authorizer carries: a role written with IAM's own
/// operations for a row that holds one, a role ARN nothing holds for the unheld row, and
/// nothing at all for the row that names none.
async fn credentials_arn(
    emulator: &MultiServiceRouter,
    case: &str,
    credentials: Credentials,
    name: &str,
    function_arn: &str,
) -> Option<String> {
    match credentials {
        Credentials::Absent => None,
        Credentials::Unheld => Some(role_arn(name)),
        Credentials::Held {
            effect,
            action,
            principal,
            allows,
        } => {
            let trust = json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": effect,
                    "Principal": {"Service": principal},
                    "Action": action,
                }],
            })
            .to_string();
            iam(
                emulator,
                case,
                "CreateRole",
                &[
                    ("RoleName", name.to_string()),
                    ("AssumeRolePolicyDocument", trust),
                ],
            )
            .await;
            written_grant(emulator, case, name, function_arn, allows).await;
            Some(role_arn(name))
        }
    }
}

/// Write the inline policy that lets the role perform `action` on the function — the
/// `iam:PutRolePolicy` a client makes beside the role it fronts an authorizer with, and the
/// one the second case makes again while the api stands.
async fn written_grant(
    emulator: &MultiServiceRouter,
    case: &str,
    role: &str,
    function_arn: &str,
    action: &str,
) {
    let policy = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": action,
            "Resource": function_arn,
        }],
    })
    .to_string();
    iam(
        emulator,
        case,
        "PutRolePolicy",
        &[
            ("RoleName", role.to_string()),
            ("PolicyName", INVOKE_POLICY.to_string()),
            ("PolicyDocument", policy),
        ],
    )
    .await;
}

/// Take that grant back off the role — the `iam:DeleteRolePolicy` a client makes when it
/// revokes what the gateway's session may do.
async fn taken_grant(emulator: &MultiServiceRouter, case: &str, role: &str) {
    iam(
        emulator,
        case,
        "DeleteRolePolicy",
        &[
            ("RoleName", role.to_string()),
            ("PolicyName", INVOKE_POLICY.to_string()),
        ],
    )
    .await;
}

/// The function URI an `Authorizer$AuthorizerUri` names a function by: "a well-formed Lambda
/// function URI, for example,
/// arn:aws:apigateway:{region}:lambda:path/2015-03-31/functions/{function-arn}/invocations".
fn authorizer_uri(function_arn: &str) -> String {
    format!(
        "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/{function_arn}/invocations"
    )
}

/// Create the row's authorizer and answer `(AuthorizerId, the document the create answered)`.
async fn given_authorizer(
    emulator: &MultiServiceRouter,
    case: &str,
    api_id: &str,
    function_arn: &str,
    credentials: Option<&str>,
) -> (String, Value) {
    let mut request = json!({
        "name": "credentials-role-gate",
        "authorizerType": "REQUEST",
        "authorizerUri": authorizer_uri(function_arn),
        "authorizerPayloadFormatVersion": "2.0",
        "enableSimpleResponses": true,
        // "If it equals 0, authorization caching is disabled", so every request's own
        // identity reaches the function and no answer below is a cached one.
        "authorizerResultTtlInSeconds": 0,
        "identitySource": [format!("$request.header.{CALLER_HEADER}")],
    });
    if let Some(credentials) = credentials {
        request["authorizerCredentialsArn"] = json!(credentials);
    }
    let (status, created) = control(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/authorizers"),
        Some(request),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateAuthorizer answered {status} {created}"
    );
    let authorizer_id = created
        .get("authorizerId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: CreateAuthorizer answered no id: {created}"))
        .to_string();
    (authorizer_id, created)
}

/// The api of one row: one `AWS_PROXY` integration over the function, the row's authorizer, the
/// gated route and its ungated sibling, the resource-based grant that admits the gateway's
/// invocation of the ROUTE's function, and the auto-deploying `$default` stage.
///
/// Answers `(ApiId, the host the api's ApiEndpoint names, the created authorizer document)`.
async fn given_api(
    emulator: &MultiServiceRouter,
    case: &str,
    function: &str,
    function_arn: &str,
    credentials: Option<&str>,
) -> (String, String, Value) {
    let (status, api) = control(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": "authorizer-credentials-api", "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateApi answered {status} {api}"
    );
    let api_id = api
        .get("apiId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: CreateApi answered no apiId: {api}"))
        .to_string();
    let host = api
        .get("apiEndpoint")
        .and_then(Value::as_str)
        .and_then(|endpoint| endpoint.split_once("://").map(|(_scheme, rest)| rest))
        .unwrap_or_else(|| panic!("case {case:?}: CreateApi announced no endpoint: {api}"))
        .to_string();

    let (status, integration) = control(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/integrations"),
        Some(lambda_integration(function_arn, "2.0")),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateIntegration answered {status} {integration}"
    );
    let integration_id = integration
        .get("integrationId")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: CreateIntegration answered no id"))
        .to_string();

    let (authorizer_id, authorizer) =
        given_authorizer(emulator, case, &api_id, function_arn, credentials).await;

    for (route_key, gated) in [(OPEN_ROUTE.0, false), (GATED_ROUTE.0, true)] {
        let mut request = json!({
            "routeKey": route_key,
            "target": format!("integrations/{integration_id}"),
        });
        if gated {
            // `CUSTOM` is the `AuthorizationType` "for using a Lambda authorizer"
            // (`Route$AuthorizationType`), bound to the authorizer by `AuthorizerId`.
            request["authorizationType"] = json!("CUSTOM");
            request["authorizerId"] = json!(authorizer_id);
        }
        let (status, route) = control(
            emulator,
            "POST",
            &format!("/v2/apis/{api_id}/routes"),
            Some(request),
        )
        .await;
        assert_eq!(
            status, 201,
            "case {case:?}: CreateRoute {route_key} answered {status} {route}"
        );
    }

    // The grant a client adds beside the api: the gateway may invoke the function for the
    // ROUTES of this api. It names no authorizer, which is what makes a gated row's answer
    // turn on the credentials role alone.
    gateway_may_invoke(
        emulator,
        case,
        function,
        Some(&format!(
            "arn:aws:execute-api:{REGION}:{}:{api_id}/*/*/*",
            ::engine::emulator_account_id()
        )),
    )
    .await;

    let (status, stage) = control(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/stages"),
        Some(json!({ "stageName": STAGE, "autoDeploy": true })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateStage answered {status} {stage}"
    );
    (api_id, host, authorizer)
}

/// Start the function's runtime before any row's traffic, through AWS Lambda's own `Invoke`, so
/// no answer below is a runtime that was still starting. The wait is for the function to ANSWER
/// — a condition — and nothing here asserts on the clock.
async fn started(emulator: &MultiServiceRouter, case: &str, function: &str) {
    let deadline = Instant::now() + DECISION_WAIT;
    loop {
        let (status, answered) = lambda(
            emulator,
            "POST",
            &format!("/2015-03-31/functions/{function}/invocations"),
            Some(json!({})),
        )
        .await;
        if status == 200 && answered.get("errorMessage").is_none() {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the function must answer an invocation before the row's traffic, \
             got {status} {answered}"
        );
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// One request to `path` of the deployed stage, presenting the authorizer's identity source.
async fn invoke(emulator: &MultiServiceRouter, host: &str, path: &str) -> Answer {
    send(
        emulator,
        host,
        "GET",
        path,
        &[(CALLER_HEADER, CALLER_VALUE)],
    )
    .await
}

/// [`invoke`], asked again while the gateway is still answering its own `500` and the row
/// expects another answer — see [`DECISION_WAIT`].
async fn served(emulator: &MultiServiceRouter, host: &str, path: &str) -> Answer {
    let deadline = Instant::now() + DECISION_WAIT;
    loop {
        let answer = invoke(emulator, host, path).await;
        if answer.status != NO_DECISION || Instant::now() >= deadline {
            return answer;
        }
        tokio::time::sleep(LOOK_INTERVAL).await;
    }
}

/// RULE: the invocation of a `REQUEST` authorizer's function is made as a session of the role
/// its `AuthorizerCredentialsArn` names, so it happens only where API Gateway may assume that
/// role and that role may invoke the function; an authorizer that reaches no decision is the
/// gateway's own `500`, while the ungated sibling route on the same stage keeps being served.
#[tokio::test(flavor = "multi_thread")]
async fn a_request_authorizer_is_invoked_only_under_a_role_the_gateway_may_assume() {
    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        // One emulator per row, so each row's records are its own.
        let (emulator, engine) = emulator();
        given_execution_role(&emulator, case).await;
        let function = format!("credentials-row-{index}");
        let function_arn =
            given_ungranted_function(&emulator, &engine, case, &function, GATE_AND_BACKEND).await;
        started(&emulator, case, &function).await;
        let role = format!("authorizer-credentials-row-{index}");
        let credentials = credentials_arn(&emulator, case, row.credentials, &role, &function_arn).await;
        let (api_id, host, authorizer) = given_api(
            &emulator,
            case,
            &function,
            &function_arn,
            credentials.as_deref(),
        )
        .await;

        // The record the create answered is the record a reader reports, member for member:
        // `AuthorizerCredentialsArn` is echoed unchanged, and nothing is invented for a row
        // that named none.
        let authorizer_id = authorizer
            .get("authorizerId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let (status, reported) = control(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/authorizers/{authorizer_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: GetAuthorizer answered {status} {reported}"
        );
        assert_eq!(
            reported.get("authorizerCredentialsArn").and_then(Value::as_str),
            credentials.as_deref(),
            "case {case:?}: expected GetAuthorizer to report the credentials role the create \
             was given, got {reported}"
        );

        // The ungated sibling needs no decision at all, so it is served whatever the gated
        // route's authorizer could do.
        let open = served(&emulator, &host, OPEN_ROUTE.1).await;
        assert_eq!(
            open.status,
            SERVED,
            "case {case:?}: expected the ungated route to be served {SERVED}, got {}",
            open.summary()
        );
        assert_eq!(
            open.text, SERVED_BODY,
            "case {case:?}: expected the integration's own body on the ungated route, got {}",
            open.summary()
        );

        if row.decides {
            let gated = served(&emulator, &host, GATED_ROUTE.1).await;
            assert_eq!(
                gated.status,
                SERVED,
                "case {case:?}: expected the authorizer's own decision to admit the request \
                 and the integration to answer it, got {}",
                gated.summary()
            );
            assert_eq!(
                gated.text, SERVED_BODY,
                "case {case:?}: expected the integration's own body, got {}",
                gated.summary()
            );
            continue;
        }

        let gated = invoke(&emulator, &host, GATED_ROUTE.1).await;
        assert_eq!(
            gated.status,
            NO_DECISION,
            "case {case:?}: expected {NO_DECISION} for an authorizer the gateway could not \
             invoke, got {}",
            gated.summary()
        );
        assert_eq!(
            message(&gated),
            NO_DECISION_MESSAGE,
            "case {case:?}: expected the gateway's own sentence, got {}",
            gated.summary()
        );
    }
}

/// The steps one standing api walks, in order: what its credentials role's own policies allow
/// at that moment, and whether the gated route's authorizer reaches a decision while they do.
///
/// The role's trust policy never changes, so each step turns on the grant alone — and the
/// api, the authorizer, the routes and the stage are the ones created once, so no step is a
/// different api answering differently.
const GRANT_STEPS: &[(&str, bool)] = &[
    (
        "the invoke grant the role carried when the api was created",
        true,
    ),
    ("the invoke grant taken off the role", false),
    ("the invoke grant written onto the role again", true),
];

/// RULE: the invocation of a `REQUEST` authorizer's function is made under the grants the
/// credentials role holds AT THAT CALL, resolved from what IAM holds then — so taking the
/// invocation away from a standing api's role refuses the next call with the gateway's own
/// `500` and granting it again admits one, while the ungated sibling route is served
/// throughout.
#[tokio::test(flavor = "multi_thread")]
async fn the_gated_route_follows_the_grant_its_credentials_role_holds_at_the_call() {
    let case = "a standing api whose credentials role loses and regains the invocation";
    let (emulator, engine) = emulator();
    given_execution_role(&emulator, case).await;
    let function = "credentials-grant-in-force";
    let function_arn =
        given_ungranted_function(&emulator, &engine, case, function, GATE_AND_BACKEND).await;
    started(&emulator, case, function).await;
    let role = "authorizer-credentials-in-force";
    let credentials = credentials_arn(&emulator, case, ASSUMABLE, role, &function_arn)
        .await
        .expect("an assumable role names a credentials ARN");
    let (_api_id, host, _authorizer) = given_api(
        &emulator,
        case,
        function,
        &function_arn,
        Some(credentials.as_str()),
    )
    .await;

    // The first step's grant is the one the role already carries, written again so each step
    // states the grant in force while it runs rather than inheriting it.
    for (step, granted) in GRANT_STEPS {
        let case = format!("{case}: {step}");
        let case = case.as_str();
        match granted {
            true => {
                written_grant(&emulator, case, role, &function_arn, INVOKE_FUNCTION_ACTION).await;
            }
            false => taken_grant(&emulator, case, role).await,
        }

        // The ungated sibling needs no decision at all, so the grant decides nothing for it.
        let open = served(&emulator, &host, OPEN_ROUTE.1).await;
        assert_eq!(
            open.status,
            SERVED,
            "case {case:?}: expected the ungated route to be served {SERVED}, got {}",
            open.summary()
        );

        if *granted {
            // A granted step looks again for an answer that is not the gateway's own `500`
            // ([`DECISION_WAIT`]): what a loaded host can still refuse transiently is the RUN of
            // the function, never the grant, which this emulator resolves per call from the
            // records IAM holds. A step that expects the refusal asks ONCE, so a grant that was
            // taken away has to be answered on the very next call.
            let gated = served(&emulator, &host, GATED_ROUTE.1).await;
            assert_eq!(
                gated.status,
                SERVED,
                "case {case:?}: expected the authorizer to be invoked under the role and the \
                 integration to answer, got {}",
                gated.summary()
            );
            assert_eq!(
                gated.text, SERVED_BODY,
                "case {case:?}: expected the integration's own body, got {}",
                gated.summary()
            );
            continue;
        }

        let gated = invoke(&emulator, &host, GATED_ROUTE.1).await;
        assert_eq!(
            gated.status,
            NO_DECISION,
            "case {case:?}: expected {NO_DECISION} while the role may not invoke the \
             authorizer, got {}",
            gated.summary()
        );
        assert_eq!(
            message(&gated),
            NO_DECISION_MESSAGE,
            "case {case:?}: expected the gateway's own sentence, got {}",
            gated.summary()
        );
    }
}
