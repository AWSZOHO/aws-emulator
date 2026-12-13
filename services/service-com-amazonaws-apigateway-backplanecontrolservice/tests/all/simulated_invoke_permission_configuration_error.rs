// SPDX-License-Identifier: CC0-1.0

//! What the execution log `TestInvokeMethod` hands back states when the method's Lambda
//! integration MAY NOT invoke its function.
//!
//! The rule under test, one level above the recorded case:
//!
//! > An invocation of a Lambda function API Gateway MAKES for a method's integration — the two
//! > `IntegrationType` values that name the "Lambda function-invoking action", `AWS` and
//! > `AWS_PROXY` — and that is refused for want of permission to invoke runs no function, so the
//! > request is answered through the api's `API_CONFIGURATION_ERROR` gateway response (`500`
//! > with `{"message": "Internal server error"}`) and the execution log states ONE configuration
//! > error for the class: the permissions error API Gateway words a function it may not invoke
//! > with. WHICH record withheld the invocation does not change that sentence — the permissions
//! > in force on the role `Integration$credentials` names and the function's own resource-based
//! > policy are two readings of one question — so the error names neither the deciding document,
//! > nor the action asked for, nor the role the call would have been made under. A record that
//! > ADMITS the invocation has the method served from the function's own run, with no
//! > configuration error in the log at all.
//!
//! `TestInvokeMethod` is where a client reads that log directly: `log` is a member of its
//! output (`smithy_query(query="operation", operation="TestInvokeMethod")` reports
//! `status`/`body`/`headers`/`multiValueHeaders`/`log`/`latency`), so the simulation is the
//! shortest path to the sentence a deployed stage writes to its own execution log group — which
//! the sibling [`crate::stage_lambda_integration_credentials_role`] asserts over the same rule
//! at a deployed stage, and [`crate::test_invoke_method_lambda_permission`] over the `SourceArn`
//! halves of the function's own grant.
//!
//! The rows span what the rule generalises over: the integration TYPE that names the function
//! (`AWS`, `AWS_PROXY`) crossed with the RECORD that decides the invocation (a role allowed
//! nothing, a role allowed the invocation of another function, the function's own resource
//! policy holding no grant for the simulated method) and, as the control each is told apart
//! from, the same two records once they admit it.
//!
//! Driven on a MULTI-THREADED runtime, as the assembled emulator serves a request: the
//! simulation awaits an invocation this same process answers.

use std::collections::BTreeMap;

use base64::Engine as _;
use serde_json::{json, Value};

use crate::dynamodb_service_integration::given_role;
use crate::execute_api_data_plane::{
    integration_response, method_response, put_integration, put_method,
};
use crate::proxy_binary_media_types::{
    lambda, member, package, wait_until_active, FUNCTION_TIMEOUT, HANDLER, REGION, ROLE,
};
use crate::rest_api_lifecycle::{create_api, gateway_with_iam_logs_and_lambda, resource_under, Gateway};
// The phrase API Gateway names this configuration error by and the body it answers such a
// request with are read from the suite that publishes them rather than spelled again here.
use crate::test_invoke_method_lambda_permission::{INTERNAL_SERVER_ERROR, INVALID_PERMISSIONS};

/// The function every integration of this suite addresses.
const FUNCTION: &str = "simulated-invoke-permissions";

/// A function of this account the integrations do NOT address, for the role that is granted the
/// invocation somewhere else.
const OTHER_FUNCTION: &str = "simulated-invoke-elsewhere";

/// The action an identity-based policy has to allow for the invocation to be made under the
/// role: `Invoke` "requires permission for the `lambda:InvokeFunction` action".
const INVOKE_ACTION: &str = "lambda:InvokeFunction";

/// The words API Gateway opens the execution-log record of a request whose integration it could
/// not perform with. What follows the colon is the configuration error itself.
const CONFIGURATION_ERROR_LINE: &str = "Execution failed due to configuration error:";

/// The sentence IAM words an unauthorized call with, which is the DECIDING document's own
/// diagnosis: it is no part of what API Gateway reports about an invocation it did not make.
const IAM_DENIAL: &str = "not authorized to perform";

/// The ONE handler behind every method here. It serves both integration types from one package:
/// the NON-PROXY integration hands it the document its request template rendered (which carries
/// `marker`), and the proxy type hands it the whole method request.
const HANDLER_SOURCE: &str = r#"
import json


def lambda_handler(event, context):
    if "marker" in event:
        return {"ran": True, "marker": event["marker"]}
    return {
        "statusCode": 200,
        "headers": {"Content-Type": "application/json"},
        "body": json.dumps({"ran": True, "marker": "proxied"}),
    }
"#;

/// The integration request template the NON-PROXY methods render the function's event from.
const REQUEST_TEMPLATE: &str = r#"{"marker":"templated"}"#;

/// The marker a served row's answer carries, whichever integration type served it.
const RAN_MARKER: &str = r#""ran""#;

/// WHICH record decides the invocation of one row's method, and what it decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decided {
    /// `Integration$credentials` names a role carrying no identity-based policy at all.
    RoleAllowedNothing,
    /// It names a role allowed the invoking action on ANOTHER function of the account.
    RoleAllowedAnotherFunction,
    /// It names a role allowed the invoking action on the function the `uri` names.
    RoleAllowedTheInvocation,
    /// It names no role, and the function's resource policy holds no grant covering this
    /// method's simulated invocation.
    FunctionPolicyHoldsNoGrant,
    /// It names no role, and the function's resource policy grants API Gateway the invocation
    /// for this method.
    FunctionPolicyGrantsIt,
}

impl Decided {
    /// The role this record is the permissions of, or `None` where the record is the FUNCTION's
    /// own resource policy.
    fn role_name(self) -> Option<&'static str> {
        match self {
            Self::RoleAllowedNothing => Some("apigw-simulated-no-policy"),
            Self::RoleAllowedAnotherFunction => Some("apigw-simulated-other-function"),
            Self::RoleAllowedTheInvocation => Some("apigw-simulated-invoke"),
            Self::FunctionPolicyHoldsNoGrant | Self::FunctionPolicyGrantsIt => None,
        }
    }

    /// The inline policy document that role carries, or `None` where it carries none.
    fn document(self, function_arn: &str, other_function_arn: &str) -> Option<Value> {
        let statement = match self {
            Self::RoleAllowedTheInvocation => json!({
                "Effect": "Allow",
                "Action": INVOKE_ACTION,
                "Resource": function_arn,
            }),
            Self::RoleAllowedAnotherFunction => json!({
                "Effect": "Allow",
                "Action": INVOKE_ACTION,
                "Resource": other_function_arn,
            }),
            // A role that is allowed nothing of the account carries one statement about
            // something else entirely, so IAM holds a role with a policy that admits this
            // invocation nothing; the two resource-policy records name no role at all.
            Self::RoleAllowedNothing => json!({
                "Effect": "Allow",
                "Action": "logs:PutLogEvents",
                "Resource": "*",
            }),
            Self::FunctionPolicyHoldsNoGrant | Self::FunctionPolicyGrantsIt => return None,
        };
        Some(json!({ "Version": "2012-10-17", "Statement": [statement] }))
    }

    /// Whether this record admits the invocation, which is what decides both the reported
    /// response and whether the log states a configuration error at all.
    fn admits_the_invocation(self) -> bool {
        matches!(self, Self::RoleAllowedTheInvocation | Self::FunctionPolicyGrantsIt)
    }

    /// The path part of the resource whose method this record decides, for each integration
    /// type: one method per row, so every row is decided on its own.
    fn path_part(self, integration_type: &str) -> String {
        let record = match self {
            Self::RoleAllowedNothing => "role-allows-nothing",
            Self::RoleAllowedAnotherFunction => "role-allows-another",
            Self::RoleAllowedTheInvocation => "role-allows-it",
            Self::FunctionPolicyHoldsNoGrant => "policy-holds-nothing",
            Self::FunctionPolicyGrantsIt => "policy-grants-it",
        };
        format!("{}-{record}", integration_type.to_lowercase().replace('_', "-"))
    }
}

/// Every record the rows are driven over.
const RECORDS: &[Decided] = &[
    Decided::RoleAllowedNothing,
    Decided::RoleAllowedAnotherFunction,
    Decided::RoleAllowedTheInvocation,
    Decided::FunctionPolicyHoldsNoGrant,
    Decided::FunctionPolicyGrantsIt,
];

/// The two integration types whose `uri` names the Lambda function-invoking action.
const TYPES: [&str; 2] = ["AWS", "AWS_PROXY"];

/// Create the one function every integration addresses, answering its ARN.
async fn given_function(gateway: &Gateway) -> String {
    let created = lambda(
        &gateway.router,
        "POST",
        "/2015-03-31/functions",
        Some(json!({
            "FunctionName": FUNCTION,
            "Role": ROLE,
            "Runtime": "python3.12",
            "Handler": HANDLER,
            "Timeout": FUNCTION_TIMEOUT,
            "Code": {
                "ZipFile": base64::engine::general_purpose::STANDARD
                    .encode(package(HANDLER_SOURCE)),
            },
        })),
    )
    .await;
    assert_eq!(
        created.status,
        201,
        "setup CreateFunction: expected 201, got {} with {:?}",
        created.status,
        created.text()
    );
    let arn = member("CreateFunction", &created.json(), "FunctionArn");
    wait_until_active(&gateway.router, FUNCTION).await;
    arn
}

/// Grant `apigateway.amazonaws.com` the invocation of the function, narrowed to the methods of
/// `path_part` in every stage of `api` — so the grant covers the ONE row that asks for it and no
/// sibling row of the same function.
async fn grant(gateway: &Gateway, case: &str, api: &str, path_part: &str) {
    let granted = lambda(
        &gateway.router,
        "POST",
        &format!("/2015-03-31/functions/{FUNCTION}/policy"),
        Some(json!({
            "StatementId": format!("apigateway-{path_part}"),
            "Action": INVOKE_ACTION,
            "Principal": "apigateway.amazonaws.com",
            "SourceArn": format!(
                "arn:aws:execute-api:{REGION}:{account}:{api}/*/*/{path_part}",
                account = engine::emulator_account_id(),
            ),
        })),
    )
    .await;
    assert_eq!(
        granted.status,
        201,
        "setup AddPermission({case:?}): expected 201, got {} with {:?}",
        granted.status,
        granted.text()
    );
}

/// The method of `record` on its own resource of `api`, integrated with the function as
/// `integration_type`. Answers the resource id.
async fn given_method(
    gateway: &Gateway,
    api: &str,
    root: &str,
    integration_type: &str,
    record: Decided,
    function_arn: &str,
    role_arn: Option<&String>,
) -> String {
    let path_part = record.path_part(integration_type);
    let resource = resource_under(gateway, api, root, &path_part).await;
    put_method(
        gateway,
        api,
        &resource,
        "GET",
        json!({ "authorizationType": "NONE" }),
    )
    .await;
    let mut integration = json!({
        "type": integration_type,
        "httpMethod": "POST",
        "uri": format!(
            "arn:aws:apigateway:{REGION}:lambda:path/2015-03-31/functions/\
             {function_arn}/invocations"
        ),
    });
    if let Some(role) = role_arn {
        integration["credentials"] = json!(role);
    }
    // Only the NON-PROXY type maps anything: the event its function is handed is the integration
    // request its template renders, and what the function returned is the backend answer its one
    // integration response maps. A proxy integration has neither to consult.
    if integration_type == "AWS" {
        integration["requestTemplates"] = json!({ "application/json": REQUEST_TEMPLATE });
    }
    put_integration(gateway, api, &resource, "GET", integration).await;
    if integration_type == "AWS" {
        method_response(gateway, api, &resource, "GET", "200", json!({})).await;
        integration_response(gateway, api, &resource, "GET", "200", json!({})).await;
    }
    resource
}

/// The line of `log` that states the configuration error of a request whose integration was not
/// performed, or `None` where the log states none.
fn configuration_error(log: &str) -> Option<&str> {
    log.lines()
        .find(|line| line.contains(CONFIGURATION_ERROR_LINE))
}

/// RULE: an invocation refused for want of permission is reported in the execution log as API
/// Gateway's one permissions error for a function a method may not invoke — whichever record
/// withheld it and whichever integration type named the function — while a record that admits it
/// has the method served from the function's own run.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_invocation_refused_for_want_of_permission_is_logged_as_a_permissions_error() {
    let gateway = gateway_with_iam_logs_and_lambda();
    let function_arn = given_function(&gateway).await;
    let other_function_arn = format!(
        "arn:aws:lambda:{REGION}:{account}:function:{OTHER_FUNCTION}",
        account = engine::emulator_account_id(),
    );
    // The role each record of the permissions kind is held under, created through IAM's own
    // calls and named by the ARN that service answers with. Every one of them lets
    // `apigateway.amazonaws.com` assume it, so what a row shows is the PERMISSIONS in force
    // rather than a role nothing can assume.
    let mut roles: BTreeMap<&str, String> = BTreeMap::new();
    for record in RECORDS {
        if let (Some(name), Some(document)) = (
            record.role_name(),
            record.document(&function_arn, &other_function_arn),
        ) {
            roles.insert(name, given_role(&gateway, name, document).await);
        }
    }

    let (api, root) = create_api(&gateway, "simulated-invoke-permissions").await;
    for integration_type in TYPES {
        for record in RECORDS {
            let case = format!("{integration_type} decided by {record:?}");
            let resource = given_method(
                &gateway,
                &api,
                &root,
                integration_type,
                *record,
                &function_arn,
                record.role_name().and_then(|name| roles.get(name)),
            )
            .await;
            if *record == Decided::FunctionPolicyGrantsIt {
                grant(&gateway, &case, &api, &record.path_part(integration_type)).await;
            }

            let simulated = gateway
                .call(
                    "POST",
                    &format!("/restapis/{api}/resources/{resource}/methods/GET"),
                    Some(json!({
                        "pathWithQueryString": format!("/{}", record.path_part(integration_type)),
                    })),
                )
                .await;
            assert_eq!(
                simulated.status, 200,
                "case {case:?}: expected TestInvokeMethod served, got {} with {:?}",
                simulated.status, simulated.body
            );
            let status = simulated.body.get("status").and_then(Value::as_i64);
            let body = simulated
                .body
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let log = simulated
                .body
                .get("log")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();

            if record.admits_the_invocation() {
                assert_eq!(
                    (status, body.contains(RAN_MARKER)),
                    (Some(200), true),
                    "case {case:?}: expected the method served from the function's own run, got \
                     {status:?} with {body:?}"
                );
                assert_eq!(
                    configuration_error(&log),
                    None,
                    "case {case:?}: expected no configuration error in the log, got {log:?}"
                );
                continue;
            }

            assert_eq!(
                (status, serde_json::from_str::<Value>(&body).ok()),
                (Some(500), Some(json!({ "message": INTERNAL_SERVER_ERROR }))),
                "case {case:?}: expected the api's configuration-error refusal, got {status:?} \
                 with {body:?}"
            );
            let stated = configuration_error(&log).unwrap_or_else(|| {
                panic!("case {case:?}: expected the log to state a configuration error, got {log:?}")
            });
            assert!(
                stated.contains(INVALID_PERMISSIONS),
                "case {case:?}: expected the configuration error {INVALID_PERMISSIONS:?}, got \
                 {stated:?}"
            );
            // One sentence for the class: it names neither the deciding document's own verdict,
            // nor the action asked for, nor the function, nor the role the call would have been
            // made under.
            let mut unnamed = vec![
                IAM_DENIAL.to_string(),
                INVOKE_ACTION.to_string(),
                function_arn.clone(),
            ];
            unnamed.extend(record.role_name().and_then(|name| roles.get(name)).cloned());
            for name in unnamed {
                assert!(
                    !stated.contains(&name),
                    "case {case:?}: expected the configuration error to name no {name:?}, got \
                     {stated:?}"
                );
            }
        }
    }
}
