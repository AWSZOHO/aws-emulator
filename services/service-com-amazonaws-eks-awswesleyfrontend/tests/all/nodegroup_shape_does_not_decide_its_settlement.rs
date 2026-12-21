// SPDX-License-Identifier: CC0-1.0

//! WHAT a managed node group was declared as, against WHETHER it ever comes up.
//!
//! The RULE under test: **a managed node group's move out of the transient status its
//! create reports is owed by the CLOCK from that create alone and is decided by nothing
//! the request declared — so whichever published `amiType` (`AMITypes`), `capacityType`
//! (`CapacityTypes`), `instanceTypes` and `diskSize` a create names, `DescribeNodegroup`
//! reports the group `ACTIVE` once that move is due, the cluster's Kubernetes API then
//! reports one node per instance the group holds carrying `{type: Ready, status:
//! "True"}`, and each such node reports the facts THAT shape decides: the platform its
//! AMI type runs (`kubernetes.io/os`, `kubernetes.io/arch`), the capacity type the group
//! was created with (`eks.amazonaws.com/capacityType`), the type the instance launched as
//! (`node.kubernetes.io/instance-type`) and the group it belongs to
//! (`eks.amazonaws.com/nodegroup`) — capacity the scheduler then places a pod on, which
//! runs its program to a terminal phase.**
//!
//! That is the chain every deploy-and-wait client blocks on: a stack or a command-line
//! tool creates the group once and then waits for `ACTIVE`, for a Ready node and for its
//! workload. A shape that never settles leaves such a client waiting for capacity that
//! never arrives, with nothing it could assert — and a shape whose nodes came up
//! reporting another platform's facts would send its workload somewhere it cannot run.
//!
//! The rows differ along what the rule generalises over — the SHAPE the create declares:
//! a create that declares no shape at all (so the group carries this service's defaults),
//! an arm64 AMI line on Spot capacity, a Bottlerocket line with a declared root volume,
//! and a Windows line. Each value is one the model publishes for its member (the enums
//! above, read through `smithy_query`), and only the last of the four is also exercised
//! by the sibling suites of this crate.
//!
//! The nodes a node group registered are the instances the Amazon EC2 services launched
//! for it, and no Amazon EC2 service is mounted in this crate's harness — so each row
//! writes its instance into the same `NodegroupCapacity::nodes` the node-group create
//! fills from those services, through the helper `kubernetes_cluster_resources.rs`
//! already owns. Every call under test is a real request: the create and the reads over
//! the shared wire harness, the node and pod reads at the address the cluster published
//! for its Kubernetes API. Every wait is for a CONDITION, re-read until it holds or a
//! generous deadline passes; nothing here measures elapsed time or sleeps a span out.

use serde_json::{json, Value};
use service_com_amazonaws_eks_awswesleyfrontend::state::{STATUS_ACTIVE, STATUS_CREATING};

use crate::certificate_authority::REGION;
use crate::kubernetes_api::dial;
use crate::kubernetes_cluster_resources::{instance, published_cluster, register_nodes};
use crate::kubernetes_container_run::pod_until;
use crate::nodegroup_data_plane_settlement::{ready_condition, served_nodes};
use crate::nodegroup_lifecycle::{create_nodegroup_in, describe_nodegroup, minimal_request};
use crate::wire::read_until;

/// The container every pod of this suite declares, and the one-shot program it runs: it
/// writes a line and exits zero under the policy that restarts nothing, so the pod
/// reaches the terminal phase a client waits for.
const CONTAINER: &str = "app";
const PROGRAM: [&str; 3] = ["sh", "-c", "echo pulled-ok"];

/// The image the pod declares: a reference no registry this emulator holds answers for,
/// so nothing here is decided by a PULL and what is under test is the capacity the pod
/// was placed on. What the node role's grants decide about a pull is the sibling
/// `nodegroup_node_pulls_its_cached_image.rs`.
const IMAGE: &str = "registry.example.com/shape-probe:1";

/// One row: the shape a create declares, and the facts the node that comes up under it
/// reports.
struct Row {
    case: &'static str,
    cluster: &'static str,
    nodegroup: &'static str,
    /// The shape members the create declares, each left out of the request when `None`.
    ami_type: Option<&'static str>,
    capacity_type: Option<&'static str>,
    disk_size: Option<i64>,
    /// The instance the node group's Auto Scaling group launched, as the Amazon EC2
    /// services report one: its id, Availability Zone, type and private address. The
    /// type is also what the create names in `instanceTypes`, so what the group was
    /// created with and what it launched agree.
    instance_id: &'static str,
    zone: &'static str,
    instance_type: &'static str,
    address: &'static str,
    /// What the node group REPORTS for the two shape members above, which for a create
    /// that declared neither is the default this service fills in.
    reported_ami_type: &'static str,
    reported_capacity_type: &'static str,
    /// The platform that AMI line runs, as the node's own labels spell it.
    operating_system: &'static str,
    architecture: &'static str,
    /// The pod this row submits, and `None` for a row whose nodes run no POSIX shell —
    /// a Windows node takes no `sh` program, so the workload arm is driven on the rows
    /// whose platform the program it declares belongs to.
    pod: Option<&'static str>,
}

/// The rows (see the module docs).
const ROWS: &[Row] = &[
    Row {
        case: "a create that declares no shape at all",
        cluster: "shape-default-host",
        nodegroup: "shape-default",
        ami_type: None,
        capacity_type: None,
        disk_size: None,
        instance_id: "i-0a1a1a1a1a1a1a1a1",
        zone: "us-west-2a",
        instance_type: "t3.medium",
        address: "10.0.1.11",
        reported_ami_type: "AL2023_x86_64_STANDARD",
        reported_capacity_type: "ON_DEMAND",
        operating_system: "linux",
        architecture: "amd64",
        pod: Some("shape-probe-default"),
    },
    Row {
        case: "an arm64 AMI line on Spot capacity",
        cluster: "shape-arm-host",
        nodegroup: "shape-arm",
        ami_type: Some("AL2023_ARM_64_STANDARD"),
        capacity_type: Some("SPOT"),
        disk_size: None,
        instance_id: "i-0b2b2b2b2b2b2b2b2",
        zone: "us-west-2b",
        instance_type: "m6g.large",
        address: "10.0.2.22",
        reported_ami_type: "AL2023_ARM_64_STANDARD",
        reported_capacity_type: "SPOT",
        operating_system: "linux",
        architecture: "arm64",
        pod: Some("shape-probe-arm"),
    },
    Row {
        case: "a Bottlerocket AMI line with a declared root volume",
        cluster: "shape-bottlerocket-host",
        nodegroup: "shape-bottlerocket",
        ami_type: Some("BOTTLEROCKET_x86_64"),
        capacity_type: Some("ON_DEMAND"),
        disk_size: Some(80),
        instance_id: "i-0c3c3c3c3c3c3c3c3",
        zone: "us-west-2c",
        instance_type: "m5.large",
        address: "10.0.3.33",
        reported_ami_type: "BOTTLEROCKET_x86_64",
        reported_capacity_type: "ON_DEMAND",
        operating_system: "linux",
        architecture: "amd64",
        pod: Some("shape-probe-bottlerocket"),
    },
    Row {
        case: "a Windows AMI line",
        cluster: "shape-windows-host",
        nodegroup: "shape-windows",
        ami_type: Some("WINDOWS_CORE_2022_x86_64"),
        capacity_type: Some("ON_DEMAND"),
        disk_size: None,
        instance_id: "i-0d4d4d4d4d4d4d4d4",
        zone: "us-west-2a",
        instance_type: "m5.large",
        address: "10.0.4.44",
        reported_ami_type: "WINDOWS_CORE_2022_x86_64",
        reported_capacity_type: "ON_DEMAND",
        operating_system: "windows",
        architecture: "amd64",
        pod: None,
    },
];

/// The request `row`'s create carries: the three required members, the shape the row
/// declares, and the one instance type its Auto Scaling group launches.
fn request_of(row: &Row) -> Value {
    let mut request = minimal_request(row.nodegroup);
    if let Some(ami_type) = row.ami_type {
        request["amiType"] = json!(ami_type);
    }
    if let Some(capacity_type) = row.capacity_type {
        request["capacityType"] = json!(capacity_type);
    }
    if let Some(disk_size) = row.disk_size {
        request["diskSize"] = json!(disk_size);
    }
    request["instanceTypes"] = json!([row.instance_type]);
    request["scalingConfig"] = json!({ "minSize": 1, "maxSize": 1, "desiredSize": 1 });
    request
}

/// The value of `key` among the labels of `node`.
fn label(node: &Value, key: &str) -> Value {
    node["metadata"]["labels"][key].clone()
}

#[tokio::test]
async fn every_declared_node_group_shape_settles_into_a_ready_node_that_runs_a_pod() {
    for row in ROWS {
        let case = row.case;
        let (router, engine, config) = published_cluster(row.cluster).await;

        // The create answers with the transient status a client polls on, whatever shape
        // it declared.
        let created = create_nodegroup_in(&router, REGION, row.cluster, &request_of(row)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateNodegroup, got {created:?}"
        );
        assert_eq!(
            created.body["nodegroup"]["status"],
            json!(STATUS_CREATING),
            "case {case:?}: the create reports the status the group comes up in, got {created:?}"
        );

        // The instances the Amazon EC2 services launched for the group.
        let launched = instance(row.instance_id, row.zone, row.instance_type, row.address);
        register_nodes(
            &engine,
            row.cluster,
            row.nodegroup,
            std::slice::from_ref(&launched),
        );

        // And the clock owes it ACTIVE: reached by LOOKING AGAIN, with nothing but the
        // read a waiting client was already making.
        let settled = read_until(
            case,
            "the node group to settle ACTIVE",
            || describe_nodegroup(&router, row.cluster, row.nodegroup),
            |answer| answer.body["nodegroup"]["status"] == json!(STATUS_ACTIVE),
        )
        .await;
        assert_eq!(
            settled.body["nodegroup"]["amiType"],
            json!(row.reported_ami_type),
            "case {case:?}: the settled group reports the AMI line it runs, got {settled:?}"
        );
        assert_eq!(
            settled.body["nodegroup"]["capacityType"],
            json!(row.reported_capacity_type),
            "case {case:?}: the settled group reports the capacity it runs on, got {settled:?}"
        );
        assert!(
            !settled.body["nodegroup"]["diskSize"].is_null(),
            "case {case:?}: the settled group reports the root volume of its instances, got \
             {settled:?}"
        );

        // The cluster now serves that instance as a node of its own, Ready, reporting the
        // facts the declared shape decides.
        let (listed, items) = served_nodes(&config, case).await;
        assert_eq!(
            items.len(),
            1,
            "case {case:?}: one node per instance the group holds, got {listed:?}"
        );
        let name = launched.node_name().to_string();
        let node = items
            .iter()
            .find(|node| node["metadata"]["name"] == json!(name))
            .unwrap_or_else(|| {
                panic!("case {case:?}: the node {name:?} must be reported, got {items:?}")
            });
        let ready = ready_condition(case, node);
        assert_eq!(
            ready["status"],
            json!("True"),
            "case {case:?}: the node {name:?} of a settled group has registered, got {ready:?}"
        );
        for (key, expected) in [
            ("kubernetes.io/os", row.operating_system),
            ("kubernetes.io/arch", row.architecture),
            ("eks.amazonaws.com/capacityType", row.reported_capacity_type),
            ("node.kubernetes.io/instance-type", row.instance_type),
            ("eks.amazonaws.com/nodegroup", row.nodegroup),
        ] {
            let actual = label(node, key);
            assert_eq!(
                actual,
                json!(expected),
                "case {case:?}: the node must report {key} as {expected:?}, got {actual:?} in \
                 {node:?}"
            );
        }

        // And it is capacity the cluster SCHEDULES on: the pod a client submits next is
        // placed on that node and its container runs there to a terminal phase.
        let Some(pod) = row.pod else {
            continue;
        };
        let submitted = dial(
            &config,
            case,
            "POST",
            "/api/v1/namespaces/default/pods",
            Some(&json!({
                "metadata": { "name": pod },
                "spec": {
                    "restartPolicy": "Never",
                    "containers": [{
                        "name": CONTAINER,
                        "image": IMAGE,
                        "command": PROGRAM,
                    }],
                },
            })),
        )
        .await;
        assert_eq!(
            submitted.status, 201,
            "case {case:?}: the pod must be created, got {submitted:?}"
        );
        let concluded = pod_until(
            &config,
            case,
            pod,
            "the pod to reach a terminal phase",
            |read| {
                read.body["status"]["phase"] == json!("Succeeded")
                    || read.body["status"]["phase"] == json!("Failed")
            },
        )
        .await;
        assert_eq!(
            concluded.body["status"]["phase"],
            json!("Succeeded"),
            "case {case:?}: the program exits zero, so the pod succeeds, got {concluded:?}"
        );
        assert_eq!(
            concluded.body["spec"]["nodeName"],
            json!(name),
            "case {case:?}: the pod runs on the node the group registered, got {concluded:?}"
        );
    }
}
