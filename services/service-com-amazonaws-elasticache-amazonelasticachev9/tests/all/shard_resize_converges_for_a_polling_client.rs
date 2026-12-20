// SPDX-License-Identifier: CC0-1.0

//! That a shard reconfiguration CONVERGES: what the mutating call answers, and what a polling client
//! then observes.
//!
//! RULE: `ModifyReplicationGroupShardConfiguration` "modifies a replication group's shards (node
//! groups) by allowing you to add shards, remove shards, or rebalance the keyspaces among existing
//! shards" — work the service begins at the call and carries out after it, so the call's own answer
//! reports the group in the transient `modifying` status and the group then SETTLES at `available`
//! holding exactly the `NodeGroupCount` the request asked for, with every member cluster of the
//! shards it ended up with available too. A client reaches that state the way it does against the
//! real service: by polling the matching report until the status it waits for is the one answered,
//! and the work is over inside a bounded window rather than waiting on a further call.
//!
//! The rows span what the rule generalises over: the DIRECTION of the change (a group grown from one
//! shard to three, one shrunk by naming the shards to retain, and one grown again from what the
//! shrink left it with) and that the shards carry replicas, each applied in turn to the same group
//! so a reshard of a group a reshard already changed converges too.
//!
//! Every assertion goes over the wire through the production router; nothing reaches into the
//! service's state. Nothing sleeps for a span and nothing asserts on the wall clock: the settled
//! status is reached by LOOKING AGAIN ([`crate::harness::poll_until`], under a generous deadline).

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::harness::{params, poll_until, Emulator, Reply, REGION, TEST_NODE_TYPE};

/// One row: the reshard to ask for and the shard count the group must end up holding.
struct Row {
    case: &'static str,
    /// The pairs the reshard sends beside `ReplicationGroupId` and `ApplyImmediately`.
    request: &'static [(&'static str, &'static str)],
    /// The `NodeGroupCount` the request asks for, which is what the group must then hold.
    shards: usize,
}

/// How many replicas each shard of the group this suite reshards carries, which is what the shards
/// a reshard ADDS are built to match.
const REPLICAS_PER_SHARD: &str = "1";

const ROWS: &[Row] = &[
    Row {
        case: "a group grown from one shard to three",
        request: &[("NodeGroupCount", "3")],
        shards: 3,
    },
    Row {
        case: "the same group shrunk by naming the shards to retain",
        request: &[
            ("NodeGroupCount", "2"),
            ("NodeGroupsToRetain.NodeGroupToRetain.1", "0001"),
            ("NodeGroupsToRetain.NodeGroupToRetain.2", "0002"),
        ],
        shards: 2,
    },
    Row {
        case: "the same group grown again from what the shrink left it with",
        request: &[("NodeGroupCount", "4")],
        shards: 4,
    },
];

/// The group this suite reshards.
const GROUP: &str = "resize-convergence";

/// Read the group back until it reports `available`, which is the status every change to a group is
/// gated on and the one a client waits for.
async fn poll_available(emulator: &Emulator, case: &str) -> Reply {
    poll_until(
        emulator,
        REGION,
        case,
        &format!("the replication group {GROUP} settling at available"),
        "DescribeReplicationGroups",
        &params(&[("ReplicationGroupId", GROUP)]),
        |reply| reply.text("ReplicationGroup/Status") == Some(state::STATUS_AVAILABLE),
    )
    .await
}

/// The `CacheClusterId`s the group reports as its members.
fn members(reply: &Reply) -> Vec<String> {
    reply
        .all("MemberClusters/ClusterId")
        .into_iter()
        .map(str::to_string)
        .collect()
}

#[tokio::test]
async fn a_reshard_settles_available_with_the_shard_count_it_was_asked_for() {
    let emulator = Emulator::new();
    let created = emulator
        .call(
            "CreateReplicationGroup",
            &params(&[
                ("ReplicationGroupId", GROUP),
                ("ReplicationGroupDescription", "a group this suite reshards"),
                ("CacheNodeType", TEST_NODE_TYPE),
                ("Engine", "redis"),
                ("ClusterMode", "enabled"),
                ("NumNodeGroups", "1"),
                ("ReplicasPerNodeGroup", REPLICAS_PER_SHARD),
                ("AutomaticFailoverEnabled", "true"),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateReplicationGroup must answer 200, got {} {}",
        created.status, created.body
    );
    poll_available(&emulator, "the group this suite reshards").await;

    for row in ROWS {
        let mut request = params(&[
            ("ReplicationGroupId", GROUP),
            ("ApplyImmediately", "true"),
        ]);
        request.extend(params(row.request));
        let resharded = emulator
            .call("ModifyReplicationGroupShardConfiguration", &request)
            .await;
        assert_eq!(
            resharded.status, 200,
            "case {:?}: the reshard must answer 200, got {} {}",
            row.case, resharded.status, resharded.body
        );
        // The call's OWN answer: the work has begun, so the group it reports is `modifying`.
        assert_eq!(
            resharded.text("ReplicationGroup/Status"),
            Some(state::STATUS_MODIFYING),
            "case {:?}: the reshard's own answer must report the group modifying, got {}",
            row.case,
            resharded.body
        );

        // And the group SETTLES, for a client that polls the report: available, holding exactly
        // the shard count the request asked for.
        let settled = poll_until(
            &emulator,
            REGION,
            row.case,
            &format!("the reshard settling at {} shards", row.shards),
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", GROUP)]),
            |reply| {
                reply.text("ReplicationGroup/Status") == Some(state::STATUS_AVAILABLE)
                    && reply.all("NodeGroups/NodeGroup/NodeGroupId").len() == row.shards
            },
        )
        .await;
        let shards = settled.all("NodeGroups/NodeGroup/NodeGroupId");
        assert_eq!(
            shards.len(),
            row.shards,
            "case {:?}: the group must hold the {} shards the reshard asked for, got {shards:?}",
            row.case,
            row.shards
        );
        for status in settled.all("NodeGroups/NodeGroup/Status") {
            assert_eq!(
                status,
                state::STATUS_AVAILABLE,
                "case {:?}: every shard of the settled group must be available, got {:?}",
                row.case,
                settled.all("NodeGroups/NodeGroup/Status")
            );
        }

        // Every member cluster of the shards the group ended up with converges too: a client that
        // reads a member of a shard the reshard added finds a cluster of this account, available.
        let members = members(&settled);
        assert!(
            !members.is_empty(),
            "case {:?}: the settled group must report its member clusters, got {}",
            row.case,
            settled.body
        );
        for member in &members {
            poll_until(
                &emulator,
                REGION,
                row.case,
                &format!("the member cluster {member} settling at available"),
                "DescribeCacheClusters",
                &params(&[("CacheClusterId", member), ("ShowCacheNodeInfo", "true")]),
                |reply| {
                    reply.text("CacheCluster/CacheClusterStatus") == Some(state::STATUS_AVAILABLE)
                },
            )
            .await;
        }
    }
}
