// SPDX-License-Identifier: CC0-1.0

//! A universal `aws-sdk:lambda:invoke` occurrence addressed at an ALIAS runs the function,
//! and the run happens on the published version that alias points at — asserted where a
//! client observes it, in what the running handler itself reports.
//!
//! RULE: at the occurrence EventBridge Scheduler makes the call its universal `Target$Arn`
//! names under `Target$RoleArn`, with `Target$Input` as that operation's own request. An
//! `Invoke` request that addresses a function at an alias — the qualifier stated in the
//! request's own `Qualifier` member here — invokes the version that alias resolves to, and
//! the run reports it as `context.function_version`: "the version of the function that
//! executed. When you invoke a function with an alias, this indicates which version the
//! alias resolved to"
//! (`smithy_query(query="doc",shape="InvocationResponse",member="ExecutedVersion",
//! model_path="services/service-com-amazonaws-lambda-awsgirapiservice/smithy-model/
//! com-amazonaws-lambda-awsgirapiservice.json")`).
//!
//! What this suite adds beside `tests/all/universal_invoke_qualified_authorization.rs` —
//! which spans WHERE the request may write the qualifier and which resource the execution
//! role's grant is then decided over — is the other end of the same occurrence: real code
//! running, which an invocation that resolves but delivers nothing cannot fake.
//!
//! Nothing here waits for a fixed span: the wait watches for the message the handler writes
//! until a generous deadline.

use std::io::Write as _;
use std::time::Instant;

use base64::Engine as _;
use serde_json::json;

use crate::dead_letter_delivery::PATIENCE;
use crate::per_schedule_target_input::{
    emulator_with_lambda, lambda, FUNCTIONS_URI, INVOKE_FUNCTION, RUNTIME,
};
use crate::schedule_invocation::{
    at_expression_body, bodies, given_execution_role_granting, given_queue, iam, scheduler,
    seconds_from_now, POLL_INTERVAL, REGION,
};
use crate::wire_harness::account_id;

/// The function the schedule invokes, and the alias the invocation addresses it at.
const FUNCTION: &str = "alias-run-reporter";
const ALIAS: &str = "blue";

/// The entry of the deployment package the handler is written as, and the `Handler`
/// naming it.
const HANDLER_ENTRY: &str = "lambda_function.py";
/// See [`HANDLER_ENTRY`].
const HANDLER_NAME: &str = "lambda_function.lambda_handler";

/// How far ahead of the clock the schedule states its one occurrence.
const OCCURRENCE_IN: u64 = 6;

/// The handler the function runs: it forwards the version the invocation resolved to onto
/// the queue whose url its environment names, which is where a client observes both that
/// the invocation reached running code and which version ran.
const REPORTING_HANDLER: &str = r#"
import json
import os

import boto3


def lambda_handler(event, context):
    boto3.client("sqs").send_message(
        QueueUrl=os.environ["SINK_URL"],
        MessageBody=json.dumps({"version": context.function_version}),
    )
    return {"reported": context.function_version}
"#;

/// The deployment package the handler travels in, base64 as `FunctionCode$ZipFile`
/// carries one: a .zip holding [`HANDLER_ENTRY`], written in memory the way a caller
/// uploads one.
fn package() -> String {
    let mut archive = std::io::Cursor::new(Vec::new());
    {
        let mut writer = zip::ZipWriter::new(&mut archive);
        let options: zip::write::FileOptions<'_, '_, ()> = zip::write::FileOptions::default();
        writer
            .start_file(HANDLER_ENTRY, options)
            .expect("the entry starts");
        writer
            .write_all(REPORTING_HANDLER.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    base64::engine::general_purpose::STANDARD.encode(archive.into_inner())
}

/// A role `lambda.amazonaws.com` may assume, granted each `(action, resource)` pair: the
/// role the FUNCTION runs as, which is what its handler's own write is judged against — not
/// the schedule's execution role, which is trusted by this service instead.
async fn given_function_role(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    name: &str,
    grants: &[(&str, &str)],
) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "lambda.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }],
    })
    .to_string();
    let (status, created) = iam(
        router,
        "CreateRole",
        &[("RoleName", name), ("AssumeRolePolicyDocument", &trust)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateRole answered {status}: {created}"
    );
    let statements: Vec<serde_json::Value> = grants
        .iter()
        .map(|(action, resource)| {
            json!({ "Effect": "Allow", "Action": action, "Resource": resource })
        })
        .collect();
    let policy = json!({ "Version": "2012-10-17", "Statement": statements }).to_string();
    let (status, written) = iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", name),
            ("PolicyName", "report-the-run"),
            ("PolicyDocument", &policy),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: PutRolePolicy answered {status}: {written}"
    );
    format!("arn:aws:iam::{}:role/{name}", account_id())
}

/// The occurrence's invocation reaches running code, and the code reports the version the
/// alias it addressed resolves to.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_alias_addressed_occurrence_runs_the_version_behind_the_alias() {
    let case = "a universal invocation addressed at an alias, whose handler reports the run";
    let (emulator, _engine) = emulator_with_lambda();
    let (sink_url, sink_arn) = given_queue(&emulator, case, "alias-run-sink").await;
    let function_role = given_function_role(
        &emulator,
        case,
        "alias-run-function-role",
        &[("sqs:SendMessage", sink_arn.as_str())],
    )
    .await;
    let (status, created) = lambda(
        &emulator,
        "POST",
        FUNCTIONS_URI,
        Some(json!({
            "FunctionName": FUNCTION,
            "Role": function_role,
            "Runtime": RUNTIME,
            "Handler": HANDLER_NAME,
            "Timeout": 60,
            "Environment": { "Variables": { "SINK_URL": sink_url } },
            "Code": { "ZipFile": package() },
        })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateFunction answered {status} {created}"
    );
    let function_arn = created["FunctionArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no FunctionArn in {created}"))
        .to_string();

    let (status, published) = lambda(
        &emulator,
        "POST",
        &format!("{FUNCTIONS_URI}/{FUNCTION}/versions"),
        Some(json!({})),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: PublishVersion answered {status} {published}"
    );
    let version = published["Version"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no Version in {published}"))
        .to_string();
    let (status, alias) = lambda(
        &emulator,
        "POST",
        &format!("{FUNCTIONS_URI}/{FUNCTION}/aliases"),
        Some(json!({ "Name": ALIAS, "FunctionVersion": version })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: CreateAlias answered {status} {alias}"
    );
    let alias_arn = alias["AliasArn"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: no AliasArn in {alias}"))
        .to_string();

    // The schedule's own execution role may invoke that ALIAS and nothing else.
    let role = given_execution_role_granting(
        &emulator,
        case,
        "alias-run-role",
        &[(INVOKE_FUNCTION, alias_arn.as_str())],
    )
    .await;
    let (status, written) = scheduler(
        &emulator,
        "POST",
        "/schedules/alias-run",
        Some(json!({
            "ScheduleExpression": format!("at({})", at_expression_body(seconds_from_now(OCCURRENCE_IN))),
            "ScheduleExpressionTimezone": "UTC",
            "FlexibleTimeWindow": { "Mode": "OFF" },
            "State": "ENABLED",
            "Target": {
                "Arn": "arn:aws:scheduler:::aws-sdk:lambda:invoke",
                "RoleArn": role,
                // The request addresses the function at the alias through its own
                // qualifier member, the function itself named by its ARN.
                "Input": json!({
                    "FunctionName": function_arn,
                    "Qualifier": ALIAS,
                    "InvocationType": "Event",
                    "Payload": "{}",
                }).to_string(),
            },
        })),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateSchedule answered {status} {written}"
    );
    assert!(
        written["ScheduleArn"]
            .as_str()
            .unwrap_or_default()
            .starts_with(&format!(
                "arn:aws:scheduler:{REGION}:{}:schedule/",
                account_id()
            )),
        "case {case:?}: expected a schedule ARN of this account and Region, got {written}"
    );

    let deadline = Instant::now() + PATIENCE;
    let reported = loop {
        let held = bodies(&emulator, &sink_url).await;
        if !held.is_empty() {
            break held;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the occurrence to run the function, got nothing on \
             the sink"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    let run: serde_json::Value = serde_json::from_str(reported.first().map_or("", String::as_str))
        .unwrap_or(serde_json::Value::Null);
    assert_eq!(
        run["version"].as_str(),
        Some(version.as_str()),
        "case {case:?}: expected the run to report the version behind the alias, got \
         {reported:?}"
    );
}
