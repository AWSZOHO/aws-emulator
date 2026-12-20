// SPDX-License-Identifier: CC0-1.0

//! WHAT `DescribeCacheClusters` publishes as a cache node's `Endpoint$Address`, for a node this
//! emulator serves an engine for.
//!
//! RULE: `Endpoint$Address` is "the DNS hostname of the cache node" — "the information required for
//! client programs to connect to a cache node" — so a node this emulator serves an engine for is
//! published at an ADDRESS this emulator answers at for that node, carrying the port its cache's
//! engine was configured to accept connections on, whatever the cache's placement: no resolver a
//! client of this emulator has answers a name this service composes, so a name is no address to
//! dial. A node this emulator serves NO engine for at all (a Memcached node) has no plane whose
//! address could be published and keeps the name the account's VPC resolves for it. Either way the
//! value is the node's own and no two nodes of the account share one, and a client that takes
//! `Address`:`Port` verbatim reaches that node's own engine.
//!
//! The rows span what the rule generalises over: whether the cluster is a MEMBER of a replication
//! group or standalone (the shape the recorded divergence was read on is one row of several),
//! whether it was PLACED in a VPC of the account, whether the group's keyspace is partitioned,
//! which engine it runs, and how many nodes the cluster holds — and the boundary row is the
//! unserved engine.
//!
//! Every assertion goes over a wire: the control-plane reads are `awsQuery` requests through the
//! production router, and each published pair is dialled exactly as it was published, through the
//! register of the data planes this emulator serves ([`crate::cache_data_plane`]) — the vantage
//! point a cache endpoint is reachable from, as on AWS. Nothing sleeps for a span: a cache is
//! waited for by LOOKING AGAIN at its status.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::time::Duration;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, open_in_vpc, Resp};
use crate::harness::{
    every_pending_change_due_in, params, poll_replication_group_available, poll_until, Emulator,
    Reply, REGION, TEST_NODE_TYPE,
};

/// The cache subnet group the placed caches of this suite sit in.
const SUBNET_GROUP: &str = "published-node-address-subnets";

/// One row: the cache to stand up, and what its nodes must publish.
struct Row {
    case: &'static str,
    /// The identifier it is created with — a `ReplicationGroupId`, or a `CacheClusterId` for a
    /// standalone row.
    id: &'static str,
    /// What the create sends beside the identity and the node type.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the cache is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
    /// Whether the cache is a replication group; the standalone rows are cache clusters.
    group: bool,
    /// Whether this emulator serves an engine for it, which decides both whether a client can open
    /// a session on the published pair and — for a standalone cluster — whether what is published
    /// is that socket's pair or the name its VPC resolves.
    served: bool,
    /// The cache cluster ids whose node endpoints this row reads.
    clusters: &'static [&'static str],
}

const ROWS: &[Row] = &[
    Row {
        case: "a two-member replication group in the account's VPC",
        id: "own-node-group",
        extra: &[
            ("Engine", "redis"),
            ("NumCacheClusters", "2"),
            ("AutomaticFailoverEnabled", "true"),
        ],
        placed: true,
        group: true,
        served: true,
        clusters: &["own-node-group-001", "own-node-group-002"],
    },
    Row {
        case: "a replication group in no VPC of the account",
        id: "own-node-vpc-less",
        extra: &[("Engine", "redis"), ("NumCacheClusters", "2")],
        placed: false,
        group: true,
        served: true,
        clusters: &["own-node-vpc-less-001", "own-node-vpc-less-002"],
    },
    Row {
        case: "a partitioned keyspace of two shards, in the account's VPC",
        id: "own-node-sharded",
        extra: &[
            ("Engine", "redis"),
            ("NumNodeGroups", "2"),
            ("ReplicasPerNodeGroup", "1"),
            ("AutomaticFailoverEnabled", "true"),
        ],
        placed: true,
        group: true,
        served: true,
        clusters: &[
            "own-node-sharded-0001-001",
            "own-node-sharded-0001-002",
            "own-node-sharded-0002-001",
            "own-node-sharded-0002-002",
        ],
    },
    Row {
        case: "a standalone valkey cluster in the account's VPC",
        id: "own-node-valkey",
        extra: &[("Engine", "valkey"), ("NumCacheNodes", "1")],
        placed: true,
        group: false,
        served: true,
        clusters: &["own-node-valkey"],
    },
    Row {
        case: "a standalone redis cluster in no VPC of the account",
        id: "own-node-standalone",
        extra: &[("Engine", "redis"), ("NumCacheNodes", "1")],
        placed: false,
        group: false,
        served: true,
        clusters: &["own-node-standalone"],
    },
    Row {
        // The boundary: an engine this emulator serves no wire for has no plane whose address
        // could be published, so its nodes keep the name their VPC answers for them.
        case: "a three-node memcached cluster in the account's VPC",
        id: "own-node-memcached",
        extra: &[("Engine", "memcached"), ("NumCacheNodes", "3")],
        placed: true,
        group: false,
        served: false,
        clusters: &["own-node-memcached"],
    },
];

/// Stand up the cache subnet group every placed row sits in.
async fn subnet_group(emulator: &Emulator) {
    let subnets = account_subnet_ids(emulator).await;
    let created = emulator
        .call(
            "CreateCacheSubnetGroup",
            &subnet_group_params(
                SUBNET_GROUP,
                "the subnets the caches of this suite sit in",
                &subnets[..2],
            ),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateCacheSubnetGroup must answer 200, got {} {}",
        created.status, created.body
    );
}

/// Create the cache of `row`, make the transition the clock owes it due, and read it back until it
/// reports itself available — the moment a client takes its endpoints.
async fn available_cache(emulator: &Emulator, row: &Row) {
    let identity = match row.group {
        true => "ReplicationGroupId",
        false => "CacheClusterId",
    };
    let mut request = params(&[(identity, row.id), ("CacheNodeType", TEST_NODE_TYPE)]);
    if row.group {
        request.extend(params(&[(
            "ReplicationGroupDescription",
            "a cache of this suite",
        )]));
    }
    request.extend(params(row.extra));
    if row.placed {
        request.extend(params(&[("CacheSubnetGroupName", SUBNET_GROUP)]));
    }
    let action = match row.group {
        true => "CreateReplicationGroup",
        false => "CreateCacheCluster",
    };
    let created = emulator.call(action, &request).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: {action} must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    every_pending_change_due_in(emulator, Duration::ZERO);
    if row.group {
        poll_replication_group_available(emulator, row.case, row.id).await;
    }
    for cluster in row.clusters {
        poll_until(
            emulator,
            REGION,
            row.case,
            &format!("the cache cluster {cluster} settling at available"),
            "DescribeCacheClusters",
            &params(&[("CacheClusterId", cluster), ("ShowCacheNodeInfo", "true")]),
            |reply| reply.text("CacheCluster/CacheClusterStatus") == Some(state::STATUS_AVAILABLE),
        )
        .await;
    }
}

/// Every node endpoint `DescribeCacheClusters(ShowCacheNodeInfo=true)` publishes for `cluster`, as
/// `(node id, address, port)` — read exactly as a client reads it.
async fn published_nodes(emulator: &Emulator, case: &str, cluster: &str) -> Vec<(String, String, String)> {
    let described = emulator
        .call(
            "DescribeCacheClusters",
            &params(&[("CacheClusterId", cluster), ("ShowCacheNodeInfo", "true")]),
        )
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: DescribeCacheClusters({cluster}) must answer 200, got {} {}",
        described.status, described.body
    );
    let ids = described.all("CacheNode/CacheNodeId");
    let addresses = described.all("CacheNode/Endpoint/Address");
    let ports = described.all("CacheNode/Endpoint/Port");
    assert!(
        !ids.is_empty(),
        "case {case:?}: {cluster} must report its nodes, got {}",
        described.body
    );
    assert_eq!(
        (addresses.len(), ports.len()),
        (ids.len(), ids.len()),
        "case {case:?}: every node of {cluster} must publish an endpoint, got {addresses:?} / \
         {ports:?} for {ids:?} in {}",
        described.body
    );
    (0..ids.len())
        .map(|index| {
            (
                ids[index].to_string(),
                addresses[index].to_string(),
                ports[index].to_string(),
            )
        })
        .collect()
}

/// The `NodeGroupMember$ReadEndpoint$Address` the group `id` publishes for each of its member
/// clusters, which is the same node's endpoint read through the group.
async fn read_endpoints(emulator: &Emulator, case: &str, id: &str) -> BTreeMap<String, String> {
    let described = emulator
        .call(
            "DescribeReplicationGroups",
            &params(&[("ReplicationGroupId", id)]),
        )
        .await;
    assert_eq!(
        described.status, 200,
        "case {case:?}: DescribeReplicationGroups({id}) must answer 200, got {} {}",
        described.status, described.body
    );
    described
        .all("NodeGroupMember/CacheClusterId")
        .into_iter()
        .map(str::to_string)
        .zip(
            described
                .all("NodeGroupMember/ReadEndpoint/Address")
                .into_iter()
                .map(str::to_string),
        )
        .collect()
}

/// Whether the nodes of the cache of `row` are published as the NAMES their VPC resolves: a node
/// this emulator serves no engine for, which has no plane whose address could be published at all
/// — while every node it does serve publishes the address its own plane answers at.
fn publishes_its_vpc_name(row: &Row) -> bool {
    row.placed && !row.served
}

/// The name the VPC a placed cache sits in resolves for the node `cache_node_id` of the cluster
/// `cluster`: that node's own name under the zone its cache's names sit in, read off this
/// service's own store through the projection it composes that name by, so the suite asserts
/// against the name the handlers answer for rather than against a second spelling of it.
fn in_vpc_node_name(emulator: &Emulator, cluster: &str, cache_node_id: &str) -> String {
    emulator.with_state(|store| {
        let record = store
            .cache_clusters
            .get(cluster)
            .unwrap_or_else(|| panic!("the cache {cluster} a suite created must be stored"));
        state::vpc_cache_node_names::cluster_node_host(record, cache_node_id)
    })
}

#[tokio::test]
async fn a_served_nodes_published_endpoint_is_an_address_this_emulator_answers_at() {
    let emulator = Emulator::new();
    subnet_group(&emulator).await;
    // Every endpoint any node of the account published, so no two nodes share one: a node is
    // reached at an endpoint of its own, and one address wearing every node's name is one backend.
    let mut across: BTreeMap<String, String> = BTreeMap::new();

    for row in ROWS {
        available_cache(&emulator, row).await;
        let through_the_group = match row.group {
            true => read_endpoints(&emulator, row.case, row.id).await,
            false => BTreeMap::new(),
        };

        for cluster in row.clusters {
            for (node, address, port) in published_nodes(&emulator, row.case, cluster).await {
                let what = format!("{cluster}'s node {node}");
                if publishes_its_vpc_name(row) {
                    // A node reachable only from inside the account's VPC publishes the NAME that
                    // VPC's resolver answers for it, which is what `Endpoint$Address` is.
                    let name = in_vpc_node_name(&emulator, cluster, &node);
                    assert_eq!(
                        address, name,
                        "case {:?}: {what} is reachable from inside the account's VPC alone, so it \
                         publishes the name that VPC resolves for it, got {address:?}",
                        row.case
                    );
                } else {
                    // A node this emulator serves is published at the address its own plane
                    // answers at.
                    let parsed: IpAddr = address.parse().unwrap_or_else(|_| {
                        panic!(
                            "case {:?}: {what} is served by this emulator, so it must publish an \
                             address this emulator answers at, got the name {address:?}",
                            row.case
                        )
                    });
                    assert!(
                        parsed.is_loopback(),
                        "case {:?}: {what} must publish an address of the interface this \
                         emulator's listeners are bound on, got {address:?}",
                        row.case
                    );
                }
                if !row.served {
                    // The boundary: a node of an engine this emulator serves no wire for has no
                    // plane at all, so there is no session to open on what it published.
                    continue;
                }
                let endpoint = format!("{address}:{port}");
                let elsewhere = across.insert(endpoint.clone(), what.clone());
                assert_eq!(
                    elsewhere, None,
                    "case {:?}: {what} is published at {endpoint}, which {elsewhere:?} already \
                     publishes",
                    row.case
                );

                // ONE endpoint per node whichever operation reports it: the group reports the
                // same host for that member's read endpoint.
                if let Some(read_endpoint) = through_the_group.get(*cluster) {
                    assert_eq!(
                        read_endpoint, &address,
                        "case {:?}: {what} and the member's ReadEndpoint must name the same node, \
                         got {read_endpoint:?} and {address:?}",
                        row.case
                    );
                }

                // And the published pair reaches THIS node's engine, dialled exactly as it was
                // published.
                let mut session = open_in_vpc(&emulator, row.case, &address, &port).await;
                let answered = command(row.case, &mut session, &["CLUSTER", "MYID"]).await;
                assert_eq!(
                    answered,
                    Resp::Bulk(state::slot_routing::node_name(cluster)),
                    "case {:?}: the session opened at {endpoint}, which the control plane \
                     published for {what}, must be served by that node itself, got {answered:?}",
                    row.case
                );
            }
        }
    }
}

#[tokio::test]
async fn a_member_added_after_the_create_publishes_an_own_address_too() {
    // The rule holds for a node this emulator minted later, not only for the ones a create made:
    // a replica added to a placed group is served a plane of its own, so its node endpoint is the
    // address that plane answers at — and the endpoints the group already published do not move.
    let emulator = Emulator::new();
    subnet_group(&emulator).await;
    let case = "a replica added to a placed group";
    let id = "own-node-scaled";
    let created = emulator
        .call(
            "CreateReplicationGroup",
            &params(&[
                ("ReplicationGroupId", id),
                ("ReplicationGroupDescription", "a group this suite scales"),
                ("CacheNodeType", TEST_NODE_TYPE),
                ("Engine", "redis"),
                ("NumCacheClusters", "2"),
                ("AutomaticFailoverEnabled", "true"),
                ("CacheSubnetGroupName", SUBNET_GROUP),
            ]),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "case {case:?}: CreateReplicationGroup must answer 200, got {} {}",
        created.status, created.body
    );
    every_pending_change_due_in(&emulator, Duration::ZERO);
    poll_replication_group_available(&emulator, case, id).await;
    let before = read_endpoints(&emulator, case, id).await;

    let scaled = emulator
        .call(
            "IncreaseReplicaCount",
            &params(&[
                ("ReplicationGroupId", id),
                ("NewReplicaCount", "2"),
                ("ApplyImmediately", "true"),
            ]),
        )
        .await;
    assert_eq!(
        scaled.status, 200,
        "case {case:?}: IncreaseReplicaCount must answer 200, got {} {}",
        scaled.status, scaled.body
    );
    every_pending_change_due_in(&emulator, Duration::ZERO);
    let settled: Reply = poll_until(
        &emulator,
        REGION,
        case,
        "the group holding three members, all available",
        "DescribeReplicationGroups",
        &params(&[("ReplicationGroupId", id)]),
        |reply| {
            reply.text("ReplicationGroup/Status") == Some(state::STATUS_AVAILABLE)
                && reply.all("NodeGroupMember/CacheClusterId").len() == 3
        },
    )
    .await;
    let members: Vec<String> = settled
        .all("NodeGroupMember/CacheClusterId")
        .into_iter()
        .map(str::to_string)
        .collect();
    let added = members
        .iter()
        .find(|member| !before.contains_key(*member))
        .unwrap_or_else(|| panic!("case {case:?}: the scale must add a member, got {members:?}"));

    for (node, address, port) in published_nodes(&emulator, case, added).await {
        let parsed: IpAddr = address.parse().unwrap_or_else(|_| {
            panic!(
                "case {case:?}: the added member's node {node} is served by this emulator, so it \
                 must publish an address this emulator answers at, got the name {address:?}"
            )
        });
        assert!(
            parsed.is_loopback(),
            "case {case:?}: the added member's node {node} must publish an address of the \
             interface this emulator's listeners are bound on, got {address:?}"
        );
        let mut session = open_in_vpc(&emulator, case, &address, &port).await;
        let answered = command(case, &mut session, &["CLUSTER", "MYID"]).await;
        assert_eq!(
            answered,
            Resp::Bulk(state::slot_routing::node_name(added)),
            "case {case:?}: the session opened at {address}:{port} must be served by the added \
             member itself, got {answered:?}"
        );
    }

    // And the members the group already published are published where they were: adding a node
    // moves no other node's endpoint.
    let after = read_endpoints(&emulator, case, id).await;
    for (member, endpoint) in &before {
        assert_eq!(
            after.get(member),
            Some(endpoint),
            "case {case:?}: {member} was published at {endpoint:?} before the scale, got {:?}",
            after.get(member)
        );
    }
}
