// SPDX-License-Identifier: CC0-1.0

//! What a container's own PROCESS reads about the MACHINE it runs on, driven end to end over
//! HTTP.
//!
//! RULE under test, over a table of architectures and invocations rather than one:
//!
//! > `RuntimePlatform$cpuArchitecture` is "the CPU architecture" a task definition's containers
//! > run on, with "the default ... `X86_64`", and a placement resolves it once for the task it
//! > places (`Task$attributes` carries it as that task's `ecs.cpu-architecture`). A container of
//! > such a task RUNS on that architecture, so its own process reads it the way every process
//! > reads the machine it is on — `uname -m`, and the `arch` that is "equivalent to `uname -m`"
//! > — and what it reads there is the KERNEL's name for the instruction set rather than the
//! > API's: `ARM64` is `aarch64` to a kernel and `X86_64` is `x86_64`. A field the emulator
//! > holds no value for (the kernel of the capacity the task runs on) is reported as a command
//! > the container could not run rather than as a value nothing stands behind.
//!
//! Sources: `smithy_query(query="shape",shape="RuntimePlatform,CPUArchitecture")` for the member,
//! its default and the two values the enum spans, and
//! `smithy_query(query="operation",operation="RegisterTaskDefinition,RunTask,DescribeTasks")` for
//! the registration, the placement and the projection read back.
//!
//! The rows differ along what the rule generalises over: the ARCHITECTURE the revision declares
//! (each member of the enum, and a revision that declares none, which takes the documented
//! default), the INVOCATION the program makes of it (the machine field, the two spellings of it,
//! the kernel name, several fields in one word, the program that writes the machine alone), and
//! whether the program USES the value it read rather than only writing it. The closing row is the
//! boundary: a field no value here stands behind is performed by nothing at all.
//!
//! Amazon ECS, IAM and CloudWatch Logs are mounted on ONE shared engine, the way the production
//! router mounts them: the execution role is created through IAM's own API, the group through
//! CloudWatch Logs' own `CreateLogGroup`, and what each container's process read is read back
//! through that service's own `GetLogEvents` — so nothing here reads the session's own buffer.
//! Every clock-owed move is POLLED for until it holds; no assertion is about how long anything
//! took.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, iam, list, logs, ok, poll_until, present_count,
    seed_awsvpc_subnets, string, ACCOUNT, SIGNED_REGION,
};

/// The cluster every task below is placed in.
const CLUSTER: &str = "machinereport";

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The image the containers start from: a release of the one public gallery this emulator serves.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The execution role every revision names, created through IAM's own API.
const EXECUTION_ROLE: &str = "ecsMachineReportExecutionRole";

/// The managed policy AWS publishes for a task execution role.
const TASK_EXECUTION_POLICY: &str =
    "arn:aws:iam::aws:policy/service-role/AmazonECSTaskExecutionRolePolicy";

/// The service principal Amazon ECS assumes a task's roles as, and the action its trust policy
/// admits.
const ECS_TASKS_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";
const ASSUME_ROLE: &str = "sts:AssumeRole";

/// The log group every container delivers to.
const LOG_GROUP: &str = "/emulator/ecs/machine-report";

/// The `awslogs-stream-prefix` the revisions configure.
const STREAM_PREFIX: &str = "ecs";

/// `Task$lastStatus` members this suite names.
const STOPPED: &str = "STOPPED";

/// The kernel name a Linux container reports, spelled out here rather than imported so a wrong
/// constant in the implementation cannot make this suite pass.
const KERNEL: &str = "Linux";

/// The machine name the kernel gives each member of `CPUArchitecture`, written out for the same
/// reason.
const AARCH64: &str = "aarch64";
const X86_64: &str = "x86_64";

/// One row: the architecture its revision declares, the program its container runs, and the line
/// that program's own reading of the machine delivers — `None` for an invocation the container
/// performs nothing of, which produces no line and no exit status at all.
struct Row {
    case: &'static str,
    /// `RuntimePlatform$cpuArchitecture`, and `None` for a revision that declares no platform.
    architecture: Option<&'static str>,
    /// The shell program the container's `command` carries.
    program: &'static str,
    /// The one line the container's process writes, or `None` for the boundary row.
    written: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        // The reported class: an ARM64 task's own process reads the kernel's name for it.
        case: "the 64-bit Arm architecture, read with the machine field",
        architecture: Some("ARM64"),
        program: "uname -m",
        written: Some(AARCH64),
    },
    Row {
        case: "the x86 64-bit architecture, read the same way",
        architecture: Some("X86_64"),
        program: "uname -m",
        written: Some(X86_64),
    },
    Row {
        // "The default is X86_64", so a revision that declares no platform runs on it.
        case: "a revision that declares no runtime platform at all",
        architecture: None,
        program: "uname -m",
        written: Some(X86_64),
    },
    Row {
        case: "the program that writes the machine alone, on Arm",
        architecture: Some("ARM64"),
        program: "arch",
        written: Some(AARCH64),
    },
    Row {
        case: "the kernel name, which an invocation selecting no field writes",
        architecture: Some("ARM64"),
        program: "uname",
        written: Some(KERNEL),
    },
    Row {
        case: "the kernel name asked for by its own option",
        architecture: Some("X86_64"),
        program: "uname -s",
        written: Some(KERNEL),
    },
    Row {
        // Several fields in one word, written in the utility's own order.
        case: "the kernel name and the machine in one word",
        architecture: Some("ARM64"),
        program: "uname -sm",
        written: Some("Linux aarch64"),
    },
    Row {
        // The value is USED rather than only written, which is what a program resolving a
        // toolchain for its own architecture does with it.
        case: "the machine used inside the program that read it",
        architecture: Some("ARM64"),
        program: "echo \"built-for-$(uname -m)\"",
        written: Some("built-for-aarch64"),
    },
    Row {
        // The boundary: a container shares the kernel of the capacity its task runs on, and this
        // emulator holds no kernel, so nothing of this invocation is performed.
        case: "a field no value here stands behind",
        architecture: Some("ARM64"),
        program: "uname -r",
        written: None,
    },
];

/// Amazon ECS, IAM and CloudWatch Logs over ONE shared engine, holding the Amazon VPC subnet an
/// `awsvpc` placement of this suite names.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    seed_awsvpc_subnets(&engine);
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
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// Create the task execution role every revision names, through IAM's own API, and answer its ARN.
async fn create_execution_role(router: &MultiServiceRouter, case: &str) -> String {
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
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
        case,
    )
    .await;
    iam(
        router,
        "AttachRolePolicy",
        &[
            ("RoleName", EXECUTION_ROLE.to_string()),
            ("PolicyArn", TASK_EXECUTION_POLICY.to_string()),
        ],
        case,
    )
    .await;
    format!("arn:aws:iam::{ACCOUNT}:role/{EXECUTION_ROLE}")
}

/// The stream one task's container delivers to: `<prefix>/<container name>/<task id>`.
fn stream_of(task_arn: &str) -> String {
    let task_id = task_arn.rsplit('/').next().unwrap_or_default();
    format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}")
}

/// The messages one stream holds, oldest first, and none for a stream nothing has delivered to.
async fn delivered_lines(router: &MultiServiceRouter, stream: &str) -> Vec<String> {
    let (_, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": stream,
            "startFromHead": true,
        }),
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

/// Register one row's FARGATE/`awsvpc` revision and place one task of it, answering its ARN.
async fn place(router: &MultiServiceRouter, index: usize, row: &Row, execution_role: &str) -> String {
    let case = row.case;
    let family = format!("machinereport-{index}");
    let container = json!({
        "name": CONTAINER,
        "image": IMAGE,
        "essential": true,
        "command": ["sh", "-c", row.program],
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
        "family": &family,
        "networkMode": "awsvpc",
        "requiresCompatibilities": ["FARGATE"],
        "cpu": "256",
        "memory": "512",
        "executionRoleArn": execution_role,
        "containerDefinitions": [container],
    });
    if let Some(architecture) = row.architecture {
        definition["runtimePlatform"] = json!({
            "cpuArchitecture": architecture,
            "operatingSystemFamily": "LINUX",
        });
    }
    let registered = ok(router, "RegisterTaskDefinition", definition, case).await;
    // The platform the revision declares is what it reports back, which is the fact the program
    // inside the container then has to agree with.
    let declared = registered["taskDefinition"]["runtimePlatform"]["cpuArchitecture"]
        .as_str()
        .map(str::to_string);
    assert_eq!(
        declared.as_deref(),
        row.architecture,
        "case {case:?}: expected the registration to report the architecture it declared, got \
         {registered}"
    );
    let placed = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": &family,
            "launchType": "FARGATE",
            "count": 1,
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    let tasks = list(&placed, "tasks", case);
    assert_eq!(
        tasks.len(),
        1,
        "case {case:?}: expected RunTask to place one task, got {placed}"
    );
    string(&tasks[0], "taskArn", case)
}

/// One task, as `DescribeTasks` reports it.
async fn describe(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
        case,
    )
    .await;
    list(&body, "tasks", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the task {task_arn} back, got {body}"))
}

/// The one container of a described task.
fn only_container(task: &Value, case: &str) -> Value {
    let containers = list(task, "containers", case);
    assert_eq!(
        containers.len(),
        1,
        "case {case:?}: expected the one container the revision declares, got {task}"
    );
    containers[0].clone()
}

/// RULE: a container's own process reads the kernel's name for the architecture its task was
/// placed on, through either program that reports one, and a field this emulator holds no value
/// for is performed by nothing.
#[tokio::test]
async fn a_containers_process_reads_the_machine_its_task_was_placed_on() {
    let router = emulator();
    create_cluster(&router, CLUSTER, "the cluster every row's task is placed into").await;
    let execution_role = create_execution_role(&router, "the task execution role").await;
    let (status, created) = logs(
        &router,
        "CreateLogGroup",
        json!({ "logGroupName": LOG_GROUP }),
    )
    .await;
    assert_eq!(
        status, 200,
        "setup: CreateLogGroup must answer 200, got {status} with {created}"
    );

    // Every row's task is placed up front, so the runs happen beside each other.
    let mut placed: Vec<String> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        placed.push(place(&router, index, row, &execution_role).await);
    }

    for (row, task_arn) in ROWS.iter().zip(&placed) {
        let case = row.case;
        let stream = stream_of(task_arn);
        let Some(written) = row.written else {
            // The boundary row: nothing performed the invocation, so the container reports the
            // detail of a run that produced nothing, no exit status, and no line at all. Polled
            // for that detail, which is what says the run is over.
            let task = poll_until(
                case,
                "the container to report a run that produced nothing",
                || describe(&router, task_arn, case),
                |task| {
                    task["containers"][0]["reason"]
                        .as_str()
                        .is_some_and(|reason| !reason.is_empty())
                },
            )
            .await;
            let container = only_container(&task, case);
            assert!(
                container["exitCode"].is_null(),
                "case {case:?}: expected no exit status for a run that produced none, got \
                 {container}"
            );
            let lines = delivered_lines(&router, &stream).await;
            assert!(
                lines.is_empty(),
                "case {case:?}: expected nothing delivered for an invocation nothing performed, \
                 got {lines:?}"
            );
            continue;
        };
        let task = poll_until(
            case,
            "the task to stop on the status its program ended with",
            || describe(&router, task_arn, case),
            |task| task["lastStatus"] == json!(STOPPED),
        )
        .await;
        let container = only_container(&task, case);
        assert_eq!(
            present_count(&container, "exitCode", case),
            Some(0),
            "case {case:?}: expected the container to exit 0, got {container}"
        );
        let read = poll_until(
            case,
            &format!("the line the container's process wrote into {stream}"),
            || async { json!(delivered_lines(&router, &stream).await) },
            |read| read.as_array().is_some_and(|lines| !lines.is_empty()),
        )
        .await;
        let lines: Vec<String> = read
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|line| line.as_str().map(str::to_string))
            .collect();
        assert_eq!(
            lines,
            vec![written.to_string()],
            "case {case:?}: expected the container's process to read {written:?}, got {lines:?}"
        );
    }
}
