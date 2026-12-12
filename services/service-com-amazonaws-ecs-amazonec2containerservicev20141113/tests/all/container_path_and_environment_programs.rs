// SPDX-License-Identifier: CC0-1.0

//! What a container's program computes with the utilities that answer out of its own words and
//! its own environment, and the status those computations give the container.
//!
//! The rule under test, over the whole class rather than one program:
//!
//! > `ContainerDefinition$command` is "the command that's passed to the container" and the
//! > container's image carries a userland, so a task definition's command is routinely a one-liner
//! > over that userland. Every utility of it whose whole effect is inside the container's own
//! > session — the words it was handed, its streams, its status and the variables the session
//! > holds — is performed by the session this emulator runs the command in, and
//! > `Container$exitCode` is "the exit code returned from the container" for that program as for
//! > any other. A program naming such a utility therefore reports the status it ended with,
//! > rather than claiming nothing about the container.
//!
//! The rows differ along what the rule generalises over: WHICH utility the program names
//! (`basename`, `dirname`, `env`, and the text utilities beside them — `tr`, `sort`, `uniq`,
//! `tail`, `sed`, `printf`), WHICH form the invocation takes (an operand with a suffix, a path
//! with trailing separators, a path naming no directory, `env` with an assignment, with `-i`,
//! with `-u`, with a utility operand and with none), and WHAT the program does with what the
//! utility wrote (compares it, exits with it, pipes it on). The forms come from POSIX:
//! "basename string [suffix]", "dirname string" and
//! "env [-i] [name=value]... [utility [argument...]]".
//!
//! Nothing here reaches into the state struct: every value asserted is read back through
//! `DescribeTasks`, and every wait is a poll for the CONDITION rather than for a span.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, container_of, create_cluster, list, ok, poll_until, service,
    string,
};

/// The cluster every row's task runs in.
const CLUSTER: &str = "containerutilities";

/// The image every row's container declares.
const IMAGE: &str = "public.ecr.aws/docker/library/busybox:1.36";

/// The one container of every row's task.
const CONTAINER: &str = "probe";

/// A variable the revision PUBLISHES to its container, which the rows that read the environment
/// ask about: `ContainerDefinition$environment` is "the environment variables to pass to a
/// container".
const PUBLISHED_NAME: &str = "PROBE";
const PUBLISHED_VALUE: &str = "onwards";

/// One row: the family it registers, the program its container runs, and the status that program
/// must end with.
struct Row {
    case: &'static str,
    family: &'static str,
    /// The program the container runs under a shell.
    program: &'static str,
    /// The status the program ends with, which is what the container reports.
    exit_status: i64,
}

/// The rows, each its own task-definition family and its own standalone task. Every status is a
/// number of the row's own, so a row cannot pass on another row's answer, and every row that
/// compares text exits 1 when the comparison fails.
const ROWS: &[Row] = &[
    Row {
        case: "the name part of an absolute path",
        family: "utilbasename",
        program: "if [ \"$(basename /opt/app/run.sh)\" = run.sh ]; then exit 11; else exit 1; fi",
        exit_status: 11,
    },
    Row {
        case: "the name part with the suffix operand removed",
        family: "utilbasenamesuffix",
        program: "if [ \"$(basename /opt/app/run.sh .sh)\" = run ]; then exit 12; else exit 1; fi",
        exit_status: 12,
    },
    Row {
        case: "the name part of a path written with trailing separators",
        family: "utilbasenametrailing",
        program: "if [ \"$(basename /opt/app/)\" = app ]; then exit 13; else exit 1; fi",
        exit_status: 13,
    },
    Row {
        case: "the directory part of a path",
        family: "utildirname",
        program: "if [ \"$(dirname /opt/app/run.sh)\" = /opt/app ]; then exit 14; else exit 1; fi",
        exit_status: 14,
    },
    Row {
        case: "the directory part of a path naming no directory at all",
        family: "utildirnameplain",
        program: "if [ \"$(dirname run.sh)\" = . ]; then exit 15; else exit 1; fi",
        exit_status: 15,
    },
    Row {
        case: "the pair composing one path out of another, which is what a program names them for",
        family: "utilpathpair",
        program: "f=/data/in/report.csv; \
                  if [ \"$(dirname \"$f\")/$(basename \"$f\" .csv).json\" = /data/in/report.json ]; \
                  then exit 16; else exit 1; fi",
        exit_status: 16,
    },
    Row {
        case: "the environment the revision published, written by a utility that reads it",
        family: "utilenvpublished",
        program: "if env | grep -q '^PROBE=onwards$'; then exit 21; else exit 1; fi",
        exit_status: 21,
    },
    Row {
        case: "a value the invocation adds for the utility it invokes",
        family: "utilenvassignment",
        program: "if env ADDED=yes env | grep -q '^ADDED=yes$'; then exit 22; else exit 1; fi",
        exit_status: 22,
    },
    Row {
        case: "that value is the invocation's own, so the session is unchanged after it",
        family: "utilenvafterwards",
        program: "env ADDED=yes true; \
                  if env | grep -q '^ADDED='; then exit 1; else exit 23; fi",
        exit_status: 23,
    },
    Row {
        case: "the environment of an invocation that keeps nothing of the session's",
        family: "utilenvignore",
        program: "if [ \"$(env -i ONLY=one env)\" = ONLY=one ]; then exit 24; else exit 1; fi",
        exit_status: 24,
    },
    Row {
        case: "a name the invocation removes from the environment it hands on",
        family: "utilenvunset",
        program: "if env -u PROBE env | grep -q '^PROBE='; then exit 1; else exit 25; fi",
        exit_status: 25,
    },
    Row {
        case: "the status of such an invocation is the status of the utility it invoked",
        family: "utilenvstatus",
        program: "if env ADDED=yes false; then exit 1; else exit 26; fi",
        exit_status: 26,
    },
    Row {
        case: "the utility it invokes is given its own arguments",
        family: "utilenvarguments",
        program: "if [ \"$(env ADDED=yes basename /opt/app/run.sh)\" = run.sh ]; \
                  then exit 27; else exit 1; fi",
        exit_status: 27,
    },
    Row {
        case: "a translation of the characters of one line",
        family: "utiltranslate",
        program: "if [ \"$(echo abc | tr a-z A-Z)\" = ABC ]; then exit 31; else exit 1; fi",
        exit_status: 31,
    },
    Row {
        case: "the largest of a series, ordered by its numeric value",
        family: "utilsorttail",
        program: "exit $(printf '3\\n41\\n7\\n' | sort -n | tail -n 1)",
        exit_status: 41,
    },
    Row {
        case: "one line edited by the stream editor",
        family: "utilstreameditor",
        program: "if [ \"$(echo one-two | sed 's/-/+/')\" = one+two ]; then exit 33; else exit 1; fi",
        exit_status: 33,
    },
    Row {
        case: "the runs of equal lines of a series collapsed to one each",
        family: "utiluniq",
        program: "exit $(printf 'a\\na\\nb\\n' | uniq | wc -l)",
        exit_status: 2,
    },
];

/// Register one row's Fargate revision and place one standalone task of it, answering the task's
/// ARN.
async fn place(router: &MultiServiceRouter, row: &Row) -> String {
    let case = row.case;
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": row.family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            // A documented Fargate task size: 256 CPU units, 512 MiB.
            "cpu": "256",
            "memory": "512",
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": IMAGE,
                "essential": true,
                "command": ["sh", "-c", row.program],
                "environment": [{ "name": PUBLISHED_NAME, "value": PUBLISHED_VALUE }],
            }],
        }),
        case,
    )
    .await;
    let placed = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": row.family,
            "count": 1,
            "launchType": "FARGATE",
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

/// RULE: every utility of the container's userland whose whole effect is inside the container's
/// own session is performed by the session running its command, so a program naming one reports
/// the status it ended with as the container's own `exitCode` — and the essential container's
/// exit stops the task.
#[tokio::test]
async fn a_container_program_computes_with_its_userland_and_reports_what_it_ended_with() {
    let router = service();
    create_cluster(&router, CLUSTER, "the cluster every row's task runs in").await;

    // Every row's task is placed up front, so each row's own waits run beside the others rather
    // than one row's after another's.
    let mut placed: Vec<String> = Vec::new();
    for row in ROWS {
        placed.push(place(&router, row).await);
    }

    for (row, task_arn) in ROWS.iter().zip(&placed) {
        let case = row.case;
        let task = poll_until(
            case,
            "the task to stop",
            || describe(&router, task_arn, case),
            |task| task["lastStatus"] == json!("STOPPED"),
        )
        .await;

        let container = container_of(&task, CONTAINER, case);
        assert_eq!(
            container["exitCode"],
            json!(row.exit_status),
            "case {case:?}: expected the container to report the status its own program ended \
             with ({}), got {container}",
            row.exit_status
        );
        // An essential container that exited is what stopped the task, so the task says so: a
        // status for the container and no stop for the task would be two readings of one run.
        assert_eq!(
            task["stopCode"],
            json!("EssentialContainerExited"),
            "case {case:?}: expected the task to be stopped by its essential container's exit, \
             got {task}"
        );
    }
}
