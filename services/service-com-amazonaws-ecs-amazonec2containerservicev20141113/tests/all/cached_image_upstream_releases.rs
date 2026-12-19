// SPDX-License-Identifier: CC0-1.0

//! What a pull through cache rule SERVES a launched task, and whose registry it serves it for.
//!
//! The rules under test:
//!
//! * **a pull through cache rule caches the image the UPSTREAM registry serves, so a reference
//!   whose repository or tag that registry publishes no image under caches nothing and the task
//!   that names it never starts** — "A pull through cache rule provides a way to cache images
//!   from an upstream registry source in your Amazon ECR private registry"
//!   (`CreatePullThroughCacheRule`), so what is cached is one upstream release and a reference
//!   that names none of them resolves to no image at all: the task stops with `Task$stopCode`
//!   `TaskFailedToStart` and a `CannotPullContainerError` `stoppedReason` naming the image, with
//!   no `startedAt`, exactly as a reference straight into that upstream registry does;
//! * **a rule belongs to the REGISTRY it was created in** — "The Amazon Web Services account ID
//!   associated with the registry" owns one registry per Region — so a reference into another
//!   Region's registry is covered by nothing and no image of it is cached there, whether that
//!   reference names the registry by the host AWS publishes for it or by the address this
//!   emulator serves it at.
//!
//! Every row drives the operations end to end over one shared engine — the rule and the
//! repositories through Amazon ECR's own API, the execution role the pull is made as through
//! IAM's, and the task through `RunTask` — and reads every value back through `DescribeTasks`
//! and Amazon ECR's `DescribeImages`. The rows differ along what the rules generalise over:
//! which upstream repository is cached, whether the upstream publishes the release asked for,
//! whether it publishes the repository at all, and which Region's registry the reference
//! addresses.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    emulator_with_ecr_and_iam, iam, ok, register_instance, string, ACCOUNT, SIGNED_REGION,
};
use crate::task_lifecycle::container;

/// The cluster every task below runs in.
pub(crate) const CLUSTER: &str = "cachedpulls";

/// The EC2 instance id the cluster's one container instance is registered under.
const CAPACITY_INSTANCE_ID: &str = "i-0c0ffee0c0ffee0c2";

/// The prefix the pull through cache rule below caches under, which every cached reference
/// carries ahead of the upstream repository's own path.
const PREFIX: &str = "mirror";

/// The upstream registry that rule caches from: the public gallery, whose own published
/// releases decide what a cached reference resolves to.
const UPSTREAM_URL: &str = "public.ecr.aws";

/// Another Region's registry, for the rows that address one: a Region of the same partition
/// that is not the Region the requests are signed for.
pub(crate) const OTHER_REGION: &str = "us-east-1";

/// How often a poll re-reads a task.
const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// How long a poll keeps trying before it gives up: the whole run of a standalone task — its
/// start, the work it was placed to do and the stop that follows — with margin for a loaded
/// test machine. Built by `Duration` arithmetic, so no figure here is a cast.
const POLL_BUDGET: Duration =
    service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::CONTAINER_WORK_SPAN
        .saturating_add(
            service_com_amazonaws_ecs_amazonec2containerservicev20141113::state::TRANSITION_SPAN
                .saturating_mul(4),
        )
        .saturating_add(Duration::from_secs(4));

/// `Task$lastStatus` of a task that has stopped.
const STOPPED: &str = "STOPPED";

/// `Task$stopCode` of a task Amazon ECS could not launch the containers of.
pub(crate) const TASK_FAILED_TO_START: &str = "TaskFailedToStart";

/// `Task$stopCode` of a task whose essential container exited — the end of a task that ran.
pub(crate) const ESSENTIAL_CONTAINER_EXITED: &str = "EssentialContainerExited";

/// The error class a container runtime reports a failed image fetch under, which is the fixed
/// part of such a `stoppedReason`.
pub(crate) const CANNOT_PULL: &str = "CannotPullContainerError";

/// The argument vector a row's container runs: a program that ends at once, so the container
/// really exits and a task that RAN is stopped for that exit.
const PROGRAM_THAT_ENDS: [&str; 3] = ["sh", "-c", "exit 0"];

/// What a row expects of the task it launched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The upstream release was cached, so the task ran and then ended.
    Ran,
    /// Nothing was cached for the reference, so the task never started.
    FailedToStart,
}

/// One row of the table: the reference a revision's container runs, and the terminal record the
/// task it places must reach.
pub(crate) struct Row {
    pub(crate) case: &'static str,
    pub(crate) family: &'static str,
    pub(crate) image: String,
    pub(crate) expected: Outcome,
}

/// One launched task, waiting to be read back.
pub(crate) struct Launched {
    pub(crate) case: &'static str,
    pub(crate) image: String,
    pub(crate) task_arn: String,
    pub(crate) expected: Outcome,
}

/// An image reference naming the path `path` of this account's registry in `region`, in the
/// spelling the Amazon ECR User Guide gives for a pull:
/// `<account>.dkr.ecr.<region>.amazonaws.com/<path>`.
fn ecr_image(region: &str, path: &str) -> String {
    format!("{ACCOUNT}.dkr.ecr.{region}.amazonaws.com/{path}")
}

/// A reference into the cache repository the rule covers for the upstream repository `path`,
/// under `tag`, in `region`.
fn cached_image(region: &str, path: &str, tag: &str) -> String {
    ecr_image(region, &format!("{PREFIX}/{path}:{tag}"))
}

/// One `awsJson1_1` call to Amazon ECR signed for `region`, which must be answered — the one
/// place such a call is built here, so the home Region's registry and another Region's are
/// addressed exactly the same way.
pub(crate) async fn ecr_in(
    router: &MultiServiceRouter,
    region: &str,
    operation: &str,
    body: Value,
) -> Value {
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header(
            "x-amz-target",
            format!("AmazonEC2ContainerRegistry_V20150921.{operation}"),
        )
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDECSTEST/20260101/{region}\
                 /ecr/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    let parsed: Value = if payload.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&payload).unwrap_or_else(|_| {
            json!({ "__unparsed": String::from_utf8_lossy(&payload).to_string() })
        })
    };
    assert_eq!(
        status, 200,
        "case {operation:?} in {region:?}: expected HTTP 200, got {status} with {parsed}"
    );
    parsed
}

/// Create the cluster the tasks below run in, with ONE container instance registered into it:
/// "The EC2 launch type runs your tasks on Amazon EC2 instances registered to your cluster".
pub(crate) async fn cluster(router: &MultiServiceRouter) {
    ok(router, "CreateCluster", json!({ "clusterName": CLUSTER }), "cluster").await;
    register_instance(router, CLUSTER, CAPACITY_INSTANCE_ID, "capacity").await;
}

/// Create the execution role Amazon ECS pulls as, through IAM's own API, carrying an inline
/// document that allows the two calls a pull of a private image makes — and answer its ARN.
pub(crate) async fn execution_role(router: &MultiServiceRouter) -> String {
    let trust = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Principal": { "Service": "ecs-tasks.amazonaws.com" },
            "Action": "sts:AssumeRole",
        }]
    })
    .to_string();
    iam(
        router,
        "CreateRole",
        &[
            ("RoleName", "cachedpull".to_string()),
            ("AssumeRolePolicyDocument", trust),
        ],
        "role",
    )
    .await;
    let grant = json!({
        "Version": "2012-10-17",
        "Statement": [{
            "Effect": "Allow",
            "Action": ["ecr:GetAuthorizationToken", "ecr:BatchGetImage"],
            "Resource": "*",
        }],
    })
    .to_string();
    iam(
        router,
        "PutRolePolicy",
        &[
            ("RoleName", "cachedpull".to_string()),
            ("PolicyName", "inline".to_string()),
            ("PolicyDocument", grant),
        ],
        "role",
    )
    .await;
    format!("arn:aws:iam::{ACCOUNT}:role/cachedpull")
}

/// Register one revision of `family` running `image` as `execution_role`, and run one task of
/// it — answering the task's ARN.
pub(crate) async fn run(
    router: &MultiServiceRouter,
    family: &str,
    image: &str,
    execution_role: &str,
    case: &str,
) -> String {
    let mut app = container("app", image);
    app["command"] = json!(PROGRAM_THAT_ENDS);
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "containerDefinitions": [app],
            "executionRoleArn": execution_role,
        }),
        case,
    )
    .await;
    let body = ok(
        router,
        "RunTask",
        json!({ "cluster": CLUSTER, "taskDefinition": family }),
        case,
    )
    .await;
    let tasks = body["tasks"].as_array().cloned().unwrap_or_default();
    let task = tasks
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected RunTask to place one task, got {body}"));
    string(task, "taskArn", case)
}

/// Poll one task until it reaches the terminal `STOPPED` status, and answer the record it
/// stopped as.
pub(crate) async fn stopped(router: &MultiServiceRouter, task_arn: &str, case: &str) -> Value {
    let deadline = Instant::now() + POLL_BUDGET;
    loop {
        let body = ok(
            router,
            "DescribeTasks",
            json!({ "cluster": CLUSTER, "tasks": [task_arn] }),
            case,
        )
        .await;
        let task = body["tasks"]
            .as_array()
            .and_then(|tasks| tasks.first().cloned())
            .unwrap_or_else(|| panic!("case {case:?}: expected one task back, got {body}"));
        if string(&task, "lastStatus", case) == STOPPED {
            return task;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the task to reach {STOPPED}, it was still {:?}: {task}",
            string(&task, "lastStatus", case)
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn a_cached_pull_serves_the_upstream_release_its_own_registry_holds() {
    let router = emulator_with_ecr_and_iam();
    cluster(&router).await;
    let role = execution_role(&router).await;

    // The rule, created in the Region the tasks run in — and the SAME prefix in another
    // Region's registry is left without one, which is what makes the cross-Region rows about
    // the registry the reference addresses rather than about the prefix.
    ecr_in(
        &router,
        SIGNED_REGION,
        "CreatePullThroughCacheRule",
        json!({
            "ecrRepositoryPrefix": PREFIX,
            "upstreamRegistryUrl": UPSTREAM_URL,
        }),
    )
    .await;

    let rows = vec![
        Row {
            case: "a release the upstream publishes, cached on this pull",
            family: "cachedrelease",
            image: cached_image(SIGNED_REGION, "amazonlinux/amazonlinux", "2023"),
            expected: Outcome::Ran,
        },
        Row {
            case: "another build of that release, which the same listing publishes",
            family: "cachedvariant",
            image: cached_image(SIGNED_REGION, "amazonlinux/amazonlinux", "2023-minimal"),
            expected: Outcome::Ran,
        },
        Row {
            case: "a release of another upstream repository",
            family: "cachedother",
            image: cached_image(SIGNED_REGION, "docker/library/busybox", "1.36"),
            expected: Outcome::Ran,
        },
        Row {
            case: "a tag the upstream repository publishes no release under",
            family: "cachedunreleased",
            image: cached_image(SIGNED_REGION, "amazonlinux/amazonlinux", "no-such-build"),
            expected: Outcome::FailedToStart,
        },
        Row {
            case: "a tag the other upstream repository publishes no release under",
            family: "cachedotherunreleased",
            image: cached_image(SIGNED_REGION, "docker/library/busybox", "no-such-release"),
            expected: Outcome::FailedToStart,
        },
        Row {
            case: "a repository the upstream registry publishes none of",
            family: "cachedunpublished",
            image: cached_image(SIGNED_REGION, "docker/library/no-such-official-image", "1"),
            expected: Outcome::FailedToStart,
        },
        Row {
            case: "the same covered reference in another Region's registry, which holds no rule",
            family: "cachedotherregion",
            image: cached_image(OTHER_REGION, "amazonlinux/amazonlinux", "2023"),
            expected: Outcome::FailedToStart,
        },
    ];

    // Every row is launched first and read back afterwards, so the spans the clock owes each
    // task run together rather than one after another.
    let mut launched: Vec<Launched> = Vec::new();
    for row in &rows {
        let task_arn = run(&router, row.family, &row.image, &role, row.case).await;
        launched.push(Launched {
            case: row.case,
            image: row.image.clone(),
            task_arn,
            expected: row.expected,
        });
    }

    for Launched {
        case,
        image,
        task_arn,
        expected,
    } in &launched
    {
        let case = *case;
        let task = stopped(&router, task_arn, case).await;
        let stop_code = string(&task, "stopCode", case);
        match expected {
            Outcome::Ran => {
                assert_eq!(
                    stop_code, ESSENTIAL_CONTAINER_EXITED,
                    "case {case:?}: expected a task that pulled {image} to end with \
                     {ESSENTIAL_CONTAINER_EXITED}, got {task}"
                );
                assert!(
                    !task["startedAt"].is_null(),
                    "case {case:?}: expected a startedAt on a task that ran, got {task}"
                );
            }
            Outcome::FailedToStart => {
                assert_eq!(
                    stop_code, TASK_FAILED_TO_START,
                    "case {case:?}: expected a task that could not pull {image} to stop with \
                     {TASK_FAILED_TO_START}, got {task}"
                );
                let reason = string(&task, "stoppedReason", case);
                assert!(
                    reason.contains(CANNOT_PULL),
                    "case {case:?}: expected the stoppedReason to report {CANNOT_PULL}, got \
                     {reason:?}"
                );
                assert!(
                    reason.contains(image.as_str()),
                    "case {case:?}: expected the stoppedReason to name the image {image}, got \
                     {reason:?}"
                );
                assert!(
                    task["startedAt"].is_null(),
                    "case {case:?}: expected no startedAt on a task that never ran, got {task}"
                );
            }
        }
    }

    // What the REGISTRY holds after those pulls, read back through its own report: the cache
    // repository of a release the upstream publishes holds that release, under the tag that was
    // pulled — and a repository a pull resolved to nothing was never created at all, in either
    // Region.
    let case = "the registry's own record of the imports";
    let cached = ecr_in(
        &router,
        SIGNED_REGION,
        "DescribeImages",
        json!({ "repositoryName": format!("{PREFIX}/amazonlinux/amazonlinux") }),
    )
    .await;
    let tags: Vec<String> = cached["imageDetails"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .flat_map(|detail| detail["imageTags"].as_array().cloned().unwrap_or_default())
        .filter_map(|tag| tag.as_str().map(str::to_string))
        .collect();
    assert!(
        tags.iter().any(|tag| tag == "2023") && !tags.iter().any(|tag| tag == "no-such-build"),
        "case {case:?}: expected the cache repository to hold the published release alone, got \
         {tags:?}"
    );
    for (region, repository) in [
        (
            SIGNED_REGION,
            format!("{PREFIX}/docker/library/no-such-official-image"),
        ),
        (
            OTHER_REGION,
            format!("{PREFIX}/amazonlinux/amazonlinux"),
        ),
    ] {
        let listed = ecr_in(&router, region, "DescribeRepositories", json!({})).await;
        let names: Vec<String> = listed["repositories"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .map(|held| string(held, "repositoryName", case))
            .collect();
        assert!(
            !names.iter().any(|name| name == &repository),
            "case {case:?}: expected no cache repository for {repository:?} in {region:?}, got \
             {names:?}"
        );
    }
}
