// SPDX-License-Identifier: CC0-1.0

//! The GENERATOR utilities a container's program writes with — the numbers it counts work over
//! and the pattern it repeats — driven end to end over HTTP.
//!
//! RULE under test, over a table of invocations rather than one:
//!
//! > A container's program writes what the generator utilities of its userland produce: "seq —
//! > print numbers from FIRST to LAST" writes the whole sequence it names, and "yes — output a
//! > string repeatedly until killed" writes its operands on a line over and over until the
//! > reader at the other end of its stream can take no more — which is how a shell program
//! > counts the work it repeats and generates a block of a stated size with no file to read one
//! > from. A sequence past the ceiling this emulator holds one invocation to is performed by
//! > nothing at all rather than written short.
//!
//! The rows differ along what the rule generalises over: the utility (the numbers, the repeated
//! pattern), the SIZE of what it generates (the handful a retry loop counts, the tens of
//! thousands a line of output is assembled over, the lines a reader takes), and whether the
//! invocation names an operand of its own or takes the utility's documented default. The closing
//! row is the boundary: a sequence past this emulator's own ceiling.
//!
//! What the container wrote is read back through CloudWatch Logs' own `GetLogEvents`, so nothing
//! here reads the session's own buffer. Every clock-owed move is POLLED for until it holds.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, list, logs, ok, poll_until, seed_awsvpc_subnets, string, SIGNED_REGION,
};

/// The cluster every task below is placed in.
const CLUSTER: &str = "generators";

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The image the containers start from.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The log group every container delivers to.
const LOG_GROUP: &str = "/emulator/ecs/generators";

/// The `awslogs-stream-prefix` the revisions configure.
const STREAM_PREFIX: &str = "gen";

/// `Task$lastStatus` member this suite polls for.
const STOPPED: &str = "STOPPED";

/// One row: the program its container runs, and the one line that program writes — `None` for an
/// invocation performed by nothing, which writes no line and produces no exit status.
struct Row {
    case: &'static str,
    /// The shell program the container's `command` carries.
    program: String,
    /// The line the program writes, or `None` for the boundary row.
    written: Option<String>,
}

/// The rows of the table.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the handful of attempts a retry loop counts",
            program: "seq 1 5 | tail -n 1".to_string(),
            written: Some("5".to_string()),
        },
        Row {
            // The size a program assembling one line of output counts over.
            case: "the tens of thousands a line of output is assembled over",
            program: "seq 1 40000 | tail -n 1".to_string(),
            written: Some("40000".to_string()),
        },
        Row {
            case: "the pattern a generator repeats, as many lines as its reader takes",
            program: "yes hello | head -n 3 | tail -n 1".to_string(),
            written: Some("hello".to_string()),
        },
        Row {
            // "repeatedly output a line with all specified STRING(s), or 'y'".
            case: "that generator's own default string, which it writes when given none",
            program: "yes | head -n 2 | tail -n 1".to_string(),
            written: Some("y".to_string()),
        },
        Row {
            // The boundary: past the ceiling this emulator holds one invocation to, nothing of
            // the invocation is performed.
            case: "a sequence past the ceiling this emulator holds one invocation to",
            program: "seq 1 1000000 | tail -n 1".to_string(),
            written: None,
        },
    ]
}

/// Amazon ECS and CloudWatch Logs over ONE shared engine.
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
        service_com_amazonaws_cloudwatchlogs_logs_20140328::EmulatedService::new(engine),
    );
    router
}

/// The stream one task's container delivers to: `<prefix>/<container name>/<task id>`.
fn stream_of(task_arn: &str) -> String {
    let task_id = task_arn.rsplit('/').next().unwrap_or_default();
    format!("{STREAM_PREFIX}/{CONTAINER}/{task_id}")
}

/// The messages one stream holds, oldest first.
async fn delivered(router: &MultiServiceRouter, stream: &str) -> Vec<String> {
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

/// Register one row's revision and place one task of it, answering the task's ARN.
async fn place(router: &MultiServiceRouter, index: usize, row: &Row) -> String {
    let case = row.case;
    let family = format!("generators-{index}");
    let container = json!({
        "name": CONTAINER,
        "image": IMAGE,
        "memory": 128,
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
    ok(
        router,
        "RegisterTaskDefinition",
        json!({ "family": &family, "containerDefinitions": [container] }),
        case,
    )
    .await;
    let placed = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": &family,
            "launchType": "EC2",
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

/// RULE: a container's program writes the whole of what its generator utilities produce, and an
/// invocation past this emulator's own ceiling is performed by nothing at all.
#[tokio::test]
async fn a_containers_program_writes_what_its_generators_produce() {
    let router = emulator();
    cluster_with_capacity(&router, CLUSTER, "the cluster every row's task is placed into").await;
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

    let rows = rows();
    let mut placed: Vec<String> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        placed.push(place(&router, index, row).await);
    }

    for (row, task_arn) in rows.iter().zip(&placed) {
        let case = row.case;
        let stream = stream_of(task_arn);
        let Some(written) = row.written.as_deref() else {
            // The boundary row: nothing performed the invocation, so the container reports the
            // detail of a run that produced nothing and delivered no line.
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
            assert!(
                task["containers"][0]["exitCode"].is_null(),
                "case {case:?}: expected no exit status for a run that produced none, got {task}"
            );
            let lines = delivered(&router, &stream).await;
            assert!(
                lines.is_empty(),
                "case {case:?}: expected nothing delivered for an invocation nothing performed, \
                 got {lines:?}"
            );
            continue;
        };
        poll_until(
            case,
            "the task to stop on the status its program ended with",
            || describe(&router, task_arn, case),
            |task| task["lastStatus"] == json!(STOPPED),
        )
        .await;
        let read = poll_until(
            case,
            &format!("the line the program wrote into {stream}"),
            || async { json!(delivered(&router, &stream).await) },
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
            "case {case:?}: expected the program to write {written:?}, got {lines:?}"
        );
    }
}
