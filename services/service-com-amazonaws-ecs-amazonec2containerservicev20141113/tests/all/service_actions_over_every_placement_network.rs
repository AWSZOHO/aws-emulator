// SPDX-License-Identifier: CC0-1.0

//! A service's actions reach the rules scoped to it over EVERY network a FARGATE placement can
//! name, read by a consumer that calls Amazon SQS and nothing else.
//!
//! The RULE under test: **whether a launched task can FETCH the images its containers run is
//! decided by the path the placement's subnet has off its VPC — a default route to an internet
//! gateway carries a task that was given a public address — so a service placed in ANY subnet
//! with such a path reaches its steady state and publishes `SERVICE_STEADY_STATE`, and one whose
//! revision names a tag no registry serves loses every launch and publishes
//! `SERVICE_TASK_CONFIGURATION_FAILURE` with the `CannotPullContainerError` its records hold,
//! each on the account's default event bus with the envelope's `resources` naming only the
//! service that acted.**
//!
//! What this suite adds to [`crate::service_events_on_rules_scoped_before_the_service`], which
//! pins the same two actions over a VPC the test builds: the placement network is what varies
//! here — the network an account has held in every Region since it existed, whose default subnets
//! come with the internet gateway and the main-table route AWS gives them (Amazon VPC User Guide,
//! "Default VPCs"), beside a VPC built resource by resource — and the consumer LONG-POLLS the
//! queues and makes no Amazon ECS call at all after the services are created, which is what a
//! client watching a service through EventBridge does.
//!
//! Sources: `smithy_query(query="operation", operation="CreateService")` for `launchType`,
//! `networkConfiguration` and the returned `Service$serviceArn`;
//! `AwsVpcConfiguration$assignPublicIp` ("whether the task's elastic network interface receives a
//! public IP address"); the Amazon ECS Developer Guide's service action events for the
//! `eventName`/`eventType` pairs; `ReceiveMessageRequest$WaitTimeSeconds` ("valid values: 0 to
//! 20") for the long poll.
//!
//! Every wait here is on a CONDITION, looked for again until it holds; nothing asserts on how long
//! anything took.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{list, ok, string};
use crate::image_pull_placement::default_subnet;
use crate::service_events_on_rules_scoped_before_the_service::{
    emulator, predicted_service_arn, public_placement,
};
use crate::task_state_change_events::{
    cluster_arn_of, drain_waiting, given_queue, given_rule, grant_delivery,
};

/// What the envelopes say about themselves, spelled out here rather than imported from the crate
/// under test, so a wrong constant in the implementation cannot make this suite pass.
const EVENT_SOURCE: &str = "aws.ecs";
const SERVICE_ACTION: &str = "ECS Service Action";
const STEADY_STATE: &str = "SERVICE_STEADY_STATE";
const TASK_CONFIGURATION_FAILURE: &str = "SERVICE_TASK_CONFIGURATION_FAILURE";
const INFO: &str = "INFO";
const ERROR: &str = "ERROR";

/// The error class a container runtime reports an image it could not fetch under.
const CANNOT_PULL: &str = "CannotPullContainerError";

/// `Task$stopCode` of a task Amazon ECS never started the containers of — the member
/// `smithy_query(query="shape", shape="com.amazonaws.ecs#TaskStopCode")` lists first, beside
/// `EssentialContainerExited`, `UserInitiated`, `ServiceSchedulerInitiated`, `SpotInterruption`,
/// `TerminationNotice` and `InfrastructureHealth`.
const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// A reference the public gallery this emulator serves publishes a release of, and one into the
/// same repository naming a tag it publishes none under — spelled bare, the way a client names a
/// Docker Official Image.
const RELEASED_IMAGE: &str = "busybox:latest";
const UNRELEASED_IMAGE: &str = "busybox:no-such-tag";

/// How long ONE receive waits inside Amazon SQS, and how long the barrier keeps looking.
///
/// The wait is the ceiling `ReceiveMessageRequest$WaitTimeSeconds` publishes ("valid values: 0
/// to 20"), which is what a consumer watching a queue asks for: a delivery that falls due while
/// the poll is in flight has to reach THAT call rather than the next one, since "if a message is
/// available, the call returns sooner than `WaitTimeSeconds`". The budget is generous beside it,
/// since every wait stops the instant its condition holds.
const LONG_POLL_SECONDS: i64 = 20;
const LOOK_BUDGET: Duration = Duration::from_secs(180);

/// Register one FARGATE `awsvpc` revision of `family` running `image`, whose container runs
/// `command` when the row names one, and answer its ARN.
///
/// A container that names no command runs the program its IMAGE declares, and one that names a
/// command runs that instead (`ContainerDefinition$command`: "the command that's passed to the
/// container", which "overrides the default command from the Docker image") — the shape a client
/// gives a service it means to KEEP running.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    image: &str,
    command: Option<&[&str]>,
    case: &str,
) -> String {
    let mut container = json!({ "name": "app", "image": image, "essential": true });
    if let Some(command) = command {
        container["command"] = json!(command);
    }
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
            "containerDefinitions": [container],
        }),
        case,
    )
    .await;
    string(&body["taskDefinition"], "taskDefinitionArn", case)
}

/// One FARGATE service of desired count 1 in `cluster` on `task_definition`, placed in `subnets`
/// with `groups`, with the deployment circuit breaker explicitly off; answers the `serviceArn` it
/// reports.
async fn create_service(
    router: &MultiServiceRouter,
    case: &str,
    cluster: &str,
    service: &str,
    task_definition: &str,
    subnets: &[String],
    groups: &[String],
) -> String {
    let mut awsvpc = json!({ "subnets": subnets, "assignPublicIp": "ENABLED" });
    if !groups.is_empty() {
        awsvpc["securityGroups"] = json!(groups);
    }
    let body = ok(
        router,
        "CreateService",
        json!({
            "cluster": cluster,
            "serviceName": service,
            "taskDefinition": task_definition,
            "desiredCount": 1,
            "launchType": "FARGATE",
            "deploymentConfiguration": {
                "deploymentCircuitBreaker": { "enable": false, "rollback": false },
            },
            "networkConfiguration": { "awsvpcConfiguration": awsvpc },
        }),
        case,
    )
    .await;
    string(&body["service"], "serviceArn", case)
}

/// Whether `envelopes` holds an action named `event_name`.
fn holds(envelopes: &[Value], event_name: &str) -> bool {
    envelopes
        .iter()
        .any(|envelope| envelope["detail"]["eventName"] == json!(event_name))
}

/// The envelopes of `held` naming `event_name`.
fn named<'held>(held: &'held [Value], event_name: &str) -> Vec<&'held Value> {
    held.iter()
        .filter(|envelope| envelope["detail"]["eventName"] == json!(event_name))
        .collect()
}

/// RULE: over each placement network, the failing service's action reaches the rule scoped to it
/// and the healthy sibling's steady state reaches both rules scoped to that sibling — with no
/// Amazon ECS call made after the services were created.
#[tokio::test]
async fn service_actions_reach_their_rules_over_every_placement_network() {
    // The rule generalises over the NETWORK the placement names and over what the containers
    // RUN, so the rows span the two networks a client places a FARGATE task in — the account's
    // own default network and a VPC built resource by resource through Amazon EC2's own API —
    // and both the container that runs the program its image declares and the one whose
    // `command` keeps it up for as long as the service wants it.
    let keeps_running: &[&str] = &["sh", "-c", "while true; do sleep 30; done"];
    let rows: [(&str, bool, Option<&[&str]>); 3] = [
        ("the account's default network", true, None),
        ("a VPC built through the EC2 API", false, None),
        (
            "a container whose command keeps it running",
            false,
            Some(keeps_running),
        ),
    ];
    for (row, (case, use_default_network, command)) in rows.into_iter().enumerate() {
        let cluster = format!("netactions{row}");
        let failing_service = format!("netbad{row}");
        let healthy_service = format!("netgood{row}");
        let router = emulator();

        let (subnets, groups) = if use_default_network {
            (vec![default_subnet(&router, case).await], Vec::new())
        } else {
            let (subnet, group) = public_placement(
                &router,
                case,
                &format!("10.8{row}.0.0"),
                &format!("ecs-net-actions-{row}"),
            )
            .await;
            (vec![subnet], vec![group])
        };

        let failing_arn = predicted_service_arn(&cluster, &failing_service);
        let healthy_arn = predicted_service_arn(&cluster, &healthy_service);
        let rules: [(String, &str, Option<Vec<&str>>); 3] = [
            (format!("netbadrule{row}"), failing_arn.as_str(), None),
            (format!("netgoodrule{row}"), healthy_arn.as_str(), None),
            (
                format!("netnearrule{row}"),
                healthy_arn.as_str(),
                Some(vec![TASK_CONFIGURATION_FAILURE, STEADY_STATE]),
            ),
        ];
        let mut queues: Vec<String> = Vec::new();
        for (rule, scoped_to, event_names) in &rules {
            let (url, queue_arn) = given_queue(&router, case, rule).await;
            grant_delivery(&router, case, &url, &queue_arn).await;
            let mut pattern = json!({
                "source": [EVENT_SOURCE],
                "detail-type": [SERVICE_ACTION],
                "resources": [scoped_to],
            });
            if let Some(event_names) = event_names {
                pattern["detail"] = json!({ "eventName": event_names });
            }
            given_rule(&router, case, rule, pattern, &queue_arn).await;
            queues.push(url);
        }

        ok(
            &router,
            "CreateCluster",
            json!({ "clusterName": &cluster }),
            case,
        )
        .await;
        let family = format!("netactionfamily{row}");
        let released = register(&router, &family, RELEASED_IMAGE, command, case).await;
        let unreleased = register(&router, &family, UNRELEASED_IMAGE, command, case).await;

        let created_failing = create_service(
            &router,
            case,
            &cluster,
            &failing_service,
            &unreleased,
            &subnets,
            &groups,
        )
        .await;
        let created_healthy = create_service(
            &router,
            case,
            &cluster,
            &healthy_service,
            &released,
            &subnets,
            &groups,
        )
        .await;
        assert_eq!(
            (created_failing.as_str(), created_healthy.as_str()),
            (failing_arn.as_str(), healthy_arn.as_str()),
            "case {case:?}: expected both minted ARNs to be the ones a client predicts"
        );

        // From here the consumer calls Amazon SQS and nothing else, long-polling each queue until
        // the actions it is waiting for have all arrived.
        let mut held: Vec<Vec<Value>> = vec![Vec::new(); queues.len()];
        let deadline = Instant::now() + LOOK_BUDGET;
        loop {
            for (index, url) in queues.iter().enumerate() {
                held[index].extend(drain_waiting(&router, case, url, LONG_POLL_SECONDS).await);
            }
            let settled = holds(&held[0], TASK_CONFIGURATION_FAILURE)
                && held[1..].iter().all(|queue| holds(queue, STEADY_STATE));
            if settled {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected {TASK_CONFIGURATION_FAILURE} on the failing service's \
                 queue and {STEADY_STATE} on both of the healthy service's, got {held:?}"
            );
        }

        for envelope in named(&held[0], TASK_CONFIGURATION_FAILURE) {
            assert_eq!(
                (
                    &envelope["source"],
                    &envelope["detail-type"],
                    &envelope["resources"],
                    &envelope["detail"]["eventType"],
                    &envelope["detail"]["clusterArn"],
                ),
                (
                    &json!(EVENT_SOURCE),
                    &json!(SERVICE_ACTION),
                    &json!([&failing_arn]),
                    &json!(ERROR),
                    &json!(cluster_arn_of(&cluster)),
                ),
                "case {case:?}: expected the failing service's own action, got {envelope}"
            );
            let reason = envelope["detail"]["reason"].as_str().unwrap_or_default();
            assert!(
                reason.starts_with(CANNOT_PULL) && reason.contains(UNRELEASED_IMAGE),
                "case {case:?}: expected detail.reason to begin {CANNOT_PULL:?} and name \
                 {UNRELEASED_IMAGE:?}, got {reason:?}"
            );
        }
        for queue in &held[1..] {
            for envelope in named(queue, STEADY_STATE) {
                assert_eq!(
                    (&envelope["resources"], &envelope["detail"]["eventType"]),
                    (&json!([&healthy_arn]), &json!(INFO)),
                    "case {case:?}: expected the healthy service's own steady state, got \
                     {envelope}"
                );
            }
            assert!(
                !holds(queue, TASK_CONFIGURATION_FAILURE),
                "case {case:?}: a rule scoped to the healthy service must receive no sibling \
                 failure, got {queue:?}"
            );
        }
        assert!(
            !holds(&held[0], STEADY_STATE),
            "case {case:?}: the failing service reaches no steady state, got {:?}",
            held[0]
        );

        // And the action is BACKED by the records Amazon ECS reports for the launches it names:
        // the tasks the failing service lost carry the stop of a task that never started and the
        // very sentence the event's `reason` carried.
        let stopped = ok(
            &router,
            "ListTasks",
            json!({
                "cluster": &cluster,
                "serviceName": &failing_service,
                "desiredStatus": "STOPPED",
            }),
            case,
        )
        .await;
        let arns = list(&stopped, "taskArns", case);
        assert!(
            !arns.is_empty(),
            "case {case:?}: expected the launches the failing service lost to be reported, got \
             {stopped}"
        );
        let described = ok(
            &router,
            "DescribeTasks",
            json!({ "cluster": &cluster, "tasks": arns }),
            case,
        )
        .await;
        for task in list(&described, "tasks", case) {
            assert_eq!(
                task["stopCode"],
                json!(TASK_FAILED_TO_START),
                "case {case:?}: expected the stop of a task that never started, got {task}"
            );
            let reason = task["stoppedReason"].as_str().unwrap_or_default();
            assert!(
                reason.starts_with(CANNOT_PULL) && reason.contains(UNRELEASED_IMAGE),
                "case {case:?}: expected the task's own stoppedReason to begin {CANNOT_PULL:?} \
                 and name {UNRELEASED_IMAGE:?}, got {reason:?}"
            );
        }
    }
}
