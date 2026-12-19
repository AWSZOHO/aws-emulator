// SPDX-License-Identifier: CC0-1.0

//! The VERSION an Amazon EKS add-on install pins is the image the cluster's own nodes
//! run, on the assembled emulator.
//!
//! The RULE under test: an add-on the control plane reports `ACTIVE` at a pinned
//! `addonVersion` IS a workload in the served cluster — the add-on's `kube-system`
//! DaemonSet runs a container whose image is tagged with exactly that version, and its
//! rollout has converged over the cluster's registered nodes
//! (`numberReady == updatedNumberScheduled == desiredNumberScheduled`, which is the
//! number of nodes carrying the node group's label, with `numberMisscheduled` 0) by the
//! time that status is reported, because the install applied that workload when the
//! control plane recorded it.
//!
//! This suite lives here rather than in the EKS crate because the nodes a DaemonSet
//! converges over are instances of ANOTHER service: Amazon EKS creates the node group's
//! capacity in Amazon EC2 Auto Scaling and Amazon EC2 and reads its instances back from
//! them, so the convergence is only real in the assembled emulator — the one the
//! production binary mounts.
//!
//! The pinned version is read out of `DescribeAddonVersions` for the cluster's own
//! Kubernetes version rather than written here. Every wait is for a CONDITION of the
//! control plane, re-read until it holds or a generous deadline passes; the cluster
//! itself is read ONCE per stage, because nothing of it is owed by then.

use std::sync::Arc;

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};

use crate::eks_service_endpoints::{default_subnets, k8s, read_until, BOOT_STACK_SIZE};
use crate::eks_wire::{cluster_body, eks, role_arn};

/// The label every Amazon EKS node carries naming the node group it belongs to.
const NODEGROUP_LABEL: &str = "eks.amazonaws.com/nodegroup";

/// The node group the cluster of this suite runs on, and how many nodes it holds.
const NODEGROUP: &str = "pinned-addon-workers";
/// See [`NODEGROUP`].
const NODES: i64 = 2;

/// The add-on the rule is asserted over: the one whose workload is a DaemonSet, so its
/// rollout is counted off the cluster's own nodes.
const ADDON: &str = "kube-proxy";

/// The path the add-on's workload is addressed at in the served cluster.
const DAEMONSET_PATH: &str = "/apis/apps/v1/namespaces/kube-system/daemonsets/kube-proxy";

/// The image the container named `container` of `workload` runs.
fn container_image(what: &str, workload: &Value, container: &str) -> String {
    workload["spec"]["template"]["spec"]["containers"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .find(|entry| entry["name"] == json!(container))
        .and_then(|entry| entry["image"].as_str())
        .unwrap_or_else(|| {
            panic!("{what}: expected a container named {container:?}, got {workload:?}")
        })
        .to_string()
}

#[test]
fn a_pinned_addon_version_is_the_image_the_clusters_nodes_run() {
    std::thread::Builder::new()
        .name("eks-pinned-addon-version".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_io()
                .enable_time()
                .build()
                .expect("a current-thread runtime");

            let subnets = default_subnets(&router, &runtime);
            let cluster = "pinned-addon-host";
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
            let active = read_until(
                &runtime,
                "the cluster to reach ACTIVE with its API server address published",
                || eks(&router, &runtime, "GET", &format!("/clusters/{cluster}"), None),
                |answer| {
                    answer.body["cluster"]["status"] == json!("ACTIVE")
                        && answer.body["cluster"]["endpoint"].is_string()
                },
            );
            let endpoint = active.body["cluster"]["endpoint"]
                .as_str()
                .expect("the published API server address")
                .to_string();
            let kubernetes_version = active.body["cluster"]["version"]
                .as_str()
                .expect("the cluster's own Kubernetes version")
                .to_string();

            let nodegroup = eks(
                &router,
                &runtime,
                "POST",
                &format!("/clusters/{cluster}/node-groups"),
                Some(json!({
                    "nodegroupName": NODEGROUP,
                    "nodeRole": role_arn("eksNodeRole"),
                    "subnets": subnets,
                    "scalingConfig": { "minSize": NODES, "maxSize": NODES, "desiredSize": NODES },
                    "instanceTypes": ["t3.medium"],
                    "amiType": "AL2023_x86_64_STANDARD",
                })),
            );
            assert_eq!(
                nodegroup.status, 200,
                "setup: the node group must be created, got {nodegroup:?} ({})",
                nodegroup.message()
            );
            read_until(
                &runtime,
                "the node group to reach ACTIVE",
                || {
                    eks(
                        &router,
                        &runtime,
                        "GET",
                        &format!("/clusters/{cluster}/node-groups/{NODEGROUP}"),
                        None,
                    )
                },
                |answer| answer.body["nodegroup"]["status"] == json!("ACTIVE"),
            );

            // The nodes the DaemonSet converges over are the node group's own instances,
            // as the cluster's API server reports them — the count the issue's client
            // holds the rollout against.
            let listed = k8s(
                &runtime,
                &endpoint,
                "the node group's nodes",
                "GET",
                &format!("/api/v1/nodes?labelSelector={NODEGROUP_LABEL}%3D{NODEGROUP}"),
                None,
            );
            assert_eq!(
                listed.status, 200,
                "the node collection must be served, got {listed:?}"
            );
            let node_count = listed.body["items"].as_array().map(Vec::len).unwrap_or_default();
            assert_eq!(
                u64::try_from(node_count).unwrap_or_default(),
                u64::try_from(NODES).unwrap_or_default(),
                "an ACTIVE node group of {NODES} must have registered its nodes, got {listed:?}"
            );

            // The workload the cluster already runs for the bootstrapped add-on, with the
            // image it runs before anything is pinned.
            let before = k8s(
                &runtime,
                &endpoint,
                "the bootstrapped DaemonSet",
                "GET",
                DAEMONSET_PATH,
                None,
            );
            assert_eq!(
                before.status, 200,
                "an active cluster must serve the bootstrapped add-on's DaemonSet, got \
                 {before:?}"
            );
            let image_before = container_image("before the pin", &before.body, ADDON);

            // The catalogue the emulator itself serves says which versions this cluster
            // can run and which one of them is the default for it.
            let published = eks(
                &router,
                &runtime,
                "GET",
                &format!(
                    "/addons/supported-versions?addonName={ADDON}\
                     &kubernetesVersion={kubernetes_version}"
                ),
                None,
            );
            assert_eq!(
                published.status, 200,
                "DescribeAddonVersions must answer, got {published:?} ({})",
                published.message()
            );
            let builds: Vec<Value> = published.body["addons"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .filter(|addon| addon["addonName"] == json!(ADDON))
                .flat_map(|addon| {
                    addon["addonVersions"]
                        .as_array()
                        .cloned()
                        .unwrap_or_default()
                })
                .collect();
            assert!(
                builds.len() >= 2,
                "the catalogue must offer this cluster at least two builds of {ADDON:?} to \
                 pin between, got {builds:?}"
            );
            let defaults: Vec<&Value> = builds
                .iter()
                .filter(|build| {
                    build["compatibilities"]
                        .as_array()
                        .map(Vec::as_slice)
                        .unwrap_or_default()
                        .iter()
                        .any(|compatibility| {
                            compatibility["clusterVersion"] == json!(kubernetes_version)
                                && compatibility["defaultVersion"] == json!(true)
                        })
                })
                .collect();
            assert_eq!(
                defaults.len(),
                1,
                "exactly one build must be the default for {kubernetes_version:?}, got \
                 {defaults:?}"
            );
            // A build the catalogue offers this cluster whose tag is NOT the one the
            // cluster is already running, so the pin is observable.
            let pinned = builds
                .iter()
                .filter_map(|build| build["addonVersion"].as_str())
                .find(|version| !image_before.ends_with(&format!(":{version}")))
                .unwrap_or_else(|| {
                    panic!(
                        "the catalogue must offer a build other than the running \
                         {image_before:?}, got {builds:?}"
                    )
                })
                .to_string();

            let installed = eks(
                &router,
                &runtime,
                "POST",
                &format!("/clusters/{cluster}/addons"),
                Some(json!({
                    "addonName": ADDON,
                    "addonVersion": pinned,
                    "resolveConflicts": "OVERWRITE",
                })),
            );
            assert_eq!(
                installed.status, 200,
                "the install must be accepted, got {installed:?} ({})",
                installed.message()
            );
            // The ONE condition the client waits on: the add-on's own status. Nothing of
            // the cluster is read while it waits, so what the cluster reports below is
            // what it owed before anybody looked.
            let settled = read_until(
                &runtime,
                "the add-on to reach ACTIVE",
                || {
                    eks(
                        &router,
                        &runtime,
                        "GET",
                        &format!("/clusters/{cluster}/addons/{ADDON}"),
                        None,
                    )
                },
                |answer| answer.body["addon"]["status"] == json!("ACTIVE"),
            );
            assert_eq!(
                settled.body["addon"]["addonVersion"],
                json!(pinned),
                "the control plane must report the version that was pinned, got {}",
                settled.text
            );

            // AND THE CLUSTER ALREADY RUNS IT: one read, no polling — the image the
            // DaemonSet's container runs is tagged with the pin and its rollout has
            // converged over the nodes the cluster holds.
            let after = k8s(
                &runtime,
                &endpoint,
                "the pinned DaemonSet",
                "GET",
                DAEMONSET_PATH,
                None,
            );
            assert_eq!(
                after.status, 200,
                "the add-on's workload must be served, got {after:?}"
            );
            let image_after = container_image("after the pin", &after.body, ADDON);
            assert!(
                image_after.ends_with(&format!(":{pinned}")),
                "expected the image tagged with the pinned build, got {image_after:?}"
            );
            assert_ne!(
                image_after, image_before,
                "the pin must move the image the cluster runs"
            );
            let status = after.body["status"].clone();
            let nodes = u64::try_from(node_count).unwrap_or_default();
            assert_eq!(
                (
                    status["desiredNumberScheduled"].as_u64(),
                    status["updatedNumberScheduled"].as_u64(),
                    status["numberReady"].as_u64(),
                    status["numberMisscheduled"].as_u64(),
                ),
                (Some(nodes), Some(nodes), Some(nodes), Some(0)),
                "the rollout of a settled install has already converged over the cluster's \
                 {nodes} node(s), got {status}"
            );
        })
        .expect("spawn the eks pinned-addon thread")
        .join()
        .expect("the eks pinned-addon thread");
}
