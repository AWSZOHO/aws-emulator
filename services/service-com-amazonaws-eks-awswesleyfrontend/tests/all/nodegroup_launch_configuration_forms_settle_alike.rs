// SPDX-License-Identifier: CC0-1.0

//! WHICHEVER form a managed node group's create declared its nodes' launch configuration
//! in, the capacity it settles into is the same one a client observes.
//!
//! The RULE under test: **the settlement a managed node group's create owes is owed for
//! every node group it accepts, whatever the request stated about how the nodes launch.
//! The create answers in the transient status (`Nodegroup$status`, `NodegroupStatus` over
//! `CREATING | ACTIVE | ...`); once the span the clock owes that create has passed,
//! `DescribeNodegroup` reports `ACTIVE`, the cluster's Kubernetes API reports one node per
//! instance the group launched carrying `{type: Ready, status: "True"}`, and a pod
//! scheduled onto such a node has its image fetched as the group's `nodeRole` ("The IAM
//! role associated with your node group", `Nodegroup$nodeRole`) and then runs its program
//! to the terminal phase that program's exit status decides. None of that is conditional
//! on `amiType`, `instanceTypes`, `capacityType` or `launchTemplate`: those members state
//! WHAT the nodes are, not WHETHER the group comes up.**
//!
//! The rows differ along what the rule generalises over: the form the create declared the
//! launch configuration in — the AMI type and instance type stated outright, both left to
//! the documented defaults ("If you don't specify an instance type in a launch template or
//! for `instanceTypes`, then `t3.medium` is used, by default",
//! `CreateNodegroupRequest$instanceTypes`), Spot capacity spread over several instance
//! types (`CreateNodegroupRequest$capacityType`), and a launch template named instead of
//! them, which is the form that carries the AMI, the instance type and the disk itself
//! (`CreateNodegroupRequest$launchTemplate`).
//!
//! Each row pulls its pod's image through a pull through cache rule of its own, so what
//! the row shows is the whole chain a deploy-and-run client drives — group `ACTIVE`, a
//! `Ready` node, an authorized pull, a terminal phase — rather than only the status the
//! control plane reports. Amazon ECR holds the rules and decides the pull and IAM holds
//! the documents in force on the node role, so both are mounted beside this service on the
//! one shared engine ([`crate::nodegroup_node_pulls_its_cached_image::emulator`]). The
//! instances a node group launched are the ones the Amazon EC2 services report and no such
//! service is mounted here, so each row writes its instance into the same
//! `NodegroupCapacity::nodes` the create fills from them
//! ([`crate::kubernetes_cluster_resources::register_nodes`]).
//!
//! Every wait is for a CONDITION, re-read until it holds or a generous deadline passes;
//! nothing here measures elapsed time.

use std::time::{Duration, Instant};

use serde_json::{json, Value};
use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_objects::POD_PHASE_SUCCEEDED;
use service_com_amazonaws_eks_awswesleyfrontend::state::STATUS_CREATING;

use crate::certificate_authority::{create_cluster, REGION};
use crate::kubernetes_api::{dial, kubeconfig_of, poll_until_active, Kubeconfig};
use crate::kubernetes_cluster_resources::{instance, register_nodes};
use crate::nodegroup_lifecycle::create_nodegroup_in;
use crate::nodegroup_node_pulls_its_cached_image::{
    create_cache_rule, described_repositories, emulator, node_role, poll_until_nodegroup_active,
    proxy_registry_host, CONTAINER, ECR_READ_POLICY, WORKER_NODE_POLICY,
};

/// How long a polled condition is given before the case fails, and how often it is looked
/// at again. Generous: the spans these cases wait out are the service's own cluster, node
/// group, pod-start, image-pull and container-run spans.
const DEADLINE: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The subnets every node group of this suite launches into: two, because a cluster's
/// capacity is spread over the subnets its create named.
const SUBNETS: [&str; 2] = ["subnet-aaaa1111", "subnet-bbbb2222"];

/// The upstream repository and release every row's pod asks for, and the registry the
/// rules cache it from — one reference, so what tells the rows apart is the node group's
/// own declaration rather than the image.
const UPSTREAM_PATH: &str = "amazonlinux/amazonlinux";
const TAG: &str = "latest";

/// The one-shot program every row's container declares: it writes a line and exits zero
/// under a restart policy that starts nothing again, so the pod reaches a terminal phase.
const PROGRAM: [&str; 3] = ["sh", "-c", "echo pulled-ok"];

/// One row: the estate it stands up, the form its create declares the launch configuration
/// in, and the instance its group launched.
struct Row {
    case: &'static str,
    cluster: &'static str,
    nodegroup: &'static str,
    /// The pull through cache rule prefix this row's image is addressed under, so each row
    /// materialises a mirrored repository of its own.
    prefix: &'static str,
    /// The members the create states about HOW the nodes launch — the form under test.
    /// Merged over the members every create carries.
    declaration: Value,
    /// The instance the group's Auto Scaling group launched, as Amazon EC2 reports one.
    instance_id: &'static str,
    zone: &'static str,
    instance_type: &'static str,
    address: &'static str,
    pod: &'static str,
}

/// The whole `CreateNodegroup` body of a row: what every create of this suite carries,
/// with the row's own declaration of the launch configuration merged over it.
fn create_body(row: &Row, role: &str) -> Value {
    let mut body = json!({
        "nodegroupName": row.nodegroup,
        "nodeRole": role,
        "subnets": SUBNETS,
        "scalingConfig": { "minSize": 1, "maxSize": 1, "desiredSize": 1 },
    });
    let members = row
        .declaration
        .as_object()
        .expect("every row declares its launch configuration as members")
        .clone();
    for (member, value) in members {
        body[member] = value;
    }
    body
}

/// The pod a row submits: one container running the row's image under [`PROGRAM`].
fn manifest(row: &Row, image: &str) -> Value {
    json!({
        "metadata": { "name": row.pod },
        "spec": {
            "restartPolicy": "Never",
            "containers": [{
                "name": CONTAINER,
                "image": image,
                "command": PROGRAM,
            }],
        },
    })
}

/// The ONE node the cluster of `row` serves, asserted to be the instance the row's group
/// launched and to report `Ready=True`; answers the name it registered under.
async fn the_ready_node(config: &Kubeconfig, row: &Row, expected_name: &str) -> String {
    let case = row.case;
    let deadline = Instant::now() + DEADLINE;
    loop {
        let listed = dial(config, case, "GET", "/api/v1/nodes", None).await;
        assert_eq!(
            listed.status, 200,
            "case {case:?}: the cluster's nodes must be served, got {listed:?}"
        );
        let items = listed.body["items"].as_array().cloned().unwrap_or_default();
        if let Some(node) = items.first() {
            assert_eq!(
                items.len(),
                1,
                "case {case:?}: the cluster reports one node per instance its group \
                 launched, got {listed:?}"
            );
            assert_eq!(
                node["metadata"]["name"],
                json!(expected_name),
                "case {case:?}: the node names the instance it is, got {listed:?}"
            );
            let ready = node["status"]["conditions"]
                .as_array()
                .and_then(|conditions| {
                    conditions
                        .iter()
                        .find(|condition| condition["type"] == json!("Ready"))
                        .cloned()
                })
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the node must report a Ready condition, got {listed:?}")
                });
            assert_eq!(
                ready["status"],
                json!("True"),
                "case {case:?}: a node of an ACTIVE node group is Ready, got {ready}"
            );
            return expected_name.to_string();
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the group's instance to be reported as a node; the last \
             answer was {listed:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The pod of `row`, read again until it reports a terminal phase.
async fn terminal_pod(config: &Kubeconfig, row: &Row) -> Value {
    let case = row.case;
    let deadline = Instant::now() + DEADLINE;
    loop {
        let read = dial(
            config,
            case,
            "GET",
            &format!("/api/v1/namespaces/default/pods/{}", row.pod),
            None,
        )
        .await;
        let phase = read.body["status"]["phase"].clone();
        if phase == json!("Succeeded") || phase == json!("Failed") {
            return read.body;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the pod to reach a terminal phase; the last answer was \
             {read:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

#[tokio::test]
async fn every_launch_configuration_form_settles_into_a_ready_node_that_pulls_and_runs() {
    let (router, engine) = emulator();

    // The node role every group of this suite runs under: the two AWS-managed policies AWS
    // documents for one, so what decides each pull is the same grant and the rows differ
    // only in how their group declared its nodes.
    let role = node_role(
        &router,
        "eksLaunchFormNodeRole",
        &[WORKER_NODE_POLICY, ECR_READ_POLICY],
    )
    .await;
    let registry = proxy_registry_host(&router).await;

    let rows = vec![
        Row {
            case: "the AMI type and the instance type stated outright",
            cluster: "launch-form-stated",
            nodegroup: "stated",
            prefix: "ptc-stated",
            declaration: json!({
                "amiType": "AL2023_x86_64_STANDARD",
                "instanceTypes": ["t3.medium"],
            }),
            instance_id: "i-0aaa1111aaa1111aa",
            zone: "us-west-2a",
            instance_type: "t3.medium",
            address: "10.0.1.11",
            pod: "stated-probe",
        },
        Row {
            case: "neither stated, so the documented defaults decide the nodes",
            cluster: "launch-form-defaulted",
            nodegroup: "defaulted",
            prefix: "ptc-defaulted",
            declaration: json!({}),
            instance_id: "i-0bbb2222bbb2222bb",
            zone: "us-west-2b",
            instance_type: "t3.medium",
            address: "10.0.2.22",
            pod: "defaulted-probe",
        },
        Row {
            case: "Spot capacity spread over several instance types",
            cluster: "launch-form-spot",
            nodegroup: "spot",
            prefix: "ptc-spot",
            declaration: json!({
                "capacityType": "SPOT",
                "amiType": "AL2023_x86_64_STANDARD",
                "instanceTypes": ["t3.medium", "t3.large"],
            }),
            instance_id: "i-0ccc3333ccc3333cc",
            zone: "us-west-2c",
            instance_type: "t3.large",
            address: "10.0.3.33",
            pod: "spot-probe",
        },
        Row {
            case: "a launch template named instead, which carries the AMI and the type",
            cluster: "launch-form-template",
            nodegroup: "templated",
            prefix: "ptc-templated",
            declaration: json!({
                "launchTemplate": { "id": "lt-0123456789abcdef0", "version": "1" },
            }),
            instance_id: "i-0ddd4444ddd4444dd",
            zone: "us-west-2a",
            instance_type: "m5.large",
            address: "10.0.4.44",
            pod: "templated-probe",
        },
    ];

    for row in &rows {
        let case = row.case;

        // THE ESTATE: a cache rule the row's image is addressed under, a cluster, and the
        // node group whose create states this row's launch configuration.
        create_cache_rule(&router, row.prefix).await;
        let created = create_cluster(&router, REGION, row.cluster).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: the cluster must be created, got {created:?}"
        );
        let described = poll_until_active(&router, REGION, row.cluster).await;
        let config = kubeconfig_of(row.cluster, &described);

        let group =
            create_nodegroup_in(&router, REGION, row.cluster, &create_body(row, &role)).await;
        assert_eq!(
            group.status, 200,
            "case {case:?}: the node group must be created, got {group:?}"
        );
        assert_eq!(
            group.body["nodegroup"]["status"],
            json!(STATUS_CREATING),
            "case {case:?}: the create answers in the transient status, got {group:?}"
        );

        // THE SETTLEMENT the clock owes that create, and the node it registered.
        poll_until_nodegroup_active(&router, row.cluster, row.nodegroup).await;
        let launched = instance(row.instance_id, row.zone, row.instance_type, row.address);
        let node_name = launched.node_name().to_string();
        register_nodes(&engine, row.cluster, row.nodegroup, &[launched]);
        the_ready_node(&config, row, &node_name).await;

        // AND THE WORKLOAD such capacity exists for: a pod whose image is addressed under
        // the row's cache rule, pulled as the group's node role and run to its phase.
        let repository = format!("{}/{UPSTREAM_PATH}", row.prefix);
        let image = format!("{registry}/{repository}:{TAG}");
        let submitted = dial(
            &config,
            case,
            "POST",
            "/api/v1/namespaces/default/pods",
            Some(&manifest(row, &image)),
        )
        .await;
        assert_eq!(
            submitted.status, 201,
            "case {case:?}: the pod must be created, got {submitted:?}"
        );

        let concluded = terminal_pod(&config, row).await;
        assert_eq!(
            concluded["spec"]["nodeName"],
            json!(node_name),
            "case {case:?}: the pod runs on the node its group registered, got {concluded}"
        );
        assert_eq!(
            concluded["status"]["phase"],
            json!(POD_PHASE_SUCCEEDED),
            "case {case:?}: expected the phase the container's status decides, got {concluded}"
        );
        let held = concluded["status"]["containerStatuses"][0].clone();
        assert_eq!(
            held["state"]["terminated"]["exitCode"],
            json!(0),
            "case {case:?}: expected the status the program exited with, got {held}"
        );
        let image_id = held["imageID"].as_str().unwrap_or_default().to_string();
        assert!(
            image_id.contains("@sha256:"),
            "case {case:?}: expected the digest the registry resolved, got {image_id:?}"
        );

        // The pull was served THROUGH the rule, so the mirrored repository is one the
        // registry's own read reports.
        let held_repositories = described_repositories(&router).await;
        assert!(
            held_repositories.contains(&repository),
            "case {case:?}: the pull must materialise {repository:?} in the registry, got \
             {held_repositories:?}"
        );
    }
}
