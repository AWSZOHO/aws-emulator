// SPDX-License-Identifier: CC0-1.0

//! A container `secrets` entry whose Secrets Manager `valueFrom` carries a JSON-KEY SELECTOR
//! exposes EXACTLY that key's value — driven end to end with Amazon ECS, Secrets Manager, IAM
//! and CloudWatch Logs on ONE shared engine, so the secret, the role and the delivered output
//! all belong to the service that owns them.
//!
//! RULE: a `Secret$valueFrom` naming a Secrets Manager secret is
//! `<secret arn>:<json-key>:<version-stage>:<version-id>`, where each selector after the ARN may
//! be left empty. A reference naming NO json key exposes the secret's whole stored string; a
//! reference naming one exposes only the value that key holds in the JSON document the secret
//! stores; and a reference naming a key the document does not state produces no value at all, so
//! the agent starts no container of the task and the task stops as a task that never ran.
//!
//! Why this suite lives beside the router: the value is Secrets Manager's, the grant that admits
//! the retrieval is IAM's, and what the container wrote is CloudWatch Logs' — so three services
//! have to agree for the rule to hold.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The account every generated emulator presents.
const ACCOUNT: &str = engine::EMULATOR_ACCOUNT_ID;

/// The Region every request below is signed for, and so the Region every task runs in.
const REGION: &str = "us-west-2";

/// The `X-Amz-Target` prefixes of the awsJson services this suite drives.
const ECS_TARGET_PREFIX: &str = "AmazonEC2ContainerServiceV20141113";
const LOGS_TARGET_PREFIX: &str = "Logs_20140328";
const SECRETS_TARGET_PREFIX: &str = "secretsmanager";

/// The network every task below is placed in, as the scenario builds one: a VPC with one
/// public subnet, an internet gateway and a default route, every record minted by Amazon EC2's
/// own operations.
const VPC_CIDR: &str = "10.190.0.0/24";
const SUBNET_CIDR: &str = "10.190.0.0/25";

/// The API version every `ec2Query` request below names.
const EC2_API_VERSION: &str = "2016-11-15";

/// The name of the security group a VPC comes with, which is the group a placement that names
/// no group of its own uses ("Your VPC automatically comes with a default security group",
/// Amazon VPC User Guide).
const DEFAULT_SECURITY_GROUP: &str = "default";

/// The cluster every task below runs in.
const CLUSTER: &str = "jsonkey";

/// The one container of every task definition below.
const CONTAINER: &str = "app";

/// The image the containers start from: a reference naming a registry this emulator answers
/// nothing for, so nothing of the image is fetched and what runs is the `command` the revision
/// states.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The log group every container delivers to, and the `awslogs-stream-prefix` every task
/// definition configures.
const LOG_GROUP: &str = "/emulator/ecs/secrets-manager-json-key";
const STREAM_PREFIX: &str = "jsonkey";

/// The name of the ONE secret every reference below names, and the document it holds: a
/// credentials document of the shape a `secrets` reference reads one key out of.
const SECRET_NAME: &str = "emulator/ecs/json-key-selector";
const PASSWORD: &str = "pa55w0rd-with-length";
const USERNAME: &str = "jsonkey-user";
const PORT: &str = "5432";

/// The environment variables the two `secrets` entries of every revision expose.
const WHOLE_VARIABLE: &str = "WHOLE";
const SELECTED_VARIABLE: &str = "JUST_KEY";

/// `Task$lastStatus` of a task that has stopped.
const STOPPED: &str = "STOPPED";

/// `Task$stopCode` of a task Amazon ECS could not launch the containers of at all, and of one
/// whose essential container ran and exited
/// (`smithy_query(query="shape",shape="TaskStopCode")` -> EssentialContainerExited,
/// InfrastructureHealth, ServiceSchedulerInitiated, SpotInterruption, TaskFailedToStart,
/// TerminationNotice, UserInitiated).
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";

/// The fixed text of the `stoppedReason` the agent words for an execution resource it could not
/// fetch from Secrets Manager, spelled out here rather than imported so a wrong wording in the
/// implementation cannot make a test pass.
const RESOURCE_INITIALIZATION_ERROR: &str =
    "ResourceInitializationError: unable to pull secrets or registry auth: execution resource \
     retrieval failed: unable to retrieve secret from asm: ";

/// The action the retrieval of a secret's value needs ("Required permissions:
/// secretsmanager:GetSecretValue", that service's own `GetSecretValue` documentation).
const GET_SECRET_VALUE: &str = "secretsmanager:GetSecretValue";

/// How long a poll keeps looking before it calls a clock-owed move stalled, and how long it
/// leaves between looks. The wait ends on the CONDITION; the deadline is only there so a move
/// that never happens fails the test instead of hanging it, and it is generous so a loaded
/// machine does not fail a row that is merely slow.
const DEADLINE: Duration = Duration::from_secs(120);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// The emulator as it is ASSEMBLED, on ONE shared engine
/// (`aws_emulator_router::build_router`): every service mounted, which is the emulator a client
/// of this scenario really dials.
///
/// Assembled rather than narrowed to the four services this rule spans because the launch below
/// reaches more of them than the rule names — the public gallery that holds the container's
/// image, the registry authentication a pull asks for, Amazon EC2's own network records — and a
/// launch step one of them decides differently would be invisible to a suite that mounted only
/// the services the assertions read.
fn emulator() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = aws_emulator_router::build_router(Arc::clone(&engine));
    router.set_request_authentication(false);
    (router, engine)
}

/// A SigV4 `Authorization` header whose credential scope names `signing_name`, which is what
/// routes the request; the signature is never checked.
fn authorization(signing_name: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{signing_name}\
         /aws4_request, SignedHeaders=host, Signature=0000"
    )
}

/// One awsJson1_1 call to the service `signing_name` serves, answered with its HTTP status and
/// parsed body.
async fn rpc(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: Value,
) -> (u16, Value) {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{signing_name}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{target_prefix}.{operation}"))
        .header("authorization", authorization(signing_name))
        .body(Bytes::from(
            serde_json::to_vec(&body).expect("the test body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed = if payload.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&payload)
            .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }))
    };
    (status, parsed)
}

/// One call that has to succeed, answered with its body.
async fn ok(
    router: &MultiServiceRouter,
    signing_name: &str,
    target_prefix: &str,
    operation: &str,
    body: Value,
    case: &str,
) -> Value {
    let (status, answer) = rpc(router, signing_name, target_prefix, operation, body).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {signing_name} {operation} must answer 200, got {status} with {answer}"
    );
    answer
}

/// One Amazon ECS call that has to succeed.
async fn ecs(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    ok(router, "ecs", ECS_TARGET_PREFIX, operation, body, case).await
}

/// One Secrets Manager call that has to succeed.
async fn secretsmanager(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    case: &str,
) -> Value {
    ok(
        router,
        "secretsmanager",
        SECRETS_TARGET_PREFIX,
        operation,
        body,
        case,
    )
    .await
}

/// One awsQuery call to IAM that has to succeed, answered with its XML body.
async fn iam(router: &MultiServiceRouter, action: &str, parameters: &[(&str, &str)], case: &str) {
    let mut body = format!("Action={action}&Version=2010-05-08");
    for (name, value) in parameters {
        body.push('&');
        body.push_str(&crate::query_wire::form_encode(name));
        body.push('=');
        body.push_str(&crate::query_wire::form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", "iam.amazonaws.com")
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("iam"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: iam {action} must answer 200, got {status} with {text}"
    );
}

/// One `ec2Query` action that has to succeed, answered with its XML body.
async fn ec2(
    router: &MultiServiceRouter,
    action: &str,
    parameters: &[(&str, &str)],
    case: &str,
) -> String {
    let mut body = format!("Action={action}&Version={EC2_API_VERSION}");
    for (name, value) in parameters {
        body.push('&');
        body.push_str(&crate::query_wire::form_encode(name));
        body.push('=');
        body.push_str(&crate::query_wire::form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ec2.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization("ec2"))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "case {case:?}: ec2 {action} must answer 200, got {status} with {text}"
    );
    text
}

/// A string member of a body, which has to be there.
fn string(body: &Value, member: &str, case: &str) -> String {
    body[member]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: expected a string {member}, got {body}"))
        .to_string()
}

/// The JSON document the one secret of this suite holds, written compactly — the shape a
/// `secrets` reference reads one key out of.
fn document() -> String {
    json!({ "USERNAME": USERNAME, "PASSWORD": PASSWORD, "PORT": PORT.parse::<u64>().unwrap_or(0) })
        .to_string()
}

/// A trust policy that lets the Amazon ECS tasks service principal assume the role, which is
/// what Amazon ECS has to do before it can retrieve a task's execution resources.
fn ecs_trust() -> String {
    json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": ["ecs-tasks.amazonaws.com"] },
            "Action": ["sts:AssumeRole"],
        }],
    })
    .to_string()
}

/// The account every row launches into: the cluster, the log group, the one secret, and the
/// execution role allowed to read that secret and to deliver the container's output.
struct Account {
    router: MultiServiceRouter,
    /// The shared engine every one of those services holds its records in, which is where the
    /// one row below that is about a step's TIMING reads and writes the launch it is about.
    engine: Arc<engine::InMemoryEngine>,
    /// The ARN Secrets Manager minted for the secret, which every `valueFrom` below is built
    /// from.
    secret_arn: String,
    /// The ARN of the execution role every revision below names.
    execution_role_arn: String,
    /// The public subnet every task is placed in, and the VPC's own default security group,
    /// both minted by Amazon EC2.
    subnet_id: String,
    security_group_id: String,
}

/// The public network every task below is placed in, built through Amazon EC2's own
/// operations: a VPC, one subnet of it, an internet gateway attached to the VPC and a default
/// route to that gateway on the route table the subnet resolves against — which is the path a
/// task with a public address fetches its images over.
async fn public_network(router: &MultiServiceRouter, case: &str) -> (String, String) {
    use crate::query_wire::{element, elements};

    let vpc = element(
        &ec2(router, "CreateVpc", &[("CidrBlock", VPC_CIDR)], case).await,
        "vpcId",
    );
    let subnet = element(
        &ec2(
            router,
            "CreateSubnet",
            &[
                ("VpcId", &vpc),
                ("CidrBlock", SUBNET_CIDR),
                ("AvailabilityZone", &format!("{REGION}a")),
            ],
            case,
        )
        .await,
        "subnetId",
    );
    let gateway = element(
        &ec2(router, "CreateInternetGateway", &[], case).await,
        "internetGatewayId",
    );
    ec2(
        router,
        "AttachInternetGateway",
        &[("InternetGatewayId", &gateway), ("VpcId", &vpc)],
        case,
    )
    .await;
    let tables = ec2(
        router,
        "DescribeRouteTables",
        &[("Filter.1.Name", "vpc-id"), ("Filter.1.Value.1", &vpc)],
        case,
    )
    .await;
    let route_table = elements(&tables, "routeTableId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: the VPC comes with a route table: {tables}"));
    ec2(
        router,
        "CreateRoute",
        &[
            ("RouteTableId", &route_table),
            ("DestinationCidrBlock", "0.0.0.0/0"),
            ("GatewayId", &gateway),
        ],
        case,
    )
    .await;
    let groups = ec2(
        router,
        "DescribeSecurityGroups",
        &[
            ("Filter.1.Name", "vpc-id"),
            ("Filter.1.Value.1", &vpc),
            ("Filter.2.Name", "group-name"),
            ("Filter.2.Value.1", DEFAULT_SECURITY_GROUP),
        ],
        case,
    )
    .await;
    let security_group = elements(&groups, "groupId")
        .into_iter()
        .next()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the VPC comes with a default security group: {groups}")
        });
    (subnet, security_group)
}

/// Stand up [`Account`].
async fn account(case: &str) -> Account {
    let (router, engine) = emulator();
    let (subnet_id, security_group_id) = public_network(&router, case).await;
    ecs(&router, "CreateCluster", json!({ "clusterName": CLUSTER }), case).await;
    ok(
        &router,
        "logs",
        LOGS_TARGET_PREFIX,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
        case,
    )
    .await;
    let created = secretsmanager(
        &router,
        "CreateSecret",
        json!({
            "Name": SECRET_NAME,
            "SecretString": document(),
            // `CreateSecret$ClientRequestToken` carries the `@idempotencyToken` trait, which an
            // AWS SDK fills in for a caller that names none; a hand-built request names its own.
            "ClientRequestToken": "3f3a6d0e-0c1c-4b52-9c1e-0f1b2c3d4e5f",
        }),
        case,
    )
    .await;
    let secret_arn = string(&created, "ARN", case);
    let role_name = "jsonkey-execution";
    iam(
        &router,
        "CreateRole",
        &[
            ("RoleName", role_name),
            ("AssumeRolePolicyDocument", &ecs_trust()),
        ],
        case,
    )
    .await;
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [
            {
                "Effect": "Allow",
                "Action": ["logs:CreateLogStream", "logs:PutLogEvents"],
                "Resource": "*",
            },
            {
                "Effect": "Allow",
                "Action": [GET_SECRET_VALUE],
                "Resource": [&secret_arn],
            },
        ],
    })
    .to_string();
    iam(
        &router,
        "PutRolePolicy",
        &[
            ("RoleName", role_name),
            ("PolicyName", "retrieve-the-secret"),
            ("PolicyDocument", &document),
        ],
        case,
    )
    .await;
    Account {
        router,
        engine,
        secret_arn,
        execution_role_arn: format!("arn:aws:iam::{ACCOUNT}:role/{role_name}"),
        subnet_id,
        security_group_id,
    }
}

/// Register one revision whose single container takes the whole secret under
/// [`WHOLE_VARIABLE`] and `reference` under [`SELECTED_VARIABLE`], and whose program — handed
/// to the shell the way `shell` spells that invocation — writes both variables to its `awslogs`
/// destination.
async fn register_definition(
    account: &Account,
    family: &str,
    reference: &str,
    shell: &[&str],
    case: &str,
) -> Value {
    let mut command: Vec<String> = shell.iter().map(|word| (*word).to_string()).collect();
    command.push(probe());
    ecs(
        &account.router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            // A documented Fargate task size: 256 CPU units, 512 MiB.
            "cpu": "256",
            "memory": "512",
            "executionRoleArn": account.execution_role_arn,
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "command": command,
                "secrets": [
                    { "name": WHOLE_VARIABLE, "valueFrom": &account.secret_arn },
                    { "name": SELECTED_VARIABLE, "valueFrom": reference },
                ],
                "logConfiguration": {
                    "logDriver": "awslogs",
                    "options": {
                        "awslogs-group": LOG_GROUP,
                        "awslogs-region": REGION,
                        "awslogs-stream-prefix": STREAM_PREFIX,
                    },
                },
            }],
        }),
        case,
    )
    .await
}

/// The program every container of this suite runs: the guards a probe of a structured secret
/// makes before it reports anything — that something was injected at all, that the whole
/// document is a document, and that the selected value is part of it — and then what each of the
/// two entries put in its environment, so what was injected is read back off the container's own
/// output rather than off the emulator's store.
fn probe() -> String {
    format!(
        "set -e\n\
         if [ -z \"${SELECTED_VARIABLE}\" ]; then exit 4; fi\n\
         case \"${WHOLE_VARIABLE}\" in \"{{\"*) ;; *) exit 5;; esac\n\
         case \"${WHOLE_VARIABLE}\" in *\"${SELECTED_VARIABLE}\"*) ;; *) exit 8;; esac\n\
         echo \"selected=${SELECTED_VARIABLE}\"\n\
         echo \"whole=${WHOLE_VARIABLE}\"\n\
         echo \"lengths selected=${{#{SELECTED_VARIABLE}}} whole=${{#{WHOLE_VARIABLE}}}\"\n\
         exit 0\n"
    )
}

/// Launch `family` once, answered with the ARN of the task that was placed.
async fn run_task(account: &Account, family: &str, case: &str) -> String {
    let placed = ecs(
        &account.router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": family,
            "launchType": "FARGATE",
            "networkConfiguration": {
                "awsvpcConfiguration": {
                    "subnets": [&account.subnet_id],
                    "securityGroups": [&account.security_group_id],
                    "assignPublicIp": "ENABLED",
                }
            },
        }),
        case,
    )
    .await;
    let failures = placed["failures"].as_array().cloned().unwrap_or_default();
    assert!(
        failures.is_empty(),
        "case {case:?}: expected RunTask to place the task, got failures {failures:?}"
    );
    let tasks = placed["tasks"].as_array().cloned().unwrap_or_default();
    assert_eq!(
        tasks.len(),
        1,
        "case {case:?}: expected RunTask to place one task, got {placed}"
    );
    string(&tasks[0], "taskArn", case)
}

/// The task id: the last segment of a task's ARN.
fn task_id_of(task_arn: &str) -> String {
    task_arn.rsplit('/').next().unwrap_or_default().to_string()
}

/// The stream the `awslogs` driver delivers one container of one task to:
/// `<prefix>/<container name>/<task id>`, the naming that driver's own
/// `awslogs-stream-prefix` documentation states.
fn stream_of(task_arn: &str) -> String {
    format!("{STREAM_PREFIX}/{CONTAINER}/{}", task_id_of(task_arn))
}

/// The task as `DescribeTasks` reports it now.
async fn describe(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let body = ecs(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
        case,
    )
    .await;
    body["tasks"][0].clone()
}

/// Look again until the task reports `STOPPED`, and answer that record.
async fn poll_to_stopped(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let task = describe(router, task_arn, case).await;
        let status = string(&task, "lastStatus", case);
        if status == STOPPED {
            return task;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the task to reach {STOPPED}, it was still {status:?}: {task}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The lines CloudWatch Logs holds in the stream one task's container delivers to, oldest first.
/// An unknown stream reads as no lines, which is what a stream nothing was delivered to holds.
async fn delivered(router: &MultiServiceRouter, task_arn: &str) -> Vec<String> {
    let (status, body) = rpc(
        router,
        "logs",
        LOGS_TARGET_PREFIX,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": stream_of(task_arn),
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

/// The lines a caller that reads the GROUP rather than one stream finds for this task: the
/// `FilterLogEvents` read, narrowed to the stream the driver delivers this container to, which
/// is how a client that holds the group and the task id finds what the container wrote.
async fn filtered(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Vec<String> {
    let body = ok(
        router,
        "logs",
        LOGS_TARGET_PREFIX,
        "FilterLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamNames": [stream_of(task_arn)],
        }),
        case,
    )
    .await;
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

/// Look again until the stream this task's container delivers to holds `expected` lines.
async fn poll_for_output(
    router: &MultiServiceRouter,
    task_arn: &str,
    expected: usize,
    case: &str,
) -> Vec<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let lines = delivered(router, task_arn).await;
        if lines.len() >= expected {
            return lines;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {expected} lines in {}, the stream held {lines:?}",
            stream_of(task_arn)
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The streams the log group holds for one task's container — none for a task whose container
/// never started.
async fn streams_of(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Vec<String> {
    let body = ok(
        router,
        "logs",
        LOGS_TARGET_PREFIX,
        "DescribeLogStreams",
        json!({ "logGroupName": LOG_GROUP, "logStreamNamePrefix": stream_of(task_arn) }),
        case,
    )
    .await;
    body["logStreams"]
        .as_array()
        .map(|streams| {
            streams
                .iter()
                .filter_map(|stream| stream["logStreamName"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// One row of the table: what the `valueFrom` of the SELECTED entry spells after the secret's
/// ARN, the value that reference exposes, and how the container's own vector hands its program
/// to the shell.
#[derive(Debug, Clone, Copy)]
struct Row {
    /// What the case is called in every assertion of it.
    case: &'static str,
    /// The family the row's revision is registered under.
    family: &'static str,
    /// The selectors written after the secret's ARN, colons included — `""` for a reference that
    /// names none at all.
    selectors: &'static str,
    /// The value the reference exposes, and `None` for a reference that exposes none, which
    /// stops the task before any container of it starts.
    exposes: Option<&'static str>,
    /// The words of the container's `command` before the program text: the shell and the
    /// options the vector gives it.
    shell: &'static [&'static str],
}

/// The two spellings a `command` hands a shell program over with: the program option on its
/// own, and that option GROUPED with the one a probe sets up front (`sh -ec <program>`), which
/// is the same invocation.
const SHELL: &[&str] = &["sh", "-c"];
const SHELL_WITH_GROUPED_OPTIONS: &[&str] = &["sh", "-ec"];

/// The table: the rows differ along WHAT follows the secret's ARN in the reference — nothing, a
/// key whose value is text, another such key, a key whose value is a number, the same key with
/// the version selectors spelled out, and a key the document does not state — and along how the
/// container's vector spells the shell invocation that carries its program.
const ROWS: &[Row] = &[
    Row {
        case: "no selector at all: the whole stored string",
        family: "jsonkey-bare",
        selectors: "",
        exposes: None,
        shell: SHELL,
    },
    Row {
        case: "a json key whose value is text",
        family: "jsonkey-password",
        selectors: ":PASSWORD::",
        exposes: Some(PASSWORD),
        shell: SHELL,
    },
    Row {
        case: "another json key of the same document",
        family: "jsonkey-username",
        selectors: ":USERNAME::",
        exposes: Some(USERNAME),
        shell: SHELL_WITH_GROUPED_OPTIONS,
    },
    Row {
        case: "a json key whose value is a number",
        family: "jsonkey-port",
        selectors: ":PORT::",
        exposes: Some(PORT),
        shell: SHELL,
    },
    Row {
        case: "a json key with the version stage spelled out",
        family: "jsonkey-staged",
        selectors: ":PASSWORD:AWSCURRENT:",
        exposes: Some(PASSWORD),
        shell: SHELL_WITH_GROUPED_OPTIONS,
    },
    Row {
        case: "a json key the document does not state",
        family: "jsonkey-absent",
        selectors: ":NO_SUCH_KEY_IN_THIS_SECRET::",
        exposes: None,
        shell: SHELL,
    },
];

/// The key a row's reference selects, and `None` for a reference naming none.
fn selected_key(row: &Row) -> Option<&'static str> {
    row.selectors
        .split(':')
        .nth(1)
        .filter(|key| !key.is_empty())
}

/// RULE: a Secrets Manager `valueFrom` round-trips byte for byte through
/// `RegisterTaskDefinition`/`DescribeTaskDefinition`, selectors and all, and the whole-document
/// reference beside it stays distinct from it.
#[tokio::test]
async fn a_json_key_reference_round_trips_byte_for_byte() {
    let case = "round trip";
    let account = account(case).await;
    for row in ROWS {
        let reference = format!("{}{}", account.secret_arn, row.selectors);
        let registered =
            register_definition(&account, row.family, &reference, row.shell, row.case).await;
        let described = ecs(
            &account.router,
            "DescribeTaskDefinition",
            json!({ "taskDefinition": row.family }),
            row.case,
        )
        .await;
        for body in [&registered, &described] {
            let secrets = body["taskDefinition"]["containerDefinitions"][0]["secrets"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                secrets.len(),
                2,
                "case {:?}: expected both secrets entries, got {body}",
                row.case
            );
            assert_eq!(
                secrets[0]["valueFrom"],
                json!(&account.secret_arn),
                "case {:?}: expected the whole-document reference unchanged, got {body}",
                row.case
            );
            assert_eq!(
                secrets[1]["valueFrom"],
                json!(&reference),
                "case {:?}: expected {reference:?} back byte for byte, got {body}",
                row.case
            );
        }
    }
}

/// RULE: a reference naming a json key exposes exactly that key's value, a reference naming none
/// exposes the whole stored string, and a key the document does not state exposes nothing — so
/// that task starts no container and stops as a task that failed to start.
#[tokio::test]
async fn a_json_key_selector_injects_only_that_keys_value() {
    let case = "selector injection";
    let account = account(case).await;
    // Every revision is registered and every task placed FIRST, so the rows settle beside each
    // other rather than one after another.
    let mut placed: Vec<(Row, String)> = Vec::new();
    for row in ROWS {
        let reference = format!("{}{}", account.secret_arn, row.selectors);
        register_definition(&account, row.family, &reference, row.shell, row.case).await;
        placed.push((*row, run_task(&account, row.family, row.case).await));
    }
    for (row, task_arn) in &placed {
        let task = poll_to_stopped(&account.router, task_arn, row.case).await;
        let absent = selected_key(row).is_some() && row.exposes.is_none();
        if absent {
            assert_eq!(
                task["startedAt"],
                Value::Null,
                "case {:?}: a task whose secret value could not be produced never runs, got \
                 {task}",
                row.case
            );
            assert_eq!(
                task["stopCode"],
                json!(TASK_FAILED_TO_START),
                "case {:?}: expected stopCode {TASK_FAILED_TO_START}, got {task}",
                row.case
            );
            let reason = string(&task, "stoppedReason", row.case);
            assert!(
                reason.starts_with(RESOURCE_INITIALIZATION_ERROR),
                "case {:?}: expected a reason beginning {RESOURCE_INITIALIZATION_ERROR:?}, got \
                 {reason:?}",
                row.case
            );
            let key = selected_key(row).unwrap_or_default();
            assert!(
                reason.contains(key) && reason.contains(&account.secret_arn),
                "case {:?}: expected the reason to name {key:?} and the secret, got {reason:?}",
                row.case
            );
            assert_eq!(
                task["containers"][0]["exitCode"],
                Value::Null,
                "case {:?}: a container that never ran reports no exitCode, got {task}",
                row.case
            );
            let streams = streams_of(&account.router, task_arn, row.case).await;
            assert!(
                streams.is_empty(),
                "case {:?}: expected no stream for a container that never started, got \
                 {streams:?}",
                row.case
            );
            continue;
        }
        assert!(
            !task["startedAt"].is_null(),
            "case {:?}: expected the task to have started before it stopped, got {task}",
            row.case
        );
        assert_eq!(
            task["stopCode"],
            json!(ESSENTIAL_CONTAINER_EXITED),
            "case {:?}: expected the stop of a task that ran, got {task}",
            row.case
        );
        assert_eq!(
            task["containers"][0]["exitCode"],
            json!(0),
            "case {:?}: expected exitCode 0, got {task}",
            row.case
        );
        let whole = document();
        let selected = row.exposes.unwrap_or(whole.as_str());
        let lines = poll_for_output(&account.router, task_arn, 3, row.case).await;
        assert_eq!(
            lines,
            vec![
                format!("selected={selected}"),
                format!("whole={whole}"),
                format!(
                    "lengths selected={} whole={}",
                    selected.chars().count(),
                    whole.chars().count()
                ),
            ],
            "case {:?}: expected the container to write the selected value and the whole \
             document, got {lines:?}",
            row.case
        );
        // And the same lines reach a caller that reads the GROUP rather than the stream, which
        // is how a client that holds only the group and the task finds them.
        let found = filtered(&account.router, task_arn, row.case).await;
        assert_eq!(
            found, lines,
            "case {:?}: expected the group read to find what the stream holds, got {found:?}",
            row.case
        );
    }
}

/// How many times the row below looks at a task whose retrieval is outstanding before it
/// answers it: enough looks, at the interval every other poll of this suite uses, that the
/// clock has passed the instant the task's start was owed at several times over.
const LOOKS_WHILE_OUTSTANDING: usize = 30;

/// Hold the retrieval of this task's execution resources OUTSTANDING, as it is between the
/// call that starts it and the answer that service gives.
///
/// The retrieval is a call to another emulated service, which in this process answers in
/// microseconds — far inside the span the task's start is owed at — so the state the rule is
/// about is written here rather than waited for. The answer that already arrived is awaited
/// FIRST and then put back: a launch flipped while that answer is still in flight would simply
/// be overwritten by it. Nothing else is touched: the launch is the one the door above placed.
async fn hold_the_retrieval_outstanding(account: &Account, task_arn: &str, case: &str) {
    use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state as ecs_state;

    let deadline = Instant::now() + DEADLINE;
    loop {
        {
            let state = ecs_state::service_state(&*account.engine).unwrap_or_else(|| {
                panic!("case {case:?}: the engine carries the Amazon ECS store")
            });
            let mut store = state.lock();
            let task = store.tasks.get_mut(task_arn).unwrap_or_else(|| {
                panic!("case {case:?}: the store holds the task that was placed")
            });
            if task.secrets_retrieval_settled {
                task.secrets_retrieval_settled = false;
                task.launch_failure = None;
                return;
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the retrieval this launch started to answer"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// ANSWER that retrieval the way the pass that makes it does, with the refusal `failure`.
fn answer_the_retrieval(account: &Account, task_arn: &str, failure: &str, case: &str) {
    use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state as ecs_state;

    let state = ecs_state::service_state(&*account.engine)
        .unwrap_or_else(|| panic!("case {case:?}: the engine carries the Amazon ECS store"));
    state
        .lock()
        .answer_outstanding_secret_retrieval(task_arn, Some(failure.to_string()));
}

/// RULE: the values a task's containers take are retrieved BEFORE any container of it is
/// created, so the task's own start WAITS for that retrieval to answer — and a refusal that
/// answers after the instant the start was owed at still stops the task, as the stop of a task
/// that never ran.
///
/// What this pins beside the table above, which proves the same stop for a retrieval that
/// answers at once: the answer arrives off the call that started it, so a launch whose start
/// was owed while it was outstanding must not have been started by the clock in the meantime —
/// a task that HAD started would keep running with no verdict at all for whatever is waiting on
/// it, because the refusal is a stop only a task that has not started takes.
#[tokio::test]
async fn a_tasks_start_waits_for_the_retrieval_of_its_execution_resources() {
    let case = "a retrieval that answers after the start was owed";
    let account = account(case).await;
    let family = "jsonkey-outstanding";
    let reference = format!("{}:PASSWORD::", account.secret_arn);
    register_definition(&account, family, &reference, SHELL, case).await;
    let task_arn = run_task(&account, family, case).await;
    hold_the_retrieval_outstanding(&account, &task_arn, case).await;
    // While it is outstanding the clock withholds the start, however often it is driven past
    // the instant that start was owed at.
    for _ in 0..LOOKS_WHILE_OUTSTANDING {
        let task = describe(&account.router, &task_arn, case).await;
        assert_eq!(
            task["startedAt"],
            Value::Null,
            "case {case:?}: a task whose execution resources are outstanding has not started, \
             got {task}"
        );
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
    // The answer, a refusal of the one value the launch could not produce: the task stops as a
    // task that never ran, with the reason that answer carried.
    let failure = format!(
        "{RESOURCE_INITIALIZATION_ERROR}json key PASSWORD not found in secret: {}",
        account.secret_arn
    );
    answer_the_retrieval(&account, &task_arn, &failure, case);
    let task = poll_to_stopped(&account.router, &task_arn, case).await;
    assert_eq!(
        task["startedAt"],
        Value::Null,
        "case {case:?}: a task whose values could not be produced never runs, got {task}"
    );
    assert_eq!(
        task["stopCode"],
        json!(TASK_FAILED_TO_START),
        "case {case:?}: expected stopCode {TASK_FAILED_TO_START}, got {task}"
    );
    assert_eq!(
        task["stoppedReason"],
        json!(&failure),
        "case {case:?}: expected the reason the answer carried, got {task}"
    );
    assert_eq!(
        task["containers"][0]["exitCode"],
        Value::Null,
        "case {case:?}: a container that never ran reports no exitCode, got {task}"
    );
    let streams = streams_of(&account.router, &task_arn, case).await;
    assert!(
        streams.is_empty(),
        "case {case:?}: expected no stream for a container that never started, got {streams:?}"
    );
}
