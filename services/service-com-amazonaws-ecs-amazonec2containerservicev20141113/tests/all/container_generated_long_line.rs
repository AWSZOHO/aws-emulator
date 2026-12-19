// SPDX-License-Identifier: CC0-1.0

//! A long output line a container's program GENERATES, delivered through `awslogs` whole, driven
//! end to end over HTTP.
//!
//! RULE under test, over a table of generators rather than one:
//!
//! > A container's program writes the bytes the utilities of its userland produce: a read of the
//! > character device that "returns as many bytes containing the value zero as were requested"
//! > answers the count the reader asked for, the byte copier writes the block its operands name,
//! > and `tr` translates the characters its sets name — "the backslash escapes" among them, the
//! > `\ooo` "character with octal value ooo" included — so a program that turns such a block into
//! > a line writes that whole line. The `awslogs` driver then delivers it: one event per line,
//! > split into consecutive events of at most the message one event carries when the line is
//! > longer than that, whose concatenation is the line again.
//!
//! Sources: the utilities' own documentation for the device, the escapes and the translation; the
//! event ceiling is CloudWatch Logs' own ("Event size: 256 KB maximum", with `PutLogEvents`
//! accounting "the sum of all event messages in UTF-8, plus 26 bytes for each log event").
//!
//! The rows differ along what the rule generalises over: HOW the block of bytes is produced (a
//! counted read of the zero device, the byte copier, a device read cut to size by its reader, a
//! repeated pattern, a width a format pads to), the ESCAPE the translation names it with (the
//! null byte written as an octal escape, a named control character), and the LENGTH — under the
//! per-event ceiling, so the line arrives in one event, and well past it, so it arrives split and
//! has to reassemble.
//!
//! CloudWatch Logs is mounted BESIDE Amazon ECS on the SAME engine, so what the driver delivered
//! is read back with that service's own `GetLogEvents`: nothing here reads the producer's own
//! buffer. Every clock-owed move is POLLED for until it holds.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, list, logs, ok, poll_until, present_count, seed_awsvpc_subnets, string,
    SIGNED_REGION,
};

/// The cluster every task below is placed in.
const CLUSTER: &str = "generatedlines";

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The image the containers start from.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The log group every container delivers to.
const LOG_GROUP: &str = "/emulator/ecs/generated-lines";

/// The `awslogs-stream-prefix` the revisions configure.
const STREAM_PREFIX: &str = "gen";

/// `Task$lastStatus` member this suite polls for.
const STOPPED: &str = "STOPPED";

/// The longest MESSAGE one delivered event carries, spelled out here rather than imported so a
/// wrong ceiling in the implementation cannot make this suite pass: CloudWatch Logs states its
/// event quota at 256 KiB and `PutLogEvents` accounts 26 bytes per event beside the message.
const MAX_EVENT_MESSAGE_BYTES: usize = 262_144 - 26;

/// One row: the program that generates one line, and the line it writes.
struct Row {
    case: &'static str,
    /// The shell program the container's `command` carries.
    program: String,
    /// The line the delivered events have to reassemble.
    line: String,
}

/// The rows of the table: five ways of generating one long line, at two lengths around the
/// per-event ceiling.
fn rows() -> Vec<Row> {
    // Under the ceiling, so the line arrives in ONE event.
    let short = 40_000;
    // Well past it, so the line arrives SPLIT and has to reassemble.
    let long = MAX_EVENT_MESSAGE_BYTES + 37_882;
    vec![
        Row {
            // A counted read of the device whose read "returns as many bytes containing the
            // value zero as were requested", turned into letters by the octal escape of that
            // byte.
            case: "a counted read of the zero device, translated by its octal escape",
            program: format!("head -c {short} /dev/zero | tr '\\0' Z"),
            line: "Z".repeat(short),
        },
        Row {
            // The same bytes from the byte copier rather than from the reader.
            case: "the block the byte copier writes, translated the same way",
            program: format!("dd if=/dev/zero bs=1000 count={} 2>/dev/null | tr '\\0' Y", short / 1000),
            line: "Y".repeat(short),
        },
        Row {
            // The device read CUT to size by the reader after it, at a length past the ceiling,
            // so the delivered events have to reassemble.
            case: "a translated device read cut to a length past the per-event ceiling",
            program: format!("tr '\\0' W < /dev/zero | head -c {long}"),
            line: "W".repeat(long),
        },
        Row {
            // The pattern a generator writes over and over, with its line endings taken out and
            // the result cut to size.
            case: "a repeated pattern with its line endings removed, cut to size",
            program: format!("yes Q | tr -d '\\n' | head -c {short}"),
            line: "Q".repeat(short),
        },
        Row {
            // The contrast row: a width a format pads to, which needs no device and no copier.
            case: "a width a format pads to, translated to a letter",
            program: format!("printf '%{short}s' '' | tr ' ' P"),
            line: "P".repeat(short),
        },
    ]
}

/// Amazon ECS and CloudWatch Logs over ONE shared engine — the two services a container's output
/// travels through.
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

/// The messages CloudWatch Logs holds in `stream`, oldest first.
async fn delivered(router: &MultiServiceRouter, stream: &str) -> Vec<String> {
    let (status, body) = logs(
        router,
        "GetLogEvents",
        json!({
            "logGroupName": LOG_GROUP,
            "logStreamName": stream,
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

/// Register one row's revision and place one task of it, answering the task's ARN.
async fn place(router: &MultiServiceRouter, index: usize, row: &Row) -> String {
    let case = row.case;
    let family = format!("generatedline-{index}");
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

/// RULE: a container whose program generates a long line runs to its end, exits with its
/// program's own status, and the `awslogs` driver delivers that whole line — in one event under
/// the per-event ceiling and in consecutive events that reassemble it past that ceiling.
#[tokio::test]
async fn a_generated_long_line_reaches_the_log_driver_whole() {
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
    // Every row's task is placed up front, so the runs happen beside each other.
    let mut placed: Vec<String> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        placed.push(place(&router, index, row).await);
    }

    for (row, task_arn) in rows.iter().zip(&placed) {
        let case = row.case;
        let task = poll_until(
            case,
            "the task to stop on the status its program ended with",
            || describe(&router, task_arn, case),
            |task| task["lastStatus"] == json!(STOPPED),
        )
        .await;
        let containers = list(&task, "containers", case);
        assert_eq!(
            containers.first().and_then(|container| present_count(
                container, "exitCode", case
            )),
            Some(0),
            "case {case:?}: expected the container to exit 0, got {task}"
        );

        let stream = stream_of(task_arn);
        // As many events as that length takes, each carrying at most one event's message.
        let wanted = row.line.len().div_ceil(MAX_EVENT_MESSAGE_BYTES);
        let read = poll_until(
            case,
            &format!("the {wanted} event(s) the line is delivered as in {stream}"),
            || async { json!(delivered(&router, &stream).await) },
            |read| {
                read.as_array()
                    .is_some_and(|events| events.len() >= wanted)
            },
        )
        .await;
        let events: Vec<String> = read
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|event| event.as_str().map(str::to_string))
            .collect();
        let lengths: Vec<usize> = events.iter().map(String::len).collect();
        assert_eq!(
            events.len(),
            wanted,
            "case {case:?}: expected the {}-byte line in {wanted} event(s), got {} with lengths \
             {lengths:?}",
            row.line.len(),
            events.len()
        );
        for (index, event) in events.iter().enumerate() {
            assert!(
                event.len() <= MAX_EVENT_MESSAGE_BYTES,
                "case {case:?}: event {index} carries {} bytes, past the \
                 {MAX_EVENT_MESSAGE_BYTES} one event may carry; lengths {lengths:?}",
                event.len()
            );
        }
        let reassembled: String = events.concat();
        assert!(
            reassembled == row.line,
            "case {case:?}: the delivered events do not reassemble the {}-byte line: {} bytes \
             came back, in events of {lengths:?}",
            row.line.len(),
            reassembled.len()
        );
    }
}
