// SPDX-License-Identifier: CC0-1.0

//! The TERMINAL status a ONE-SHOT standalone task reaches, whatever the task holds while it
//! runs — driven end to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! # The rule under test
//!
//! > A standalone task an ESSENTIAL container of which has EXITED always reaches `lastStatus`
//! > `STOPPED`, with the stop record Amazon ECS words for that end (`stopCode`
//! > `EssentialContainerExited`, its `stoppedReason`, and the instants the stop passed through)
//! > and with the exit status that container's program produced — whatever ELSE the task holds:
//! > the process namespace its revision's `pidMode` shares across its containers, how many
//! > containers it declares, the status the program ended with, and a sibling container — of
//! > either essentiality — whose own program is still being performed when the essential one
//! > ends, which is stopped WITH the task rather than waited for.
//!
//! The docs the rule is read off:
//!
//! * `ContainerDefinition$essential`: "If the `essential` parameter of a container is marked as
//!   `true`, and that container fails or stops for any reason, all other containers that are
//!   part of the task are stopped. If the `essential` parameter of a container is marked as
//!   `false`, its failure doesn't affect the rest of the containers in a task."
//! * `TaskStopCode` (`smithy_query(query="shape",shape="TaskStopCode")` -> `TaskFailedToStart`,
//!   `EssentialContainerExited`, `UserInitiated`, `ServiceSchedulerInitiated`,
//!   `SpotInterruption`, `TerminationNotice`, `InfrastructureHealth`):
//!   `EssentialContainerExited` is "The task stopped because an essential container exited".
//! * `Container$exitCode`: "The exit code returned from the container."
//! * `Task$stoppedAt`: "The Unix timestamp for the time when the task was stopped. More
//!   specifically, it's for the time when the task transitioned from the `RUNNING` state to
//!   `STOPPED`"; `Task$executionStoppedAt`: "The Unix timestamp for the time when the task
//!   execution stopped."
//! * `TaskDefinition$pidMode`: "If `task` is specified, all containers within the specified task
//!   share the same process namespace", and the Fargate note that "if `task` is specified, all
//!   containers within the specified task share the same process namespace. If no value is
//!   specified, the default is a private namespace for each container."
//!
//! # What the rows span
//!
//! The rows differ along what the rule generalises over: the `pidMode` the revision states
//! (`task`, none), how many containers the task declares and under which `essential` (a
//! short-lived observer beside a sibling that stays up, essential and not, and an observer on
//! its own), and the status the observer's program ends with (success, and a status of its
//! own). The observer of every multi-container row runs
//! `ps` — the reading the shared namespace is FOR — while its sibling's program is still being
//! performed, so the stop each row waits for is one taken with a sibling container still
//! running.
//!
//! Every task runs on FARGATE with an `awsvpc` interface, so each stop also waits out the
//! release of the interface the task held. Every wait is a poll for the CONDITION the clock
//! owes ([`crate::ecs_wire::poll_until`]), never a sleep, and every value asserted is read back
//! through `DescribeTasks`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, list, ok, poll_until, present_count, service,
    string,
};

/// The cluster every task below runs in. It holds NO container instance: a Fargate task runs on
/// capacity nobody registers.
const CLUSTER: &str = "oneshotsettles";

/// The image every container below names. Nothing is fetched from it: what runs is the
/// `command` the revision states.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The container whose program ENDS, which is the one every row's stop is earned by.
const OBSERVER: &str = "observer";

/// The container that STAYS UP beside it, and is still performing its own program when the
/// observer's ends.
const SLEEPER: &str = "sleeper";

/// The program the sleeper runs: a loop with no end of its own, so nothing of this suite's
/// timing decides whether it is still running when its sibling ends.
const STAYS_UP: &str = "while :; do sleep 1; done";

/// The lowest Fargate Linux platform version that serves a `pidMode` of `task`, which every row
/// launches on so the one member the rows differ in is served for all of them.
const PLATFORM_VERSION: &str = "1.4.0";

/// `Task$stopCode` of a task whose essential container exited, and the reason Amazon ECS words
/// for that code.
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";
const ESSENTIAL_CONTAINER_EXITED_REASON: &str = "Essential container in task exited";

/// One row: the revision it registers and the stop its task must come to rest with.
struct Row {
    case: &'static str,
    family: &'static str,
    /// The `pidMode` the revision states, if any.
    pid_mode: Option<&'static str>,
    /// The program the observer container runs.
    program: &'static str,
    /// The status that program ends with, which is the observer's `exitCode`.
    status: i64,
    /// The sibling that stays up beside the observer: `Some(essential)` for a revision that
    /// declares one, with the `essential` it declares it under, and `None` for one that
    /// declares the observer alone.
    sleeper: Option<bool>,
}

const ROWS: [Row; 6] = [
    Row {
        case: "pidMode task, an observer that reads the shared namespace beside a sleeper",
        family: "oneshotpidmodetask",
        pid_mode: Some("task"),
        program: "ps -o pid,ppid,args",
        status: 0,
        sleeper: Some(false),
    },
    Row {
        case: "no pidMode, the same two containers in private namespaces",
        family: "oneshotprivatens",
        pid_mode: None,
        program: "ps -o pid,ppid,args",
        status: 0,
        sleeper: Some(false),
    },
    Row {
        case: "pidMode task, an observer that ends with a status of its own",
        family: "oneshotpidmodestatus",
        pid_mode: Some("task"),
        program: "ps -o pid,ppid,args; exit 7",
        status: 7,
        sleeper: Some(false),
    },
    Row {
        case: "pidMode task, an observer that ends while an ESSENTIAL sibling is still running",
        family: "oneshotpidmodeessential",
        pid_mode: Some("task"),
        program: "ps -o pid,ppid,args",
        status: 0,
        sleeper: Some(true),
    },
    Row {
        case: "pidMode task, a single-container task with no sibling at all",
        family: "oneshotpidmodealone",
        pid_mode: Some("task"),
        program: "echo alone",
        status: 0,
        sleeper: None,
    },
    Row {
        case: "no pidMode, a single-container task that ends with a status of its own",
        family: "oneshotalonestatus",
        pid_mode: None,
        program: "echo leaving; exit 3",
        status: 3,
        sleeper: None,
    },
];

/// One container definition running `program` under a shell.
fn container(name: &str, program: &str, essential: bool) -> Value {
    json!({
        "name": name,
        "image": IMAGE,
        "memory": 128,
        "essential": essential,
        "command": ["/bin/sh", "-c", program],
    })
}

/// Register the Fargate-compatible `awsvpc` revision one row states, and read its `pidMode`
/// back: the namespace the row is about is resolved from the registered revision.
async fn register(router: &MultiServiceRouter, row: &Row) {
    let mut containers = vec![container(OBSERVER, row.program, true)];
    if let Some(essential) = row.sleeper {
        containers.push(container(SLEEPER, STAYS_UP, essential));
    }
    let body = ok(
        router,
        "RegisterTaskDefinition",
        {
            let mut request = json!({
                "family": row.family,
                "networkMode": "awsvpc",
                "cpu": "256",
                "memory": "512",
                "requiresCompatibilities": ["FARGATE"],
                "containerDefinitions": containers,
            });
            if let Some(pid_mode) = row.pid_mode {
                request["pidMode"] = json!(pid_mode);
            }
            request
        },
        row.case,
    )
    .await;
    assert_eq!(
        body["taskDefinition"]["pidMode"].as_str(),
        row.pid_mode,
        "case {:?}: expected the revision to read back pidMode {:?}, got {body}",
        row.case,
        row.pid_mode
    );
}

/// `RunTask` one standalone Fargate task of a row's family, assert it was placed with no
/// failure, and answer its ARN.
async fn run_task(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    let body = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": row.family,
            "count": 1,
            "launchType": "FARGATE",
            "platformVersion": PLATFORM_VERSION,
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    assert_eq!(
        list(&body, "failures", case),
        Vec::<Value>::new(),
        "case {case:?}: expected RunTask to report no failure, got {body}"
    );
    let placed = list(&body, "tasks", case);
    assert_eq!(
        placed.len(),
        1,
        "case {case:?}: expected RunTask to place one task, got {body}"
    );
    string(&placed[0], "taskArn", case)
}

/// One task, as `DescribeTasks` reports it.
async fn describe_task(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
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

/// One container of a reported task, by name.
fn reported_container(task: &Value, name: &str, case: &str) -> Value {
    list(task, "containers", case)
        .into_iter()
        .find(|held| held["name"] == json!(name))
        .unwrap_or_else(|| panic!("case {case:?}: expected the container {name} back, got {task}"))
}

#[tokio::test]
async fn a_one_shot_task_reaches_stopped_whatever_its_containers_hold() {
    let router = service();
    create_cluster(&router, CLUSTER, "the one-shot tasks' cluster").await;

    // Every row's task is placed FIRST and read afterwards, so the rows wait out one another's
    // transitions rather than each one's in turn.
    let mut placed: Vec<(usize, String)> = Vec::new();
    for (index, row) in ROWS.iter().enumerate() {
        register(&router, row).await;
        placed.push((index, run_task(&router, row).await));
    }

    for (index, task_arn) in &placed {
        let row = &ROWS[*index];
        let case = row.case;

        let stopped = poll_until(
            case,
            "the one-shot task to reach its terminal STOPPED",
            || describe_task(&router, task_arn, case),
            |task| task["lastStatus"] == json!("STOPPED"),
        )
        .await;

        // The terminal status, and the record of HOW the task stopped.
        assert_eq!(
            (
                string(&stopped, "lastStatus", case).as_str(),
                string(&stopped, "desiredStatus", case).as_str(),
                string(&stopped, "stopCode", case).as_str(),
                string(&stopped, "stoppedReason", case).as_str(),
            ),
            (
                "STOPPED",
                "STOPPED",
                ESSENTIAL_CONTAINER_EXITED,
                ESSENTIAL_CONTAINER_EXITED_REASON,
            ),
            "case {case:?}: expected the stop an exited essential container earns, got {stopped}"
        );
        // The instants the stop passed through are all recorded, so a client reading a settled
        // task finds when it stopped rather than a member a later read would fill in.
        for member in ["stoppingAt", "stoppedAt", "executionStoppedAt"] {
            assert!(
                stopped[member].as_f64().is_some(),
                "case {case:?}: expected the stopped task to report {member}, got {stopped}"
            );
        }

        // The exit status the essential container's own program produced, which is what a
        // caller of a one-shot task reads to tell success from failure.
        let observer = reported_container(&stopped, OBSERVER, case);
        assert_eq!(
            present_count(&observer, "exitCode", case),
            Some(row.status),
            "case {case:?}: expected the exit status the observer's program produced, got \
             {stopped}"
        );
        assert_eq!(
            observer["lastStatus"],
            json!("STOPPED"),
            "case {case:?}: expected the exited container to report STOPPED, got {stopped}"
        );

        // And the sibling that was still running is stopped with the task: "that container
        // fails or stops for any reason, all other containers that are part of the task are
        // stopped".
        if row.sleeper.is_some() {
            let sleeper = reported_container(&stopped, SLEEPER, case);
            assert_eq!(
                sleeper["lastStatus"],
                json!("STOPPED"),
                "case {case:?}: expected the sibling to be stopped with the task, got {stopped}"
            );
        }
    }
}
