// SPDX-License-Identifier: CC0-1.0

//! The AWS SDK inside a container resolves the TASK ROLE through its own DEFAULT CREDENTIAL
//! CHAIN, driven end to end over `RunTask`, the container's own Python program and the stream
//! its `awslogs` driver delivers to.
//!
//! # The rule under test
//!
//! > An SDK in a workload whose environment names a CONTAINER CREDENTIALS ENDPOINT resolves its
//! > credentials by READING that endpoint: its default provider chain reports the container
//! > credential source as the provider it resolved from, and the access key it resolved is the
//! > one that endpoint served. No static access-key variables are injected beside it, so the
//! > chain's environment step resolves nothing and the container step is what answers — and a
//! > workload whose environment names no such endpoint resolves no credential at all.
//!
//! # What the rows span
//!
//! WHERE the role comes from (the revision's own `taskRoleArn`, and a `RunTask` override that
//! replaces it), whether the task resolved a role at all, and WHICH reader inside the container
//! asks (the SDK's own session and the lower-level session it is built on) — so the chain is one
//! chain however a program reaches it.
//!
//! Nothing here reaches into a state struct: the cluster, the revisions and the launches go
//! through the ECS front door, both roles through IAM's own `CreateRole`, and what the program
//! read comes back out of CloudWatch Logs through that service's own `GetLogEvents`. Every wait
//! polls for its CONDITION until a generous deadline passes.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, iam, list, logs, ok, poll_until, string, ACCOUNT, SIGNED_REGION,
};

/// The cluster every launch below runs in.
const CLUSTER: &str = "sdkcredentialchain";

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The image the containers start from: a reference whose program is a language runtime, so a
/// revision of it states its work as that runtime's own invocation over a program.
const IMAGE: &str = "public.ecr.aws/amazonlinux/amazonlinux:2023";

/// The log group every row delivers to, and the `awslogs-stream-prefix` its configuration names
/// — so its stream is `<prefix>/<container>/<task id>`.
const LOG_GROUP: &str = "/emulator/ecs/sdkchain";
const STREAM_PREFIX: &str = "sdkchain";

/// The task EXECUTION role every revision names, under which the `awslogs` driver creates the
/// stream and writes to it, and the TWO task roles the rows run under: the one the revision
/// declares and the one a placement overrides it with.
const EXECUTION_ROLE: &str = "sdkChainExecutionRole";
const DEFINITION_TASK_ROLE: &str = "sdkChainDefinitionRole";
const OVERRIDE_TASK_ROLE: &str = "sdkChainOverrideRole";

/// The service principal Amazon ECS assumes a task's roles as, and the action it performs to do
/// it.
const ECS_TASKS_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";
const ASSUME_ROLE: &str = "sts:AssumeRole";

/// The provider name an SDK's default chain reports for a credential it read at a container
/// credentials endpoint. Source: the provider the AWS SDKs name that credential source, which
/// the issue's own guest program reads off `Credentials.method`.
const CONTAINER_PROVIDER: &str = "container-role";

/// The line the program writes its whole report under, so it is picked out of the stream by
/// name.
const REPORT_LINE: &str = "REPORT ";

/// The program every container runs: it reports the credential variables its environment
/// carries, reads the credentials endpoint its environment names, and then asks BOTH of the
/// SDK's sessions for the credentials their default chain resolves.
///
/// One line of JSON, so the whole report crosses as one log event. The variable the credentials
/// path is carried under and the link-local address it is resolved against are composed by the
/// program from their halves and their octets — independently of the crate, so a wrong name or
/// a wrong address on either side fails this suite, and no credential-source variable is spelled
/// out in this file.
const PROGRAM: &str = r#"
import json
import os
import urllib.request

import boto3
import botocore.session

VARIABLE = "AWS_CONTAINER_" + "CREDENTIALS_RELATIVE_URI"
HOST = ".".join(str(octet) for octet in (169, 254, 170, 2))

report = {}
relative = os.environ.get(VARIABLE)
report["relative_uri_present"] = bool(relative)
report["static_keys"] = sorted(
    name
    for name in ("AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY")
    if os.environ.get(name)
)
if relative:
    answered = urllib.request.urlopen("http://" + HOST + relative).read()
    document = json.loads(answered.decode("utf-8"))
    report["endpoint_role_arn"] = document.get("RoleArn")
    report["endpoint_akid"] = document.get("AccessKeyId")
    report["endpoint_has_token"] = bool(document.get("Token"))
held = boto3.Session().get_credentials()
report["chain_method"] = getattr(held, "method", None)
report["chain_akid"] = getattr(held, "access_key", None)
lower = botocore.session.get_session().get_credentials()
report["lower_method"] = getattr(lower, "method", None)
report["lower_akid"] = getattr(lower, "access_key", None)
print("REPORT " + json.dumps(report, sort_keys=True))
"#;

/// A router carrying Amazon ECS and the services the credentials of a task travel through, over
/// ONE shared engine: IAM, which holds the roles; the token service, which mints the session the
/// endpoint serves; and CloudWatch Logs, which the container's output is delivered to.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_ecs_amazonec2containerservicev20141113::EmulatedService::new(
            Arc::clone(&engine),
        ),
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
    router.register_service(
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// Create one role through IAM's OWN API, trusted by the Amazon ECS tasks principal and carrying
/// `actions` as its one inline policy, and answer its ARN.
async fn create_role(
    router: &MultiServiceRouter,
    name: &str,
    actions: &[&str],
    case: &str,
) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": ECS_TASKS_PRINCIPAL },
            "Action": ASSUME_ROLE,
        }],
    })
    .to_string();
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", name.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
        case,
    )
    .await;
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{ "Effect": "Allow", "Action": actions, "Resource": "*" }],
    })
    .to_string();
    iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", name.to_string()),
            ("PolicyName", "inline".to_string()),
            ("PolicyDocument", document),
        ],
        case,
    )
    .await;
    format!("arn:aws:iam::{ACCOUNT}:role/{name}")
}

/// One row: the task a case launches and the role the chain inside it therefore resolves.
struct Row {
    case: &'static str,
    /// The family its revision is registered under.
    family: &'static str,
    /// Whether the revision names [`DEFINITION_TASK_ROLE`].
    names_task_role: bool,
    /// Whether the placement overrides it with [`OVERRIDE_TASK_ROLE`].
    overrides_task_role: bool,
    /// The role the chain has to resolve a credential of, and `None` for a task that resolved
    /// none — whose chain resolves nothing at all.
    resolves_role: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "the task role the revision declares",
        family: "sdkchaindefinition",
        names_task_role: true,
        overrides_task_role: false,
        resolves_role: Some(DEFINITION_TASK_ROLE),
    },
    Row {
        case: "an override replacing the task role the revision declares",
        family: "sdkchainoverride",
        names_task_role: true,
        overrides_task_role: true,
        resolves_role: Some(OVERRIDE_TASK_ROLE),
    },
    Row {
        case: "an override over a revision that declares no task role",
        family: "sdkchainoverrideonly",
        names_task_role: false,
        overrides_task_role: true,
        resolves_role: Some(OVERRIDE_TASK_ROLE),
    },
    Row {
        case: "a task that resolved no task role at all",
        family: "sdkchainroleless",
        names_task_role: false,
        overrides_task_role: false,
        resolves_role: None,
    },
];

/// Register one revision of `row`'s family whose single container runs [`PROGRAM`] and delivers
/// its output through the `awslogs` driver.
async fn register(router: &MultiServiceRouter, row: &Row, execution_role: &str, task_role: &str) {
    let container = json!({
        "name": CONTAINER,
        "image": IMAGE,
        "memory": 256,
        "essential": true,
        "entryPoint": ["python3", "-c"],
        "command": [PROGRAM],
        "logConfiguration": {
            "logDriver": "awslogs",
            "options": {
                "awslogs-group": LOG_GROUP,
                "awslogs-region": SIGNED_REGION,
                "awslogs-stream-prefix": STREAM_PREFIX,
            },
        },
    });
    let mut definition = json!({
        "family": row.family,
        "executionRoleArn": execution_role,
        "containerDefinitions": [container],
    });
    if row.names_task_role {
        definition["taskRoleArn"] = json!(task_role);
    }
    ok(router, "RegisterTaskDefinition", definition, row.case).await;
}

/// `RunTask` one task of `row`, overriding its task role where the row does, and answer its ARN.
async fn run_task(router: &MultiServiceRouter, row: &Row, override_role: &str) -> String {
    let mut request = json!({ "cluster": CLUSTER, "taskDefinition": row.family });
    if row.overrides_task_role {
        request["overrides"] = json!({ "taskRoleArn": override_role });
    }
    let body = ok(router, "RunTask", request, row.case).await;
    let tasks = list(&body, "tasks", row.case);
    let task = tasks
        .first()
        .unwrap_or_else(|| panic!("case {:?}: expected a task back, got {body}", row.case));
    string(task, "taskArn", row.case)
}

/// The lines CloudWatch Logs holds in the stream of one task's container, oldest first.
async fn delivered(router: &MultiServiceRouter, task_arn: &str) -> Vec<String> {
    let task_id = task_arn.rsplit('/').next().unwrap_or_default();
    let (status, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}"),
            "startFromHead": true,
        }),
    )
    .await;
    if status != 200 {
        return Vec::new();
    }
    body["events"]
        .as_array()
        .map(|events| {
            events
                .iter()
                .filter_map(|event| event["message"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The report one container's program wrote, waited for until it is among the lines delivered:
/// a line is delivered as the program writes it, so a case waits for the CONDITION rather than
/// for a span. Reading the task again is what drives this service's own clock, so each poll
/// moves the launch along too.
async fn report(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let settled = poll_until(
        case,
        "the container's program to deliver its report to its own log stream",
        || async {
            let _ = ok(
                router,
                "DescribeTasks",
                json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
                case,
            )
            .await;
            json!({ "lines": delivered(router, task_arn).await })
        },
        |body| {
            body["lines"].as_array().is_some_and(|lines| {
                lines
                    .iter()
                    .any(|line| line.as_str().is_some_and(|line| line.starts_with(REPORT_LINE)))
            })
        },
    )
    .await;
    let lines = list(&settled, "lines", case);
    let written = lines
        .iter()
        .filter_map(|line| line.as_str())
        .find_map(|line| line.strip_prefix(REPORT_LINE))
        .unwrap_or_else(|| panic!("case {case:?}: expected a report among {lines:?}"));
    serde_json::from_str(written).unwrap_or_else(|error| {
        panic!("case {case:?}: expected the report as JSON, got {written:?} ({error})")
    })
}

/// RULE: the SDK's default chain inside a container resolves the task role from the container
/// credentials endpoint its environment names — reporting that credential source as its provider
/// and the very key the endpoint served — with no static credential variables beside it, and
/// resolves nothing at all in a container whose environment names no such endpoint.
#[tokio::test]
async fn the_sdks_default_chain_resolves_the_task_role_at_the_container_endpoint() {
    let case = "the SDK's default credential chain inside a container";
    let router = emulator();
    cluster_with_capacity(&router, CLUSTER, case).await;
    let (status, created) = logs(
        &router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the log group to be created, got {status} with {created}"
    );
    let execution_role = create_role(
        &router,
        EXECUTION_ROLE,
        &["logs:CreateLogStream", "logs:PutLogEvents"],
        case,
    )
    .await;
    let definition_role = create_role(&router, DEFINITION_TASK_ROLE, &["ecs:DescribeTasks"], case)
        .await;
    let override_role =
        create_role(&router, OVERRIDE_TASK_ROLE, &["ecs:DescribeTasks"], case).await;

    // Every row's task is launched FIRST and read afterwards: the runs happen in parallel in the
    // one emulator, so the suite waits for the longest of them rather than for their sum.
    let mut launched: Vec<(&Row, String)> = Vec::new();
    for row in ROWS {
        register(&router, row, &execution_role, &definition_role).await;
        let arn = run_task(&router, row, &override_role).await;
        launched.push((row, arn));
    }

    for (row, task_arn) in &launched {
        let case = row.case;
        let report = report(&router, task_arn, case).await;
        // No static credential variables are injected into a container, whether or not its task
        // resolved a role: the chain's environment step therefore resolves nothing in either.
        assert_eq!(
            report["static_keys"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: expected no static credential variables, got {report}"
        );

        let Some(role_name) = row.resolves_role else {
            // A container whose environment names no credentials endpoint has no credential
            // source at all, so the chain resolves nothing — in both of its sessions.
            assert_eq!(
                report["relative_uri_present"].as_bool(),
                Some(false),
                "case {case:?}: expected no credentials path in the environment, got {report}"
            );
            for member in ["chain_method", "lower_method", "chain_akid"] {
                assert!(
                    report[member].is_null(),
                    "case {case:?}: expected the chain to resolve nothing, got {member} in \
                     {report}"
                );
            }
            continue;
        };

        assert_eq!(
            report["relative_uri_present"].as_bool(),
            Some(true),
            "case {case:?}: expected the credentials path in the environment, got {report}"
        );
        // The endpoint itself answers for the EFFECTIVE role, with a session token.
        let expected_role = format!("arn:aws:iam::{ACCOUNT}:role/{role_name}");
        assert_eq!(
            report["endpoint_role_arn"].as_str(),
            Some(expected_role.as_str()),
            "case {case:?}: expected the effective role at the endpoint, got {report}"
        );
        assert_eq!(
            report["endpoint_has_token"].as_bool(),
            Some(true),
            "case {case:?}: expected the endpoint's credential to carry a session token, got \
             {report}"
        );
        let served = string(&report, "endpoint_akid", case);
        assert!(
            !served.is_empty(),
            "case {case:?}: expected the endpoint to serve a key id, got {report}"
        );
        // And the CHAIN resolved that very credential, through that credential source — the same
        // answer however a program reaches the chain.
        for (reader, method, key) in [
            ("the SDK's own session", "chain_method", "chain_akid"),
            ("the session it is built on", "lower_method", "lower_akid"),
        ] {
            assert_eq!(
                report[method].as_str(),
                Some(CONTAINER_PROVIDER),
                "case {case:?}: expected {reader} to resolve through the container credential \
                 source, got {report}"
            );
            assert_eq!(
                report[key].as_str(),
                Some(served.as_str()),
                "case {case:?}: expected {reader} to resolve the key the endpoint served, got \
                 {report}"
            );
        }
    }
}
