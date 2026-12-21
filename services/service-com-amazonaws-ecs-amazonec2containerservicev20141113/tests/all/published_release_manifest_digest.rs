// SPDX-License-Identifier: CC0-1.0

//! The digest a container reports for an image the gallery PUBLISHES a manifest digest of,
//! driven end to end over the shared wire harness in [`crate::ecs_wire`].
//!
//! The rule under test: **`Container$imageDigest` is "The container image manifest digest", so
//! a container reports the digest of the manifest the registry resolved its reference to — a
//! property of the RESOLVED IMAGE and of nothing else, so for a release whose published digest
//! this emulator holds
//! ([`::service_com_amazonaws_ecrpublic_spencerfrontendservice::state::published_images`]) every
//! container of that release reports that published digest, whichever spelling its reference
//! carries, on every read and in every task, while a container of any OTHER release reports
//! that release's own digest instead.**
//!
//! [`crate::published_image_digest`] asks the general question of the same member — one release,
//! one digest, distinct between releases, and none for an image no registry here resolved. This
//! suite pins the value for the release whose digest the publisher states, which is the half no
//! derivation can answer: the image's manifest is published by its publisher and no registry
//! this emulator serves holds it.
//!
//! The rows differ along what the rule generalises over: WHICH release the reference names (the
//! one a published digest is held for, another release of that same repository, a release of
//! another repository), and HOW the reference spells the registry that serves it (no host at
//! all with and without a tag, the mirrored namespace written out, the registry the images are
//! mirrored from, the gallery alias that mirrors them).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::ecs_wire::{
    awsvpc_network_configuration, create_cluster, is_sha256_digest, list, ok, poll_until, service,
    string,
};

/// The cluster every task below runs in.
const CLUSTER: &str = "releasedigest";

/// `Task$lastStatus` of a task whose containers are running, which is after its images were
/// fetched.
const RUNNING: &str = "RUNNING";

/// A program that keeps the container up for as long as its task lives, so every row's task
/// settles the same way whatever the image it ran declares as its own program.
const STAYS_UP: [&str; 3] = ["sh", "-c", "while true; do sleep 1; done"];

/// The digest the gallery publishes for the release the rows below name, written out here
/// rather than read from the emulator, so the expectation is stated independently of what the
/// code under test computes.
const PUBLISHED: &str = "sha256:a46257e06c82ad85242d0d38077d0a52d9896389ca60a1a59d3463db586e5fa4";

/// One row: the reference a revision runs, and whether it names the release the published
/// digest above belongs to.
struct Row {
    case: &'static str,
    family: &'static str,
    image: &'static str,
    published: bool,
}

/// The rows, each its own revision in the one cluster.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "the published release, named by the bare repository and tag",
            family: "releasedigestbare",
            image: "busybox:latest",
            published: true,
        },
        Row {
            case: "the same release through a reference that names no tag at all",
            family: "releasedigestnotag",
            image: "busybox",
            published: true,
        },
        Row {
            case: "the same release under the namespace the mirrored images live in",
            family: "releasedigestnamespaced",
            image: "library/busybox:latest",
            published: true,
        },
        Row {
            case: "the same release under the registry the gallery mirrors it from",
            family: "releasedigesthosted",
            image: "docker.io/library/busybox:latest",
            published: true,
        },
        Row {
            case: "the same release through the gallery alias that mirrors it",
            family: "releasedigestalias",
            image: "public.ecr.aws/docker/library/busybox:latest",
            published: true,
        },
        Row {
            case: "another release of that same repository",
            family: "releasedigestotherrelease",
            image: "busybox:1.36",
            published: false,
        },
        Row {
            case: "a release of another mirrored repository",
            family: "releasedigestotherrepository",
            image: "nginx:latest",
            published: false,
        },
    ]
}

/// Register one Fargate-compatible `awsvpc` revision of `family` running `image`.
async fn register(router: &MultiServiceRouter, family: &str, image: &str, case: &str) {
    ok(
        router,
        "RegisterTaskDefinition",
        json!({
            "family": family,
            "networkMode": "awsvpc",
            "cpu": "256",
            "memory": "512",
            "requiresCompatibilities": ["FARGATE"],
            "containerDefinitions": [{
                "name": "app",
                "image": image,
                "memory": 128,
                "essential": true,
                "command": STAYS_UP,
            }],
        }),
        case,
    )
    .await;
}

/// Run one task of `family` and answer its ARN.
async fn run(router: &MultiServiceRouter, family: &str, case: &str) -> String {
    let body = ok(
        router,
        "RunTask",
        json!({
            "cluster": CLUSTER,
            "taskDefinition": family,
            "launchType": "FARGATE",
            "count": 1,
            "networkConfiguration": awsvpc_network_configuration(),
        }),
        case,
    )
    .await;
    let tasks = list(&body, "tasks", case);
    let task = tasks
        .first()
        .unwrap_or_else(|| panic!("case {case:?}: expected RunTask to place one task, got {body}"));
    string(task, "taskArn", case)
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
        .unwrap_or_else(|| panic!("case {case:?}: expected one task back, got {body}"))
}

/// The `imageDigest` the one container of `task_arn` reports once its containers are RUNNING,
/// which is after their images were fetched.
async fn running_container_digest(
    router: &MultiServiceRouter,
    task_arn: &str,
    case: &str,
) -> String {
    let task = poll_until(
        case,
        "the task to reach RUNNING, which is after its image was fetched",
        || describe_task(router, task_arn, case),
        |task| task["lastStatus"] == json!(RUNNING),
    )
    .await;
    let containers = list(&task, "containers", case);
    let container = containers
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected the one container, got {task}"));
    string(&container, "imageDigest", case)
}

#[tokio::test]
async fn a_container_reports_the_digest_the_gallery_publishes_for_the_release_it_ran() {
    let router = service();
    create_cluster(&router, CLUSTER, "published release digest").await;

    let rows = rows();
    for row in &rows {
        register(&router, row.family, row.image, row.case).await;
    }
    // Every task is placed first and read afterwards: each settles on its own clock, so the
    // whole table costs one start rather than one per row.
    let mut placed = Vec::new();
    for row in &rows {
        placed.push(run(&router, row.family, row.case).await);
    }
    // A SECOND task of the first row's revision: the digest belongs to the resolved image, so
    // two tasks of one image report one digest.
    let second_task = run(&router, rows[0].family, "a second task of the published release").await;

    for (row, task_arn) in rows.iter().zip(&placed) {
        let case = row.case;
        let digest = running_container_digest(&router, task_arn, case).await;
        assert!(
            is_sha256_digest(&digest),
            "case {case:?}: expected the sha256 manifest digest of {}, got {digest:?}",
            row.image
        );
        if row.published {
            assert_eq!(
                digest, PUBLISHED,
                "case {case:?}: expected {} to report the digest the gallery publishes for that \
                 release, got {digest:?}",
                row.image
            );
        } else {
            assert_ne!(
                digest, PUBLISHED,
                "case {case:?}: expected {} to report its OWN release's digest rather than \
                 another release's, got {digest:?}",
                row.image
            );
        }
        // A read reports: the same container read again carries the same digest.
        let again = running_container_digest(&router, task_arn, case).await;
        assert_eq!(
            again, digest,
            "case {case:?}: expected the digest of {} to be the same on a second read, got \
             {again:?} against {digest:?}",
            row.image
        );
    }

    let case = "a second task of the published release";
    let digest = running_container_digest(&router, &second_task, case).await;
    assert_eq!(
        digest, PUBLISHED,
        "case {case:?}: expected another task of {} to report the same published digest, got \
         {digest:?}",
        rows[0].image
    );
}
