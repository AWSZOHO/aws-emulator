// SPDX-License-Identifier: CC0-1.0

//! What a client does with the endpoints a replication-group read handed it, taken VERBATIM.
//!
//! RULE: `Endpoint$Address` is "the DNS hostname of the cache node" — "the information required
//! for client programs to connect to a cache node" — so every endpoint of a replication group,
//! each member's `NodeGroupMember$ReadEndpoint` ("the information required for client programs to
//! connect to a node for read operations") and the shard's `PrimaryEndpoint` / `ReaderEndpoint`, is
//! published as a host THIS EMULATOR answers at for that endpoint, and the value as published
//! ACCEPTS a connection at the pair it carries, served by this group's own engine.
//!
//! For a group placed in a VPC of the account the name that endpoint answers at INSIDE that VPC
//! stands beside the published address: it RESOLVES there to at least one address and to nothing
//! but the addresses the group's own nodes hold on their interfaces — a member's own name to exactly
//! ONE address, that node's. Nothing a group publishes is a value its holder cannot use, and no name
//! this service composes is published in place of an address a client can dial.
//!
//! What this suite adds to its siblings: [`crate::in_vpc_replication_group_node_names`] and
//! [`crate::placed_group_nodes_publish_resolvable_names`] read the names this service COMPOSES for
//! a group's nodes and check what the VPC answers for each; this one starts from the published
//! members alone — the only values a client ever sees — and walks every one of them through the
//! two steps a client takes with an endpoint, resolving and dialling, so a published value that no
//! resolver answers or that nothing serves fails here whichever member carried it.
//!
//! The rows span what the rule generalises over: how many members the group holds (one, two,
//! three), whether automatic failover and Multi-AZ are asked for, whether the create named a `Port`
//! of its own, and whether the group was placed in a VPC of the account at all.
//!
//! Every assertion goes over a wire or through a register another crate reads: the control-plane
//! reads are `awsQuery` requests through the production router, the node addresses come from Amazon
//! EC2's own `DescribeNetworkInterfaces`, the in-VPC answers out of the register the DNS of a VPC
//! resolves a resource name through (`service_common::vpc_resource_names`), and every session is
//! opened on the exact published pair. Nothing sleeps for a span: the group is waited for by
//! LOOKING AGAIN at its status.

use std::collections::BTreeSet;
use std::net::Ipv4Addr;
use std::time::Duration;

use service_com_amazonaws_elasticache_amazonelasticachev9::state;
use service_common::vpc_resource_names::{InVpcNameAnswer, VpcResourceNameRegister};
use state::ec2_cache_node_interfaces::{interface_description, CACHE_INTERFACE_REQUESTER};

use crate::cache_cluster_lifecycle::{account_subnet_ids, subnet_group_params};
use crate::cache_data_plane::{command, open_in_vpc, Resp};
use crate::harness::{
    assert_published_cache_host, every_pending_change_due_in, params,
    poll_replication_group_available, Emulator, Reply, REGION, TEST_NODE_TYPE,
};

/// The cache subnet group the placed groups of this suite sit in.
const SUBNET_GROUP: &str = "published-endpoint-subnets";

/// One row: the group to stand up and how many members it ends up with.
struct Row {
    case: &'static str,
    /// The `ReplicationGroupId` it is created with.
    id: &'static str,
    /// What the create sends beside the identity, the description, the node type and the engine.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the group is placed in [`SUBNET_GROUP`], which puts it in the account's VPC.
    placed: bool,
    /// How many member clusters it runs.
    members: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "a single member in the account's VPC",
        id: "published-endpoint-one",
        extra: &[("NumCacheClusters", "1")],
        placed: true,
        members: 1,
    },
    Row {
        case: "two members in the account's VPC on a port the create named",
        id: "published-endpoint-two",
        extra: &[
            ("NumCacheClusters", "2"),
            ("AutomaticFailoverEnabled", "true"),
            ("Port", "7002"),
        ],
        placed: true,
        members: 2,
    },
    Row {
        case: "three members across two zones, in the account's VPC",
        id: "published-endpoint-three",
        extra: &[
            ("NumCacheClusters", "3"),
            ("AutomaticFailoverEnabled", "true"),
            ("MultiAZEnabled", "true"),
        ],
        placed: true,
        members: 3,
    },
    Row {
        case: "a group in no VPC of the account",
        id: "published-endpoint-vpc-less",
        extra: &[("NumCacheClusters", "2"), ("AutomaticFailoverEnabled", "true")],
        placed: false,
        members: 2,
    },
];

/// Stand up the cache subnet group the placed rows sit in and answer the VPC it is in.
async fn placement(emulator: &Emulator) -> String {
    let reported = emulator.account_subnets().await;
    let vpc = reported
        .first()
        .map(|subnet| subnet.vpc.clone())
        .expect("the account must have a subnet to place a cache in");
    let subnets = account_subnet_ids(emulator).await;
    let created = emulator
        .call(
            "CreateCacheSubnetGroup",
            &subnet_group_params(
                SUBNET_GROUP,
                "the subnets the groups of this suite sit in",
                &subnets[..2],
            ),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "setup: CreateCacheSubnetGroup must answer 200, got {} {}",
        created.status, created.body
    );
    vpc
}

/// Create the group of `row`, make the transition the clock owes it due, and read it back until it
/// reports itself `available` — the moment a client takes its endpoints.
async fn available_group(emulator: &Emulator, row: &Row) -> Reply {
    let mut request = params(&[
        ("ReplicationGroupId", row.id),
        ("ReplicationGroupDescription", "a group of this suite"),
        ("CacheNodeType", TEST_NODE_TYPE),
        ("Engine", "redis"),
    ]);
    request.extend(params(row.extra));
    if row.placed {
        request.extend(params(&[("CacheSubnetGroupName", SUBNET_GROUP)]));
    }
    let created = emulator.call("CreateReplicationGroup", &request).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateReplicationGroup must answer 200, got {} {}",
        row.case, created.status, created.body
    );
    every_pending_change_due_in(emulator, Duration::ZERO);
    poll_replication_group_available(emulator, row.case, row.id).await
}

/// One published endpoint: what it is, the `Address` and the `Port` as the read carried them, and
/// the member it names where it is a member's own.
struct Published {
    what: String,
    address: String,
    port: String,
    /// `Some((cache cluster id, cache node id))` for a member's own read endpoint, `None` for an
    /// endpoint of the GROUP's — a role, which no member owns.
    member: Option<(String, String)>,
    /// `Some(label)` for an endpoint of a ROLE's, which ElastiCache gives that label
    /// (`master` / `replica`), `None` for a member's own.
    role: Option<&'static str>,
}

/// Every endpoint the read `described` publishes for the group of `row`: the shard's two role
/// endpoints and each member's own read endpoint.
fn published_endpoints(row: &Row, described: &Reply) -> Vec<Published> {
    let mut endpoints: Vec<Published> = Vec::new();
    for (what, path, label) in [
        (
            "the writer endpoint",
            "NodeGroup/PrimaryEndpoint",
            state::vpc_cache_node_names::WRITER_LABEL,
        ),
        (
            "the reader endpoint",
            "NodeGroup/ReaderEndpoint",
            state::vpc_cache_node_names::READER_LABEL,
        ),
    ] {
        let [address, port] = ["Address", "Port"].map(|member| {
            described
                .text(&format!("{path}/{member}"))
                .unwrap_or_else(|| {
                    panic!(
                        "case {:?}: {what} must carry an {member}, got {}",
                        row.case, described.body
                    )
                })
                .to_string()
        });
        endpoints.push(Published {
            what: what.to_string(),
            address,
            port,
            member: None,
            role: Some(label),
        });
    }
    let clusters = described.all("NodeGroupMember/CacheClusterId");
    let nodes = described.all("NodeGroupMember/CacheNodeId");
    let addresses = described.all("NodeGroupMember/ReadEndpoint/Address");
    let ports = described.all("NodeGroupMember/ReadEndpoint/Port");
    assert_eq!(
        (clusters.len(), nodes.len(), addresses.len(), ports.len()),
        (row.members, row.members, row.members, row.members),
        "case {:?}: every one of the {} members must publish a read endpoint, got {} in {}",
        row.case,
        row.members,
        addresses.len(),
        described.body
    );
    for index in 0..row.members {
        endpoints.push(Published {
            what: format!("{}'s read endpoint", clusters[index]),
            address: addresses[index].to_string(),
            port: ports[index].to_string(),
            member: Some((clusters[index].to_string(), nodes[index].to_string())),
            role: None,
        });
    }
    endpoints
}

/// The private address the interface this service placed for each node of the account holds,
/// keyed by the description that interface carries, read through `ec2:DescribeNetworkInterfaces`.
async fn interface_addresses(emulator: &Emulator, case: &str) -> Vec<(String, Ipv4Addr)> {
    let placed_by_elasticache = ::aws_sdk_ec2::types::Filter::builder()
        .name("requester-id")
        .values(CACHE_INTERFACE_REQUESTER)
        .build();
    let described = emulator
        .ec2(REGION)
        .describe_network_interfaces()
        .filters(placed_by_elasticache)
        .send()
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: EC2 must report the account's interfaces, got {error}")
        });
    described
        .network_interfaces()
        .iter()
        .filter_map(|interface| {
            Some((
                interface.description()?.to_string(),
                interface.private_ip_address()?.parse().ok()?,
            ))
        })
        .collect()
}

/// What the DNS of the VPC `vpc_id` answers for `name`, out of the register its resolvers read a
/// resource name through.
fn answered(emulator: &Emulator, vpc_id: &str, name: &str) -> Option<InVpcNameAnswer> {
    VpcResourceNameRegister::of(&**emulator.engine())
        .expect("the engine vends the register of in-VPC resource names")
        .answer(vpc_id, name)
}

/// The name ONE endpoint of the group `group_id` answers at inside the VPC it was placed in: the
/// member's own name for a member's read endpoint, and the role's own name for a role endpoint.
///
/// Read off this service's own store through the projection it composes those names by, so a suite
/// asserts against the names the handlers answer for rather than against a second spelling of them.
fn in_vpc_name(
    emulator: &Emulator,
    group_id: &str,
    member: Option<&(String, String)>,
    role: Option<&'static str>,
) -> String {
    emulator.with_state(|store| {
        let group = store
            .replication_groups
            .get(group_id)
            .unwrap_or_else(|| panic!("the group {group_id} a suite created must be stored"));
        match (member, role) {
            (Some((cluster, node)), _) => {
                state::vpc_cache_node_names::node_host(group, cluster, node)
            }
            (None, Some(label)) => state::vpc_cache_node_names::role_host(group, label),
            (None, None) => panic!("every published endpoint is a member's or a role's"),
        }
    })
}

#[tokio::test]
async fn every_published_group_endpoint_resolves_and_answers_where_it_was_published() {
    let emulator = Emulator::new();
    let vpc = placement(&emulator).await;

    for row in ROWS {
        let described = available_group(&emulator, row).await;
        let endpoints = published_endpoints(row, &described);
        // The addresses the group's OWN nodes hold in the account's network, which is the set every
        // name of this group may answer with and nothing beyond it.
        let interfaces = interface_addresses(&emulator, row.case).await;
        let mut group_addresses: BTreeSet<Ipv4Addr> = BTreeSet::new();
        for endpoint in &endpoints {
            if let Some((cluster, node)) = &endpoint.member {
                let wanted = interface_description(cluster, node);
                if let Some((_, address)) =
                    interfaces.iter().find(|(held, _)| *held == wanted)
                {
                    group_addresses.insert(*address);
                }
            }
        }
        if row.placed {
            assert_eq!(
                group_addresses.len(),
                row.members,
                "case {:?}: each of the {} members must hold an interface in {vpc}, got \
                 {group_addresses:?}",
                row.case,
                row.members
            );
        }

        for endpoint in &endpoints {
            let Published {
                what,
                address,
                port,
                member,
                role,
            } = endpoint;
            // WHAT was published: a host this emulator answers at for the endpoint, which is what
            // a client dials verbatim.
            assert_published_cache_host(row.case, what, address);

            if row.placed {
                // STEP ONE a client INSIDE the VPC takes: resolve the name that endpoint answers
                // at there, read through the projection this service composes it by. Every
                // address it answers with is one of this group's own nodes', and a member's own
                // name answers exactly the one address that node holds.
                let name = in_vpc_name(&emulator, row.id, member.as_ref(), *role);
                let resolved = answered(&emulator, &vpc, &name);
                let addresses = match resolved {
                    Some(InVpcNameAnswer::Addresses(addresses)) => addresses,
                    other => panic!(
                        "case {:?}: {what}, named {name} inside {vpc}, must resolve there to \
                         the node(s) it names, got {other:?}",
                        row.case
                    ),
                };
                assert!(
                    !addresses.is_empty(),
                    "case {:?}: {what}, named {name}, must answer with an address of \
                     the node it names",
                    row.case
                );
                for answered_address in &addresses {
                    assert!(
                        group_addresses.contains(answered_address),
                        "case {:?}: {what} answers {answered_address}, which is no node of this \
                         group ({group_addresses:?})",
                        row.case
                    );
                }
                if let Some((cluster, node)) = member {
                    let wanted = interface_description(cluster, node);
                    let held = interfaces
                        .iter()
                        .find(|(description, _)| *description == wanted)
                        .map(|(_, held)| *held);
                    assert_eq!(
                        addresses.as_slice(),
                        held.as_slice(),
                        "case {:?}: {what} must answer with exactly the address {cluster}'s own \
                         interface holds, got {addresses:?}",
                        row.case
                    );
                }
            }

            // STEP TWO: dial the pair that was published, from inside the cache's VPC, and be
            // served by this group's own engine.
            let mut session = open_in_vpc(&emulator, row.case, address, port).await;
            let answer = command(row.case, &mut session, &["PING"]).await;
            assert_eq!(
                answer,
                Resp::Status("PONG".to_string()),
                "case {:?}: {what}, {address}:{port}, must answer PING, got {answer:?}",
                row.case
            );
        }
    }
}
