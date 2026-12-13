// SPDX-License-Identifier: CC0-1.0

//! The program of a container that STARTS while this emulator is already performing as many
//! container programs as it performs at once.
//!
//! RULE under test: **a task that reaches `RUNNING` is a task whose containers are running** —
//! "if the `essential` parameter of a container is marked as `true`, and that container fails or
//! stops for any reason, all other containers that are part of the task are stopped"
//! (`ContainerDefinition$essential`) is stated of a container whose program RAN, and
//! `Container$exitCode` is "the exit code returned from the container", so the program a
//! container's launch names is performed and the status it ended with is what the container
//! reports. How many programs this emulator performs AT ONCE is its own ceiling
//! (`state::MAX_CONTAINER_RUNS`), and a ceiling is a bound on the work in flight rather than a
//! rule about which task gets to run: the room for a container that has just started comes from
//! the run that has been going LONGEST, which then reports no status of its own and says so
//! (`state::RECLAIMED_RUN_DETAIL`, carried on `Container$reason` — "a short (1024 max characters)
//! human-readable string to provide additional details about a running or stopped container").
//!
//! Why it matters: the program of a task a SERVICE maintains never ends on its own — a service
//! "runs and maintains your desired number of tasks from a specified task definition"
//! (`CreateService`) — so such a run holds its place for as long as its task is there. A ceiling
//! that denied the NEWEST container its program instead would leave every task placed after a
//! handful of long-lived ones reporting `RUNNING`, with its log stream created and its metric
//! series silent, and nothing for a client to tell that from a workload that published nothing:
//! the control plane would report a healthy publisher that publishes nothing for the rest of the
//! process's life.
//!
//! The rows differ along what the rule generalises over: how many runs are already going when the
//! row's task is placed (none, and the ceiling's worth of programs that never end), and how many
//! containers that task places (one, and two — so the room for a task of several containers comes
//! from several runs, and never from a container of the task itself).
//!
//! Nothing here reaches into a state struct: the cluster and its capacity, the revisions and the
//! launches go through the ECS front door, the task role through IAM's own `CreateRole` and
//! `PutRolePolicy`, and every value asserted is read back through `DescribeTasks` and CloudWatch's
//! own `GetMetricStatistics`. Every wait polls for its CONDITION until a generous deadline passes,
//! and nothing asserts how long anything took.

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::{
    MAX_CONTAINER_RUNS, RECLAIMED_RUN_DETAIL,
};

use crate::ecs_wire::{container_of, iam, list, ok, register_instance, string, ACCOUNT, SIGNED_REGION};

/// The cluster every launch below runs in.
const CLUSTER: &str = "runceiling";

/// The image every container starts from: the official AWS CLI image, which is what a workload
/// whose program is a sequence of `aws` commands is routinely built on.
const IMAGE: &str = "public.ecr.aws/aws-cli/aws-cli:2.36.44";

/// The task role every revision names, whose session the programs' calls are signed with, and the
/// principal Amazon ECS assumes it as.
const TASK_ROLE: &str = "runCeilingTaskRole";
const ECS_TASKS_PRINCIPAL: &str = "ecs-tasks.amazonaws.com";
const ASSUME_ROLE: &str = "sts:AssumeRole";

/// How much memory one container reserves. Small, so the ceiling's worth of them fits on the
/// capacity the cluster registers below.
const CONTAINER_MEMORY: i64 = 64;

/// How many container instances the cluster registers, and the EC2 instance id each is registered
/// under.
const CAPACITY_INSTANCES: usize = 2;
const CAPACITY_INSTANCE_IDS: [&str; CAPACITY_INSTANCES] =
    ["i-0aaaaaaaaaaaaaaa1", "i-0aaaaaaaaaaaaaaa2"];

/// The family the runs that FILL the ceiling are placed from, and how many of them one `RunTask`
/// places ("count" is capped at 10 by `RunTask`).
const HELD_FAMILY: &str = "runceilingheld";
const HELD_PER_LAUNCH: usize = 8;

/// The namespace the programs publish into, the metric they publish, and the dimension that tells
/// one program's publish from another's.
const NAMESPACE: &str = "flint/runceiling";
const METRIC: &str = "Ran";
const COMPONENT_DIMENSION: &str = "Component";

/// The component the runs that fill the ceiling publish under.
const HELD_COMPONENT: &str = "held";

/// The period a metric read aggregates into and the span it reads around the publish — both
/// generous, so a read is never a race with the clock.
const PERIOD_SECS: i64 = 60;
const WINDOW_SECS: i64 = 300;

/// How often a poll re-reads the emulator, and how long it keeps looking. The deadline is here
/// only so a program that never runs fails the test instead of hanging it.
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const POLL_BUDGET: Duration = Duration::from_secs(60);

/// One container of a row's task: the name it carries and the status its program ends with.
struct Container {
    name: &'static str,
    exit_code: i64,
}

/// One row: the task it places, and whether the ceiling is already full of programs that never end
/// when it is placed.
struct Row {
    case: &'static str,
    family: &'static str,
    /// Whether every run this emulator performs at once is already going — of programs that never
    /// end — when this row's task is placed.
    ceiling_full: bool,
    /// The containers the task places, each publishing under its own component dimension.
    containers: &'static [Container],
}

/// The rows, in the order they are placed: the control first, while nothing else is running, and
/// then the two placed against a FULL ceiling.
const ROWS: &[Row] = &[
    Row {
        case: "a task placed while nothing else is running",
        family: "runceilingfree",
        ceiling_full: false,
        containers: &[Container {
            name: "freerunner",
            exit_code: 7,
        }],
    },
    Row {
        case: "a task placed while every run this emulator performs at once is going",
        family: "runceilingfull",
        ceiling_full: true,
        containers: &[Container {
            name: "fullrunner",
            exit_code: 9,
        }],
    },
    Row {
        case: "a task of TWO containers placed against the same full ceiling",
        family: "runceilingpair",
        ceiling_full: true,
        containers: &[
            Container {
                name: "pairfirst",
                exit_code: 11,
            },
            Container {
                name: "pairsecond",
                exit_code: 13,
            },
        ],
    },
];

/// A router carrying Amazon ECS and the services a container's program reaches through the CLI its
/// session provides, over ONE shared engine: IAM and the token service, which hold the task role
/// and mint the session its calls are signed with, and CloudWatch, which the programs publish to.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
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
        service_com_amazonaws_sts_awssecuritytokenservicev20110615::EmulatedService::new(
            Arc::clone(&engine),
        ),
    );
    router.register_service(
        service_com_amazonaws_cloudwatch_graniteserviceversion20100801::EmulatedService::new(engine),
    );
    router
}

/// One `x-amz-json-1.0` CloudWatch call, the way a client makes it, answered with its parsed body.
async fn cloudwatch(router: &MultiServiceRouter, operation: &str, body: Value, case: &str) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("monitoring.{SIGNED_REGION}.amazonaws.com"))
        .header("content-type", "application/x-amz-json-1.0")
        .header(
            "x-amz-target",
            format!("GraniteServiceVersion20100801.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDECSTEST/20260101/{SIGNED_REGION}\
                 /monitoring/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(body.to_string()))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = serde_json::from_slice(&payload)
        .unwrap_or_else(|_| json!({ "__unparsed": String::from_utf8_lossy(&payload) }));
    assert_eq!(
        status, 200,
        "case {case:?}: cloudwatch {operation} must answer 200, got {status} with {parsed}"
    );
    parsed
}

/// Create the task role through IAM's OWN API, with a trust policy that lets Amazon ECS assume it
/// and the publish as its one inline policy, and answer its ARN.
async fn create_task_role(router: &MultiServiceRouter, case: &str) -> String {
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
            ("RoleName", TASK_ROLE.to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
        case,
    )
    .await;
    let document = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["cloudwatch:PutMetricData"],
            "Resource": "*",
        }],
    })
    .to_string();
    iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", TASK_ROLE.to_string()),
            ("PolicyName", "publish".to_string()),
            ("PolicyDocument", document),
        ],
        case,
    )
    .await;
    format!("arn:aws:iam::{ACCOUNT}:role/{TASK_ROLE}")
}

/// The publish one program makes: one observation under the component dimension `component`.
fn publish(component: &str) -> String {
    format!(
        "aws cloudwatch put-metric-data --namespace {NAMESPACE} --metric-name {METRIC} \
         --value 1 --unit Count --dimensions {COMPONENT_DIMENSION}={component} --no-cli-pager"
    )
}

/// The program a container that FILLS the ceiling runs: it publishes that it is running and then
/// waits with no end of its own, the way the workload of a task a service maintains does.
fn held_program() -> String {
    format!("{}; sleep infinity", publish(HELD_COMPONENT))
}

/// The program one of a row's containers runs: it publishes under its own component and ends with
/// the status that container's row states.
fn row_program(container: &Container) -> String {
    format!(
        "{}; exit {}",
        publish(container.name),
        container.exit_code
    )
}

/// Register one revision of `family` whose containers run `programs` through a shell, as the task
/// role.
async fn register(
    router: &MultiServiceRouter,
    family: &str,
    task_role: &str,
    programs: &[(&str, String)],
    case: &str,
) {
    let containers: Vec<Value> = programs
        .iter()
        .map(|(name, program)| {
            json!({
                "name": name,
                "image": IMAGE,
                "memory": CONTAINER_MEMORY,
                "essential": true,
                "entryPoint": ["sh", "-c"],
                "command": [program],
            })
        })
        .collect();
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "taskRoleArn": task_role,
            "containerDefinitions": containers,
        }),
        case,
    )
    .await;
}

/// `RunTask` `count` tasks of `family`, and answer their ARNs.
async fn run_tasks(
    router: &MultiServiceRouter,
    family: &str,
    count: usize,
    case: &str,
) -> Vec<String> {
    let body = ok(
        router,
        "RunTask",
        json!({ "cluster": CLUSTER, "taskDefinition": family, "count": count }),
        case,
    )
    .await;
    let placed = list(&body, "tasks", case);
    assert_eq!(
        placed.len(),
        count,
        "case {case:?}: expected {count} tasks placed, got {body}"
    );
    placed
        .iter()
        .map(|task| string(task, "taskArn", case))
        .collect()
}

/// The instant this run reads the clock at, in whole seconds since the epoch.
fn now_secs() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
    )
    .unwrap_or_default()
}

/// How many observations the component `component` has published, as CloudWatch's own read of the
/// window around now reports them.
async fn published(router: &MultiServiceRouter, component: &str, case: &str) -> f64 {
    let at = now_secs();
    let read = cloudwatch(
        router,
        "GetMetricStatistics",
        json!({
            "Namespace": NAMESPACE,
            "MetricName": METRIC,
            "Dimensions": [{ "Name": COMPONENT_DIMENSION, "Value": component }],
            "StartTime": at - WINDOW_SECS,
            "EndTime": at + PERIOD_SECS,
            "Period": PERIOD_SECS,
            "Statistics": ["Sum"],
        }),
        case,
    )
    .await;
    read["Datapoints"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|datapoint| datapoint["Sum"].as_f64())
        .sum()
}

/// Read the published count of `component` again until it reaches `wanted`, and answer what it last
/// read: the publish is the side effect of a program really running, so this is what says the
/// programs are going.
async fn published_until(
    router: &MultiServiceRouter,
    component: &str,
    wanted: f64,
    case: &str,
) -> f64 {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let held = published(router, component, case).await;
        if held >= wanted {
            return held;
        }
        if Instant::now() >= deadline {
            return held;
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Fill the ceiling: place [`MAX_CONTAINER_RUNS`] tasks whose programs publish once and then wait
/// with no end of their own, and answer their ARNs once every one of them has published — so every
/// run this emulator performs at once is going when the caller places its own task.
async fn fill_the_ceiling(router: &MultiServiceRouter, case: &str) -> Vec<String> {
    let mut held = Vec::new();
    while held.len() < MAX_CONTAINER_RUNS {
        let count = HELD_PER_LAUNCH.min(MAX_CONTAINER_RUNS - held.len());
        held.extend(run_tasks(router, HELD_FAMILY, count, case).await);
    }
    let publishes = published_until(router, HELD_COMPONENT, held.len() as f64, case).await;
    assert!(
        publishes >= held.len() as f64,
        "case {case:?}: expected every one of the {} runs that fill the ceiling to publish, \
         got {publishes}",
        held.len()
    );
    held
}

/// Read one task again until its `lastStatus` is `STOPPED`, and answer it: a standalone task is
/// stopped once the essential container it was placed to run has exited, which is what makes that
/// container's program certainly over.
async fn stopped_task(router: &MultiServiceRouter, arn: &str, case: &str) -> Value {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let body = ok(
            router,
            "DescribeTasks",
            json!({ "cluster": CLUSTER, "tasks": [arn] }),
            case,
        )
        .await;
        let task = list(&body, "tasks", case)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case:?}: expected the task back, got {body}"));
        if string(&task, "lastStatus", case) == "STOPPED" {
            return task;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the task to stop once its program ended, last read {task}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// How many of the tasks `arns` names hold a container reporting that its run was given up to make
/// room for a container that started later.
async fn given_up(router: &MultiServiceRouter, arns: &[String], case: &str) -> usize {
    let body = ok(
        router,
        "DescribeTasks",
        json!({ "cluster": CLUSTER, "tasks": arns }),
        case,
    )
    .await;
    list(&body, "tasks", case)
        .iter()
        .filter(|task| {
            task["containers"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|container| container["reason"].as_str() == Some(RECLAIMED_RUN_DETAIL))
        })
        .count()
}

#[tokio::test]
async fn a_task_that_reaches_running_runs_its_containers_programs_at_the_run_ceiling() {
    let setup = "the cluster the ceiling rows run in";
    let router = emulator();
    crate::ecs_wire::create_cluster(&router, CLUSTER, setup).await;
    for instance in CAPACITY_INSTANCE_IDS {
        register_instance(&router, CLUSTER, instance, setup).await;
    }
    let task_role = create_task_role(&router, setup).await;
    register(
        &router,
        HELD_FAMILY,
        &task_role,
        &[("held", held_program())],
        setup,
    )
    .await;

    let mut held: Vec<String> = Vec::new();
    // How many containers have been started against the FULL ceiling so far, which is how many
    // runs the emulator has had to give up to make room for them.
    let mut started_against_the_ceiling = 0;
    for row in ROWS {
        if row.ceiling_full && held.is_empty() {
            held = fill_the_ceiling(&router, row.case).await;
        }
        let programs: Vec<(&str, String)> = row
            .containers
            .iter()
            .map(|container| (container.name, row_program(container)))
            .collect();
        register(&router, row.family, &task_role, &programs, row.case).await;
        let arns = run_tasks(&router, row.family, 1, row.case).await;
        let arn = arns.first().cloned().unwrap_or_default();
        let task = stopped_task(&router, &arn, row.case).await;
        for container in row.containers {
            // The program RAN: the status it ended with is what its container reports...
            let reported = container_of(&task, container.name, row.case);
            assert_eq!(
                reported["exitCode"].as_i64(),
                Some(container.exit_code),
                "case {:?}: expected {:?} to report the status its program ended with \
                 ({}), got {reported}",
                row.case,
                container.name,
                container.exit_code
            );
            // ...and the call its program made really reached the service it named.
            let publishes = published_until(&router, container.name, 1.0, row.case).await;
            assert!(
                (publishes - 1.0).abs() < f64::EPSILON,
                "case {:?}: expected the one observation {:?} published to be readable, \
                 got {publishes}",
                row.case,
                container.name
            );
        }
        if row.ceiling_full {
            let before = started_against_the_ceiling;
            started_against_the_ceiling += row.containers.len();
            // The room came from the runs that had been going longest, and each of them says so
            // rather than leaving its container looking like one that produced nothing. How MANY
            // were needed is what the ceiling had left: a row's own programs end, so the places
            // they held are free again for the row after it, and never more than one run is given
            // up per container started against the ceiling.
            let reclaimed = given_up(&router, &held, row.case).await;
            assert!(
                reclaimed > before && reclaimed <= started_against_the_ceiling,
                "case {:?}: expected between {} and {started_against_the_ceiling} of the runs \
                 filling the ceiling to have been given up, got {reclaimed}",
                row.case,
                before + 1
            );
        }
    }
}
