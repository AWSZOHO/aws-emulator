// SPDX-License-Identifier: CC0-1.0

//! A `TOKEN` Lambda authorizer that a CloudFormation stack created, gating a method attached to
//! the api AFTER the stack settled and reached through a redeploy of the stack's own stage — on
//! the emulator a customer STARTS, over a real TLS connection, with that process's own
//! request-signature verification on.
//!
//! RULE UNDER TEST, one level above the recorded case: **a method whose `authorizationType` is
//! `CUSTOM` is gated by the `Authorizer` its `authorizerId` names WHATEVER created that
//! authorizer and WHENEVER the method itself was attached, and every call on it is answered
//! TERMINALLY on the connection it arrived on: through the deployed stage, a request carrying
//! nothing at the authorizer's `identitySource` is refused `401` with the fixed body
//! `{"message":"Unauthorized"}` and the function never runs, a request whose returned policy
//! explicitly denies the addressed method is refused `403` with API Gateway's explicit-deny
//! sentence, and one whose policy allows it reaches the method's integration and is answered
//! `200` with the integration response's own content; while `TestInvokeMethod`, which addresses
//! the method directly instead of through a stage, BYPASSES that authorizer and answers its
//! modelled envelope reporting status `200` and the integration body whether or not the identity
//! source is presented.**
//!
//! `Method$authorizationType` gives `CUSTOM` "for using a custom authorizer";
//! `Authorizer$authorizerUri` is "the authorizer's Uniform Resource Identifier (URI) … For
//! `TOKEN` or `REQUEST` authorizers, this must be a well-formed Lambda function URI", so the
//! decision is that function's RETURN VALUE; `Authorizer$identitySource` is "the identity source
//! for which authorization is requested", so a request carrying nothing there presents no
//! identity to decide; `Authorizer$authorizerResultTtlInSeconds` "if it equals 0, authorization
//! caching is disabled", so each request's own value reaches the function.
//! `smithy_query(query="operation", operation="TestInvokeMethod")` models it as `POST
//! /restapis/{restApiId}/resources/{resourceId}/methods/{httpMethod}` answering HTTP `200` with
//! `status`/`body`/`headers`/`multiValueHeaders`/`log`/`latency`, and it takes no authorizer
//! input at all — it simulates the method request, so a stage's gate is not applied to it.
//!
//! Why a suite that STARTS the binary: the started process is the only place where the front
//! door's own request authentication, the TLS listener, the function Lambda runs, the api
//! CloudFormation created and the stage a later `CreateDeployment` repointed are all the ones a
//! customer gets, and a client of a published invoke address holds no credential of this
//! emulator at all. An answer that never arrives there is indistinguishable from one that was
//! allowed, so every leg asserts the FIRST answer on the connection, with no retry of the
//! request itself.
//!
//! The rows differ along what the rule generalises over: the HTTP method the gate is attached
//! under, the path part its resource sits on, the stage the redeploy points at, the token the
//! row's own handler accepts and the content its integration response renders — so no row's gate
//! can stand in for another's. Each row drives every class of call: the three the stage answers
//! and the three simulated ones, the third of which presents a token the authorizer would have
//! denied.
//!
//! Nothing here waits a span of its own choosing: a stack reaching `CREATE_COMPLETE` and a
//! function reaching `Active` are each waited for by looking again until they hold, against one
//! generous deadline.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::cfn_deployed_pipeline_on_a_started_emulator::{Started, REGION};
use crate::query_wire::{element, opt_element};

/// The `StackStatus` every row is waited for.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";

/// How long to wait for work another service owes — a stack settling, a function reaching
/// `Active` — and how long between two looks. Generous on purpose: everything waited for happens
/// in the started process, so a loaded host does not decide the outcome.
const BUDGET: Duration = Duration::from_secs(120);
const LOOK_AGAIN: Duration = Duration::from_millis(100);

/// How long one invocation is given, as the function's own `Timeout`. One row leaves it to
/// `AWS::Lambda::Function`'s own default, which is the configuration a template that states none
/// gets, and the other states a generous one — the gate's decision must not depend on which.
const FUNCTION_TIMEOUT: u64 = 120;

/// The identity source every authorizer below declares, and the request header it names.
const IDENTITY_SOURCE: &str = "method.request.header.Authorization";
const IDENTITY_HEADER: &str = "Authorization";

/// The logical ids the template declares its resources under.
const ROLE_ID: &str = "LambdaExecutionRole";
const FUNCTION_ID: &str = "AuthorizerFunction";
const API_ID: &str = "RestApi";
const RESOURCE_ID: &str = "GatedResource";
const AUTHORIZER_ID: &str = "TokenAuthorizer";

/// AWS's own managed execution-role policy for a function — the three CloudWatch Logs writes a
/// run makes.
const BASIC_EXECUTION_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AWSLambdaBasicExecutionRole";

/// The fixed envelope a call presenting nothing at the identity source is refused with: the
/// authorizer never runs, so no part of it is taken from the request, the api, the authorizer or
/// any state.
const UNAUTHORIZED: (u16, &str) = (401, r#"{"message":"Unauthorized"}"#);

/// The fixed envelope a call the returned policy explicitly DENIES is refused with — likewise
/// fixed text throughout, under the capitalised member this class words its sentence in.
const EXPLICIT_DENY: (u16, &str) = (
    403,
    concat!(
        r#"{"Message":"User is not authorized to access this resource with an explicit deny "#,
        r#"in an identity-based policy"}"#
    ),
);

/// The authorizer handler one row deploys: it allows exactly the token the row accepts and
/// explicitly denies every other, naming the method the call addressed as the policy's resource,
/// as AWS's own Lambda-authorizer blueprint does.
fn authorizer_handler(accepted: &str) -> String {
    format!(
        r#"
def handler(event, context):
    token = event.get("authorizationToken") or ""
    effect = "Allow" if token == "{accepted}" else "Deny"
    return {{
        "principalId": "principal-" + token,
        "policyDocument": {{
            "Version": "2012-10-17",
            "Statement": [
                {{
                    "Action": "execute-api:Invoke",
                    "Effect": effect,
                    "Resource": event["methodArn"],
                }}
            ],
        }},
    }}
"#
    )
}

/// One row: the stack it deploys, the verb the gate is attached under, where it sits, the stage
/// the redeploy points at, the token its authorizer accepts, one it denies, and the content its
/// integration response renders.
struct Row {
    case: &'static str,
    stack: &'static str,
    verb: &'static str,
    path_part: &'static str,
    stage: &'static str,
    accepted: &'static str,
    refused: &'static str,
    body: &'static str,
    /// The `Timeout` the template states for the authorizer's function, or `None` to leave it
    /// to the resource type's own default.
    timeout: Option<u64>,
    /// The `EndpointConfiguration` types the template declares for the api, or `None` to leave
    /// the api's endpoint type to the resource type's own default — the stage is published at
    /// the api's `execute-api` endpoint either way
    /// (`RestApi$disableExecuteApiEndpoint`).
    endpoint_types: Option<&'static str>,
}

/// The rows: two gates, differing in every value the rule is indifferent to.
const ROWS: &[Row] = &[
    Row {
        case: "a GET gate on /echo redeployed to the stack's own stage",
        stack: "started-stack-authorizer-echo",
        verb: "GET",
        path_part: "echo",
        stage: "sim2real",
        accepted: "sim2real-accepted-token",
        refused: "not-the-right-token",
        body: r#"{"message": "authorized"}"#,
        timeout: None,
        endpoint_types: None,
    },
    Row {
        case: "a POST gate on /relay accepting another token, on another stage",
        stack: "started-stack-authorizer-relay",
        verb: "POST",
        path_part: "relay",
        stage: "live",
        accepted: "second-token",
        refused: "third-token",
        body: r#"{"relayed": true}"#,
        timeout: Some(FUNCTION_TIMEOUT),
        endpoint_types: Some("REGIONAL"),
    },
];

/// The template one row deploys: the function with its execution role, the api, the resource the
/// gate will sit on, the `TOKEN` authorizer, the grant that lets this api invoke the function
/// SCOPED to that authorizer, a placeholder unauthenticated root method so the api can be
/// deployed at all, the deployment and the stage.
fn template(row: &Row) -> String {
    let mut function = json!({
        "Type": "AWS::Lambda::Function",
        "Properties": {
            "Runtime": "python3.12",
            "Handler": "index.handler",
            "Role": { "Fn::GetAtt": [ROLE_ID, "Arn"] },
            "Code": { "ZipFile": authorizer_handler(row.accepted) }
        }
    });
    if let Some(timeout) = row.timeout {
        function
            .get_mut("Properties")
            .and_then(Value::as_object_mut)
            .expect("the function's properties")
            .insert("Timeout".to_string(), json!(timeout));
    }
    let mut api = json!({
        "Type": "AWS::ApiGateway::RestApi",
        "Properties": { "Name": row.stack }
    });
    if let Some(types) = row.endpoint_types {
        api.get_mut("Properties")
            .and_then(Value::as_object_mut)
            .expect("the api's properties")
            .insert(
                "EndpointConfiguration".to_string(),
                json!({ "Types": [types] }),
            );
    }
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            ROLE_ID: {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": { "Service": "lambda.amazonaws.com" },
                            "Action": "sts:AssumeRole"
                        }]
                    },
                    "ManagedPolicyArns": [BASIC_EXECUTION_POLICY]
                }
            },
            FUNCTION_ID: function,
            API_ID: api,
            RESOURCE_ID: {
                "Type": "AWS::ApiGateway::Resource",
                "Properties": {
                    "RestApiId": { "Ref": API_ID },
                    "ParentId": { "Fn::GetAtt": [API_ID, "RootResourceId"] },
                    "PathPart": row.path_part
                }
            },
            AUTHORIZER_ID: {
                "Type": "AWS::ApiGateway::Authorizer",
                "Properties": {
                    "RestApiId": { "Ref": API_ID },
                    "Name": format!("{}-gate", row.path_part),
                    "Type": "TOKEN",
                    "IdentitySource": IDENTITY_SOURCE,
                    "AuthorizerResultTtlInSeconds": 0,
                    "AuthorizerUri": {
                        "Fn::Sub": format!(
                            "arn:aws:apigateway:${{AWS::Region}}:lambda:path/2015-03-31/\
                             functions/${{{FUNCTION_ID}.Arn}}/invocations"
                        )
                    }
                }
            },
            "AuthorizerPermission": {
                "Type": "AWS::Lambda::Permission",
                "Properties": {
                    "Action": "lambda:InvokeFunction",
                    "FunctionName": { "Fn::GetAtt": [FUNCTION_ID, "Arn"] },
                    "Principal": "apigateway.amazonaws.com",
                    "SourceArn": {
                        "Fn::Sub": format!(
                            "arn:aws:execute-api:${{AWS::Region}}:${{AWS::AccountId}}:\
                             ${{{API_ID}}}/authorizers/${{{AUTHORIZER_ID}}}"
                        )
                    }
                }
            },
            "RootMethod": {
                "Type": "AWS::ApiGateway::Method",
                "Properties": {
                    "RestApiId": { "Ref": API_ID },
                    "ResourceId": { "Fn::GetAtt": [API_ID, "RootResourceId"] },
                    "HttpMethod": "GET",
                    "AuthorizationType": "NONE",
                    "MethodResponses": [{ "StatusCode": "200" }],
                    "Integration": {
                        "Type": "MOCK",
                        "RequestTemplates": { "application/json": r#"{"statusCode": 200}"# },
                        "IntegrationResponses": [{ "StatusCode": "200" }]
                    }
                }
            },
            "ApiDeployment": {
                "Type": "AWS::ApiGateway::Deployment",
                "DependsOn": ["RootMethod", "AuthorizerPermission"],
                "Properties": {
                    "RestApiId": { "Ref": API_ID },
                    "Description": "the placeholder deployment"
                }
            },
            "ApiStage": {
                "Type": "AWS::ApiGateway::Stage",
                "Properties": {
                    "RestApiId": { "Ref": API_ID },
                    "DeploymentId": { "Ref": "ApiDeployment" },
                    "StageName": row.stage
                }
            }
        },
        "Outputs": {
            "RestApiId": { "Value": { "Ref": API_ID } },
            "ResourceId": { "Value": { "Ref": RESOURCE_ID } },
            "AuthorizerId": { "Value": { "Ref": AUTHORIZER_ID } },
            "StageName": { "Value": row.stage },
            "FunctionName": { "Value": { "Ref": FUNCTION_ID } }
        }
    })
    .to_string()
}

/// One signed API Gateway control-plane call that has to answer `expected`, and its body parsed.
fn apigw(
    emulator: &Started,
    what: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
    expected: u16,
) -> Value {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let (status, text) = emulator.call(
        "apigateway",
        method,
        path,
        &[("content-type", "application/json")],
        payload.into_bytes(),
    );
    assert_eq!(
        status, expected,
        "setup {what:?}: must answer HTTP {expected}, got {status} with {text}; the log:\n{}",
        emulator.log()
    );
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// The outputs the row's stack published, once CloudFormation reports it `CREATE_COMPLETE`.
fn settled_outputs(emulator: &Started, row: &Row) -> BTreeMap<String, String> {
    let case = row.case;
    let body = template(row);
    let (status, text) = emulator.cloudformation(
        "CreateStack",
        &[
            ("StackName", row.stack),
            ("TemplateBody", &body),
            // The template declares a role, which is what CAPABILITY_IAM acknowledges.
            ("Capabilities.member.1", "CAPABILITY_IAM"),
        ],
    );
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack must be accepted, got {status} with {text}; the log:\n{}",
        emulator.log()
    );

    let deadline = Instant::now() + BUDGET;
    let (reported, described) = loop {
        let (status, body) = emulator.cloudformation("DescribeStacks", &[("StackName", row.stack)]);
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeStacks must answer 200, got {status} with {body}"
        );
        let reported = opt_element(&body, "StackStatus").unwrap_or_default();
        if reported == CREATE_COMPLETE
            || reported.ends_with("_FAILED")
            || reported.contains("ROLLBACK")
            || Instant::now() >= deadline
        {
            break (reported, body);
        }
        std::thread::sleep(LOOK_AGAIN);
    };
    assert_eq!(
        reported, CREATE_COMPLETE,
        "case {case:?}: the stack must reach {CREATE_COMPLETE}, got {reported:?} with \
         {described}; the log:\n{}",
        emulator.log()
    );
    crate::query_wire::outputs_of(&described)
}

/// Wait until Lambda reports `function` `Active` — a transition that service owes the clock,
/// looked for rather than slept out.
fn wait_until_active(emulator: &Started, case: &str, function: &str) {
    let deadline = Instant::now() + BUDGET;
    let reported = loop {
        let (status, text) = emulator.call(
            "lambda",
            "GET",
            &format!("/2015-03-31/functions/{function}/configuration"),
            &[("content-type", "application/json")],
            Vec::new(),
        );
        assert_eq!(
            status, 200,
            "case {case:?}: GetFunctionConfiguration({function:?}) must answer 200, got {status} \
             with {text}"
        );
        let configuration: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
        let state = configuration
            .get("State")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if state == "Active" || Instant::now() >= deadline {
            break state;
        }
        std::thread::sleep(LOOK_AGAIN);
    };
    assert_eq!(
        reported, "Active",
        "case {case:?}: Lambda must report {function:?} Active before the gate is driven, got \
         {reported:?}; the log:\n{}",
        emulator.log()
    );
}

/// Attach the gated method to the stack's resource AFTER the stack settled, give it a `MOCK`
/// integration answering the row's own content, and redeploy the stack's stage so it serves it.
fn attach_and_redeploy(emulator: &Started, row: &Row, published: &BTreeMap<String, String>) {
    let api = &published["RestApiId"];
    let resource = &published["ResourceId"];
    let authorizer = &published["AuthorizerId"];
    let stage = &published["StageName"];
    let verb = row.verb;
    let methods = format!("/restapis/{api}/resources/{resource}/methods/{verb}");

    apigw(
        emulator,
        "PutMethod",
        "PUT",
        &methods,
        Some(json!({ "authorizationType": "CUSTOM", "authorizerId": authorizer })),
        201,
    );
    apigw(
        emulator,
        "PutIntegration",
        "PUT",
        &format!("{methods}/integration"),
        Some(json!({
            "type": "MOCK",
            "requestTemplates": { "application/json": r#"{"statusCode": 200}"# }
        })),
        201,
    );
    apigw(
        emulator,
        "PutMethodResponse",
        "PUT",
        &format!("{methods}/responses/200"),
        Some(json!({})),
        201,
    );
    apigw(
        emulator,
        "PutIntegrationResponse",
        "PUT",
        &format!("{methods}/integration/responses/200"),
        Some(json!({ "responseTemplates": { "application/json": row.body } })),
        201,
    );
    apigw(
        emulator,
        "CreateDeployment",
        "POST",
        &format!("/restapis/{api}/deployments"),
        Some(json!({ "stageName": stage })),
        201,
    );
}

/// WHICH published address a client dialled the stage at. All of them name the one deployed
/// stage, so the gate's decision is the same at every one of them: the api's own
/// `execute-api` endpoint host (`RestApi$disableExecuteApiEndpoint`, "clients can invoke your API
/// with the default `https://{api_id}.execute-api.{region}.amazonaws.com` endpoint"), and the
/// addressings this emulator rewrites that endpoint as for a client that resolves it nowhere.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Addressing {
    /// The api's own endpoint host, with the invoke path whole.
    ExecuteApiHost,
    /// The emulator's own endpoint, with the endpoint named behind the reserved data-plane
    /// prefix ahead of the stage.
    PrefixedPathStyle,
    /// The emulator's own endpoint, with the api id as the leading path segment.
    PathStyle,
    /// The emulator's own endpoint, with the stage alone — the path an exported definition's
    /// reader writes under the advertised authority.
    StageOnly,
}

/// The path and the `Host` one addressing of `stage` carries.
fn addressed(
    emulator: &Started,
    addressing: Addressing,
    api: &str,
    stage: &str,
    resource_path: &str,
) -> (String, String) {
    let invoke_path = format!("/{stage}/{resource_path}");
    match addressing {
        Addressing::ExecuteApiHost => (
            invoke_path,
            format!("{api}.execute-api.{REGION}.amazonaws.com"),
        ),
        Addressing::PrefixedPathStyle => (
            format!("/_aws/execute-api/{api}{invoke_path}"),
            emulator.authority(),
        ),
        Addressing::PathStyle => (format!("/{api}{invoke_path}"), emulator.authority()),
        Addressing::StageOnly => (invoke_path, emulator.authority()),
    }
}

/// One invoke of the deployed stage as a client of one of its published addresses makes it: no
/// credential of this emulator at all, read ONCE.
fn invoked(
    emulator: &Started,
    row: &Row,
    addressing: Addressing,
    api: &str,
    stage: &str,
    presented: Option<&str>,
) -> (u16, String) {
    let (path, host) = addressed(emulator, addressing, api, stage, row.path_part);
    let url = format!("https://{}{path}", emulator.authority());
    let mut request = emulator
        .client()
        .request(
            row.verb.parse().expect("a method name the client knows"),
            &url,
        )
        .header("host", host);
    if let Some(presented) = presented {
        request = request.header(IDENTITY_HEADER, presented);
    }
    let response = request
        .send()
        .unwrap_or_else(|error| panic!("nothing answered at {url}: {error}"));
    let status = response.status().as_u16();
    (status, response.text().unwrap_or_default())
}

/// The compact JSON of a data-plane answer, so a body is compared by its CONTENT rather than by
/// the whitespace one renderer happened to use. A body that is not JSON is its own text.
fn compact(body: &str) -> String {
    serde_json::from_str::<Value>(body).map_or_else(|_| body.to_string(), |value| value.to_string())
}

/// RULE: every class of call on a stack-created gate over a later-attached method is answered
/// terminally — the stage enforces the authorizer's own decision, and `TestInvokeMethod` bypasses
/// it.
#[test]
fn a_stack_created_token_authorizer_gates_a_later_attached_method_on_a_started_emulator() {
    let emulator = Started::start();
    for row in ROWS {
        let case = row.case;
        let published = settled_outputs(&emulator, row);
        for wanted in [
            "RestApiId",
            "ResourceId",
            "AuthorizerId",
            "StageName",
            "FunctionName",
        ] {
            assert!(
                published.contains_key(wanted),
                "case {case:?}: the stack must publish {wanted}, got {published:?}"
            );
        }
        wait_until_active(&emulator, case, &published["FunctionName"]);
        attach_and_redeploy(&emulator, row, &published);

        let api = published["RestApiId"].clone();
        let resource = published["ResourceId"].clone();
        let stage = published["StageName"].clone();

        // The api really does hold the authorizer the stack created, under the id the method
        // was attached with — read back out of the service that OWNS it.
        let read = apigw(
            &emulator,
            "GetAuthorizer",
            "GET",
            &format!("/restapis/{api}/authorizers/{}", published["AuthorizerId"]),
            None,
            200,
        );
        assert_eq!(
            read.get("type").and_then(Value::as_str),
            Some("TOKEN"),
            "case {case:?}: the api must hold the stack's TOKEN authorizer, got {read}"
        );

        // The deployed stage enforces the gate end to end, answering each class terminally.
        let legs: [(&str, Option<&str>, u16, String); 3] = [
            (
                "nothing at the identity source",
                None,
                UNAUTHORIZED.0,
                compact(UNAUTHORIZED.1),
            ),
            (
                "a token the returned policy explicitly denies",
                Some(row.refused),
                EXPLICIT_DENY.0,
                compact(EXPLICIT_DENY.1),
            ),
            (
                "the token the returned policy allows",
                Some(row.accepted),
                200,
                compact(row.body),
            ),
        ];
        for (which, presented, expected_status, expected_body) in legs {
            for addressing in [
                Addressing::ExecuteApiHost,
                Addressing::PrefixedPathStyle,
                Addressing::PathStyle,
                Addressing::StageOnly,
            ] {
                let (status, answered) =
                    invoked(&emulator, row, addressing, &api, &stage, presented);
                assert_eq!(
                    status, expected_status,
                    "case {case:?} / the stage at {addressing:?} with {which}: expected HTTP \
                     {expected_status}, got {status} with body {answered:?}; the log:\n{}",
                    emulator.log()
                );
                assert_eq!(
                    compact(&answered),
                    expected_body,
                    "case {case:?} / the stage at {addressing:?} with {which}: expected \
                     {expected_body:?}, got {answered:?}"
                );
            }
        }

        // TestInvokeMethod addresses the method directly, so the gate is bypassed whatever the
        // call presents at the identity source — and whether or not it states a path at all.
        let simulations: [(&str, Value); 4] = [
            ("no members beyond the addressed method", json!({})),
            ("no headers at all", json!({ "pathWithQueryString": format!("/{}", row.path_part) })),
            (
                "the accepted token at the identity source",
                json!({
                    "pathWithQueryString": format!("/{}", row.path_part),
                    "headers": { IDENTITY_HEADER: row.accepted },
                }),
            ),
            (
                "a token the authorizer would deny",
                json!({
                    "pathWithQueryString": format!("/{}", row.path_part),
                    "headers": { IDENTITY_HEADER: row.refused },
                }),
            ),
        ];
        for (which, body) in simulations {
            let envelope = apigw(
                &emulator,
                "TestInvokeMethod",
                "POST",
                &format!("/restapis/{api}/resources/{resource}/methods/{}", row.verb),
                Some(body),
                200,
            );
            assert_eq!(
                envelope.get("status").and_then(Value::as_i64),
                Some(200),
                "case {case:?} / TestInvokeMethod with {which}: expected the simulation to \
                 report status 200, got {envelope}; the log:\n{}",
                emulator.log()
            );
            let reported = envelope
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or_default();
            assert_eq!(
                compact(reported),
                compact(row.body),
                "case {case:?} / TestInvokeMethod with {which}: expected the integration body \
                 {:?}, got {envelope}",
                row.body
            );
        }
    }
    // Every stack this suite deployed is one CloudFormation still reports, which is what the
    // legs above were driven against.
    for row in ROWS {
        let (status, body) = emulator.cloudformation("DescribeStacks", &[("StackName", row.stack)]);
        assert_eq!(
            status, 200,
            "case {:?}: DescribeStacks must answer 200 after the legs, got {status} with {body}",
            row.case
        );
        assert_eq!(
            element(&body, "StackStatus"),
            CREATE_COMPLETE,
            "case {:?}: the stack must still report {CREATE_COMPLETE}, got {body}",
            row.case
        );
    }
}
