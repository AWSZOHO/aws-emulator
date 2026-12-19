// SPDX-License-Identifier: CC0-1.0

//! What an Amazon EKS add-on's `configurationValues` RUN in the cluster a client dials,
//! on the assembled emulator.
//!
//! The RULE under test: an add-on the control plane reports `ACTIVE` IS a workload of the
//! cluster it was installed on, so the replica count its `configurationValues` names is the
//! count that workload's `spec.replicas` reports and converges to in `status.readyReplicas`;
//! an `UpdateAddon` carrying another count MOVES both, because the install is reconciled
//! rather than written once; and a `DeleteAddon` that preserves nothing takes the workload
//! off the cluster, after which a read of that object answers the not-found every Kubernetes
//! client reads a missing object as and a further `UpdateAddon` is refused
//! `ResourceNotFoundException`.
//!
//! The suite lives here rather than in the EKS crate because the cluster the workload runs on
//! is only whole in the assembled emulator: the nodes its pods are placed on are instances
//! Amazon EKS creates in Amazon EC2 Auto Scaling and Amazon EC2 and reads back from them, and
//! the subnets the cluster is placed in are Amazon EC2's — the EKS crate's own suite for this
//! rule (`services/service-com-amazonaws-eks-awswesleyfrontend/tests/all/addon_configuration_reaches_the_workload.rs`)
//! has to write those nodes into the node group itself, through that crate's public `state`
//! module, because no Amazon EC2 service is mounted in its harness. What this one adds to it
//! is therefore the whole flow as a CLIENT drives it: the node group's capacity comes from the
//! services that own it, and every Kubernetes read is one HTTP/1.1 exchange on the address
//! `DescribeCluster` published.
//!
//! The rows differ along what the rule generalises over: the count the install asks for (one
//! past the count the build ships, and the shipped count itself), the count the update then
//! asks for (back to the shipped count, and several past it — so the move is read in both
//! directions), and whether the install pins a build of the catalogue or takes the default one.

use std::sync::Arc;

use aws_emulator_router::{build_router, InMemoryEngine};
use serde_json::{json, Value};

use crate::eks_service_endpoints::{
    default_subnets, k8s, look_again, read_until, BOOT_STACK_SIZE, POLLS,
};
use crate::eks_wire::{eks, role_arn};

/// The add-on the rule is asserted over: the one whose published configuration document
/// declares a replica count, so a client can ask for another one, and whose workload is a
/// Deployment, so that count is the object's own `spec.replicas`.
const ADDON: &str = "metrics-server";

/// The node group the cluster runs on, and how many nodes it holds — enough capacity for
/// every count a row asks for.
const NODEGROUP: &str = "addon-configuration-workers";
/// See [`NODEGROUP`].
const NODES: i64 = 3;

/// The path the add-on's workload is addressed at on the cluster's own API server.
const DEPLOYMENT_PATH: &str = "/apis/apps/v1/namespaces/kube-system/deployments/metrics-server";

/// One row: what the install asks for, what the update then asks for, and whether the
/// install pins a build.
struct Configured {
    case: &'static str,
    /// How far past the count the build ships the install asks for.
    installed_above_shipped: u64,
    /// How far past it the update then asks for, which is 0 for an update back to the
    /// shipped count.
    reconfigured_above_shipped: u64,
    /// Whether the install names a build of the catalogue rather than taking the default.
    pins_a_build: bool,
}

/// The count the published document declares as the one the build SHIPS, read the way a
/// client reads it: the one integer key of the document carrying a JSON Schema `default`.
fn shipped_replicas(document: &Value) -> (String, u64) {
    let properties = document["properties"]
        .as_object()
        .cloned()
        .unwrap_or_default();
    let carrying: Vec<(String, u64)> = properties
        .iter()
        .filter(|(_, declared)| declared["type"] == json!("integer"))
        .filter_map(|(key, declared)| {
            declared["default"]
                .as_u64()
                .map(|default| (key.clone(), default))
        })
        .collect();
    assert_eq!(
        carrying.len(),
        1,
        "the published document must declare exactly one integer key carrying a default, got \
         {carrying:?} among {:?}",
        properties.keys().collect::<Vec<&String>>()
    );
    carrying
        .first()
        .cloned()
        .unwrap_or_else(|| unreachable!("the assertion above holds one entry"))
}

/// Read `path` on the cluster's API server until it answers `status`; panic naming `what`
/// when the poll budget passes first.
///
/// It is [`crate::eks_service_endpoints::api_until`]'s loop for a status OTHER than 200,
/// which that helper cannot express: the removal of an object is read as the not-found every
/// Kubernetes client reads a missing object as.
fn read_until_status(
    runtime: &tokio::runtime::Runtime,
    endpoint: &str,
    what: &str,
    path: &str,
    status: u16,
) {
    let mut last = k8s(runtime, endpoint, what, "GET", path, None);
    for _ in 0..POLLS {
        if last.status == status {
            return;
        }
        look_again(runtime);
        last = k8s(runtime, endpoint, what, "GET", path, None);
    }
    panic!("expected {what} to answer {status}; the last read answered {last:?}");
}

/// RULE: the replica count an install's `configurationValues` asks for is the count the
/// add-on's workload runs in the cluster a client dials, an update MOVES it, and a delete
/// that preserves nothing takes the workload away with the add-on.
#[test]
fn an_addons_configuration_is_what_the_dialled_cluster_runs() {
    std::thread::Builder::new()
        .name("eks-addon-configuration".to_string())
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

            // The cluster a client creates, over the account's own subnets, with the
            // creator mapped to a Kubernetes identity so its reads of the cluster are
            // served — which is how a client that has just created a cluster reaches it.
            let subnets = default_subnets(&router, &runtime);
            let cluster = "addon-configuration-host";
            let created = eks(
                &router,
                &runtime,
                "POST",
                "/clusters",
                Some(json!({
                    "name": cluster,
                    "roleArn": role_arn("eksClusterRole"),
                    "resourcesVpcConfig": { "subnetIds": subnets },
                    "accessConfig": {
                        "authenticationMode": "API_AND_CONFIG_MAP",
                        "bootstrapClusterCreatorAdminPermissions": true,
                    },
                })),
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

            // The capacity its add-on's pods are placed on: instances the node group
            // created in the services that own them, read back as the cluster's nodes.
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
            let listed = k8s(
                &runtime,
                &endpoint,
                "the cluster's nodes",
                "GET",
                "/api/v1/nodes",
                None,
            );
            assert_eq!(
                listed.status, 200,
                "the cluster must serve its nodes, got {listed:?}"
            );
            let ready = listed.body["items"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .filter(|node| {
                    node["status"]["conditions"]
                        .as_array()
                        .map(Vec::as_slice)
                        .unwrap_or_default()
                        .iter()
                        .any(|condition| {
                            condition["type"] == json!("Ready") && condition["status"] == json!("True")
                        })
                })
                .count();
            assert_eq!(
                u64::try_from(ready).unwrap_or_default(),
                u64::try_from(NODES).unwrap_or_default(),
                "an ACTIVE node group of {NODES} must report that many Ready nodes, got {listed:?}"
            );

            // The builds the catalogue offers THIS cluster, which is what an install may
            // pin, and the count the build it installs ships — both read off the emulator
            // rather than written here.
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
            let pinned = builds
                .iter()
                .find(|build| {
                    build["compatibilities"]
                        .as_array()
                        .map(Vec::as_slice)
                        .unwrap_or_default()
                        .iter()
                        .any(|compatibility| compatibility["clusterVersion"] == json!(kubernetes_version))
                })
                .and_then(|build| build["addonVersion"].as_str())
                .unwrap_or_else(|| {
                    panic!(
                        "the catalogue must offer this cluster a build of {ADDON:?} declaring \
                         {kubernetes_version:?}, got {builds:?}"
                    )
                })
                .to_string();
            let schema = eks(
                &router,
                &runtime,
                "GET",
                &format!("/addons/configuration-schemas?addonName={ADDON}&addonVersion={pinned}"),
                None,
            );
            assert_eq!(
                schema.status, 200,
                "DescribeAddonConfiguration must answer, got {schema:?} ({})",
                schema.message()
            );
            let document: Value = schema.body["configurationSchema"]
                .as_str()
                .and_then(|text| serde_json::from_str(text).ok())
                .unwrap_or_else(|| {
                    panic!("the published document must be a JSON schema, got {schema:?}")
                });
            let (replica_key, shipped) = shipped_replicas(&document);

            let rows = [
                Configured {
                    case: "one past the shipped count, at a pinned build, back to the shipped one",
                    installed_above_shipped: 1,
                    reconfigured_above_shipped: 0,
                    pins_a_build: true,
                },
                Configured {
                    case: "the shipped count, at the catalogue's default build, moved up by \
                           several",
                    installed_above_shipped: 0,
                    reconfigured_above_shipped: 2,
                    pins_a_build: false,
                },
            ];

            for row in rows {
                let case = row.case;
                let installed = shipped + row.installed_above_shipped;
                let reconfigured = shipped + row.reconfigured_above_shipped;

                // Nothing of this add-on is on the cluster yet, and the path ANSWERS.
                let before = k8s(
                    &runtime,
                    &endpoint,
                    "the workload before the install",
                    "GET",
                    DEPLOYMENT_PATH,
                    None,
                );
                assert_eq!(
                    before.status, 404,
                    "case {case:?}: an add-on that is not installed runs no workload, got \
                     {before:?}"
                );

                let mut request = json!({
                    "addonName": ADDON,
                    "configurationValues":
                        json!({ replica_key.as_str(): installed }).to_string(),
                    // What a client asks for when the add-on's resources may already be in
                    // the cluster.
                    "resolveConflicts": "OVERWRITE",
                });
                if row.pins_a_build {
                    request["addonVersion"] = json!(pinned);
                }
                let install = eks(
                    &router,
                    &runtime,
                    "POST",
                    &format!("/clusters/{cluster}/addons"),
                    Some(request.clone()),
                );
                assert_eq!(
                    install.status, 200,
                    "case {case:?}: expected 200 from CreateAddon, got {install:?} ({})",
                    install.message()
                );

                // The control plane settles the install, and the cluster then runs the
                // count it was asked for and has converged to it.
                let settled = read_until(
                    &runtime,
                    "the install to settle ACTIVE",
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
                    settled.body["addon"]["configurationValues"],
                    request["configurationValues"],
                    "case {case:?}: the add-on must report the configuration it was installed \
                     with, got {}",
                    settled.text
                );
                let workload = k8s(
                    &runtime,
                    &endpoint,
                    "the installed add-on's workload",
                    "GET",
                    DEPLOYMENT_PATH,
                    None,
                );
                assert_eq!(
                    (
                        workload.status,
                        workload.body["spec"]["replicas"].as_u64(),
                        workload.body["status"]["readyReplicas"].as_u64(),
                        workload.body["status"]["availableReplicas"].as_u64(),
                    ),
                    (200, Some(installed), Some(installed), Some(installed)),
                    "case {case:?}: a settled install runs the {installed} replicas it was \
                     configured with, got {workload:?}"
                );

                // A change to the count MOVES the workload.
                let update = eks(
                    &router,
                    &runtime,
                    "POST",
                    &format!("/clusters/{cluster}/addons/{ADDON}/update"),
                    Some(json!({
                        "configurationValues":
                            json!({ replica_key.as_str(): reconfigured }).to_string(),
                        "resolveConflicts": "OVERWRITE",
                    })),
                );
                assert_eq!(
                    update.status, 200,
                    "case {case:?}: expected 200 from UpdateAddon, got {update:?} ({})",
                    update.message()
                );
                read_until(
                    &runtime,
                    "the reconfigured add-on to settle ACTIVE again",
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
                let moved = k8s(
                    &runtime,
                    &endpoint,
                    "the reconfigured add-on's workload",
                    "GET",
                    DEPLOYMENT_PATH,
                    None,
                );
                assert_eq!(
                    (
                        moved.status,
                        moved.body["spec"]["replicas"].as_u64(),
                        moved.body["status"]["readyReplicas"].as_u64(),
                    ),
                    (200, Some(reconfigured), Some(reconfigured)),
                    "case {case:?}: the reconfigured count {reconfigured} must reach the \
                     workload, got {moved:?}"
                );

                // And the removal takes the workload with it.
                let deleted = eks(
                    &router,
                    &runtime,
                    "DELETE",
                    &format!("/clusters/{cluster}/addons/{ADDON}?preserve=false"),
                    None,
                );
                assert_eq!(
                    deleted.status, 200,
                    "case {case:?}: expected 200 from DeleteAddon, got {deleted:?} ({})",
                    deleted.message()
                );
                read_until(
                    &runtime,
                    "the add-on to leave the cluster",
                    || {
                        eks(
                            &router,
                            &runtime,
                            "GET",
                            &format!("/clusters/{cluster}/addons/{ADDON}"),
                            None,
                        )
                    },
                    |answer| answer.status == 404,
                );
                read_until_status(
                    &runtime,
                    &endpoint,
                    "the removed add-on's workload to leave the cluster",
                    DEPLOYMENT_PATH,
                    404,
                );

                // An add-on that is gone takes no update: the modelled refusal for a
                // resource this API does not hold.
                let refused = eks(
                    &router,
                    &runtime,
                    "POST",
                    &format!("/clusters/{cluster}/addons/{ADDON}/update"),
                    Some(json!({
                        "configurationValues":
                            json!({ replica_key.as_str(): shipped }).to_string(),
                    })),
                );
                assert_eq!(
                    (refused.status, refused.error_type.clone()),
                    (404, Some("ResourceNotFoundException".to_string())),
                    "case {case:?}: expected the modelled refusal of a removed add-on, got \
                     {refused:?} ({})",
                    refused.message()
                );
            }
        })
        .expect("spawn the eks addon-configuration thread")
        .join()
        .expect("the eks addon-configuration thread");
}
