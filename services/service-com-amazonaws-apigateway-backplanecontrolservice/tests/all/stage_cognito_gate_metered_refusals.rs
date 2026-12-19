// SPDX-License-Identifier: CC0-1.0

//! What a `COGNITO_USER_POOLS`-gated method's decisions come to in the series a client METERS
//! that traffic by — the second place, beside the backend's own log group, where "the refused
//! request never reached the backend" is observable.
//!
//! THE RULE UNDER TEST, one level above the recorded case:
//!
//! > A deployed method whose `authorizationType` is `COGNITO_USER_POOLS` answers every request
//! > it accepts, and every answer is ACCOUNTED: the stage publishes, per request it answered,
//! > one observation of `Count`, one of `4XXError` and one of `5XXError` in the
//! > `AWS/ApiGateway` namespace under `ApiName` and `Stage` together — 1 for the class the
//! > answer's status belongs to and 0 for the class it does not — so a value no pool the
//! > authorizer's `providerARNs` name signed is one request of the stage and one CLIENT error
//! > of it, and never a server error. The integration is not performed for such a request, so
//! > it contributes NO `IntegrationLatency` sample (that series' `SampleCount` is how many
//! > calls an integration answered) and NOTHING to the backing function's own `AWS/Lambda`
//! > `Invocations` series under `FunctionName`; a request presenting a token one of those pools
//! > minted is admitted, is a request of the stage that is no client error, and adds exactly
//! > one `IntegrationLatency` sample and exactly one invocation of that function.
//!
//! Why this is its own level, beside the suites that read the backend's own log group
//! ([`crate::stage_cognito_gate_spares_its_backend`] reads a side effect the handler wrote,
//! [`crate::stage_cognito_gate_watched_by_a_filtered_log_read`] the narrowed log read, and
//! [`crate::stage_cognito_gate_on_the_served_wire`] the whole group over a real socket): a
//! client that has to prove an unauthenticated caller never reached a private backend reads the
//! COUNTERS — a dashboard, an alarm, a monthly report — and those live in another service's
//! store, keyed on the api and on the function rather than on anything the gate returns. Two
//! defects an answer-only reading cannot see become visible here: a refusal counted as a server
//! error of the stage (which makes an availability alarm fire on every unauthenticated caller),
//! and a refused request that was nonetheless metered as an invocation of the backend (which is
//! "the backend ran" to every reader of that series, whatever the log group holds).
//!
//! The rows differ along what the rule generalises over: WHAT the request presents at the
//! authorizer's identity source (nothing at all, the header carrying nothing, a value that is no
//! token under the RFC 6750 bearer scheme, a verifiable token of a pool this authorizer does not
//! list, the listed pool's own identity token, and that token under the bearer scheme), whether
//! the gate admits it, and HOW MANY requests the row drives — a different number per row, so no
//! row's counts can stand in for another's, and each row is asserted on the CHANGE its own
//! requests made to every series rather than on a total.
//!
//! `Method$authorizationType` gives `COGNITO_USER_POOLS` "for using a Cognito user pool",
//! `Authorizer$providerARNs` is "a list of the Amazon Cognito user pool ARNs for the
//! `COGNITO_USER_POOLS` authorizer" and `Authorizer$identitySource` "specifies the request header
//! mapping expression for the custom header holding the authorization token". The metric
//! vocabulary — the two namespaces, the dimension sets `{ApiName, Stage}` and `{FunctionName}`,
//! and the metric names — is the published metrics-and-dimensions reference of each service,
//! since no modelled operation expresses metric emission; the readers are CloudWatch's own
//! `GetMetricStatistics`.
//!
//! Only a cross-service suite can pin this: the pool that mints and signs the token and
//! publishes the key set it is checked against is Amazon Cognito's, the function behind the
//! method and the invocations metered on it are AWS Lambda's, the series all of them land in are
//! the CloudWatch emulator's own store, and the api, the authorizer and the stage are API
//! Gateway's — all on ONE engine, as `core/router/src/lib.rs` mounts them.

use std::io::Write as _;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cognitoidentityprovider_awscognitoidentityproviderservice as cognito_idp;

/// The Region every request below is signed for and every ARN names.
const REGION: &str = "us-east-1";

/// The api whose series this suite reads, the stage it is deployed to, and the resource path of
/// its one gated method. A REST API's series are dimensioned on the api's NAME, so the name is
/// what identifies them.
const API_NAME: &str = "cognito-gate-metered-refusals";
const STAGE: &str = "prod";
const RESOURCE_PATH: &str = "secure";

/// The function the gated method's `AWS_PROXY` integration names, and the handler its package
/// declares.
const FUNCTION: &str = "cognito-metered-backend";
const HANDLER: &str = "lambda_function.lambda_handler";

/// The role the created function names. No IAM store is mounted here, so it is a value the
/// create carries rather than a record this suite relies on.
const ROLE: &str = "arn:aws:iam::000000000000:role/lambda-exec";

/// The header the authorizer declares as its identity source.
const TOKEN_HEADER: &str = "Authorization";

/// The permanent password this suite's fixture users sign in with — a value written for this
/// test and used nowhere else. It satisfies a pool's default password policy.
const GOOD_PASSWORD: &str = "Str0ng-Passw0rd!";

/// The status and the body an uncustomized `UNAUTHORIZED` gateway response carries, and the
/// class the endpoint names it in.
const UNAUTHORIZED: u16 = 401;
const UNAUTHORIZED_MESSAGE: &str = "Unauthorized";
const ERROR_TYPE_HEADER: &str = "x-amzn-errortype";
const UNAUTHORIZED_EXCEPTION: &str = "UnauthorizedException";

/// CloudWatch's `X-Amz-Target` prefix and its signing name (`sigv4Name: monitoring`), which is
/// what routes a read of a series to it.
const CLOUDWATCH_TARGET_PREFIX: &str = "GraniteServiceVersion20100801";
const CLOUDWATCH_SIGNING_NAME: &str = "monitoring";

/// The namespace a deployed REST API stage publishes what it answered in, and the two dimensions
/// one stage's series is identified by.
const APIGATEWAY_NAMESPACE: &str = "AWS/ApiGateway";
const API_NAME_DIMENSION: &str = "ApiName";
const STAGE_DIMENSION: &str = "Stage";

/// The series of that namespace this suite reads: how many requests the stage answered, how many
/// of them were answered in the client-error and in the server-error class, and the sample per
/// request an INTEGRATION answered.
const COUNT_METRIC: &str = "Count";
const CLIENT_ERROR_METRIC: &str = "4XXError";
const SERVER_ERROR_METRIC: &str = "5XXError";
const INTEGRATION_LATENCY_METRIC: &str = "IntegrationLatency";

/// The namespace Lambda publishes what it was asked to run in, the dimension one function's
/// series is identified by, and the series that counts the invocations it admitted.
const LAMBDA_NAMESPACE: &str = "AWS/Lambda";
const FUNCTION_NAME_DIMENSION: &str = "FunctionName";
const INVOCATIONS_METRIC: &str = "Invocations";

/// The period a read below asks for, in seconds: the regular storage resolution these
/// datapoints are published at ("must be … a multiple of 60", `GetMetricStatisticsInput$Period`).
/// The window either side of the traffic is generous, because what decides which slot a
/// datapoint falls in is the instant the request was answered at.
const PERIOD: i64 = 60;

/// How long ONE request to the deployed stage is given to be answered. A request still open
/// after this was never going to be answered at all, so it is asserted rather than waited out.
const ANSWER_DEADLINE: Duration = Duration::from_secs(60);

/// How long this suite waits for another service's own clock-owed transition (a created function
/// becoming `Active`), and how often it looks. Generous, and on the CONDITION rather than on a
/// span, so a loaded host never decides the outcome.
const WAIT: Duration = Duration::from_secs(30);
const LOOK: Duration = Duration::from_millis(50);

/// How close two folded figures must be to be the same count. Every observation here is a whole
/// request, so the comparison is only insulated against the arithmetic of folding them.
const TOLERANCE: f64 = 1e-9;

/// The handler behind the gated method: it answers the proxy envelope the client is served,
/// naming the request's own nonce and the subject the authorizer published for the admitted
/// token. It reaches nothing outside its own invocation, because what this suite observes is
/// that the invocation HAPPENED rather than what it did.
const HANDLER_SOURCE: &str = r#"
import json


def lambda_handler(event, context):
    nonce = (event.get("queryStringParameters") or {}).get("nonce", "NONE")
    claims = ((event.get("requestContext") or {}).get("authorizer") or {}).get("claims") or {}
    return {
        "statusCode": 200,
        "headers": {"Content-Type": "application/json"},
        "body": json.dumps({"served": nonce, "sub": claims.get("sub", "NONE")}),
    }
"#;

/// One dispatched request, and what came back.
struct Answer {
    status: u16,
    body: Value,
    text: String,
    /// The class the endpoint named the answer in, where it named one.
    error_type: Option<String>,
}

impl Answer {
    fn summary(&self) -> String {
        format!("{} {}", self.status, self.text)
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
    router.register_service(cognito_idp::EmulatedService::new(Arc::clone(&engine)));
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(engine),
    );
    router
}

/// A SigV4 `Authorization` whose credential scope names `signing_name`, which is what routes the
/// request. The signature itself is never checked here.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/{signing_name}/\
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
) -> Answer {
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
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get(ERROR_TYPE_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response.into_body();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    Answer {
        status,
        body,
        text,
        error_type,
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
    let answer = dispatch(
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
        answer.status,
        expected,
        "setup {case:?}: expected HTTP {expected} from {method} {path}, got {}",
        answer.summary()
    );
    answer.body
}

/// One awsJson1_1 call to the user pools service, which must succeed.
async fn cognito(router: &MultiServiceRouter, operation: &str, body: &Value) -> Value {
    let answer = dispatch(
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
        answer.status,
        200,
        "setup {operation}: expected HTTP 200, got {}",
        answer.summary()
    );
    answer.body
}

/// One AWS Lambda call over its `restJson1` wire, answering its status and parsed body.
async fn lambda(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let answer = dispatch(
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
    (answer.status, answer.body)
}

/// One CloudWatch call (`awsJson1_0`) that has to succeed.
async fn cloudwatch(router: &MultiServiceRouter, case: &str, operation: &str, body: Value) -> Value {
    let answer = dispatch(
        router,
        "POST",
        &format!("{CLOUDWATCH_SIGNING_NAME}.{REGION}.amazonaws.com"),
        "/",
        &[
            ("content-type", "application/x-amz-json-1.0"),
            ("authorization", &authorization(CLOUDWATCH_SIGNING_NAME)),
            (
                "x-amz-target",
                &format!("{CLOUDWATCH_TARGET_PREFIX}.{operation}"),
            ),
        ],
        Bytes::from(body.to_string()),
    )
    .await;
    assert_eq!(
        answer.status,
        200,
        "case {case:?}: expected HTTP 200 from {operation}, got {}",
        answer.summary()
    );
    answer.body
}

/// A required non-empty string member of a response body.
fn member(case: &str, body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| panic!("setup {case:?}: no {name:?} in {body}"))
        .to_string()
}

/// Seconds since the epoch, as a timestamp a metric read states its window in.
fn now_seconds() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("a clock after the epoch")
        .as_secs_f64()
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

/// What one fixture pool answers with: its ARN, the identity token a sign-in of its one user
/// produced, and the subject that token names.
struct Pool {
    arn: String,
    id_token: String,
    subject: String,
}

/// Mint one pool, one app client and one confirmed user, and sign that user in — so every token
/// this suite presents is one a pool ITSELF minted and signed.
async fn pool_with_signed_in_user(
    router: &MultiServiceRouter,
    pool_name: &str,
    username: &str,
) -> Pool {
    let created = cognito(router, "CreateUserPool", &json!({ "PoolName": pool_name })).await;
    let id = member("CreateUserPool", &created["UserPool"], "Id");
    let arn = member("CreateUserPool", &created["UserPool"], "Arn");
    let client = cognito(
        router,
        "CreateUserPoolClient",
        &json!({
            "UserPoolId": id,
            "ClientName": format!("{pool_name}-client"),
            // The flow the sign-in below uses, plus the refresh flow AWS requires beside any
            // other `ALLOW_` flow.
            "ExplicitAuthFlows": ["ALLOW_ADMIN_USER_PASSWORD_AUTH", "ALLOW_REFRESH_TOKEN_AUTH"],
        }),
    )
    .await;
    let client_id = member("CreateUserPoolClient", &client["UserPoolClient"], "ClientId");
    cognito(
        router,
        "AdminCreateUser",
        &json!({ "UserPoolId": id, "Username": username }),
    )
    .await;
    cognito(
        router,
        "AdminSetUserPassword",
        &json!({
            "UserPoolId": id,
            "Username": username,
            "Password": GOOD_PASSWORD,
            "Permanent": true,
        }),
    )
    .await;
    let signed_in = cognito(
        router,
        "AdminInitiateAuth",
        &json!({
            "UserPoolId": id,
            "ClientId": client_id,
            "AuthFlow": "ADMIN_USER_PASSWORD_AUTH",
            "AuthParameters": { "USERNAME": username, "PASSWORD": GOOD_PASSWORD },
        }),
    )
    .await;
    let id_token = member(
        "AdminInitiateAuth",
        &signed_in["AuthenticationResult"],
        "IdToken",
    );
    let user = cognito(
        router,
        "AdminGetUser",
        &json!({ "UserPoolId": id, "Username": username }),
    )
    .await;
    let subject = user["UserAttributes"]
        .as_array()
        .and_then(|attributes| {
            attributes
                .iter()
                .find(|attribute| attribute.get("Name").and_then(Value::as_str) == Some("sub"))
        })
        .map(|attribute| member("AdminGetUser", attribute, "Value"))
        .expect("the created user's own subject attribute");
    Pool {
        arn,
        id_token,
        subject,
    }
}

/// Poll `GetFunctionConfiguration` until Lambda first reports the function `Active`, which is
/// that service's own clock-owed transition.
async fn wait_until_active(router: &MultiServiceRouter) {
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
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup CreateFunction: the function never became Active, last read {configuration}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// What one series holds over the window: what its datapoints sum to, and how many observations
/// they aggregate.
#[derive(Debug, Default, Clone, Copy)]
struct Held {
    sum: f64,
    samples: f64,
}

impl Held {
    /// What this reading holds beyond `earlier`: the observations made between the two reads.
    fn since(self, earlier: Self) -> Self {
        Self {
            sum: self.sum - earlier.sum,
            samples: self.samples - earlier.samples,
        }
    }
}

/// Read ONE series over the window around now and fold what it holds, exactly as a client reads
/// one.
async fn held(
    router: &MultiServiceRouter,
    case: &str,
    namespace: &str,
    metric: &str,
    dimensions: Value,
) -> Held {
    let at = now_seconds();
    let window = 2.0 * PERIOD as f64;
    let answered = cloudwatch(
        router,
        case,
        "GetMetricStatistics",
        json!({
            "Namespace": namespace,
            "MetricName": metric,
            "Dimensions": dimensions,
            "StartTime": at - window,
            "EndTime": at + window,
            "Period": PERIOD,
            "Statistics": ["Sum", "SampleCount"],
        }),
    )
    .await;
    let mut folded = Held::default();
    for datapoint in answered["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        folded.sum += datapoint["Sum"].as_f64().unwrap_or_default();
        folded.samples += datapoint["SampleCount"].as_f64().unwrap_or_default();
    }
    folded
}

/// The dimension set that names this suite's stage: the api's name and the stage together.
fn stage_dimensions() -> Value {
    json!([
        { "Name": API_NAME_DIMENSION, "Value": API_NAME },
        { "Name": STAGE_DIMENSION, "Value": STAGE },
    ])
}

/// The dimension set that names the backing function: the function alone.
fn function_dimensions() -> Value {
    json!([{ "Name": FUNCTION_NAME_DIMENSION, "Value": FUNCTION }])
}

/// Every series this rule is about, read in one go.
#[derive(Debug, Default, Clone, Copy)]
struct Metered {
    count: Held,
    client_errors: Held,
    server_errors: Held,
    integration_latency: Held,
    invocations: Held,
}

impl Metered {
    /// What has been published since `earlier`, series by series.
    fn since(self, earlier: Self) -> Self {
        Self {
            count: self.count.since(earlier.count),
            client_errors: self.client_errors.since(earlier.client_errors),
            server_errors: self.server_errors.since(earlier.server_errors),
            integration_latency: self.integration_latency.since(earlier.integration_latency),
            invocations: self.invocations.since(earlier.invocations),
        }
    }
}

/// Read all five series: the stage's three counters and its integration samples, and the
/// function's own invocations.
async fn metered(router: &MultiServiceRouter, case: &str) -> Metered {
    Metered {
        count: held(
            router,
            case,
            APIGATEWAY_NAMESPACE,
            COUNT_METRIC,
            stage_dimensions(),
        )
        .await,
        client_errors: held(
            router,
            case,
            APIGATEWAY_NAMESPACE,
            CLIENT_ERROR_METRIC,
            stage_dimensions(),
        )
        .await,
        server_errors: held(
            router,
            case,
            APIGATEWAY_NAMESPACE,
            SERVER_ERROR_METRIC,
            stage_dimensions(),
        )
        .await,
        integration_latency: held(
            router,
            case,
            APIGATEWAY_NAMESPACE,
            INTEGRATION_LATENCY_METRIC,
            stage_dimensions(),
        )
        .await,
        invocations: held(
            router,
            case,
            LAMBDA_NAMESPACE,
            INVOCATIONS_METRIC,
            function_dimensions(),
        )
        .await,
    }
}

/// Whether two folded figures are the same count.
fn same(left: f64, right: f64) -> bool {
    (left - right).abs() < TOLERANCE
}

/// The whole wiring, as a deployment of a pool-gated Lambda-backed api builds one: the function
/// and the grant that admits its invocation, the api, the user-pool authorizer, the gated
/// method, the proxy integration and the deployment that mints the stage. Answers the api id.
async fn deployed(router: &MultiServiceRouter, pool_arn: &str) -> String {
    let (status, function) = lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(HANDLER_SOURCE)),
            },
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup CreateFunction: expected HTTP 201, got {status} with {function}"
    );
    let function_arn = member("CreateFunction", &function, "FunctionArn");

    let api = apigw(
        router,
        "CreateRestApi",
        "POST",
        "/restapis",
        Some(json!({ "name": API_NAME })),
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
            "name": "pool-authorizer",
            "type": "COGNITO_USER_POOLS",
            "providerARNs": [pool_arn],
            "identitySource": format!("method.request.header.{TOKEN_HEADER}"),
            // "If it equals 0, authorization caching is disabled": every request's own value is
            // evaluated, so one row cannot be decided by another's held result.
            "authorizerResultTtlInSeconds": 0,
        })),
        201,
    )
    .await;
    let authorizer = member("CreateAuthorizer", &authorizer, "id");

    let resource = apigw(
        router,
        "CreateResource",
        "POST",
        &format!("/restapis/{api}/resources/{root}"),
        Some(json!({ "pathPart": RESOURCE_PATH })),
        201,
    )
    .await;
    let resource = member("CreateResource", &resource, "id");
    apigw(
        router,
        "PutMethod",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET"),
        Some(json!({
            "authorizationType": "COGNITO_USER_POOLS",
            "authorizerId": authorizer,
        })),
        201,
    )
    .await;
    apigw(
        router,
        "PutIntegration",
        "PUT",
        &format!("/restapis/{api}/resources/{resource}/methods/GET/integration"),
        Some(json!({
            "type": "AWS_PROXY",
            "httpMethod": "POST",
            "uri": format!(
                "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
                 {function_arn}/invocations"
            ),
        })),
        201,
    )
    .await;

    // "Grants a principal permission to use a function" (`AddPermission`), scoped to the methods
    // of this api, as a client scripts it after wiring the integration.
    let (status, granted) = lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{FUNCTION}/policy"),
        Some(json!({
            "StatementId": "apigateway-invoke-backend",
            "Action": "lambda:InvokeFunction",
            "Principal": "apigateway.amazonaws.com",
            "SourceArn": format!(
                "arn:aws:execute-api:{REGION}:{account}:{api}/*/*",
                account = engine::emulator_account_id(),
            ),
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "setup AddPermission: expected HTTP 201, got {status} with {granted}"
    );

    apigw(
        router,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": STAGE })),
        201,
    )
    .await;

    wait_until_active(router).await;
    api
}

/// What the gate owes one row's requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// The authorizer admitted them, so the integration answered each of them.
    Served,
    /// The authorizer admitted nobody, so each is the api's `UNAUTHORIZED` gateway response and
    /// the integration was never performed.
    Unauthorized,
}

/// One row: what every request of it presents at the authorizer's identity source, how many
/// requests it drives, and what the gate owes them.
struct Row {
    case: String,
    /// The value the `Authorization` header carries, or `None` to present nothing at all.
    presented: Option<String>,
    requests: usize,
    expected: Expected,
}

#[tokio::test]
async fn a_cognito_gated_stage_meters_its_refusals_as_client_errors_and_no_invocation() {
    let router = emulator();

    // The pool the api's authorizer lists, and a second pool it does not: a token the second
    // minted is a verifiable token of an issuer this gate does not accept.
    let home = pool_with_signed_in_user(&router, "metered-home-pool", "alice").await;
    let foreign = pool_with_signed_in_user(&router, "metered-foreign-pool", "bob").await;
    let api = deployed(&router, &home.arn).await;

    let rows: Vec<Row> = vec![
        Row {
            case: "nothing at the identity source".to_string(),
            presented: None,
            requests: 3,
            expected: Expected::Unauthorized,
        },
        Row {
            case: "the header carrying nothing".to_string(),
            presented: Some(String::new()),
            requests: 2,
            expected: Expected::Unauthorized,
        },
        Row {
            case: "a value that is no token, under the bearer scheme".to_string(),
            presented: Some("Bearer not-a-real-jwt.at.all".to_string()),
            requests: 4,
            expected: Expected::Unauthorized,
        },
        Row {
            case: "another pool's token, which this authorizer does not list".to_string(),
            presented: Some(foreign.id_token.clone()),
            requests: 1,
            expected: Expected::Unauthorized,
        },
        Row {
            case: "the listed pool's own identity token".to_string(),
            presented: Some(home.id_token.clone()),
            requests: 2,
            expected: Expected::Served,
        },
        Row {
            case: "that same token under the bearer scheme".to_string(),
            presented: Some(format!("Bearer {}", home.id_token)),
            requests: 3,
            expected: Expected::Served,
        },
    ];

    for (index, row) in rows.iter().enumerate() {
        let case = &row.case;
        // What every series held before this row's requests, so each row is graded on the change
        // ITS OWN requests made rather than on a total another row contributed to.
        let before = metered(&router, case).await;

        for beat in 0..row.requests {
            let nonce = format!("row-{index}-beat-{beat}");
            let mut headers: Vec<(&str, &str)> = Vec::new();
            if let Some(presented) = &row.presented {
                headers.push((TOKEN_HEADER, presented.as_str()));
            }
            let host = format!("{api}.execute-api.{REGION}.amazonaws.com");
            let path = format!("/{STAGE}/{RESOURCE_PATH}?nonce={nonce}");
            let answered = tokio::time::timeout(
                ANSWER_DEADLINE,
                dispatch(&router, "GET", &host, &path, &headers, Bytes::new()),
            )
            .await;
            let answer = answered.unwrap_or_else(|_| {
                panic!(
                    "case {case:?}: beat {beat} must be answered by the stage within \
                     {ANSWER_DEADLINE:?}, got no HTTP response at all"
                )
            });
            match row.expected {
                Expected::Served => {
                    assert_eq!(
                        answer.status,
                        200,
                        "case {case:?}: beat {beat} expected HTTP 200 from the admitted \
                         invocation, got {}",
                        answer.summary()
                    );
                    assert_eq!(
                        answer.body,
                        json!({ "served": nonce, "sub": home.subject }),
                        "case {case:?}: beat {beat} expected the function's own envelope body, \
                         got {}",
                        answer.summary()
                    );
                }
                Expected::Unauthorized => {
                    assert_eq!(
                        answer.status,
                        UNAUTHORIZED,
                        "case {case:?}: beat {beat} expected HTTP {UNAUTHORIZED}, got {}",
                        answer.summary()
                    );
                    assert_eq!(
                        answer.body,
                        json!({ "message": UNAUTHORIZED_MESSAGE }),
                        "case {case:?}: beat {beat} expected the UNAUTHORIZED gateway response \
                         body, got {}",
                        answer.summary()
                    );
                    assert_eq!(
                        answer.error_type.as_deref(),
                        Some(UNAUTHORIZED_EXCEPTION),
                        "case {case:?}: beat {beat} expected {ERROR_TYPE_HEADER:?} to name \
                         {UNAUTHORIZED_EXCEPTION:?}, got {:?}",
                        answer.error_type
                    );
                }
            }
        }

        let driven = row.requests as f64;
        let admitted = match row.expected {
            Expected::Served => driven,
            Expected::Unauthorized => 0.0,
        };
        let refused = driven - admitted;
        let published = metered(&router, case).await.since(before);

        // Every request the stage answered is one request of it, refusals included.
        assert!(
            same(published.count.sum, driven) && same(published.count.samples, driven),
            "case {case:?}: expected {driven} observations of {COUNT_METRIC} summing to {driven} \
             for the {driven} request(s) driven, got {:?}",
            published.count
        );
        // The client-error counter is published for every request, 1 for the ones in that class.
        assert!(
            same(published.client_errors.samples, driven)
                && same(published.client_errors.sum, refused),
            "case {case:?}: expected {driven} observations of {CLIENT_ERROR_METRIC} summing to \
             {refused}, got {:?}",
            published.client_errors
        );
        // And so is the server-error counter — a decision about a presented value is never one.
        assert!(
            same(published.server_errors.samples, driven) && same(published.server_errors.sum, 0.0),
            "case {case:?}: expected {driven} observations of {SERVER_ERROR_METRIC} summing to 0, \
             got {:?}",
            published.server_errors
        );
        // One integration sample per request an integration answered, and none for a refusal.
        assert!(
            same(published.integration_latency.samples, admitted),
            "case {case:?}: expected {admitted} sample(s) of {INTEGRATION_LATENCY_METRIC}, got {:?}",
            published.integration_latency
        );
        // And the function's own series: exactly one invocation per admitted request, none at all
        // for a refused one — the reading that says "the backend ran" to every client.
        assert!(
            same(published.invocations.sum, admitted)
                && same(published.invocations.samples, admitted),
            "case {case:?}: expected {admitted} observation(s) of {LAMBDA_NAMESPACE} \
             {INVOCATIONS_METRIC} for {FUNCTION:?} summing to {admitted}, got {:?}",
            published.invocations
        );
    }
}
