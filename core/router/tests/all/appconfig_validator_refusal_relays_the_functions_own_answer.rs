// SPDX-License-Identifier: CC0-1.0

//! A `LAMBDA` validator's refusal carries the INVOCATION's own answer, for a validator function
//! a CloudFormation stack declared — grant included.
//!
//! RULE: a validator "provides a syntactic or semantic check to ensure the configuration that
//! you want to deploy functions as intended … the configuration deployment or update can only
//! proceed when the configuration data is valid"
//! (`smithy_query(query="doc",shape="Validator")`), and for a `LAMBDA` validator the verdict is
//! the FUNCTION's: a function that runs and reports an error refuses the call it gates with
//! `BadRequestException` / HTTP 400
//! (`smithy_query(query="operation",operation="StartDeployment,ValidateConfiguration")`) whose
//! `Message` RELAYS that invocation's own result — the `FunctionError` it signalled, the
//! `LogResult` it carried and the response payload, which for a run that raised is the error
//! document the function's runtime wrote — while a configuration the same function finds
//! compliant is let through.
//!
//! Only a cross-service suite can state it this way: the function is DECLARED BY A STACK, so
//! CloudFormation provisions the execution role in IAM, the function in AWS Lambda and — with
//! them — the `AWS::Lambda::Permission` that lets AppConfig invoke it, because AppConfig invokes
//! a validator as its own service principal and a function carrying no such grant is one it
//! cannot invoke at all (which is a different rule, read by the AppConfig crate's
//! `lambda_validator_invocation_grant`). What the refusal must carry is then asserted against an
//! INDEPENDENT, DIRECT `Invoke` of that same function with the same event, so nothing about the
//! expected document is written here: the relay has to be what the invocation answers.
//!
//! The rows differ along what the rule generalises over: the error CLASS the handler raises and
//! the SENTENCE it raises with (including one carrying quotes, braces and non-ASCII text), both
//! taken from the configuration document itself so one deployed function serves every row.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::cloudformation_completed_stack_output_values::{
    authorization, completed_stack, dispatch, Answered, REGION, SETTLE_DEADLINE,
};
use crate::query_wire::outputs_of;

/// The stack every row's function comes from, and the logical ids it declares.
const STACK: &str = "xsvc-appconfig-relayed-validator";
/// The name the stack gives the validator function, which is what a read of it addresses.
const FUNCTION_NAME: &str = "xsvc-appconfig-relayed-validator";
/// The output the stack publishes the function's ARN under.
const FUNCTION_ARN_OUTPUT: &str = "FunctionArn";

/// The `State` AWS Lambda reports for a function ready to be invoked.
const FUNCTION_ACTIVE: &str = "Active";

/// How often a condition the clock owes is looked at again. The wait is on the CONDITION, so
/// nothing here sleeps a fixed span on a service's behalf.
const LOOK: Duration = Duration::from_millis(50);

/// The validator's handler: it reads the candidate configuration it was handed, returns for a
/// document that declares itself compliant, and RAISES for one that does not — with the class
/// and the sentence THAT DOCUMENT names, so one deployed function serves every row and nothing
/// about what it raises is written in the template.
const VALIDATOR_HANDLER: &str = r#"import base64
import json

CLASSES = {
    "ValueError": ValueError,
    "RuntimeError": RuntimeError,
    "AssertionError": AssertionError,
    "KeyError": KeyError,
}


def lambda_handler(event, context):
    document = json.loads(base64.b64decode(event["content"]))
    if document.get("compliant") is True:
        return {"valid": True}
    raise CLASSES[document["class"]](document["sentence"])
"#;

/// The services this suite exercises, on ONE engine exactly as `core/router/src/lib.rs` mounts
/// them: the stack's resources are created in the services that own them, and the validator's
/// invocation is dispatched back into this same router.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The suite exercises the services, not SigV4: each call carries a credential scope so the
    // router can name the target service, without a computed signature.
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_iam_awsidentitymanagementv20100508::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(
        service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    router.register_service(
        service_com_amazonaws_appconfig_amazonappconfig::EmulatedService::new(engine),
    );
    router
}

/// One AppConfig `restJson1` call.
async fn appconfig(router: &MultiServiceRouter, method: &str, path: &str, body: &Value) -> Answered {
    let payload = if body.is_null() {
        Bytes::new()
    } else {
        Bytes::from(serde_json::to_vec(body).expect("the request body serializes"))
    };
    dispatch(
        router,
        method,
        &format!("appconfig.{REGION}.amazonaws.com"),
        path,
        &[
            ("content-type", "application/json"),
            ("authorization", &authorization("appconfig")),
        ],
        payload,
    )
    .await
}

/// One AWS Lambda `restJson1` call.
async fn lambda(router: &MultiServiceRouter, method: &str, path: &str, body: Bytes) -> Answered {
    dispatch(
        router,
        method,
        &format!("lambda.{REGION}.amazonaws.com"),
        path,
        &[
            ("content-type", "application/json"),
            ("authorization", &authorization("lambda")),
        ],
        body,
    )
    .await
}

/// The template the fixture deploys: the execution role AWS Lambda has to be able to assume,
/// the validator function running [`VALIDATOR_HANDLER`], and the grant that lets AppConfig
/// invoke it — the three resources an account declares for a validator of its own.
fn stack_template() -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "Role": {
                "Type": "AWS::IAM::Role",
                "Properties": {
                    "AssumeRolePolicyDocument": {
                        "Version": "2012-10-17",
                        "Statement": [{
                            "Effect": "Allow",
                            "Principal": {"Service": "lambda.amazonaws.com"},
                            "Action": "sts:AssumeRole",
                        }],
                    },
                },
            },
            "Validator": {
                "Type": "AWS::Lambda::Function",
                "Properties": {
                    "FunctionName": FUNCTION_NAME,
                    "Runtime": "python3.12",
                    "Handler": "index.lambda_handler",
                    "Role": {"Fn::GetAtt": ["Role", "Arn"]},
                    "Timeout": 10,
                    "Code": {"ZipFile": VALIDATOR_HANDLER},
                },
            },
            // AppConfig invokes a validator as `appconfig.amazonaws.com`, so the account's own
            // grant on the function is what lets the check run at all.
            "InvokeGrant": {
                "Type": "AWS::Lambda::Permission",
                "Properties": {
                    "FunctionName": {"Fn::GetAtt": ["Validator", "Arn"]},
                    "Action": "lambda:InvokeFunction",
                    "Principal": "appconfig.amazonaws.com",
                },
            },
        },
        "Outputs": {
            FUNCTION_ARN_OUTPUT: {"Value": {"Fn::GetAtt": ["Validator", "Arn"]}},
        },
    })
    .to_string()
}

/// Wait until AWS Lambda reports the stack's function `Active`, which is the state an
/// invocation needs: a function still provisioning would refuse it, which is another rule.
async fn wait_until_active(router: &MultiServiceRouter) {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let read = lambda(
            router,
            "GET",
            &format!("/2015-03-31/functions/{FUNCTION_NAME}/configuration"),
            Bytes::new(),
        )
        .await;
        let reported = read.json();
        if reported["State"].as_str() == Some(FUNCTION_ACTIVE) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "setup: Lambda must report {FUNCTION_NAME:?} {FUNCTION_ACTIVE}, last reported \
             {reported}"
        );
        tokio::time::sleep(LOOK).await;
    }
}

/// One minted id out of a 201 answer.
fn minted_id(case: &str, what: &str, answered: &Answered) -> String {
    assert_eq!(
        answered.status,
        201,
        "case {case:?}: creating {what} must answer 201, got {} with {}",
        answered.status,
        answered.text()
    );
    answered.json()["Id"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: creating {what} answered no Id: {}", answered.text()))
        .to_string()
}

/// The event AppConfig hands a `LAMBDA` validator, as the AppConfig User Guide's validator page
/// documents its members — built here so the INDEPENDENT invocation below is handed the same
/// call AppConfig makes.
fn validator_event(application: &str, profile: &str, version: &str, document: &str) -> Value {
    json!({
        "applicationId": application,
        "configurationProfileId": profile,
        "configurationVersion": version,
        "content": ::aws_smithy_types::base64::encode(document.as_bytes()),
        "uri": "hosted",
    })
}

/// Write one hosted configuration version of `profile` and answer the version number the
/// profile reports for it.
///
/// The write carries the document as its BODY (`CreateHostedConfigurationVersion` takes the
/// configuration itself), and the number is read back out of the profile's own listing rather
/// than out of the write's answer: a stored version is one the service reports.
async fn host_version(
    router: &MultiServiceRouter,
    case: &str,
    application: &str,
    profile: &str,
    document: &str,
) -> String {
    let versions = format!(
        "/applications/{application}/configurationprofiles/{profile}/hostedconfigurationversions"
    );
    let written = dispatch(
        router,
        "POST",
        &format!("appconfig.{REGION}.amazonaws.com"),
        &versions,
        &[
            ("content-type", "application/json"),
            ("authorization", &authorization("appconfig")),
        ],
        Bytes::from(document.to_string()),
    )
    .await;
    assert_eq!(
        written.status,
        201,
        "case {case:?}: a hosted version is stored whatever a validator thinks of it, got {} with \
         {}",
        written.status,
        written.text()
    );
    let listed = appconfig(router, "GET", &versions, &Value::Null).await;
    let newest = listed.json()["Items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item["VersionNumber"].as_i64())
                .max()
                .unwrap_or_default()
        })
        .unwrap_or_default();
    assert!(
        newest > 0,
        "case {case:?}: the profile must report the version it stored, got {}",
        listed.text()
    );
    newest.to_string()
}

/// What a DIRECT invocation of the same function with the same event answered: the
/// `FunctionError` its header carried and the payload it returned — the two parts of the
/// invocation's own result that a relayed refusal has to carry.
async fn invoked(router: &MultiServiceRouter, case: &str, event: &Value) -> (String, String) {
    let host = format!("lambda.{REGION}.amazonaws.com");
    let request = http::Request::builder()
        .method("POST")
        .uri(format!(
            "https://{host}/2015-03-31/functions/{FUNCTION_NAME}/invocations"
        ))
        .header("host", &host)
        .header("content-type", "application/json")
        .header("authorization", authorization("lambda"))
        .body(Bytes::from(
            serde_json::to_vec(event).expect("the event serializes"),
        ))
        .expect("a well-formed request");
    let response = Box::pin(router.dispatch(request)).await;
    let (parts, body) = response.into_parts();
    assert_eq!(
        parts.status.as_u16(),
        200,
        "case {case:?}: a synchronous Invoke answers 200 even for a run that raised, got {} with \
         {}",
        parts.status,
        String::from_utf8_lossy(&body)
    );
    let function_error = parts
        .headers
        .get("x-amz-function-error")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    assert!(
        !function_error.is_empty(),
        "case {case:?}: the run raised, so the invocation reports a FunctionError, got {}",
        String::from_utf8_lossy(&body)
    );
    (function_error, String::from_utf8_lossy(&body).to_string())
}

/// The error document `payload` is, as the document a runtime's error report is.
fn document_of(case: &str, payload: &str) -> Value {
    serde_json::from_str(payload).unwrap_or_else(|error| {
        panic!("case {case:?}: expected the runtime's error document, got {payload:?} ({error})")
    })
}

/// The error document one gated call's refusal RELAYED: the fixed text of the relay, then the
/// payload as the document it is.
fn relayed_document(case: &str, reader: &str, answered: &Answered, prefix: &str) -> Value {
    let message = answered.json()["Message"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    assert!(
        message.starts_with(prefix),
        "case {case:?}: {reader} must relay the invocation's own answer, opening {prefix:?}, got \
         {message:?}"
    );
    document_of(case, &message[prefix.len()..])
}

/// Assert the relayed document reports exactly what the DIRECT invocation reported: the error
/// class the handler raised, the sentence it raised with, and the frames of the stack it
/// raised from — everything of the invocation's answer except the id of the run itself, which
/// belongs to the invocation rather than to the verdict.
fn assert_report(case: &str, reader: &str, relayed: &Value, payload: &str) {
    let answered = document_of(case, payload);
    for member in ["errorType", "errorMessage", "stackTrace"] {
        assert_eq!(
            relayed.get(member),
            answered.get(member),
            "case {case:?}: {reader} must relay the {member} the invocation reported, got \
             {relayed} against {answered}"
        );
    }
}

/// The id of the run an error document names, asserted to be there: Lambda reports one per
/// invocation.
fn request_id_of(case: &str, reader: &str, document: &Value) -> String {
    let request_id = document["requestId"].as_str().unwrap_or_default().to_string();
    assert!(
        !request_id.is_empty(),
        "case {case:?}: {reader}'s document names the invocation that reported the error, got \
         {document}"
    );
    request_id
}

/// RULE: the refusal of a call a stack-declared `LAMBDA` validator rejects relays that
/// invocation's own answer, and a configuration the same validator finds compliant is deployed
/// and validated.
#[tokio::test]
async fn a_stack_declared_validators_refusal_relays_the_answer_the_function_gave() {
    let router = build_router();
    let described = completed_stack(&router, "the fixture", STACK, &stack_template(), &[]).await;
    let function = outputs_of(&described)
        .get(FUNCTION_ARN_OUTPUT)
        .cloned()
        .unwrap_or_else(|| panic!("setup: the stack must publish the function ARN: {described}"));
    wait_until_active(&router).await;

    let strategy = minted_id(
        "the fixture",
        "the deployment strategy",
        &appconfig(
            &router,
            "POST",
            "/deploymentstrategies",
            &json!({
                "Name": "xsvc-appconfig-relayed-instant",
                "DeploymentDurationInMinutes": 0,
                "FinalBakeTimeInMinutes": 0,
                "GrowthFactor": 100.0,
                "GrowthType": "LINEAR",
                "ReplicateTo": "NONE",
            }),
        )
        .await,
    );

    // (case, the error class the handler raises, the sentence it raises with)
    let rows: [(&str, &str, &str); 3] = [
        (
            "the runtime's own error class",
            "RuntimeError",
            "replicas must be an integer",
        ),
        (
            "a sentence carrying quotes, braces and non-ASCII text",
            "ValueError",
            "cannot accept {\"mode\": \"beta\"} \u{2014} prüfung fehlgeschlagen",
        ),
        (
            "an assertion the handler made",
            "AssertionError",
            "the document declares no version",
        ),
    ];

    for (index, (case, class, sentence)) in rows.into_iter().enumerate() {
        let application = minted_id(
            case,
            "the application",
            &appconfig(
                &router,
                "POST",
                "/applications",
                &json!({"Name": format!("xsvc-relayed-app-{index}")}),
            )
            .await,
        );
        let environment = minted_id(
            case,
            "the environment",
            &appconfig(
                &router,
                "POST",
                &format!("/applications/{application}/environments"),
                &json!({"Name": format!("xsvc-relayed-env-{index}")}),
            )
            .await,
        );
        let profile = minted_id(
            case,
            "the configuration profile",
            &appconfig(
                &router,
                "POST",
                &format!("/applications/{application}/configurationprofiles"),
                &json!({
                    "Name": format!("xsvc-relayed-profile-{index}"),
                    "LocationUri": "hosted",
                    "Validators": [{"Type": "LAMBDA", "Content": function}],
                }),
            )
            .await,
        );

        // The document this row's validator rejects, and the one it finds compliant. The class
        // and the sentence travel IN the document, so what the function raises is what the row
        // states.
        let rejected = json!({"class": class, "sentence": sentence}).to_string();
        let compliant = json!({"compliant": true}).to_string();
        let rejected_version =
            host_version(&router, case, &application, &profile, &rejected).await;
        let compliant_version =
            host_version(&router, case, &application, &profile, &compliant).await;

        // What the invocation itself answers for that document, read by invoking the function
        // DIRECTLY with the event AppConfig hands it — so the expectation below is the
        // function's own answer rather than a sentence written here.
        let event = validator_event(&application, &profile, &rejected_version, &rejected);
        let (function_error, payload) = invoked(&router, case, &event).await;
        let relayed_prefix = format!("Function Error: {function_error}, Log Result: null, Payload: ");

        let deployments = format!("/applications/{application}/environments/{environment}/deployments");
        let release = json!({
            "DeploymentStrategyId": strategy,
            "ConfigurationProfileId": profile,
            "ConfigurationVersion": rejected_version,
        });
        let refused = appconfig(&router, "POST", &deployments, &release).await;
        assert_eq!(
            refused.status,
            400,
            "case {case:?}: the validator rejected the content, so the deployment is refused, got \
             {} with {}",
            refused.status,
            refused.text()
        );
        let refused_document = relayed_document(case, "StartDeployment", &refused, &relayed_prefix);
        assert_report(case, "StartDeployment", &refused_document, &payload);
        let validators = format!(
            "/applications/{application}/configurationprofiles/{profile}/validators\
             ?configuration_version={rejected_version}"
        );
        let reported = appconfig(&router, "POST", &validators, &Value::Null).await;
        assert_eq!(
            reported.status,
            400,
            "case {case:?}: ValidateConfiguration reports the same verdict, got {} with {}",
            reported.status,
            reported.text()
        );
        let reported_document =
            relayed_document(case, "ValidateConfiguration", &reported, &relayed_prefix);
        assert_report(case, "ValidateConfiguration", &reported_document, &payload);

        // The request id belongs to the INVOCATION, so each gated call's refusal names its own
        // run rather than repeating the one the direct invocation above reported.
        let ids = [
            request_id_of(case, "the direct invocation", &document_of(case, &payload)),
            request_id_of(case, "StartDeployment", &refused_document),
            request_id_of(case, "ValidateConfiguration", &reported_document),
        ];
        for (first, second) in [(0, 1), (0, 2), (1, 2)] {
            assert_ne!(
                ids[first], ids[second],
                "case {case:?}: each invocation reports its own request id, got {ids:?}"
            );
        }

        // Nothing was recorded for the refused call.
        let listed = appconfig(&router, "GET", &deployments, &Value::Null).await;
        assert_eq!(
            listed.json()["Items"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: a refused deployment leaves no record, got {}",
            listed.text()
        );

        // The SAME validator, a configuration it finds compliant: both gated calls go through.
        let accepted = appconfig(
            &router,
            "POST",
            &deployments,
            &json!({
                "DeploymentStrategyId": strategy,
                "ConfigurationProfileId": profile,
                "ConfigurationVersion": compliant_version,
            }),
        )
        .await;
        assert_eq!(
            accepted.status,
            201,
            "case {case:?}: the validator found this content compliant, so the deployment \
             proceeds, got {} with {}",
            accepted.status,
            accepted.text()
        );
        let validated = appconfig(
            &router,
            "POST",
            &format!(
                "/applications/{application}/configurationprofiles/{profile}/validators\
                 ?configuration_version={compliant_version}"
            ),
            &Value::Null,
        )
        .await;
        assert_eq!(
            validated.status,
            204,
            "case {case:?}: a configuration every validator passes is reported valid, got {} \
             with {}",
            validated.status,
            validated.text()
        );
    }
}
