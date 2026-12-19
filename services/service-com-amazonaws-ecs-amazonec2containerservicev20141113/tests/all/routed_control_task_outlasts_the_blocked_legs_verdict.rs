// SPDX-License-Identifier: CC0-1.0

//! The POSITIVE CONTROL of a placement differential is still running when the negative leg's
//! verdict arrives, driven end to end over the shared wire harness in [`crate::ecs_wire`] with
//! Amazon EC2 and Amazon ECR mounted beside this service, so every subnet and every image is
//! created through the owning service's own API.
//!
//! RULE under test: **a wait a container's program names is time that container is UP, and the
//! wall clock one such wait may spend is this emulator's own bound — so that bound must outlast
//! the verdicts of this emulator a client reads such a container BESIDE. A task placed where its
//! images can be fetched and whose essential container is waiting therefore reports
//! `Task$lastStatus` `RUNNING` with the `Task$startedAt` it reached it at and no stop recorded
//! against it, for as long as it takes the other leg of the same differential — a task placed
//! where no path reaches the registry — to reach its own terminal status, which is the whole of
//! what a client comparing the two does. `Task$stopCode` `EssentialContainerExited` names a
//! container whose program really ran and ended; a launch Amazon ECS could not make at all is
//! `TaskFailedToStart`, with the runtime's `CannotPullContainerError` as the
//! `Task$stoppedReason`, no `startedAt` and no `Container$exitCode`.**
//!
//! Sources: `smithy_query(query="operation",operation="DescribeTasks")` for `Task$lastStatus`
//! ("the last known status for the task"), `Task$startedAt` ("the Unix timestamp for the time
//! when the task started (the task transitioned from the `PENDING` state to the `RUNNING`
//! state)"), `Task$stopCode` ("the stop code indicating why a task was stopped") and
//! `Task$stoppedReason`; `smithy_query(query="shape",shape="TaskStopCode")` for the two members
//! those two launches earn.
//!
//! What this suite adds over its siblings is the ORDER a client reads the pair in, which is the
//! one reading neither of them takes on its own: [`crate::container_program_waits`] pins that a
//! waiting program keeps its task running, [`crate::image_pull_placement`] and
//! [`crate::registry_path_decides_every_launch`] pin which placement can fetch an image — and
//! this one reads the control AFTER the blocked leg has reached its verdict, because a client
//! telling one leg from the other has to wait out the slower of the two before it can compare
//! them. Nothing here waits for a span: the control is read when that verdict arrives.
//!
//! The rows differ along what the rule generalises over — the SPELLING of the long-lived program
//! the control's essential container runs (a shell program that is nothing but the wait, one with
//! a step before it, the argument vector the runtime exec's, a wait the program goes round a loop
//! on, and a wait with no end of its own) — and each row runs BOTH legs of the differential off
//! the same revision, so the only thing that differs between the two is the placement.

use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::{
    wait_ceiling, FAILED_IMAGE_FETCH_TIMEOUT,
};
use smithy_server_runtime::MultiServiceRouter;

// The shared wire harness, and the ONE fixture of this binary for the image fetch: the estate
// built through Amazon EC2's own API and the repository pushed through Amazon ECR's own API are
// shared with [`crate::image_pull_placement`] rather than copied.
use crate::ecs_wire::{assert_absent, create_cluster, emulator_with_ec2, ok, string, ACCOUNT};
use crate::image_pull_placement::{
    assert_failed_to_start, describe, ecr_image, network, push_ecr_image, run_in, settled, CLUSTER,
    RUNNING,
};

/// `Task$stopCode` of a task whose essential container exited, which is the classification the
/// control may NOT carry: its program never ended. Spelled out here rather than imported, so a
/// wrong spelling in the implementation cannot make this suite pass.
const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";

/// The container every revision below declares.
const CONTAINER: &str = "app";

/// One row: the long-lived program the essential container of both its legs runs.
struct Row {
    case: &'static str,
    /// The family the row's revision is registered under.
    family: &'static str,
    /// `ContainerDefinition$command`, the vector the runtime exec's.
    command: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "a shell program that is nothing but an hour's wait",
        family: "controlwhole",
        command: &["sh", "-c", "sleep 3600"],
    },
    Row {
        // The reported shape: a workload that says it is up and then stays there.
        case: "a wait after a step that wrote",
        family: "controlannounced",
        command: &["sh", "-c", "echo ready; sleep 1800"],
    },
    Row {
        case: "the wait spelled as the whole argument vector",
        family: "controlvector",
        command: &["sleep", "3600"],
    },
    Row {
        case: "a wait the program goes round a loop on",
        family: "controlloop",
        command: &["sh", "-c", "while true; do sleep 5; done"],
    },
    Row {
        case: "a wait with no end of its own",
        family: "controlendless",
        command: &["sh", "-c", "echo ready; sleep infinity"],
    },
];

/// Register one Fargate-compatible `awsvpc` revision of `family` whose single essential
/// container runs `command` against `image`.
///
/// It names an EXECUTION role, the principal Amazon ECS fetches an image as: a Fargate revision
/// whose image is held in Amazon ECR and that names none could be pulled by nobody, which
/// `RegisterTaskDefinition` refuses.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    image: &str,
    command: &[&str],
    case: &str,
) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["FARGATE"],
            "executionRoleArn": format!("arn:aws:iam::{ACCOUNT}:role/ecs-execution"),
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": image,
                "essential": true,
                "command": command,
            }],
        }),
        case,
    )
    .await;
}

/// Assert that `task` is a running task of a control placement: up, carrying the instant it came
/// up, and claiming nothing about a program that has not ended.
fn assert_running_control(task: &Value, case: &str) {
    let status = string(task, "lastStatus", case);
    assert_eq!(
        status, RUNNING,
        "case {case:?}: expected the control task to be {RUNNING} — a program that is still \
         waiting has not exited, so a stop of {ESSENTIAL_CONTAINER_EXITED} would report an exit \
         that never happened — got {task}"
    );
    assert!(
        !task["startedAt"].is_null(),
        "case {case:?}: expected the instant the control task reached {RUNNING}, got {task}"
    );
    assert_absent(task, "stopCode", case);
    assert_absent(task, "stoppedReason", case);
    assert_absent(task, "stoppedAt", case);
    for container in task["containers"].as_array().cloned().unwrap_or_default() {
        assert!(
            container["exitCode"].is_null(),
            "case {case:?}: expected no exitCode on a container whose program is still \
             waiting, got {container}"
        );
    }
}

/// RULE as the relation between the two spans it rests on, asserted directly rather than through
/// a placement: the wall clock this emulator gives ONE wait of a long-lived program outlasts the
/// slowest verdict it makes a client wait out for a launch — the stop a placement with no path to
/// its registry earns, which nothing answers — with as much again for the reads that client makes
/// of both legs. Two spans that were equal would leave which leg a comparison caught to the calls
/// it happened to make in between.
///
/// The band swept is the one a long-lived program is written in, from the minutes up to the day,
/// which is where the cap rather than the seconds named decides.
#[test]
fn one_named_wait_outlasts_the_slowest_launch_verdict_of_this_service() {
    for seconds in [240_u64, 300, 600, 900, 1_800, 3_600, 86_400] {
        let stated = Duration::from_secs(seconds);
        let spends = wait_ceiling(stated);
        assert!(
            spends >= FAILED_IMAGE_FETCH_TIMEOUT * 2,
            "case a long-lived program naming {seconds}s: one wait of it must outlast the \
             {FAILED_IMAGE_FETCH_TIMEOUT:?} a launch nothing answers is waited out for, and as \
             much again for a client's reads of both legs, got {spends:?}"
        );
    }
}

#[tokio::test]
async fn the_routed_control_task_is_running_when_the_blocked_legs_verdict_arrives() {
    let router = emulator_with_ec2();
    create_cluster(&router, CLUSTER, "control").await;
    push_ecr_image(&router, "control").await;
    let network = network(&router).await;
    let image = ecr_image();

    for row in ROWS {
        register(&router, row.family, &image, row.command, row.case).await;
    }

    // Both legs of every row are launched before either is read: each settles on its own clock,
    // so the whole table costs one start rather than one per row.
    let routed = [network.routed_by_gateway.clone()];
    let blocked_placement = [network.isolated.clone()];
    let mut legs = Vec::new();
    for row in ROWS {
        let control = run_in(&router, row.family, &routed, "ENABLED", row.case).await;
        let blocked = run_in(&router, row.family, &blocked_placement, "DISABLED", row.case).await;
        legs.push((row, control, blocked));
    }

    // The control comes up first — a placement that reaches the registry starts its task as fast
    // as any other.
    for (row, control, _) in &legs {
        let task = settled(&router, control, row.case).await;
        assert_running_control(&task, row.case);
    }

    // Then the blocked leg reaches its own verdict, which is the wait a client comparing the two
    // legs really makes: a placement with no path to the registry answers nothing, so Amazon ECS
    // has nothing to report about that task until the fetch has been given up on.
    for (row, _, blocked) in &legs {
        let task = settled(&router, blocked, row.case).await;
        assert_failed_to_start(&task, &image, row.case);
    }

    // And the control is STILL running now that the verdict it is read beside has arrived — which
    // is what makes the two legs tellable apart at the moment a client compares them.
    for (row, control, _) in &legs {
        let task = describe(&router, control, row.case).await;
        assert_running_control(&task, row.case);
    }
}
