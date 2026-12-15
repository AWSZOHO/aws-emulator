// SPDX-License-Identifier: CC0-1.0

//! A container naming the BUILD VARIANT of a release family or channel of the gallery's
//! mirrored official images, and the service rollout that moves onto one.
//!
//! The rule under test, over the whole class rather than one request:
//!
//! > A Docker Official Image publishes one release under several names at once — the full
//! > version, every version family that release leads, and the moving channel it is on — and it
//! > publishes each BUILD VARIANT of that release (an Alpine-based build, a libc flavour, a
//! > build carrying an extra interpreter) under that same set of names with the variant's
//! > suffix on each of them, the suffix alone standing for the variant of the `latest` channel.
//! > So a reference naming the variant of a FAMILY resolves to an image exactly as the variant
//! > of a full version or of a channel does: the registry resolves it to a manifest digest and
//! > the task's container is launched from it, while a suffix the repository publishes no build
//! > under resolves to no image at all and the task is stopped `TaskFailedToStart` before its
//! > containers run.
//!
//! What follows for a SERVICE is the second test here: a service whose task definition is
//! moved onto a revision naming another release of the same image starts a new deployment that
//! REPLACES the task set it inherited ("When you update any of these parameters, Amazon ECS
//! starts new tasks with the new configuration"), so the tasks the service runs afterwards
//! share none with the ones it ran before — which cannot happen while the replacement's own
//! image resolves to nothing, because a replacement that never starts stops nothing.
//!
//! The rows differ along what the rule generalises over: which repository the reference names
//! (each of the three mirrored images this emulator holds the releases of), which KIND of name
//! the variant is published on (a major version family, a minor family, a full point release, a
//! moving channel), which variant it is (the Alpine builds, the interpreter build, the libc
//! flavours), and whether the repository publishes that build at all.
//!
//! Nothing here reaches into a state struct: every value asserted is read back through
//! `DescribeTasks`, `ListTasks` and `DescribeServices`.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, is_sha256_digest, list, ok, poll_until, service,
    string,
};

/// The cluster every task and service below runs in.
const CLUSTER: &str = "variantreleases";

/// The one container name every revision here declares.
const CONTAINER: &str = "app";

/// `Task$lastStatus` of a task that is up, and of one that has stopped.
const RUNNING: &str = "RUNNING";
const STOPPED: &str = "STOPPED";

/// `Task$stopCode` of a task Amazon ECS could not launch the containers of at all
/// (`smithy_query(query="shape",shape="TaskStopCode")`).
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// The class a container runtime reports a failed image fetch under, and what it reports for a
/// reference the registry resolved to no content.
const CANNOT_PULL: &str = "CannotPullContainerError";
const NOT_FOUND: &str = "not found";

/// One row: the family it registers, the reference its container runs, and whether the
/// repository that reference names publishes a build under the tag it asks for.
struct Row {
    case: &'static str,
    family: &'static str,
    image: &'static str,
    released: bool,
}

/// The rows, each its own task-definition family and its own standalone task.
///
/// Each image is one the gallery's mirror publishes the releases of, and each tag is a name from
/// that repository's own published tag listing — the variant suffix carried on a version family,
/// on a point release and on a moving channel.
const ROWS: &[Row] = &[
    Row {
        case: "the Alpine-based build of the server image's MAJOR release family",
        family: "variantmajoralpine",
        image: "public.ecr.aws/docker/library/nginx:1-alpine",
        released: true,
    },
    Row {
        case: "the interpreter build of that same major family",
        family: "variantmajorperl",
        image: "public.ecr.aws/docker/library/nginx:1-perl",
        released: true,
    },
    Row {
        case: "the slim Alpine build of a minor family of the same image",
        family: "variantminorslim",
        image: "nginx:1.29-alpine-slim",
        released: true,
    },
    Row {
        case: "the Alpine-based build of one of its moving channels",
        family: "variantchannelalpine",
        image: "docker.io/library/nginx:mainline-alpine",
        released: true,
    },
    Row {
        case: "the interpreter build of the other moving channel",
        family: "variantchannelperl",
        image: "public.ecr.aws/docker/library/nginx:stable-perl",
        released: true,
    },
    Row {
        case: "the libc flavour of the small image's major release family",
        family: "variantsmallmajor",
        image: "public.ecr.aws/docker/library/busybox:1-glibc",
        released: true,
    },
    Row {
        case: "the libc flavour of one of that image's point releases",
        family: "variantsmallpoint",
        image: "busybox:1.37.0-musl",
        released: true,
    },
    Row {
        case: "the Alpine-based build of the other server image's major family",
        family: "variantotherserver",
        image: "public.ecr.aws/docker/library/httpd:2-alpine",
        released: true,
    },
    Row {
        case: "a build variant that server image publishes none of, on a family it publishes",
        family: "variantunbuilt",
        image: "public.ecr.aws/docker/library/nginx:1-nosuchbuild",
        released: false,
    },
    Row {
        case: "a libc flavour the small image publishes none of",
        family: "variantsmallunbuilt",
        image: "public.ecr.aws/docker/library/busybox:1-nosuchlibc",
        released: false,
    },
];

/// Register one Fargate-compatible `awsvpc` revision of `family` running `image`.
///
/// The container declares no entry point and no command, so what runs in it is the command the
/// IMAGE declares, and it maps the port a server image listens on.
async fn register(router: &MultiServiceRouter, family: &str, image: &str, case: &str) -> String {
    let body = ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["FARGATE"],
            "containerDefinitions": [{
                "name": CONTAINER,
                "image": image,
                // "at least one of 'memory' or 'memoryReservation' must be specified" for a
                // container of a revision this service places.
                "memory": 128,
                "essential": true,
                "portMappings": [{ "containerPort": 80, "protocol": "tcp" }],
            }],
        }),
        case,
    )
    .await;
    string(&body["taskDefinition"], "taskDefinitionArn", case)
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

/// The one container of `task`.
fn only_container(task: &Value, case: &str) -> Value {
    let containers = list(task, "containers", case);
    assert_eq!(
        containers.len(),
        1,
        "case {case:?}: expected the one container the revision declares, got {task}"
    );
    containers
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected one container, got {task}"))
}

/// RULE: the variant of a release family or channel is a release the mirror publishes, so the
/// registry resolves it to a manifest digest and the task's containers are launched from it;
/// a suffix the repository publishes no build under resolves to no image, and the task is
/// stopped before its containers run.
#[tokio::test]
async fn a_build_variant_of_a_release_family_resolves_to_the_image_it_names() {
    let router = service();
    create_cluster(&router, CLUSTER, "the cluster every row's task runs in").await;

    // Every row's task is placed up front, so each row's own clock-owed start runs beside the
    // others rather than one row's after another's.
    let mut placed: Vec<String> = Vec::new();
    for row in ROWS {
        register(&router, row.family, row.image, row.case).await;
        let body = ok(
            &router,
            "RunTask",
            json!({
                "cluster": CLUSTER,
                "taskDefinition": row.family,
                "launchType": "FARGATE",
                "count": 1,
                "networkConfiguration": awsvpc_network_configuration(),
            }),
            row.case,
        )
        .await;
        let tasks = list(&body, "tasks", row.case);
        let task = tasks.first().unwrap_or_else(|| {
            panic!(
                "case {:?}: expected RunTask to place one task, got {body}",
                row.case
            )
        });
        placed.push(string(task, "taskArn", row.case));
    }

    for (row, task_arn) in ROWS.iter().zip(&placed) {
        let case = row.case;
        let task = poll_until(
            case,
            &format!("the task to settle at {RUNNING} or {STOPPED}"),
            || describe_task(&router, task_arn, case),
            |task| task["lastStatus"] == json!(RUNNING) || task["lastStatus"] == json!(STOPPED),
        )
        .await;
        let container = only_container(&task, case);
        if row.released {
            let digest = string(&container, "imageDigest", case);
            assert!(
                is_sha256_digest(&digest),
                "case {case:?}: expected the manifest digest the registry resolved for {}, got \
                 {digest:?}",
                row.image
            );
            let stopped = task["stoppedReason"].as_str().unwrap_or_default();
            assert!(
                !stopped.contains(CANNOT_PULL),
                "case {case:?}: expected {} to be fetched, got {stopped:?}",
                row.image
            );
            assert_ne!(
                task["stopCode"],
                json!(TASK_FAILED_TO_START),
                "case {case:?}: expected the launch of {} to be made, got {task}",
                row.image
            );
        } else {
            assert_eq!(
                task["lastStatus"],
                json!(STOPPED),
                "case {case:?}: expected a task whose reference {} names no image to be \
                 {STOPPED}, got {task}",
                row.image
            );
            assert_eq!(
                string(&task, "stopCode", case),
                TASK_FAILED_TO_START,
                "case {case:?}: expected stopCode {TASK_FAILED_TO_START}, got {task}"
            );
            let reason = string(&task, "stoppedReason", case);
            for expected in [CANNOT_PULL, NOT_FOUND, row.image] {
                assert!(
                    reason.contains(expected),
                    "case {case:?}: expected the stoppedReason to report {expected:?}, got \
                     {reason:?}"
                );
            }
        }
    }
}

/// The service the rollout test deploys, and the family its revisions belong to.
const ROLLING_SERVICE: &str = "variantrollout";
const ROLLING_FAMILY: &str = "variantrolloutfamily";

/// The release the service is created on, and the one it is then moved to: the moving channel
/// of the server image, and the Alpine-based build of its major release family.
const FIRST_RELEASE: &str = "public.ecr.aws/docker/library/nginx:latest";
const SECOND_RELEASE: &str = "public.ecr.aws/docker/library/nginx:1-alpine";

/// What the service's tasks are, as a client reads them: the ARNs `ListTasks` answers for the
/// tasks it wants RUNNING, beside what `DescribeTasks` reports for each of them.
async fn service_tasks(router: &MultiServiceRouter, case: &str) -> Value {
    let listed = ok(
        router,
        "ListTasks",
        json!({
            "cluster": CLUSTER,
            "serviceName": ROLLING_SERVICE,
            "desiredStatus": RUNNING,
        }),
        case,
    )
    .await;
    let arns = list(&listed, "taskArns", case);
    if arns.is_empty() {
        return json!({ "taskArns": [], "tasks": [] });
    }
    let described = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": arns.clone() }),
        case,
    )
    .await;
    json!({ "taskArns": arns, "tasks": described["tasks"] })
}

/// The ARNs of a [`service_tasks`] reading.
fn task_arns(reading: &Value) -> Vec<String> {
    reading["taskArns"]
        .as_array()
        .map(|arns| {
            arns.iter()
                .map(|arn| arn.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether a reading holds tasks and every one of them reports `RUNNING`.
fn all_running(reading: &Value) -> bool {
    let tasks = reading["tasks"].as_array().cloned().unwrap_or_default();
    !tasks.is_empty() && tasks.iter().all(|task| task["lastStatus"] == json!(RUNNING))
}

/// RULE: moving a service onto a revision that names another release of the same image starts a
/// deployment that replaces the task set it inherited, so the tasks the service runs once that
/// rollout has settled share none with the ones it ran before, and the service reports the
/// revision it was moved to.
#[tokio::test]
async fn a_service_moved_onto_another_published_release_rolls_onto_new_tasks() {
    let case = "a service moved onto the Alpine build of the image's major release family";
    let router = service();
    create_cluster(&router, CLUSTER, case).await;

    let first = register(&router, ROLLING_FAMILY, FIRST_RELEASE, case).await;
    ok(
        &router,
        "CreateService",
        json!({
            "cluster": CLUSTER,
            "serviceName": ROLLING_SERVICE,
            "taskDefinition": first,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    let before = poll_until(
        case,
        "the service's first task to be RUNNING",
        || service_tasks(&router, case),
        all_running,
    )
    .await;
    let before = task_arns(&before);

    // The SAME family, one release on: a revision naming another release the mirror publishes.
    let second = register(&router, ROLLING_FAMILY, SECOND_RELEASE, case).await;
    assert_ne!(
        first, second,
        "case {case:?}: a second RegisterTaskDefinition must mint a new revision"
    );
    ok(
        &router,
        "UpdateService",
        json!({
            "cluster": CLUSTER,
            "service": ROLLING_SERVICE,
            "taskDefinition": second.clone(),
        }),
        case,
    )
    .await;

    // The rollout is several clock-owed spans — the replacement is placed, comes up, and the
    // task it replaces is then retired — so the task set it leaves behind is polled for.
    let after = poll_until(
        case,
        "the rollout to leave a RUNNING task set of its own",
        || service_tasks(&router, case),
        |reading| {
            all_running(reading) && task_arns(reading).iter().all(|arn| !before.contains(arn))
        },
    )
    .await;
    let after = task_arns(&after);
    assert!(
        !after.is_empty() && after.iter().all(|arn| !before.contains(arn)),
        "case {case:?}: a new deployment replaces the task set it inherited; before {before:?}, \
         after {after:?}"
    );

    let read = ok(
        &router,
        "DescribeServices",
        json!({ "cluster": CLUSTER, "services": [ROLLING_SERVICE] }),
        case,
    )
    .await;
    let described = list(&read, "services", case)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the service back, got {read}"));
    assert_eq!(
        string(&described, "taskDefinition", case),
        second,
        "case {case:?}: expected the service to report the revision it was moved to, got \
         {described}"
    );
}
