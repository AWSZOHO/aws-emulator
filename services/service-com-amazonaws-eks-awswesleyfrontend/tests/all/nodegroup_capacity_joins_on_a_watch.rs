// SPDX-License-Identifier: CC0-1.0

//! A client that waits for worker capacity by WATCHING the cluster's node collection is
//! TOLD when the capacity of a node group it created joins.
//!
//! The RULE under test: **the move the clock owes a managed node group out of the
//! transient status its create reports (`Nodegroup$status`, which the model targets at
//! `NodegroupStatus`) is materialised by any later look at the cluster, whether that look
//! is a control-plane read or a stream the cluster's own Kubernetes API is holding open —
//! so a watch of the node collection (`GET /api/v1/nodes?watch=true`, which is what a
//! client that waits for a node condition drives) reports every instance the node group
//! holds as an `ADDED` event carrying a `Node` with `{type: Ready, status: "True"}` and
//! the `eks.amazonaws.com/nodegroup` label naming that group, with no call about the node
//! group made between its create and the event; and the control plane then reports the
//! node group in the terminal status the stream already told the client about.**
//!
//! That is the only way a client built on a Kubernetes client observes capacity arriving:
//! such a client LISTS and then WATCHES, it does not poll. A node group whose settlement
//! happened only where somebody read the node collection as a document would leave a
//! client holding a watch waiting for capacity it is never told about — and a wait that is
//! never answered is a client that spends its whole budget and asserts nothing, rather
//! than one that fails.
//!
//! The rows differ along what the rule generalises over: how many instances the node group
//! holds (which decides how many nodes have to be reported), when the instances are
//! recorded relative to the watch being opened, and the form of the watch request — a
//! plain one, and the one a client that builds its cache from the stream alone asks for
//! (`sendInitialEvents` from `resourceVersion=0`).
//!
//! The nodes a node group registered are the instances the Amazon EC2 services launched
//! for it, and no Amazon EC2 service is mounted in this crate's harness — so the rows write
//! them into the same `NodegroupCapacity::nodes` the node-group create fills from those
//! services, through the helper `kubernetes_cluster_resources.rs` already owns. The watch
//! itself is read with the raw client `kubernetes_watch_stream.rs` already owns: a TLS
//! connection to the published address trusting nothing but the published certificate
//! authority, and the chunked body read as it arrives. Every wait is for a CONDITION, read
//! again until it holds or a generous deadline passes; nothing here measures elapsed time.

use serde_json::{json, Value};
use service_com_amazonaws_eks_awswesleyfrontend::state::{STATUS_ACTIVE, STATUS_CREATING};

use crate::certificate_authority::REGION;
use crate::kubernetes_cluster_resources::{instance, published_cluster, register_nodes};
use crate::kubernetes_watch_stream::{until, Watching};
use crate::nodegroup_lifecycle::{create_nodegroup_in, describe_nodegroup, minimal_request};

/// How long the client asks the server to hold the stream open for.
///
/// GENEROUS, and far above the span the service owes a node group's move: the loop below
/// returns the moment the events it waits for have arrived, so this is only the window in
/// which they may arrive — nothing here is bounded by how fast the host runs.
const WATCH_SECONDS: u64 = 120;

/// One instance an Auto Scaling group launched for a node group, as `(instance id,
/// Availability Zone, instance type, private address)`.
type Launched = (&'static str, &'static str, &'static str, &'static str);

/// When the instances the group holds are recorded, relative to the watch being opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recorded {
    /// Before the client opens its watch, so the capacity exists and only the node group's
    /// own move is still owed.
    BeforeTheWatchOpens,
    /// After it, so both the capacity and the move arrive while the stream is open.
    AfterTheWatchOpens,
}

/// One row: the node group, the instances its Auto Scaling group holds, when they are
/// recorded, and the form of the watch request the client makes.
struct Row {
    case: &'static str,
    cluster: &'static str,
    nodegroup: &'static str,
    launched: &'static [Launched],
    recorded: Recorded,
    /// Whether the client asks for the collection itself on the stream
    /// (`sendInitialEvents=true&resourceVersion=0`) rather than listing it first.
    sends_initial_events: bool,
}

/// The rows. They differ along how many instances the group holds, when those instances
/// are recorded and which form of watch request the client makes.
const ROWS: &[Row] = &[
    Row {
        case: "one instance, recorded before a plain watch is opened",
        cluster: "watched-capacity-one",
        nodegroup: "joining-one",
        launched: &[("i-0cc33333cc33333cc", "us-west-2a", "t3.medium", "10.0.7.71")],
        recorded: Recorded::BeforeTheWatchOpens,
        sends_initial_events: false,
    },
    Row {
        case: "two instances in two zones, recorded after a watch that sends the initial \
               events is opened",
        cluster: "watched-capacity-two",
        nodegroup: "joining-two",
        launched: &[
            ("i-0dd44444dd44444ee", "us-west-2b", "m5.large", "10.0.8.82"),
            ("i-0ee55555ee55555ff", "us-west-2c", "t3.large", "10.0.9.93"),
        ],
        recorded: Recorded::AfterTheWatchOpens,
        sends_initial_events: true,
    },
];

/// Whether `node` carries the condition a client waits on: `{type: Ready, status:
/// "True"}`.
fn is_ready(node: &Value) -> bool {
    node["status"]["conditions"]
        .as_array()
        .is_some_and(|conditions| {
            conditions.iter().any(|condition| {
                condition["type"] == json!("Ready") && condition["status"] == json!("True")
            })
        })
}

/// Whether `event` reports the node `name` as added, Ready and belonging to `nodegroup`.
fn joined(event: &Value, nodegroup: &str, name: &str) -> bool {
    event["type"] == json!("ADDED")
        && event["object"]["kind"] == json!("Node")
        && event["object"]["metadata"]["name"] == json!(name)
        && event["object"]["metadata"]["labels"]["eks.amazonaws.com/nodegroup"] == json!(nodegroup)
        && is_ready(&event["object"])
}

// ---------------------------------------------------------------------------
// RULE: see the module docs — the node group's clock-owed move reaches a client that only
// holds a watch open on the cluster's nodes, and the control plane then agrees with it.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_watch_of_the_clusters_nodes_is_told_when_a_node_groups_capacity_joins() {
    for row in ROWS {
        let Row {
            case,
            cluster,
            nodegroup,
            launched,
            recorded,
            sends_initial_events,
        } = row;
        let (router, engine, config) = published_cluster(cluster).await;

        // The ONE call this client makes about the node group until the verdict below.
        let created =
            create_nodegroup_in(&router, REGION, cluster, &minimal_request(nodegroup)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected 200 from CreateNodegroup, got {created:?}"
        );
        assert_eq!(
            created.body["nodegroup"]["status"],
            json!(STATUS_CREATING),
            "case {case:?}: the create reports the transient status a client waits on, got \
             {created:?}"
        );

        let instances: Vec<_> = launched
            .iter()
            .map(|(id, zone, instance_type, address)| instance(id, zone, instance_type, address))
            .collect();
        let names: Vec<String> = instances
            .iter()
            .map(|held| held.node_name().to_string())
            .collect();
        if *recorded == Recorded::BeforeTheWatchOpens {
            register_nodes(&engine, cluster, nodegroup, &instances);
        }

        let path = if *sends_initial_events {
            format!(
                "/api/v1/nodes?watch=true&sendInitialEvents=true&resourceVersion=0\
                 &timeoutSeconds={WATCH_SECONDS}"
            )
        } else {
            format!("/api/v1/nodes?watch=true&timeoutSeconds={WATCH_SECONDS}")
        };
        let mut watching = Watching::open(&config, case, &path).await;

        if *recorded == Recorded::AfterTheWatchOpens {
            register_nodes(&engine, cluster, nodegroup, &instances);
        }

        // Every instance the group holds arrives on the stream the client is holding open,
        // without it asking the control plane anything. The events are kept across the
        // names: one look at the stream can carry several of them, and an event already
        // read is one the client was already told about.
        let mut told: Vec<Value> = Vec::new();
        for name in &names {
            if !told.iter().any(|event| joined(event, nodegroup, name)) {
                told.extend(
                    until(
                        &mut watching,
                        case,
                        &format!("the node {name:?} reported as a Ready node of the node group"),
                        |event| joined(event, nodegroup, name),
                    )
                    .await,
                );
            }
            let reported = told
                .iter()
                .find(|event| joined(event, nodegroup, name))
                .cloned()
                .unwrap_or(Value::Null);
            assert_eq!(
                reported["object"]["status"]["nodeInfo"]["kubeletVersion"]
                    .as_str()
                    .map(str::is_empty),
                Some(false),
                "case {case:?}: a node that joined publishes the kubelet it registered with, \
                 got {reported:?}"
            );
        }
        assert_eq!(
            watching.status(),
            Some(200),
            "case {case:?}: a watch is answered with the stream, got {:?}",
            watching.read.lines().next()
        );

        // Only NOW is the node group asked about: the control plane reports the terminal
        // status the stream already told this client about.
        let settled = describe_nodegroup(&router, cluster, nodegroup).await;
        assert_eq!(
            settled.body["nodegroup"]["status"],
            json!(STATUS_ACTIVE),
            "case {case:?}: the node group whose nodes joined reports a terminal status, got \
             {settled:?}"
        );
    }
}
