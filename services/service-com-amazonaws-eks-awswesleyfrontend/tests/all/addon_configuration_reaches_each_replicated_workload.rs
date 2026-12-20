// SPDX-License-Identifier: CC0-1.0

//! The replica count an install configures, carried to the workload of EVERY add-on
//! the catalogue publishes such a count for — not only the one whose Deployment is
//! named after the add-on itself.
//!
//! The RULE under test: an installed add-on IS a workload of the cluster it was
//! installed on, so the replica count its `configurationValues` names — under the key
//! that add-on's OWN published document declares it by — is the count the Deployment
//! that add-on installs reports in `spec.replicas` and converges to in
//! `status.readyReplicas`; an `UpdateAddon` carrying another count moves both, because
//! the install is reconciled rather than written once; and a `DeleteAddon` that
//! preserves nothing takes that Deployment off the cluster, after which a read of the
//! object answers the not-found every Kubernetes client reads a missing object as and a
//! further `UpdateAddon` is refused as the API models a missing add-on.
//!
//! `addon_configuration_reaches_the_workload.rs` drives that rule over the counts ONE
//! add-on is installed with. What this suite adds is the other half of what the rule
//! generalises over: the ADD-ON. The rows differ in the key the add-on's document
//! spells its count by (`replicas` and `replicaCount`, the two spellings the published
//! charts use), in the count its build ships, and in the NAME of the Deployment the
//! install writes — which for one row is a component's name rather than the add-on's,
//! so a cluster that only ever answered for an object named after the add-on would fail
//! it.
//!
//! The clients are the shared ones: the wire harness in `tests/all/wire.rs` for the
//! control plane and the kubeconfig-built dialler in `tests/all/kubernetes_api.rs` for
//! the cluster's own API server.

use std::time::{Duration, Instant};

use serde_json::Value;
use smithy_server_runtime::MultiServiceRouter;

use crate::addon_catalog_publication::{configuration_schema, schema_root};
use crate::addon_deletion::delete_addon;
use crate::addon_lifecycle::{catalog_builds, create_addon, default_cluster_version, describe_addon};
use crate::certificate_authority::REGION;
use crate::kubernetes_api::{dial, Kubeconfig};
use crate::kubernetes_cluster_resources::{
    active_nodegroup, instance, published_cluster, register_nodes,
};
use crate::wire::{call, encode_label, error_code, Answer};

/// How long a polled condition is given before a case fails. Generous: the spans waited
/// out are the service's own and nothing here measures elapsed time.
const DEADLINE: Duration = Duration::from_secs(60);

/// How often a polled condition is looked at again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The namespace both add-ons below install into, which is where their workloads are
/// read.
const KUBE_SYSTEM: &str = "kube-system";

/// One add-on the catalogue publishes a replica count for, and the counts a row asks
/// for.
struct Configured {
    case: &'static str,
    /// The add-on installed.
    addon: &'static str,
    /// The Deployment its install writes, which is the object the count is read off.
    workload: &'static str,
    /// The key its published document declares the replica count by.
    key: &'static str,
    /// How far past the count the build ships the install asks for.
    installed_above_shipped: u64,
    /// How far past it the update then asks for.
    reconfigured_above_shipped: u64,
}

/// The add-ons this suite drives the rule over.
///
/// SOURCE, per row: the key is the one the document
/// `DescribeAddonConfiguration` publishes for the add-on declares its count by (each
/// row's key is checked against that document below rather than trusted), and the
/// Deployment is the workload Amazon EKS documents the add-on as installing — the name
/// `kubectl -n kube-system get deployments` reports it by.
const PUBLISHED_REPLICA_COUNTS: &[Configured] = &[
    Configured {
        case: "the metrics server, whose Deployment carries the add-on's own name",
        addon: "metrics-server",
        workload: "metrics-server",
        key: "replicas",
        installed_above_shipped: 1,
        reconfigured_above_shipped: 0,
    },
    Configured {
        case: "the EBS CSI driver, whose controller Deployment is named for the component",
        addon: "aws-ebs-csi-driver",
        workload: "ebs-csi-controller",
        key: "replicaCount",
        installed_above_shipped: 2,
        reconfigured_above_shipped: 1,
    },
];

/// The path one add-on's Deployment is addressed at on the cluster's API server.
fn deployment_path(workload: &str) -> String {
    format!("/apis/apps/v1/namespaces/{KUBE_SYSTEM}/deployments/{workload}")
}

/// `UpdateAddon` over its modelled route.
async fn update_addon(
    router: &MultiServiceRouter,
    cluster: &str,
    addon: &str,
    body: &Value,
) -> Answer {
    call(
        router,
        REGION,
        "POST",
        &format!(
            "/clusters/{}/addons/{}/update",
            encode_label(cluster),
            encode_label(addon)
        ),
        &body.to_string(),
    )
    .await
}

/// The count the published document declares as the one the build SHIPS, read the way
/// a client reads it: the `default` of the integer key that document spells the count
/// by.
fn shipped_replicas(case: &str, key: &str, document: &Value) -> u64 {
    let declared = &schema_root(document)["properties"][key];
    assert_eq!(
        declared["type"],
        serde_json::json!("integer"),
        "case {case:?}: the published document must declare {key:?} as an integer, got \
         {declared:?}"
    );
    declared["default"].as_u64().unwrap_or_else(|| {
        panic!("case {case:?}: the published document must declare the shipped count as the \
                default of {key:?}, got {declared:?}")
    })
}

/// Read one add-on's Deployment until `holds` is true of the answer, or the deadline
/// passes.
async fn deployment_until<Holds>(
    config: &Kubeconfig,
    case: &str,
    workload: &str,
    what: &str,
    holds: Holds,
) -> Value
where
    Holds: Fn(u16, &Value) -> bool,
{
    let path = deployment_path(workload);
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = dial(config, case, "GET", &path, None).await;
        if holds(read.status, &read.body) {
            return read.body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {what} never held, last read {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `DescribeAddon` until `holds` is true of the answer, or the deadline passes.
async fn addon_until<Holds>(
    router: &MultiServiceRouter,
    cluster: &str,
    addon: &str,
    case: &str,
    what: &str,
    holds: Holds,
) -> Answer
where
    Holds: Fn(&Answer) -> bool,
{
    let deadline = Instant::now() + DEADLINE;
    loop {
        let described = describe_addon(router, cluster, addon).await;
        if holds(&described) {
            return described;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: {what} never held, last read {described:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

// ---------------------------------------------------------------------------
// RULE: the replica count an install's `configurationValues` names under the add-on's
// own published key is the count that add-on's Deployment runs and converges to, an
// update moves it, and a delete that preserves nothing takes the Deployment away with
// the add-on — whatever the add-on, the key's spelling or the workload's name.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn every_published_replica_count_reaches_its_addons_own_workload() {
    let cluster = "addon-replicas-per-workload";
    let (router, engine, config) = published_cluster(cluster).await;
    active_nodegroup(&router, cluster, "workers").await;
    register_nodes(
        &engine,
        cluster,
        "workers",
        &[
            instance("i-0aaa1111aaa1111aa", "us-west-2a", "t3.medium", "10.0.1.11"),
            instance("i-0bbb2222bbb2222bb", "us-west-2b", "t3.medium", "10.0.2.12"),
        ],
    );
    let kubernetes_version = default_cluster_version(&router).await;

    for row in PUBLISHED_REPLICA_COUNTS {
        let case = row.case;

        // The build the catalogue offers THIS cluster, and the count that build ships —
        // both read off the emulator rather than written here.
        let builds = catalog_builds(&router, row.addon, &kubernetes_version).await;
        let build = builds
            .iter()
            .filter_map(|build| build["addonVersion"].as_str())
            .next()
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: the catalogue must offer this cluster a build of {:?}, got \
                     {builds:?}",
                    row.addon
                )
            })
            .to_string();
        let document = configuration_schema(&router, row.addon, &build).await;
        let shipped = shipped_replicas(case, row.key, &document);
        let installed = shipped + row.installed_above_shipped;
        let reconfigured = shipped + row.reconfigured_above_shipped;

        // Nothing of this add-on is on the cluster yet: the path ANSWERS, with the
        // not-found every Kubernetes client reads a missing object as.
        let before = dial(&config, case, "GET", &deployment_path(row.workload), None).await;
        assert_eq!(
            before.status, 404,
            "case {case:?}: an add-on that is not installed runs no workload, got {before:?}"
        );

        let request = serde_json::json!({
            "addonName": row.addon,
            "addonVersion": build,
            "configurationValues": serde_json::json!({ row.key: installed }).to_string(),
            // What a client asks for when the add-on's resources may already be in the
            // cluster.
            "resolveConflicts": "OVERWRITE",
        });
        let created = create_addon(&router, cluster, &request).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateAddon, got {created:?}"
        );

        // The control plane settles the install, and the workload it applied then
        // reports the count asked for and has converged to it.
        let settled = addon_until(
            &router,
            cluster,
            row.addon,
            case,
            "the install settled ACTIVE",
            |answer| answer.body["addon"]["status"] == serde_json::json!("ACTIVE"),
        )
        .await;
        assert_eq!(
            settled.body["addon"]["configurationValues"],
            request["configurationValues"],
            "case {case:?}: the add-on reports the configuration it was installed with, got \
             {settled:?}"
        );
        let workload = deployment_until(
            &config,
            case,
            row.workload,
            "the installed add-on's workload ran the configured replicas",
            |status, body| {
                status == 200
                    && body["spec"]["replicas"] == serde_json::json!(installed)
                    && body["status"]["readyReplicas"] == serde_json::json!(installed)
            },
        )
        .await;
        assert_eq!(
            workload["status"]["availableReplicas"],
            serde_json::json!(installed),
            "case {case:?}: every ready replica is available, got {workload:?}"
        );

        // A change to the count MOVES the workload: the install is reconciled rather
        // than written once.
        let updated = update_addon(
            &router,
            cluster,
            row.addon,
            &serde_json::json!({
                "configurationValues":
                    serde_json::json!({ row.key: reconfigured }).to_string(),
                "resolveConflicts": "OVERWRITE",
            }),
        )
        .await;
        assert_eq!(
            updated.status, 200,
            "case {case:?}: expected 200 from UpdateAddon, got {updated:?}"
        );
        deployment_until(
            &config,
            case,
            row.workload,
            "the reconfigured count reached the workload",
            |status, body| {
                status == 200
                    && body["spec"]["replicas"] == serde_json::json!(reconfigured)
                    && body["status"]["readyReplicas"] == serde_json::json!(reconfigured)
            },
        )
        .await;

        // And the removal takes the workload with it.
        let deleted = delete_addon(&router, cluster, row.addon, Some(false)).await;
        assert_eq!(
            deleted.status, 200,
            "case {case:?}: expected 200 from DeleteAddon, got {deleted:?}"
        );
        addon_until(
            &router,
            cluster,
            row.addon,
            case,
            "the add-on left the cluster",
            |answer| answer.status == 404,
        )
        .await;
        deployment_until(
            &config,
            case,
            row.workload,
            "the removed add-on's workload left the cluster",
            |status, _| status == 404,
        )
        .await;

        // An add-on that is gone takes no update: the modelled refusal for a resource
        // this API does not hold.
        let refused = update_addon(
            &router,
            cluster,
            row.addon,
            &serde_json::json!({
                "configurationValues": serde_json::json!({ row.key: shipped }).to_string(),
            }),
        )
        .await;
        assert_eq!(
            refused.status, 404,
            "case {case:?}: expected 404 from UpdateAddon on a removed add-on, got {refused:?}"
        );
        assert_eq!(
            error_code(&refused),
            "ResourceNotFoundException",
            "case {case:?}: expected the modelled refusal, got {refused:?}"
        );
    }
}
