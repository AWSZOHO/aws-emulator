// SPDX-License-Identifier: CC0-1.0

//! The cluster's node registry held against the capacity its managed node groups hold,
//! over DRAWN shapes rather than a handful of written ones.
//!
//! The RULE under test: **once the clock has settled a managed node group's create — the
//! move `Nodegroup$status` makes out of `CREATING` into `ACTIVE`, the transient and
//! terminal values of the `NodegroupStatus` enum the model targets that member at — the
//! cluster's Kubernetes API reports exactly one node per instance that node group's
//! capacity holds, no more and no fewer: each registered under the name its own instance
//! carries, labelled with the node group it belongs to and with the facts the instance
//! launched with, and carrying `{type: Ready, status: "True"}`. A cluster's whole node
//! collection is the UNION of its node groups' capacity and nothing else, and a pod the
//! client submits is placed on one of those nodes and runs to a terminal phase.**
//!
//! That is the capacity every deploy-and-wait client blocks on: a stack or a command-line
//! tool creates the node group and then waits for a node to report `Ready` and for its
//! workload to conclude, so a node group that settles without registering its instances,
//! or a cluster that reports a node for capacity nothing holds, leaves such a client
//! waiting on — or scheduling onto — capacity that is not there.
//!
//! It is an INVARIANT over a space rather than a list of named shapes, so it is asserted
//! with a GENERATOR: `proptest` draws HOW MANY instances each node group holds and what
//! each one launched as (its Availability Zone and instance type), together with the AMI
//! line and the capacity type the create declares, each from the catalog the model
//! publishes for that member. The sibling suites assert this rule on written rows of one
//! or two instances under one node group per cluster; what is drawn here is the
//! CARDINALITY and the coexistence — several node groups on ONE cluster, each holding a
//! drawn number of instances, so the collection is checked as the union it is. The seed is
//! a constant every assertion names, so a failing case is reached again by running the
//! test again; nothing is written to disk.
//!
//! The nodes a node group registered are the instances the Amazon EC2 services launched
//! for it, and no Amazon EC2 service is mounted in this crate's harness — so each case
//! writes its instances into the same `NodegroupCapacity::nodes` the node-group create
//! fills from those services, through the helper `kubernetes_cluster_resources.rs` already
//! owns. Every call under test is a real request: the create and the reads over the shared
//! wire harness, the node and pod reads at the address the cluster published for its
//! Kubernetes API. Every wait is for a CONDITION, re-read until it holds or a generous
//! deadline passes, and the one span a case would otherwise sit out is driven on the
//! record through the clock-driving writer `asynchronous_control_plane_windows.rs` already
//! owns; nothing here measures elapsed time.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_eks_awswesleyfrontend::state::kubernetes_objects::POD_PHASE_SUCCEEDED;
use service_com_amazonaws_eks_awswesleyfrontend::state::{
    NodeInstance, STATUS_ACTIVE, STATUS_CREATING,
};

use crate::asynchronous_control_plane_windows::hold_nodegroup_activation;
use crate::certificate_authority::REGION;
use crate::kubernetes_api::{dial, Kubeconfig};
use crate::kubernetes_cluster_resources::{instance, published_cluster, register_nodes};
use crate::kubernetes_container_run::pod_until;
use crate::nodegroup_data_plane_settlement::{ready_condition, served_nodes};
use crate::nodegroup_lifecycle::{create_nodegroup_in, describe_nodegroup, minimal_request};
use crate::wire::read_until;

/// The generator's seed, 32 bytes, named by every assertion below so a failure says which
/// draw produced it and the same draw is reached by running the test again.
const SEED: &str = "eks-nodegroup-capacity-registry!";

/// How many cases are drawn. BOUNDED: each one creates a node group on the single cluster
/// this suite stands up, and a cluster holds at most 30 of them
/// (`crate::state::MAX_NODEGROUPS_PER_CLUSTER`).
const DRAWN_CASES: usize = 12;

/// The largest number of instances a drawn node group's Auto Scaling group holds, which is
/// also the `maxSize` every create declares.
const MAX_INSTANCES: usize = 4;

/// The Availability Zones a drawn instance launched in: the zone names of the Region these
/// suites work in. What a node reports for its zone is the instance's own
/// (`topology.kubernetes.io/zone`), so the catalog is that Region's zones.
const ZONES: [&str; 4] = ["us-west-2a", "us-west-2b", "us-west-2c", "us-west-2d"];

/// The instance types a drawn instance launched as. Amazon EC2 instance types, among them
/// the one `CreateNodegroupRequest$instanceTypes` documents as the default ("if you don't
/// specify an instance type in a launch template or for instanceTypes, then t3.medium is
/// used, by default").
const INSTANCE_TYPES: [&str; 5] = [
    "t3.medium",
    "m5.large",
    "m6g.large",
    "c5.xlarge",
    "t4g.small",
];

/// The AMI lines a drawn create declares, from the published catalog of the enum the
/// member targets (`smithy_query(query="shape", shape="AMITypes")`): its Linux lines, whose
/// nodes run the POSIX program each case's pod declares. The Windows lines of that same
/// enum are a written row of the sibling `nodegroup_shape_does_not_decide_its_settlement`.
const AMI_LINES: [&str; 6] = [
    "AL2_x86_64",
    "AL2_ARM_64",
    "AL2023_x86_64_STANDARD",
    "AL2023_ARM_64_STANDARD",
    "BOTTLEROCKET_x86_64",
    "BOTTLEROCKET_ARM_64",
];

/// Every value the capacity-type member publishes
/// (`smithy_query(query="shape", shape="CapacityTypes")`).
const CAPACITY_TYPES: [&str; 3] = ["ON_DEMAND", "SPOT", "CAPACITY_BLOCK"];

/// The container every pod of this suite declares, and the one-shot program it runs: it
/// writes a line and exits zero under the policy that restarts nothing, so the pod reaches
/// the terminal phase a client waits for.
const CONTAINER: &str = "app";
const PROGRAM: [&str; 3] = ["sh", "-c", "echo pulled-ok"];

/// The image those pods declare: a reference no registry this emulator holds answers for,
/// so nothing here is decided by a PULL and what is under test is the capacity the pod was
/// placed on. What a node role's grants decide about a pull is the sibling
/// `nodegroup_node_pulls_its_cached_image.rs`.
const IMAGE: &str = "registry.example.com/registry-probe:1";

/// One drawn case: the instances the node group's Auto Scaling group holds, as indices
/// into [`ZONES`] and [`INSTANCE_TYPES`], and the shape its create declares.
#[derive(Debug, Clone)]
struct Drawn {
    launched: Vec<(usize, usize)>,
    ami: usize,
    capacity: usize,
}

/// The drawn cases. Nothing is written to disk — failure persistence is off and a drawn
/// case is a plain tuple of indices.
fn drawn_cases() -> Vec<Drawn> {
    use proptest::strategy::{Strategy, ValueTree};
    use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

    assert_eq!(
        SEED.len(),
        32,
        "seed {SEED:?}: the generator's seed is 32 bytes, got {}",
        SEED.len()
    );
    let mut runner = TestRunner::new_with_rng(
        Config {
            // The case count is this function's own, which draws one value tree per case;
            // what this configuration contributes is that no failure is persisted to disk.
            failure_persistence: None,
            ..Config::default()
        },
        TestRng::from_seed(RngAlgorithm::ChaCha, SEED.as_bytes()),
    );
    let strategy = (
        proptest::collection::vec(
            (0..ZONES.len(), 0..INSTANCE_TYPES.len()),
            0..=MAX_INSTANCES,
        ),
        0..AMI_LINES.len(),
        0..CAPACITY_TYPES.len(),
    );
    (0..DRAWN_CASES)
        .map(|case| {
            let (launched, ami, capacity) = strategy
                .new_tree(&mut runner)
                .unwrap_or_else(|error| {
                    panic!("seed {SEED:?}: case {case} could not be drawn: {error}")
                })
                .current();
            Drawn {
                launched,
                ami,
                capacity,
            }
        })
        .collect()
}

/// The instances of the case at `index`, as the Auto Scaling group and Amazon EC2 report
/// the ones they launched for it: an instance id and a private address of its own, so no
/// two cases of this cluster register the same node.
fn instances_of(index: usize, drawn: &Drawn) -> Vec<NodeInstance> {
    drawn
        .launched
        .iter()
        .enumerate()
        .map(|(held, (zone, kind))| {
            let id = format!("i-0{:016x}", index * MAX_INSTANCES + held);
            let address = format!("10.{}.{}.11", index + 1, held + 1);
            instance(&id, ZONES[*zone], INSTANCE_TYPES[*kind], &address)
        })
        .collect()
}

/// The `CreateNodegroup` request of a drawn case: the three required members, the shape it
/// declares, and a scaling configuration whose desired size is the capacity its Auto
/// Scaling group holds.
fn request_of(nodegroup: &str, drawn: &Drawn) -> Value {
    let mut request = minimal_request(nodegroup);
    request["amiType"] = json!(AMI_LINES[drawn.ami]);
    request["capacityType"] = json!(CAPACITY_TYPES[drawn.capacity]);
    request["scalingConfig"] = json!({
        "minSize": 0,
        "maxSize": MAX_INSTANCES,
        "desiredSize": drawn.launched.len(),
    });
    request
}

/// The nodes the cluster serves FOR `nodegroup`, asked for the way a client asks for the
/// nodes of one node group: the collection restricted by the label Amazon EKS puts the
/// node group's name in.
async fn nodes_of(config: &Kubeconfig, case: &str, nodegroup: &str) -> Vec<Value> {
    let read = dial(
        config,
        case,
        "GET",
        &format!("/api/v1/nodes?labelSelector=eks.amazonaws.com%2Fnodegroup%3D{nodegroup}"),
        None,
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case {case:?}: the node group's nodes must be served, got {read:?}"
    );
    read.body["items"].as_array().cloned().unwrap_or_default()
}

/// The value of `key` among the labels of `node`.
fn label(node: &Value, key: &str) -> Value {
    node["metadata"]["labels"][key].clone()
}

/// The names of `nodes`, as the registry reports them.
fn names_of(nodes: &[Value]) -> BTreeSet<String> {
    nodes
        .iter()
        .filter_map(|node| node["metadata"]["name"].as_str().map(str::to_string))
        .collect()
}

// ---------------------------------------------------------------------------
// RULE: see the module docs — the cluster's node registry is exactly the capacity its
// node groups hold, whatever shape each was declared with and however many instances it
// holds, and a pod submitted to it runs on that capacity.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_clusters_nodes_are_exactly_the_instances_its_node_groups_hold() {
    let cluster = "drawn-capacity-host";
    let (router, engine, config) = published_cluster(cluster).await;

    let cases = drawn_cases();
    // Every node the cluster is expected to serve, accumulated as the cases add their
    // capacity: the union the collection is checked against after each one.
    let mut expected: BTreeSet<String> = BTreeSet::new();
    // Whether any drawn case held capacity at all, so the workload arm below is known to
    // have run rather than silently skipped.
    let mut any_capacity = false;

    for (index, drawn) in cases.iter().enumerate() {
        let nodegroup = format!("drawn-{index:02}");
        let case = format!(
            "seed {SEED:?}: case {index} ({} instance(s), amiType {}, capacityType {})",
            drawn.launched.len(),
            AMI_LINES[drawn.ami],
            CAPACITY_TYPES[drawn.capacity]
        );
        let case = case.as_str();

        // The create reports the transient status a client polls on, whatever shape it
        // declared and whatever capacity the group will hold.
        let created = create_nodegroup_in(&router, REGION, cluster, &request_of(&nodegroup, drawn))
            .await;
        assert_eq!(
            created.status, 200,
            "{case}: expected 200 from CreateNodegroup, got {created:?}"
        );
        assert_eq!(
            created.body["nodegroup"]["status"],
            json!(STATUS_CREATING),
            "{case}: the create reports the status the group comes up in, got {created:?}"
        );

        // The instances the Amazon EC2 services launched for the group, and the clock's
        // move brought forward on the record so the case asserts the settled state rather
        // than sitting the span out.
        let instances = instances_of(index, drawn);
        register_nodes(&engine, cluster, &nodegroup, &instances);
        hold_nodegroup_activation(
            &engine,
            cluster,
            &nodegroup,
            SystemTime::now() - Duration::from_secs(1),
        );
        let settled = read_until(
            case,
            "the node group to reach ACTIVE",
            || describe_nodegroup(&router, cluster, &nodegroup),
            |answer| answer.body["nodegroup"]["status"] == json!(STATUS_ACTIVE),
        )
        .await;
        assert_eq!(
            settled.body["nodegroup"]["status"],
            json!(STATUS_ACTIVE),
            "{case}: the settled group reports the terminal status, got {settled:?}"
        );

        // ONE NODE PER INSTANCE THE GROUP HOLDS: no more and no fewer, each named for its
        // own instance and reporting what that instance launched with.
        let served = nodes_of(&config, case, &nodegroup).await;
        assert_eq!(
            served.len(),
            instances.len(),
            "{case}: the cluster must serve one node per instance the group holds, got {:?}",
            names_of(&served)
        );
        for (held, expected_instance) in instances.iter().enumerate() {
            let name = expected_instance.node_name();
            let node = served
                .iter()
                .find(|node| node["metadata"]["name"] == json!(name))
                .unwrap_or_else(|| {
                    panic!(
                        "{case}: instance {held} must be a node named {name:?}, got {:?}",
                        names_of(&served)
                    )
                });
            assert_eq!(
                ready_condition(case, node)["status"],
                json!("True"),
                "{case}: the node {name:?} must report Ready, got {node}"
            );
            assert_eq!(
                label(node, "eks.amazonaws.com/nodegroup"),
                json!(nodegroup),
                "{case}: the node {name:?} must name the group it belongs to, got {node}"
            );
            assert_eq!(
                label(node, "node.kubernetes.io/instance-type"),
                json!(expected_instance.instance_type),
                "{case}: the node {name:?} must report the type its instance launched as, \
                 got {node}"
            );
            assert_eq!(
                label(node, "topology.kubernetes.io/zone"),
                json!(expected_instance.availability_zone),
                "{case}: the node {name:?} must report the zone its instance launched in, \
                 got {node}"
            );
            // And it is reachable BY NAME, which is how a client reads one node.
            let read = dial(
                &config,
                case,
                "GET",
                &format!("/api/v1/nodes/{name}"),
                None,
            )
            .await;
            assert_eq!(
                (read.status, read.body["metadata"]["name"].clone()),
                (200, json!(name)),
                "{case}: the node {name:?} must be served by name, got {read:?}"
            );
        }

        // THE WHOLE COLLECTION IS THE UNION: every node of every group created so far and
        // no other — a cluster never reports a node no node group holds.
        expected.extend(instances.iter().map(|held| held.node_name().to_string()));
        let (listed, items) = served_nodes(&config, case).await;
        assert_eq!(
            names_of(&items),
            expected,
            "{case}: the cluster's nodes must be exactly the capacity its groups hold, got \
             {listed:?}"
        );

        // AND THE CAPACITY RUNS A WORKLOAD: a pod submitted to a cluster that has nodes is
        // placed on one of them and runs its program to a terminal phase.
        if expected.is_empty() {
            continue;
        }
        any_capacity = true;
        let pod = format!("probe-{index:02}");
        let admitted = dial(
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
            admitted.status, 201,
            "{case}: expected 201 from the pod create, got {admitted:?}"
        );
        let concluded = pod_until(&config, case, &pod, "the pod to reach a terminal phase", |read| {
            read.body["status"]["phase"] == json!(POD_PHASE_SUCCEEDED)
                || read.body["status"]["phase"] == json!("Failed")
        })
        .await;
        assert_eq!(
            concluded.body["status"]["phase"],
            json!(POD_PHASE_SUCCEEDED),
            "{case}: a pod whose one container exited zero succeeded, got {concluded:?}"
        );
        let placed = concluded.body["spec"]["nodeName"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        assert!(
            expected.contains(&placed),
            "{case}: expected the pod on one of the cluster's own nodes {expected:?}, got \
             {placed:?}"
        );
    }

    assert!(
        any_capacity,
        "seed {SEED:?}: the drawn cases must include capacity for the workload arm to run, \
         got {cases:?}"
    );
}
