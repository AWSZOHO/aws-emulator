// SPDX-License-Identifier: CC0-1.0

//! What a cluster that reports itself UP holds, end to end over the wire.
//!
//! Every case drives the real HTTP path — `POST /` with
//! `X-Amz-Target: ElasticMapReduce.<Op>` and an `awsJson1_1` body — through the router's
//! `dispatch`, using the harness `tests/all/cluster_instances.rs` owns, and resolves every
//! instance Amazon EMR reports in the service that OWNS instances. Nothing reaches into
//! either service's state struct.
//!
//! THE RULE: a cluster `RunJobFlow` accepted and that reports a state in which it is up —
//! `RUNNING` or `WAITING`, "a running cluster" and one "idling with no steps"
//! (`ClusterState`) — has the Amazon EC2 instances every one of its collections asked for AT
//! THE MOMENT it reports that state: `ListInstances` "provides information for all active
//! Amazon EC2 instances" of the cluster and reports one `RUNNING` record per node asked for,
//! narrowed per role by `InstanceGroupTypes`, each naming through `Ec2InstanceId` "the unique
//! identifier of the instance in Amazon EC2" — an instance Amazon EC2 itself holds, up in the
//! subnet the launch placed the cluster in. A cluster that is up and lists nothing has no
//! capacity at all, and a cluster whose capacity could not be launched is not up.
//!
//! This is the COUPLING between the state a cluster reports and the capacity behind it: what
//! each instance reports about itself, its placement group and the listing's filters and paging
//! are `tests/all/cluster_instances.rs`, and the image each node boots is
//! `tests/all/cluster_node_image_architecture.rs`.
//!
//! The rows span what the rule generalises over: the CPU architecture of the instance types a
//! collection asks for (Graviton, x86-64, and one cluster of each), how many nodes each role
//! asks for (a single primary and the three of a highly available cluster, core nodes and a
//! task group), the form the launch states its capacity in (an explicit `InstanceGroups` list
//! and the uniform instance count), whether the launch asks Amazon EMR for a placement group of
//! its own, and the release it names. Every instance type below is one Amazon EMR publishes for
//! the release the row names (`SupportedInstanceType$Type`, `ListSupportedInstanceTypes`).
//!
//! Nothing here waits a fixed time and nothing asserts on a clock: every phase is a stored due
//! instant, so each wait LOOKS AGAIN until the condition holds or a generous deadline passes.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use serde_json::{json, Value};

use crate::cluster_instances::{
    described_in_ec2, ec2_ids, emr, emulator, launch_with, list_instances, subnet, Emulator,
    POLL_INTERVAL, WAIT_DEADLINE,
};

/// The states a cluster reports while it is up (`com.amazonaws.emr#ClusterState`): the ones
/// whose capacity this rule is about.
const UP: [&str; 2] = ["RUNNING", "WAITING"];

/// The state a cluster that is up with nothing to run reports — every launch below carries no
/// step and asks to stay up, so this is the one it settles in.
const IDLE: &str = "WAITING";

/// The states a cluster never leaves, which end a wait for one that is coming up.
const TERMINAL: [&str; 3] = ["TERMINATING", "TERMINATED", "TERMINATED_WITH_ERRORS"];

/// `com.amazonaws.emr#InstanceState` for an instance that is part of the cluster.
const INSTANCE_RUNNING: &str = "RUNNING";

/// `com.amazonaws.ec2#InstanceStateName` for an instance Amazon EC2 has brought up.
const EC2_RUNNING: &str = "running";

/// One row: the launch's shape, and the nodes per role the rule says the cluster then holds.
struct Row {
    label: &'static str,
    /// The further top-level `RunJobFlow` members this launch carries, beside the ones every
    /// launch states.
    members: Value,
    /// `RunJobFlow$Instances`, less the subnet and the stay-up flag the harness states.
    instances: Value,
    /// `(InstanceGroupType, how many nodes of that role the launch asked for)`.
    roles: &'static [(&'static str, usize)],
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            label: "three Graviton primaries and one Graviton core node, placed by the launch",
            members: json!({
                "ReleaseLabel": "emr-6.15.0",
                "PlacementGroupConfigs": [
                    { "InstanceRole": "MASTER", "PlacementStrategy": "SPREAD" },
                ],
            }),
            instances: json!({
                "InstanceGroups": [
                    { "Name": "primary", "InstanceRole": "MASTER", "InstanceType": "m7g.xlarge", "InstanceCount": 3 },
                    { "Name": "core", "InstanceRole": "CORE", "InstanceType": "m7g.xlarge", "InstanceCount": 1 },
                ],
            }),
            roles: &[("MASTER", 3), ("CORE", 1)],
        },
        Row {
            label: "one x86-64 primary and nothing else",
            members: json!({}),
            instances: json!({
                "InstanceGroups": [
                    { "Name": "primary", "InstanceRole": "MASTER", "InstanceType": "m5.xlarge", "InstanceCount": 1 },
                ],
            }),
            roles: &[("MASTER", 1)],
        },
        Row {
            label: "a Graviton primary with x86-64 core nodes and a Graviton task group",
            members: json!({}),
            instances: json!({
                "InstanceGroups": [
                    { "Name": "primary", "InstanceRole": "MASTER", "InstanceType": "c6g.xlarge", "InstanceCount": 1 },
                    { "Name": "core", "InstanceRole": "CORE", "InstanceType": "m5.xlarge", "InstanceCount": 2 },
                    { "Name": "task", "InstanceRole": "TASK", "InstanceType": "m6g.large", "InstanceCount": 1 },
                ],
            }),
            roles: &[("MASTER", 1), ("CORE", 2), ("TASK", 1)],
        },
        Row {
            label: "the uniform instance count, a Graviton primary and x86-64 core nodes",
            members: json!({ "ReleaseLabel": "emr-6.15.0" }),
            instances: json!({
                "InstanceCount": 3,
                "MasterInstanceType": "m6g.xlarge",
                "SlaveInstanceType": "m5.xlarge",
            }),
            roles: &[("MASTER", 1), ("CORE", 2)],
        },
    ]
}

/// The state `cluster_id` reports now.
async fn state(emulator: &Emulator, cluster_id: &str) -> String {
    emr(
        &emulator.router,
        "DescribeCluster",
        json!({ "ClusterId": cluster_id }),
    )
    .await["Cluster"]["Status"]["State"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Watch `cluster_id` until it reports a state it is no longer coming up through, and answer
/// that state — so a cluster that failed instead of coming up is asserted on rather than
/// waited out.
async fn await_settled(emulator: &Emulator, case: &str, cluster_id: &str) -> String {
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let reported = state(emulator, cluster_id).await;
        if UP.contains(&reported.as_str()) || TERMINAL.contains(&reported.as_str()) {
            return reported;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the cluster never finished coming up, last {reported:?}"
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The instances Amazon EC2 holds under `ids` once every one of them is up there, looked for
/// until the deadline passes rather than waited out.
///
/// WHY this is a look-again rather than one read: the EXISTENCE of each instance is asserted
/// at the instant the cluster reports being up (every id below came out of that same listing,
/// and an id Amazon EC2 does not hold fails this), but the `InstanceStateName` it is in is
/// Amazon EC2's own clock-owed move — an instance it launched is `pending` and it owes it
/// `running` on a span of its own, which this suite does not get to assume coincides with
/// Amazon EMR's. So the id set is asserted immediately and the state it reaches is looked for.
async fn alive_in_ec2(emulator: &Emulator, case: &str, ids: &[String]) {
    let deadline = Instant::now() + WAIT_DEADLINE;
    loop {
        let held = described_in_ec2(emulator, ids).await;
        let up = ids.len() == held.len()
            && held.values().all(|instance| instance.state == EC2_RUNNING);
        if up {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected Amazon EC2 to hold {ids:?} {EC2_RUNNING}, got {:?}",
            held.iter()
                .map(|(id, instance)| (id.clone(), instance.state.clone()))
                .collect::<BTreeMap<_, _>>()
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Every instance in `listed` reports `INSTANCE_RUNNING`, which is what makes it capacity the
/// cluster HAS rather than capacity it is still waiting for.
fn assert_all_running(case: &str, what: &str, listed: &[Value]) {
    for instance in listed {
        assert_eq!(
            instance["Status"]["State"].as_str(),
            Some(INSTANCE_RUNNING),
            "case {case:?}: every {what} of a cluster that is up is {INSTANCE_RUNNING}, got \
             {instance}"
        );
    }
}

/// THE RULE over the whole table: a cluster that reports being up holds, at that moment, one
/// `RUNNING` instance per node its collections asked for — reported per role, and each one an
/// instance Amazon EC2 holds up in the cluster's own subnet.
#[tokio::test]
async fn a_cluster_that_is_up_holds_the_capacity_its_collections_asked_for() {
    let emulator = emulator();
    let subnet_id = subnet(&emulator).await;
    let rows = rows();

    // Every row's cluster is launched FIRST, so the phases the clock owes them run together
    // rather than one row's waiting standing in front of the next row's launch.
    let mut launched: Vec<String> = Vec::new();
    for row in &rows {
        launched.push(
            launch_with(
                &emulator,
                row.label,
                &subnet_id,
                row.instances.clone(),
                row.members.clone(),
            )
            .await,
        );
    }

    for (row, cluster_id) in rows.iter().zip(&launched) {
        let case = row.label;
        let asked_for: usize = row.roles.iter().map(|(_, count)| count).sum();

        // A launch that asked for no steps and to stay up comes up to the state a cluster
        // idles in — not to a shutdown, which is the other way a cluster can end up with no
        // capacity.
        let reported = await_settled(&emulator, case, cluster_id).await;
        assert_eq!(
            reported, IDLE,
            "case {case:?}: a cluster that was accepted and asked to stay up reports {IDLE}, \
             got {reported:?}"
        );

        // THE RULE, read at the instant the cluster says it is up: the whole capacity is
        // there, and all of it is part of the cluster.
        let listed = list_instances(&emulator, case, cluster_id, json!({})).await;
        assert_eq!(
            listed.len(),
            asked_for,
            "case {case:?}: a cluster reporting {reported} lists the {asked_for} instances its \
             collections asked for, got {listed:?}"
        );
        assert_all_running(case, "instance", &listed);

        // And per role, which is how a client counts the nodes of one collection type.
        for (role, count) in row.roles {
            let of_role = list_instances(
                &emulator,
                case,
                cluster_id,
                json!({ "InstanceGroupTypes": [role] }),
            )
            .await;
            assert_eq!(
                of_role.len(),
                *count,
                "case {case:?}: the cluster lists {count} {role} instances, got {of_role:?}"
            );
            assert_all_running(case, role, &of_role);
        }

        // BACKED: every instance the cluster names is one the service that OWNS instances
        // holds, up in the subnet the launch placed the cluster in, and no two of the
        // cluster's nodes are the same Amazon EC2 instance.
        let ids = ec2_ids(&listed);
        for (instance, id) in listed.iter().zip(&ids) {
            assert!(
                !id.is_empty(),
                "case {case:?}: every instance of a cluster that is up names the Amazon EC2 \
                 instance it is, got {instance}"
            );
        }
        let distinct: BTreeSet<&String> = ids.iter().collect();
        assert_eq!(
            distinct.len(),
            ids.len(),
            "case {case:?}: two nodes must not name one Amazon EC2 instance, got {ids:?}"
        );
        // Read at the instant the cluster reports being up: every node it names EXISTS in the
        // service that owns instances, in the subnet the launch placed the cluster in.
        let now_held = described_in_ec2(&emulator, &ids).await;
        for id in &ids {
            let ec2 = now_held.get(id).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: Amazon EC2 holds no instance {id:?}, only {:?}",
                    now_held.keys().collect::<Vec<_>>()
                )
            });
            assert_eq!(
                ec2.subnet_id.as_deref(),
                Some(subnet_id.as_str()),
                "case {case:?}: {id} runs in the subnet the launch placed the cluster in"
            );
        }
        // And Amazon EC2 brings each of them up, on the clock-owed move that is its own
        // ([`alive_in_ec2`]).
        alive_in_ec2(&emulator, case, &ids).await;
    }
}
