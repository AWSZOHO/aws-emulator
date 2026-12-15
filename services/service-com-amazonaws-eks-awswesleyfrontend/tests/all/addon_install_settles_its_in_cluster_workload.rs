// SPDX-License-Identifier: CC0-1.0

//! WHEN an add-on's in-cluster workload has converged, measured against the status its
//! control-plane record reports.
//!
//! The RULE under test: **the workload an Amazon EKS add-on installs is applied at the
//! instant the control plane recorded that install, and the pods it runs are owed their
//! start from that instant — not from the instant a client first reads the cluster. So
//! once `DescribeAddon` reports the install settled, the FIRST read of the add-on's
//! workload already shows the image of the version that was pinned and a converged
//! rollout, and the same holds for the workloads Amazon EKS bootstrapped into the
//! cluster once the cluster itself is active.**
//!
//! This is what a polling client depends on: it waits on the control plane and then
//! reads the cluster, so a workload whose pods are only created by that read leaves it
//! waiting out a further span for a rollout that was owed before it looked.
//!
//! Each case reads the workload exactly ONCE after the control plane has settled — no
//! poll loop around the cluster read — because the assertion is that nothing more is
//! owed by then. The rows differ along what the rule generalises over: which `apps/v1`
//! resource the add-on's workload is (a DaemonSet that runs one pod per node and a
//! Deployment that runs replicas), whether Amazon EKS bootstrapped the add-on into the
//! cluster (so the install takes a running workload over) or not, and whether the pinned
//! version is the catalogue's default build or another build it offers that cluster.
//!
//! The versions come out of `DescribeAddonVersions` for the cluster's own Kubernetes
//! version rather than being written here. Nothing in this suite measures elapsed time:
//! the one condition it waits for is the add-on's status, re-read until it settles.

use std::time::{Duration, Instant};

use serde_json::Value;

use crate::addon_lifecycle::{catalog_builds, catalog_default_version, create_addon, describe_addon};
use crate::kubernetes_api::{dial, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};

/// How long the add-on's status is given to settle before a case fails. Generous: the
/// span is the service's own and nothing here measures elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often that status is looked at again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The namespace the add-ons of these rows are installed into.
const KUBE_SYSTEM: &str = "kube-system";

/// The status an install that came up settles in.
const ACTIVE: &str = "ACTIVE";

/// How many nodes the cluster of this suite holds, which is what a DaemonSet of it
/// converges over.
const NODES: u64 = 2;

/// One row: the add-on, the `apps/v1` resource its workload is, the name that workload
/// carries in the add-on namespace, and whether Amazon EKS bootstraps the add-on into
/// every cluster it creates.
///
/// SOURCE: the workload Amazon EKS documents each add-on as installing, and
/// `CreateCluster$bootstrapSelfManagedAddons` for which of them a created cluster already
/// runs ("the default networking add-ons include vpc-cni, coredns, and kube-proxy").
const ROWS: [(&str, &str, &str, bool); 3] = [
    // The add-on the issue cited: a DaemonSet, already running in the cluster, so the
    // install takes it over at the version it pins.
    ("kube-proxy", "daemonsets", "kube-proxy", true),
    // A DaemonSet of an add-on no cluster is bootstrapped with, so its workload is
    // installed rather than taken over.
    ("eks-pod-identity-agent", "daemonsets", "eks-pod-identity-agent", false),
    // And a Deployment, whose replicas are run through the ReplicaSet of the revision
    // the install applied rather than one per node.
    ("metrics-server", "deployments", "metrics-server", false),
];

/// The path one workload of the add-on namespace is addressed at.
fn workload_path(resource: &str, name: &str) -> String {
    format!("/apis/apps/v1/namespaces/{KUBE_SYSTEM}/{resource}/{name}")
}

/// One workload of the add-on namespace, read back over the published address.
async fn read_workload(config: &Kubeconfig, case: &str, resource: &str, name: &str) -> Value {
    let read = dial(config, case, "GET", &workload_path(resource, name), None).await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: the add-on's workload must be served, got {read:?}"
    );
    read.body
}

/// The image the container named for the workload runs.
fn workload_image(case: &str, workload: &Value, container: &str) -> String {
    workload["spec"]["template"]["spec"]["containers"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .find(|entry| entry["name"] == serde_json::json!(container))
        .and_then(|entry| entry["image"].as_str())
        .unwrap_or_else(|| {
            panic!("case {case:?}: expected a container named {container:?}, got {workload:?}")
        })
        .to_string()
}

/// Whether the `status` of a workload of `resource` reports a CONVERGED rollout: for a
/// DaemonSet one pod of the current revision on every node the cluster holds, all of
/// them ready and none misscheduled; for a Deployment every replica it runs updated and
/// ready.
fn converged(resource: &str, status: &Value) -> bool {
    if resource == "daemonsets" {
        return status["desiredNumberScheduled"].as_u64() == Some(NODES)
            && status["updatedNumberScheduled"].as_u64() == Some(NODES)
            && status["numberReady"].as_u64() == Some(NODES)
            && status["numberMisscheduled"].as_u64() == Some(0);
    }
    let replicas = status["replicas"].as_u64().unwrap_or_default();
    replicas >= 1
        && status["updatedReplicas"].as_u64() == Some(replicas)
        && status["readyReplicas"].as_u64() == Some(replicas)
}

/// The build to PIN for `addon`: a build the catalogue offers that cluster which is not
/// its default — and the default itself for an add-on that offers only one, which is
/// still a pin a client can ask for.
async fn pinned_build(
    router: &smithy_server_runtime::MultiServiceRouter,
    addon: &str,
    kubernetes_version: &str,
) -> (String, bool) {
    let default = catalog_default_version(router, addon, kubernetes_version)
        .await
        .unwrap_or_else(|| panic!("setup {addon:?}: the catalogue publishes a default build"));
    let other = catalog_builds(router, addon, kubernetes_version)
        .await
        .iter()
        .filter_map(|build| build["addonVersion"].as_str())
        .find(|version| *version != default.as_str())
        .map(str::to_string);
    match other {
        Some(version) => (version, false),
        None => (default, true),
    }
}

/// RULE: an install the control plane reports as settled is an install whose workload has
/// already converged — the first read of it carries the pinned image and a converged
/// rollout — and a cluster Amazon EKS bootstrapped an add-on into runs that add-on's
/// workload converged from the instant the cluster is active.
#[tokio::test]
async fn an_installs_workload_has_converged_once_the_control_plane_reports_it_settled() {
    let cluster = "addon-settles-with-its-workload";
    let (router, engine, config) = published_cluster(cluster).await;
    active_nodegroup(&router, cluster, "workers").await;
    register_nodes(
        &engine,
        cluster,
        "workers",
        &[
            instance("i-0bbb4444bbb4444bb", "us-west-2a", "t3.medium", "10.0.4.11"),
            instance("i-0ccc5555ccc5555cc", "us-west-2b", "t3.medium", "10.0.5.12"),
        ],
    );
    let kubernetes_version = crate::addon_lifecycle::default_cluster_version(&router).await;

    for (addon, resource, workload, bootstrapped) in ROWS {
        // A workload Amazon EKS bootstrapped into the cluster was applied as the cluster
        // was created, so the cluster being active is all a client waits for: the FIRST
        // read of it reports it converged.
        if bootstrapped {
            let case = format!("{addon} as bootstrapped");
            let read = read_workload(&config, &case, resource, workload).await;
            assert!(
                converged(resource, &read["status"]),
                "case {case:?}: an active cluster's bootstrapped add-on runs a converged \
                 workload on the first read, got {read:?}"
            );
        }

        let (pinned, only_build) = pinned_build(&router, addon, &kubernetes_version).await;
        let case = format!(
            "{addon} pinned to {pinned}{}",
            if only_build { " (its only build)" } else { "" }
        );
        let case = case.as_str();
        let installed = create_addon(
            &router,
            cluster,
            &serde_json::json!({
                "addonName": addon,
                "addonVersion": pinned,
                // What a client asks for when the add-on's resources may already be in
                // the cluster, which is the case for a bootstrapped one.
                "resolveConflicts": "OVERWRITE",
            }),
        )
        .await;
        assert_eq!(
            installed.status, 200,
            "case {case:?}: a build the catalogue offers this cluster must install, got \
             {installed:?}"
        );

        // The ONE condition a client waits on: the add-on's own status. Nothing of the
        // cluster is read inside this loop, so what the cluster reports below is what it
        // owed before anybody looked.
        let deadline = Instant::now() + DEADLINE;
        let settled = loop {
            let described = describe_addon(&router, cluster, addon).await;
            assert_eq!(
                described.status, 200,
                "case {case:?}: DescribeAddon must answer, got {described:?}"
            );
            if described.body["addon"]["status"] == serde_json::json!(ACTIVE) {
                break described;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the clock owes this install {ACTIVE}, got {described:?}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        };
        assert_eq!(
            settled.body["addon"]["addonVersion"],
            serde_json::json!(pinned),
            "case {case:?}: the version the control plane reports is the one pinned, got \
             {settled:?}"
        );

        // And the cluster already runs it: ONE read, no polling.
        let read = read_workload(&config, case, resource, workload).await;
        let image = workload_image(case, &read, workload);
        assert!(
            image.ends_with(&format!(":{pinned}")),
            "case {case:?}: expected the image tagged with the pinned build, got {image:?}"
        );
        assert!(
            converged(resource, &read["status"]),
            "case {case:?}: the rollout of a settled install has already converged, got \
             {read:?}"
        );
    }
}
