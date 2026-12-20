// SPDX-License-Identifier: CC0-1.0

//! The HOST NAME a container's own program reads, over HTTP end to end: `RunTask`, the program
//! the container runs, and the lines its `awslogs` driver delivers to CloudWatch Logs.
//!
//! RULE: a container runs on a host that HAS a name — the one the container runtime gave it,
//! which it states in the container's environment (`HOSTNAME`) — and every program inside that
//! container reads the SAME name, whichever way it asks: the `hostname` utility of its shell
//! ("hostname — show or set the system's host name") and the two calls a program asks its
//! operating system for that name through, `socket.gethostname()` ("a string containing the
//! hostname of the machine where the Python interpreter is currently executing") and
//! `socket.getfqdn()` ("a fully qualified domain name for name. If name is omitted or empty, it
//! is interpreted as the local host"). Reading the name is not reaching a network, so it does
//! not fail for a container that has none to reach; a container nothing named a host for reads
//! the only host its program runs on, this process's own loopback host.
//!
//! Why this suite is here: the container's shell and the Python a container's command runs are
//! two different programs of this emulator over one container, and a program that labels the
//! work it did with the host that did it — which every sharded workload does — reads that name
//! through whichever of them its image ships. The two must agree.
//!
//! The rows differ along what the rule generalises over: WHERE the name comes from (the
//! `hostname` a container definition declares, and nothing at all) and therefore whether the
//! container has a name of its own.
//!
//! CloudWatch Logs is mounted BESIDE Amazon ECS on the SAME engine, so every line travels the
//! real in-process callback into the real log service and is read back through that service's own
//! `GetLogEvents`.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    cluster_with_capacity, emulator_with_cloudwatch_and_logs, list, logs, ok, poll_until, string,
    SIGNED_REGION,
};

/// The cluster every task below runs in.
const CLUSTER: &str = "hostnames";

/// The one container of every revision below.
const CONTAINER: &str = "app";

/// The log group the containers deliver to, and the `awslogs-stream-prefix` they configure — so
/// each stream is `<prefix>/<container>/<task id>`, that driver's own naming.
const LOG_GROUP: &str = "/emulator/ecs/host-name";
const STREAM_PREFIX: &str = "host";

/// The image the containers start from: one this emulator knows no image of, so what each row
/// observes is the container's own program and nothing an image shipped into it.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The labels the program writes its four readings under, and the last line of the program,
/// which is what each row waits for in the stream.
const ENVIRONMENT_LINE: &str = "env=";
const SHELL_LINE: &str = "shell=";
const CALL_LINE: &str = "python=";
const QUALIFIED_LINE: &str = "fqdn=";
const DONE_LINE: &str = "done";

/// The name this runtime answers for a program whose environment states no host name: this
/// process's own loopback host, the only host such a program runs on.
const LOOPBACK_NAME: &str = "localhost";

/// The hostname one row's container declares, and the row that declares none.
const DECLARED_HOSTNAME: &str = "shard-worker-3";

/// The program every container runs: it writes the name its environment states, the name the
/// shell's own utility answers, and the two names the Python a container's command runs reads
/// from its operating system — each between brackets, so a reading that is EMPTY is still a
/// line this suite can tell from a missing one.
fn program() -> String {
    [
        format!("echo \"{ENVIRONMENT_LINE}[$HOSTNAME]\""),
        format!("echo \"{SHELL_LINE}[$(hostname)]\""),
        format!(
            "python3 -c \"import socket; print('{CALL_LINE}[%s]' % socket.gethostname()); \
             print('{QUALIFIED_LINE}[%s]' % socket.getfqdn())\""
        ),
        format!("echo {DONE_LINE}"),
    ]
    .join("; ")
}

/// Register one revision of `family` whose single essential container runs that program, with
/// the `hostname` the row declares.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    hostname: Option<&str>,
    case: &str,
) -> String {
    let mut container = json!({
        "name": CONTAINER,
        "image": IMAGE,
        "memory": 128,
        "essential": true,
        "entryPoint": ["sh", "-c"],
        "command": [program()],
        "logConfiguration": {
            "logDriver": "awslogs",
            "options": {
                "awslogs-group": LOG_GROUP,
                "awslogs-region": SIGNED_REGION,
                "awslogs-stream-prefix": STREAM_PREFIX,
            },
        },
    });
    if let Some(hostname) = hostname {
        container["hostname"] = json!(hostname);
    }
    let body = ok(
        router,
        "RegisterTaskDefinition",
        json!({ "family": family, "containerDefinitions": [container] }),
        case,
    )
    .await;
    string(&body["taskDefinition"], "taskDefinitionArn", case)
}

/// Launch one standalone task of `task_definition` and answer its ARN.
async fn run_task(router: &MultiServiceRouter, task_definition: &str, case: &str) -> String {
    let body = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": task_definition,
            "launchType": "EC2",
        }),
        case,
    )
    .await;
    let tasks = list(&body, "tasks", case);
    assert_eq!(
        tasks.len(),
        1,
        "case {case:?}: expected RunTask to place one task, got {body}"
    );
    string(&tasks[0], "taskArn", case)
}

/// The messages CloudWatch Logs holds in one container's own stream, oldest first.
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

/// What one container's program wrote, waited for until its last line is there: a line is
/// delivered as the program writes it, so this waits for the CONDITION rather than for a span.
async fn readings(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Vec<String> {
    let settled = poll_until(
        case,
        "the container's program to deliver every line it wrote",
        || async { json!({ "lines": delivered(router, task_arn).await }) },
        |body| {
            body["lines"]
                .as_array()
                .is_some_and(|lines| lines.iter().any(|line| line == DONE_LINE))
        },
    )
    .await;
    list(&settled, "lines", case)
        .iter()
        .filter_map(|line| line.as_str().map(str::to_string))
        .collect()
}

/// The reading written under `label`, with the brackets around it taken off.
fn reading(lines: &[String], label: &str, case: &str) -> String {
    let written = lines
        .iter()
        .find_map(|line| line.strip_prefix(label))
        .unwrap_or_else(|| panic!("case {case:?}: expected a {label:?} line among {lines:?}"));
    written
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected {label:?} to be written between brackets, got {written:?}")
        })
        .to_string()
}

/// One row: the hostname its container declares, and the name its programs therefore read.
struct Row {
    case: &'static str,
    family: &'static str,
    /// What `ContainerDefinition$hostname` names, and `None` for a container that names none.
    declares: Option<&'static str>,
    /// The name every program inside the container reads.
    expected: &'static str,
    /// Whether the shell's own utility has a name to write.
    shell_writes_it: bool,
}

/// The table. The rows differ along what the rule generalises over — see the module header.
const ROWS: &[Row] = &[
    Row {
        case: "a container whose definition declares its hostname",
        family: "hostnamedeclared",
        declares: Some(DECLARED_HOSTNAME),
        expected: DECLARED_HOSTNAME,
        shell_writes_it: true,
    },
    Row {
        case: "a container nothing named a host for",
        family: "hostnamenone",
        declares: None,
        expected: LOOPBACK_NAME,
        shell_writes_it: false,
    },
];

/// RULE: every program inside a container reads the same name for the host it runs on — the one
/// the runtime gave that container — and the call that reads it answers a name rather than
/// failing, whether or not anything named a host for the container at all.
#[tokio::test]
async fn every_program_in_a_container_reads_the_same_host_name() {
    let case = "the host name a container's programs read";
    let router = emulator_with_cloudwatch_and_logs();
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

    // Every row's task is launched FIRST and read afterwards, so the suite waits for the longest
    // of the runs rather than for their sum.
    let mut launched: Vec<(&Row, String)> = Vec::new();
    for row in ROWS {
        let definition = register(&router, row.family, row.declares, row.case).await;
        launched.push((row, run_task(&router, &definition, row.case).await));
    }

    for (row, task_arn) in &launched {
        let case = row.case;
        let lines = readings(&router, task_arn, case).await;
        let shell = reading(&lines, SHELL_LINE, case);
        let call = reading(&lines, CALL_LINE, case);
        let qualified = reading(&lines, QUALIFIED_LINE, case);
        let environment = reading(&lines, ENVIRONMENT_LINE, case);

        assert_eq!(
            call, row.expected,
            "case {case:?}: expected the call that reads the machine's name to answer \
             {:?}, got {call:?} out of {lines:?}",
            row.expected
        );
        // "If name is omitted or empty, it is interpreted as the local host", which is the same
        // host and so the same name: these hosts carry no domain to qualify it with.
        assert_eq!(
            qualified, row.expected,
            "case {case:?}: expected the qualified name of the local host to be {:?}, got \
             {qualified:?} out of {lines:?}",
            row.expected
        );
        if row.shell_writes_it {
            assert_eq!(
                shell, row.expected,
                "case {case:?}: the shell's own utility and the call must answer ONE name, got \
                 {shell:?} against {call:?}"
            );
            assert_eq!(
                environment, row.expected,
                "case {case:?}: expected the container's environment to state {:?}, got \
                 {environment:?}",
                row.expected
            );
        } else {
            // Nothing named a host for this container, so the runtime stated none and the
            // utility has none to write — and nothing is invented for either.
            assert_eq!(
                environment, "",
                "case {case:?}: expected no host name in the container's environment, got \
                 {environment:?}"
            );
            assert_eq!(
                shell, "",
                "case {case:?}: expected the utility to write no name, got {shell:?}"
            );
        }
    }
}
