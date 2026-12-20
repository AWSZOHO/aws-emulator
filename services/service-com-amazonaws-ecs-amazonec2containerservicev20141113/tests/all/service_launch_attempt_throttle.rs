// SPDX-License-Identifier: CC0-1.0

//! How often the Amazon ECS service scheduler tries again for a service whose tasks never
//! start.
//!
//! The RULE under test: **a service's scheduler maintains its desired count by replacing a
//! task that stops, but a task that stops WITHOUT EVER HAVING RUN is a launch the
//! configuration itself lost — so the scheduler incrementally slows down how often it attempts
//! to start that service's tasks, says so on the service's own event stream (`(service <name>)
//! is unable to consistently start tasks successfully.`), and resumes its ordinary scheduling
//! once the service is updated. A service whose launch REACHES `RUNNING` is never held back.**
//!
//! Sources: `CreateService` ("Runs and maintains your desired number of tasks from a specified
//! task definition ... if any of your tasks fail or stop, the Amazon ECS service scheduler
//! launches another instance of your task definition to replace it"); the Amazon ECS Developer
//! Guide's service throttle logic, which states that a service whose tasks stop without having
//! entered a `RUNNING` state has its launch attempts incrementally slowed and earns that event
//! message, and that an update to the service resumes normal scheduling;
//! `smithy_query(query="shape", shape="com.amazonaws.ecs#TaskStopCode")` -> `TaskFailedToStart`
//! for the stop a launch that was never made earns; `smithy_query(query="operation",
//! operation="DescribeTasks")` for `Task$createdAt` ("the Unix timestamp for the time when the
//! task was created") and `Task$stopCode`.
//!
//! The rows span what the rule generalises over: WHY the launch cannot be made — a tag the
//! public gallery publishes no release of, and a repository the mirrored namespace's catalogue
//! does not list at all — beside the control the differential needs, a service whose image that
//! gallery does serve.
//!
//! Every wait here is on a CONDITION, looked for again until it holds. The only spans asserted
//! on are LOWER bounds on how far apart the scheduler placed two launches, which a slow host can
//! only widen.

use std::time::Duration;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, poll_until, string};
use crate::service_events_on_rules_scoped_before_the_service::{emulator, public_placement};

/// The sentence Amazon ECS writes on a service's event stream when its scheduler begins to
/// throttle the launches of that service, spelled out here rather than imported from the crate
/// under test, so a wrong constant in the implementation cannot make this suite pass.
const UNABLE_TO_CONSISTENTLY_START: &str = "is unable to consistently start tasks successfully.";

/// `Task$stopCode` of a task Amazon ECS never started the containers of.
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// A reference the public gallery this emulator serves publishes a release of, and the two
/// references no registry it holds serves: a tag of a repository that gallery publishes no
/// release under, and a repository the mirrored namespace's catalogue does not list.
const RELEASED_IMAGE: &str = "public.ecr.aws/docker/library/busybox:latest";
const UNRELEASED_TAG: &str = "public.ecr.aws/docker/library/busybox:no-such-release";
const UNLISTED_REPOSITORY: &str = "sim2real-no-such-repository:latest";

/// How many launches a row waits for the scheduler to lose before it reads the spacing: enough
/// for the ladder to have doubled twice, so what is asserted is the SLOWDOWN rather than one
/// step of it.
const LOST_LAUNCHES_READ: usize = 4;

/// The least the scheduler holds the launch after the `n`-th lost one back by: one transition
/// span of this store for the first, doubling with each further loss. LOWER bounds — a loaded
/// host widens every gap and narrows none — spelled out here rather than imported, so the
/// implementation's own ladder cannot make this suite pass.
const LEAST_GAP_AFTER_LOSS: [Duration; 3] = [
    Duration::from_millis(500),
    Duration::from_millis(1_000),
    Duration::from_millis(2_000),
];

/// One FARGATE `awsvpc` revision of `family` running `image`, answered as its ARN.
async fn register(router: &MultiServiceRouter, family: &str, image: &str, case: &str) -> String {
    let body = ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "requiresCompatibilities": ["FARGATE"],
            // A documented Fargate task size: 256 CPU units, 512 MiB.
            "cpu": "256",
            "memory": "512",
            "containerDefinitions": [{
                "name": "app",
                "image": image,
                "essential": true,
            }],
        }),
        case,
    )
    .await;
    string(&body["taskDefinition"], "taskDefinitionArn", case)
}

/// One FARGATE service of desired count 1 on `revision`, placed in `subnet` with `group`, the
/// deployment circuit breaker explicitly off so nothing else ends its rollout.
async fn create_service(
    router: &MultiServiceRouter,
    cluster: &str,
    service: &str,
    revision: &str,
    subnet: &str,
    group: &str,
    case: &str,
) {
    ok(
        router,
        "CreateService",
        json!({
            "cluster": cluster,
            "serviceName": service,
            "taskDefinition": revision,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "deploymentConfiguration": {
                "deploymentCircuitBreaker": { "enable": false, "rollback": false },
            },
            "networkConfiguration": { "awsvpcConfiguration": {
                "subnets": [subnet],
                "securityGroups": [group],
                "assignPublicIp": "ENABLED",
            } },
        }),
        case,
    )
    .await;
}

/// The tasks `service` has lost, oldest first, as `(createdAt, stopCode)` — read through the
/// operations a client reads them through.
async fn lost_launches(
    router: &MultiServiceRouter,
    cluster: &str,
    service: &str,
    case: &str,
) -> Vec<(f64, Value)> {
    let listed = ok(
        router,
        "ListTasks",
        json!({ "cluster": cluster, "serviceName": service, "desiredStatus": "STOPPED" }),
        case,
    )
    .await;
    let arns = list(&listed, "taskArns", case);
    if arns.is_empty() {
        return Vec::new();
    }
    let described = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": cluster, "tasks": arns }),
        case,
    )
    .await;
    let mut tasks: Vec<(f64, Value)> = list(&described, "tasks", case)
        .into_iter()
        .map(|task| {
            (
                task["createdAt"].as_f64().unwrap_or_default(),
                task["stopCode"].clone(),
            )
        })
        .collect();
    tasks.sort_by(|(left, _), (right, _)| left.total_cmp(right));
    tasks
}

/// The messages on `service`'s own event stream.
async fn service_events(
    router: &MultiServiceRouter,
    cluster: &str,
    service: &str,
    case: &str,
) -> Vec<String> {
    let described = ok(
        router,
        "DescribeServices",
        json!({ "cluster": cluster, "services": [service] }),
        case,
    )
    .await;
    list(&described, "services", case)
        .first()
        .and_then(|service| service["events"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|event| event["message"].as_str().map(str::to_string))
        .collect()
}

/// RULE: the launches a service keeps losing are placed further and further apart, the
/// scheduler says so on that service's stream, and an update puts it back to ordinary
/// scheduling.
#[tokio::test]
async fn the_scheduler_slows_down_the_launches_a_service_keeps_losing() {
    let rows: [(&str, &str); 2] = [
        ("a tag the gallery publishes no release of", UNRELEASED_TAG),
        (
            "a repository the mirrored catalogue does not list",
            UNLISTED_REPOSITORY,
        ),
    ];
    for (row, (case, image)) in rows.into_iter().enumerate() {
        let router = emulator();
        let cluster = format!("throttle{row}");
        let service = format!("throttled{row}");
        let family = format!("throttlefamily{row}");
        let (subnet, group) = public_placement(
            &router,
            case,
            &format!("10.9{row}.0.0"),
            &format!("throttle{row}"),
        )
        .await;
        ok(
            &router,
            "CreateCluster",
            json!({ "clusterName": &cluster }),
            case,
        )
        .await;
        let unlaunchable = register(&router, &family, image, case).await;
        create_service(
            &router,
            &cluster,
            &service,
            &unlaunchable,
            &subnet,
            &group,
            case,
        )
        .await;

        // The scheduler keeps replacing the launch it lost, so a row waits for the launches
        // whose spacing it reads rather than for a span of the clock.
        poll_until(
            case,
            &format!("the scheduler to have lost {LOST_LAUNCHES_READ} launches"),
            || async {
                ok(
                    &router,
                    "ListTasks",
                    json!({
                        "cluster": &cluster,
                        "serviceName": &service,
                        "desiredStatus": "STOPPED",
                    }),
                    case,
                )
                .await
            },
            |listed| {
                listed["taskArns"]
                    .as_array()
                    .is_some_and(|arns| arns.len() >= LOST_LAUNCHES_READ)
            },
        )
        .await;
        let lost = lost_launches(&router, &cluster, &service, case).await;
        for (created_at, stop_code) in &lost {
            assert_eq!(
                stop_code,
                &json!(TASK_FAILED_TO_START),
                "case {case:?}: expected every lost launch to carry the stop of a task that \
                 never started, got {stop_code} for the launch created at {created_at}"
            );
        }
        // Each further loss holds the next launch back for longer: the gap between the
        // launches either side of the n-th loss is at least the n-th step of the ladder.
        for (index, least) in LEAST_GAP_AFTER_LOSS.iter().enumerate() {
            let (earlier, _) = lost[index];
            let (later, _) = lost[index + 1];
            let gap = Duration::from_secs_f64((later - earlier).max(0.0));
            assert!(
                gap >= *least,
                "case {case:?}: expected the launch after loss {} to be held back at least \
                 {least:?}, got {gap:?} (createdAt {earlier} then {later})",
                index + 1
            );
        }
        // And the scheduler says on the service's own stream that it cannot consistently
        // start the service's tasks.
        let events = service_events(&router, &cluster, &service, case).await;
        assert!(
            events.iter().any(|message| {
                message.contains(&format!("(service {service})"))
                    && message.contains(UNABLE_TO_CONSISTENTLY_START)
            }),
            "case {case:?}: expected the scheduler's throttle entry on the service's stream, \
             got {events:?}"
        );

        // An UPDATE is a change to the configuration those launches were lost on, so the
        // scheduler schedules the service at its ordinary cadence again: the revision it can
        // launch comes up with no further call.
        let launchable = register(&router, &family, RELEASED_IMAGE, case).await;
        ok(
            &router,
            "UpdateService",
            json!({
                "cluster": &cluster,
                "service": &service,
                "taskDefinition": &launchable,
            }),
            case,
        )
        .await;
        let described = poll_until(
            case,
            "the updated service to hold its task",
            || async {
                ok(
                    &router,
                    "DescribeServices",
                    json!({ "cluster": &cluster, "services": [&service] }),
                    case,
                )
                .await
            },
            |described| described["services"][0]["runningCount"] == json!(1),
        )
        .await;
        assert_eq!(
            described["services"][0]["runningCount"],
            json!(1),
            "case {case:?}: expected the updated service to run its task, got {described}"
        );
    }
}

/// RULE (the control): a service whose launch REACHES `RUNNING` is never held back, and its
/// stream carries no throttle entry.
#[tokio::test]
async fn a_service_whose_launch_starts_is_never_held_back() {
    let case = "an image the gallery serves";
    let router = emulator();
    let cluster = "throttlecontrol";
    let service = "healthy";
    let (subnet, group) = public_placement(&router, case, "10.99.0.0", "throttlecontrol").await;
    ok(
        &router,
        "CreateCluster",
        json!({ "clusterName": cluster }),
        case,
    )
    .await;
    let revision = register(&router, "throttlecontrolfamily", RELEASED_IMAGE, case).await;
    create_service(&router, cluster, service, &revision, &subnet, &group, case).await;
    let described = poll_until(
        case,
        "the service to hold its task",
        || async {
            ok(
                &router,
                "DescribeServices",
                json!({ "cluster": cluster, "services": [service] }),
                case,
            )
            .await
        },
        |described| described["services"][0]["runningCount"] == json!(1),
    )
    .await;
    assert_eq!(
        described["services"][0]["runningCount"],
        json!(1),
        "case {case:?}: expected the service to run its task, got {described}"
    );
    let lost = lost_launches(&router, cluster, service, case).await;
    assert!(
        lost.is_empty(),
        "case {case:?}: expected the service to have lost no launch, got {lost:?}"
    );
    let events = service_events(&router, cluster, service, case).await;
    assert!(
        !events
            .iter()
            .any(|message| message.contains(UNABLE_TO_CONSISTENTLY_START)),
        "case {case:?}: expected no throttle entry on a service whose launch started, got \
         {events:?}"
    );
}
