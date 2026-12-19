// SPDX-License-Identifier: CC0-1.0

//! A managed node group's post-create lifecycle CONVERGES, in the assembled emulator the
//! production binary mounts.
//!
//! RULE under test: every status a managed node group's lifecycle passes through is
//! TRANSIENT — the clock owes the terminal one, and a client that keeps reading reaches it.
//! `CreateNodegroup` leaves the node group `CREATING` and it becomes `ACTIVE`;
//! `UpdateNodegroupConfig` returns an `Update`, leaves the node group `UPDATING` and the
//! update `InProgress`, and the node group returns to `ACTIVE` carrying the NEW
//! `scalingConfig` while the update reports `Successful`; `DeleteNodegroup` leaves it
//! `DELETING` and `DescribeNodegroup` is then refused `ResourceNotFoundException` (HTTP
//! 404), after which the cluster that held it can itself be deleted and stops being
//! readable. Nothing sleeps for a due instant inside the emulator, so each step is POLLED
//! until the condition holds, with a generous deadline.
//!
//! This suite lives here rather than in the EKS crate because the lifecycle it drives
//! crosses services: the node group's capacity is created in Amazon EC2 Auto Scaling and
//! Amazon EC2 and released there again, which only the assembled router mounts — the one
//! difference between this flow and the EKS crate's own in-process cover of the same rule.
//! The scale step is the one a client's `eks wait nodegroup-active` blocks on, and the
//! delete step the one a teardown blocks on, so both are driven here end to end.
//!
//! The SECOND rule, on the same lifecycle: what the node group converges ON is BACKED by
//! the service that owns its capacity. A managed node group IS an Auto Scaling group, so
//! every size the node group reports is a size that group is really set to, and the nodes
//! its cluster's Kubernetes API reports are the instances that group really holds — at the
//! size it was created with and at every size it is changed to, and without the nodes
//! leaving the cluster while a change it "continues to function during" runs.
//!
//! The harness is the test crate's own (`eks_wire`).

use std::sync::Arc;

use aws_emulator_router::{build_router, InMemoryEngine};
use smithy_server_runtime::MultiServiceRouter;

use crate::eks_service_endpoints::{k8s, read_until};
use crate::eks_stack_deployed_nodegroup_pulls_its_cached_image::ready_nodes;
use crate::eks_wire::{autoscaling, cluster_body, ec2, eks, role_arn, Answer};
use crate::query_wire::{element, elements, opt_element};

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

// How often a clock-owed read is looked at again, and for how long in all, is the crate's
// own: every wait here goes through `crate::eks_service_endpoints::read_until`, which looks
// again ON the runtime the estate is served by rather than by parking the thread that drives
// it, with a deadline far above every span this service owes.

#[test]
fn a_node_group_scales_and_is_torn_down_to_a_not_found() {
    std::thread::Builder::new()
        .name("eks-nodegroup-lifecycle".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            // The estate this drives opens sockets and waits for instants of its own — the
            // cluster's API server address, a launched instance's telemetry — so the runtime
            // it is served on carries the IO and the timers that work needs, exactly as the
            // second test of this suite does.
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_io()
                .enable_time()
                .build()
                .expect("a current-thread runtime");

            // The account's own default subnets, read from EC2 rather than invented.
            let defaults = ec2(
                &router,
                &runtime,
                "DescribeSubnets",
                &[
                    ("Filter.1.Name", "default-for-az"),
                    ("Filter.1.Value.1", "true"),
                ],
            );
            assert_eq!(
                defaults.status, 200,
                "setup: DescribeSubnets must succeed, got {defaults:?}"
            );
            let available = elements(&defaults.text, "subnetId");
            assert!(
                available.len() >= 2,
                "setup: the account must have default subnets, got {available:?}"
            );
            let subnets = vec![available[0].clone(), available[1].clone()];

            let cluster = "nodegroup-lifecycle-host";
            let created = eks(
                &router,
                &runtime,
                "POST",
                "/clusters",
                Some(cluster_body(cluster, &subnets)),
            );
            assert_eq!(
                created.status, 200,
                "setup: the cluster must be created, got {created:?} ({})",
                created.message()
            );
            read_until(
                &runtime,
                "the cluster to reach ACTIVE",
                || eks(&router, &runtime, "GET", &format!("/clusters/{cluster}"), None),
                |answer| answer.body["cluster"]["status"] == serde_json::json!("ACTIVE"),
            );

            let nodegroup = "ng-lifecycle";
            let path = format!("/clusters/{cluster}/node-groups/{nodegroup}");
            let answer = eks(
                &router,
                &runtime,
                "POST",
                &format!("/clusters/{cluster}/node-groups"),
                Some(serde_json::json!({
                    "nodegroupName": nodegroup,
                    "nodeRole": role_arn("eksNodeRole"),
                    "subnets": subnets,
                    "scalingConfig": { "minSize": 1, "maxSize": 2, "desiredSize": 1 },
                })),
            );
            assert_eq!(
                answer.status, 200,
                "the node group must be created, got {answer:?} ({})",
                answer.message()
            );
            assert_eq!(
                answer.body["nodegroup"]["status"],
                serde_json::json!("CREATING"),
                "a create leaves the node group CREATING, got {}",
                answer.text
            );

            // 1. CREATING -> ACTIVE.
            let active = read_until(
                &runtime,
                "the node group to reach ACTIVE",
                || eks(&router, &runtime, "GET", &path, None),
                |answer| answer.body["nodegroup"]["status"] == serde_json::json!("ACTIVE"),
            );
            assert_eq!(
                active.body["nodegroup"]["scalingConfig"]["desiredSize"],
                serde_json::json!(1),
                "the node group must carry the sizes it was created with, got {}",
                active.text
            );
            let group_name = active.body["nodegroup"]["resources"]["autoScalingGroups"][0]["name"]
                .as_str()
                .expect("the Auto Scaling group backing the node group")
                .to_string();

            // 2. UPDATING -> ACTIVE, carrying the NEW scaling configuration, with the
            // update's own record reaching `Successful`.
            let scaled = eks(
                &router,
                &runtime,
                "POST",
                &format!("{path}/update-config"),
                Some(serde_json::json!({
                    "scalingConfig": { "minSize": 2, "maxSize": 4, "desiredSize": 3 },
                })),
            );
            assert_eq!(
                scaled.status, 200,
                "the scale must be accepted, got {scaled:?} ({})",
                scaled.message()
            );
            let update_id = scaled.body["update"]["id"]
                .as_str()
                .expect("the update's own id")
                .to_string();
            let settled = read_until(
                &runtime,
                "the node group to return to ACTIVE carrying the new scaling configuration",
                || eks(&router, &runtime, "GET", &path, None),
                |answer| {
                    answer.body["nodegroup"]["status"] == serde_json::json!("ACTIVE")
                        && answer.body["nodegroup"]["scalingConfig"]["desiredSize"]
                            == serde_json::json!(3)
                },
            );
            assert_eq!(
                settled.body["nodegroup"]["scalingConfig"]["maxSize"],
                serde_json::json!(4),
                "the settled node group must carry every size the update named, got {}",
                settled.text
            );
            let update = read_until(
                &runtime,
                "the update to report Successful",
                || {
                    eks(
                        &router,
                        &runtime,
                        "GET",
                        &format!("/clusters/{cluster}/updates/{update_id}?nodegroupName={nodegroup}"),
                        None,
                    )
                },
                |answer| answer.body["update"]["status"] == serde_json::json!("Successful"),
            );
            assert_eq!(
                update.body["update"]["type"],
                serde_json::json!("ConfigUpdate"),
                "the update must report what it changed, got {}",
                update.text
            );

            // 3. DELETING -> not found, and the capacity goes with it.
            let deleted = eks(&router, &runtime, "DELETE", &path, None);
            assert_eq!(
                deleted.status, 200,
                "the delete must be accepted, got {deleted:?} ({})",
                deleted.message()
            );
            assert_eq!(
                deleted.body["nodegroup"]["status"],
                serde_json::json!("DELETING"),
                "a delete leaves the node group DELETING, got {}",
                deleted.text
            );
            let gone = read_until(
                &runtime,
                "the node group to be reported absent once its removal has finished",
                || eks(&router, &runtime, "GET", &path, None),
                |answer| answer.status == 404,
            );
            assert_eq!(
                gone.error_type.as_deref(),
                Some("ResourceNotFoundException"),
                "the removed node group must be refused ResourceNotFoundException, got {gone:?}"
            );
            let released = autoscaling(
                &router,
                &runtime,
                "DescribeAutoScalingGroups",
                &[("AutoScalingGroupNames.member.1", group_name.as_str())],
            );
            assert_eq!(
                opt_element(&released.text, "AutoScalingGroupName"),
                None,
                "the removed node group's Auto Scaling group must be released, got {}",
                released.text
            );

            // 4. And the cluster that held it can now be deleted: the node group no longer
            // holds it, and the cluster stops being readable.
            let cluster_deleted = eks(
                &router,
                &runtime,
                "DELETE",
                &format!("/clusters/{cluster}"),
                None,
            );
            assert_eq!(
                cluster_deleted.status, 200,
                "the cluster must be deleted once its node group is gone, got \
                 {cluster_deleted:?} ({})",
                cluster_deleted.message()
            );
            let cluster_gone = read_until(
                &runtime,
                "the deleted cluster to be reported absent",
                || eks(&router, &runtime, "GET", &format!("/clusters/{cluster}"), None),
                |answer| answer.status == 404,
            );
            assert_eq!(
                cluster_gone.error_type.as_deref(),
                Some("ResourceNotFoundException"),
                "the deleted cluster must be refused ResourceNotFoundException, got \
                 {cluster_gone:?}"
            );
        })
        .expect("spawn the eks nodegroup-lifecycle thread")
        .join()
        .expect("the eks nodegroup-lifecycle thread");
}

// ---------------------------------------------------------------------------
// The capacity those sizes are: the Auto Scaling group behind the node group, and the
// instances it holds, which are the cluster's nodes.
// ---------------------------------------------------------------------------

/// One change the node group is taken through, and the capacity it must run at
/// afterwards.
#[derive(Debug, Clone, Copy)]
struct SizeRow {
    case: &'static str,
    /// Whether this change ASKS for the sizes below, or changes something else
    /// entirely and must leave the capacity exactly where the row before it left it.
    asks_for_the_sizes: bool,
    min_size: i64,
    max_size: i64,
    desired_size: i64,
}

/// The changes ONE node group is taken through, in order. They differ along what the
/// rule generalises over — the direction and size of the change, and whether the
/// change names a size at all: out, out to the group's own maximum, back in to one,
/// and a change of something else that names no size.
const SIZE_ROWS: &[SizeRow] = &[
    SizeRow {
        case: "scaled out to three",
        asks_for_the_sizes: true,
        min_size: 2,
        max_size: 4,
        desired_size: 3,
    },
    SizeRow {
        case: "scaled out to its maximum",
        asks_for_the_sizes: true,
        min_size: 2,
        max_size: 4,
        desired_size: 4,
    },
    SizeRow {
        case: "scaled back in to one",
        asks_for_the_sizes: true,
        min_size: 1,
        max_size: 4,
        desired_size: 1,
    },
    SizeRow {
        case: "a label change that names no size",
        asks_for_the_sizes: false,
        min_size: 1,
        max_size: 4,
        desired_size: 1,
    },
];

/// The instance ids the Auto Scaling group `group_name` reports it holds.
fn group_instances(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    group_name: &str,
) -> Answer {
    autoscaling(
        router,
        runtime,
        "DescribeAutoScalingGroups",
        &[("AutoScalingGroupNames.member.1", group_name)],
    )
}

/// The cluster's nodes whose `Ready` condition is `True`, read off its published
/// Kubernetes API the way a client reads them.
fn ready_cluster_nodes(
    runtime: &tokio::runtime::Runtime,
    endpoint: &str,
    case: &str,
) -> Vec<serde_json::Value> {
    let answered = k8s(runtime, endpoint, case, "GET", "/api/v1/nodes?limit=500", None);
    assert_eq!(
        answered.status, 200,
        "case {case:?}: the node collection must be served, got {answered:?}"
    );
    ready_nodes(&answered)
}

#[test]
fn a_node_groups_sizes_are_backed_by_its_auto_scaling_group() {
    std::thread::Builder::new()
        .name("eks-nodegroup-backed-capacity".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            // The cluster publishes a Kubernetes API address of its own, which this
            // suite dials to read the nodes: the runtime therefore drives IO, unlike
            // the control-plane-only runtime of the lifecycle test above.
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_io()
                .enable_time()
                .build()
                .expect("a current-thread runtime");

            // The account's own default subnets, read from EC2 rather than invented.
            let defaults = ec2(
                &router,
                &runtime,
                "DescribeSubnets",
                &[
                    ("Filter.1.Name", "default-for-az"),
                    ("Filter.1.Value.1", "true"),
                ],
            );
            assert_eq!(
                defaults.status, 200,
                "setup: DescribeSubnets must succeed, got {defaults:?}"
            );
            let available = elements(&defaults.text, "subnetId");
            assert!(
                available.len() >= 2,
                "setup: the account must have default subnets, got {available:?}"
            );
            let subnets = vec![available[0].clone(), available[1].clone()];

            let cluster = "nodegroup-backed-capacity-host";
            let created = eks(
                &router,
                &runtime,
                "POST",
                "/clusters",
                Some(cluster_body(cluster, &subnets)),
            );
            assert_eq!(
                created.status, 200,
                "setup: the cluster must be created, got {created:?} ({})",
                created.message()
            );
            let running = read_until(
                &runtime,
                "the cluster to reach ACTIVE",
                || eks(&router, &runtime, "GET", &format!("/clusters/{cluster}"), None),
                |answer| answer.body["cluster"]["status"] == serde_json::json!("ACTIVE"),
            );
            let endpoint = running.body["cluster"]["endpoint"]
                .as_str()
                .unwrap_or_else(|| {
                    panic!(
                        "setup: the cluster must publish its API server address, got {}",
                        running.text
                    )
                })
                .to_string();

            let nodegroup = "ng-backed-capacity";
            let path = format!("/clusters/{cluster}/node-groups/{nodegroup}");
            let answer = eks(
                &router,
                &runtime,
                "POST",
                &format!("/clusters/{cluster}/node-groups"),
                Some(serde_json::json!({
                    "nodegroupName": nodegroup,
                    "nodeRole": role_arn("eksNodeRole"),
                    "subnets": subnets,
                    "scalingConfig": { "minSize": 1, "maxSize": 4, "desiredSize": 1 },
                })),
            );
            assert_eq!(
                answer.status, 200,
                "setup: the node group must be created, got {answer:?} ({})",
                answer.message()
            );
            let active = read_until(
                &runtime,
                "the node group to reach ACTIVE",
                || eks(&router, &runtime, "GET", &path, None),
                |answer| answer.body["nodegroup"]["status"] == serde_json::json!("ACTIVE"),
            );
            let group_name = active.body["nodegroup"]["resources"]["autoScalingGroups"][0]["name"]
                .as_str()
                .expect("the Auto Scaling group backing the node group")
                .to_string();

            // THE SIZE IT WAS CREATED WITH is the group's own, and its one instance is
            // the cluster's one node.
            let held = group_instances(&router, &runtime, &group_name);
            assert_eq!(
                element(&held.text, "DesiredCapacity"),
                "1",
                "the created node group's group must hold the size it was created \
                 with, got {}",
                held.text
            );
            let ready = ready_cluster_nodes(&runtime, &endpoint, "as created");
            assert_eq!(
                ready.len(),
                1,
                "case \"as created\": the cluster must report one Ready node, got {ready:?}"
            );

            for row in SIZE_ROWS {
                let case = row.case;
                let body = if row.asks_for_the_sizes {
                    serde_json::json!({
                        "scalingConfig": {
                            "minSize": row.min_size,
                            "maxSize": row.max_size,
                            "desiredSize": row.desired_size,
                        },
                    })
                } else {
                    serde_json::json!({
                        "labels": { "addOrUpdateLabels": { "tier": "backend" } },
                    })
                };
                let changed = eks(
                    &router,
                    &runtime,
                    "POST",
                    &format!("{path}/update-config"),
                    Some(body),
                );
                assert_eq!(
                    changed.status, 200,
                    "case {case:?}: the change must be accepted, got {changed:?} ({})",
                    changed.message()
                );

                // WHILE THE CHANGE RUNS the node group goes on functioning, so the
                // cluster still has nodes to schedule on: read once, with no poll, so
                // this is the state inside the change's own span.
                let during = ready_cluster_nodes(&runtime, &endpoint, case);
                assert!(
                    !during.is_empty(),
                    "case {case:?}: the cluster must keep its Ready nodes while the \
                     change runs, got {during:?}"
                );

                let settled = read_until(
                    &runtime,
                    "the node group to carry the sizes the change leaves it with",
                    || eks(&router, &runtime, "GET", &path, None),
                    |answer| {
                        answer.body["nodegroup"]["status"] == serde_json::json!("ACTIVE")
                            && answer.body["nodegroup"]["scalingConfig"]["desiredSize"]
                                == serde_json::json!(row.desired_size)
                    },
                );
                assert_eq!(
                    settled.body["nodegroup"]["scalingConfig"]["minSize"],
                    serde_json::json!(row.min_size),
                    "case {case:?}: the node group must carry the minimum the change \
                     leaves it with, got {}",
                    settled.text
                );

                // AND THAT SIZE IS THE AUTO SCALING GROUP'S OWN: the group is set to
                // the same triple, and holds that many instances once the launches and
                // terminations it made are through.
                let held = read_until(
                    &runtime,
                    "the Auto Scaling group to hold the node group's new size",
                    || group_instances(&router, &runtime, &group_name),
                    |answer| {
                        elements(&answer.text, "InstanceId").len()
                            == usize::try_from(row.desired_size).unwrap_or_default()
                    },
                );
                for (member, expected) in [
                    ("MinSize", row.min_size),
                    ("MaxSize", row.max_size),
                    ("DesiredCapacity", row.desired_size),
                ] {
                    assert_eq!(
                        opt_element(&held.text, member),
                        Some(expected.to_string()),
                        "case {case:?}: the group behind the node group must carry \
                         {member} {expected}, got {}",
                        held.text
                    );
                }

                // ...and those instances are the cluster's NODES: one Ready node per
                // instance the group holds, which is what a client schedules onto.
                let ready = ready_cluster_nodes(&runtime, &endpoint, case);
                assert_eq!(
                    ready.len(),
                    usize::try_from(row.desired_size).unwrap_or_default(),
                    "case {case:?}: the cluster must report one Ready node per instance \
                     the group holds, got {ready:?}"
                );
            }
        })
        .expect("spawn the eks nodegroup-backed-capacity thread")
        .join()
        .expect("the eks nodegroup-backed-capacity thread");
}
