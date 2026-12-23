// SPDX-License-Identifier: CC0-1.0

//! The IPv6 ADDRESSES of a load balancer's own nodes, and what the names it publishes answer
//! for them.
//!
//! RULE under test: **a load balancer whose `IpAddressType` gives it IPv6 addresses — every
//! value of that member but `ipv4` — holds, on each of its node interfaces, ONE IPv6 address
//! taken out of the IPv6 CIDR block of the subnet that node sits in, and a load balancer whose
//! type gives it none holds none; so every value the load balancer publishes for a client to
//! reach it by resolves to exactly the addresses of its nodes — the IPv4 addresses its `Scheme`
//! gives them answered as `A` records, and those IPv6 addresses answered as `AAAA` records,
//! each under the name that was asked about.** `IpAddressType` pairs each value with the
//! families a load balancer then has: `ipv4` is "(IPv4 addresses)", `dualstack` "(IPv4 and IPv6
//! addresses)" and `dualstack-without-public-ipv4` "(public IPv6 addresses and private IPv4 and
//! IPv6 addresses)" (`CreateLoadBalancerInput$IpAddressType`), and `LoadBalancer$DNSName` is
//! "the public DNS name of the load balancer" — the value a client resolves.
//!
//! Nothing here is canned. The network is made through Amazon EC2's own API (a VPC with an
//! Amazon-provided IPv6 block, one dual-stack subnet per zone), every load balancer is created
//! through `CreateLoadBalancer`, its nodes are read back through `DescribeNetworkInterfaces` —
//! the records a client reads them from — and each row's expectation is computed from those
//! records, so a name answered with an address no node holds, or a node holding an address
//! outside its own subnet's range, fails.
//!
//! The rows span what the rule generalises over: the `IpAddressType` (`ipv4`, `dualstack`,
//! `dualstack-without-public-ipv4`, and a request that names none at all, whose nodes are
//! IPv4-only), the SCHEME that decides which IPv4 address a node answers at
//! (`internet-facing`, `internal`), the FAMILY (`application`, `network`) and how many zones
//! the load balancer has a node in (two, one). The second test is the same rule over a real DNS
//! exchange with the resolver an execution environment publishes, which is how a client
//! observes it — the message is framed and read by the maintained crate this workspace writes
//! and reads DNS with (`simple-dns`, the one `service_common::dns_record_wire` writes the
//! server's side of the same exchange with) — and the third is the rule over a type set AFTER
//! the create.

use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::Arc;

use service_common::published_resource_names::PublishedResourceNameRegister;
use simple_dns::rdata::RData;
use simple_dns::{Name, Packet, PacketFlag, Question, QCLASS, QTYPE, RCODE, TYPE};
use smithy_server_runtime::MultiServiceRouter;

use crate::node_interface_public_address::{ec2_client, node_interfaces};
use crate::provisioning_loop::{action, call, p};
use crate::target_security_group_health_check::emulator_with_ec2_engine;

/// The range of the VPC every row's load balancer is placed in.
const VPC_CIDR: &str = "10.94.0.0/16";

/// One subnet of that VPC: its IPv4 range and the Availability Zone it sits in. One per zone,
/// so a row can be placed across two zones or in one.
const SUBNETS: [(&str, &str); 2] = [
    ("10.94.1.0/24", "us-west-2a"),
    ("10.94.2.0/24", "us-west-2b"),
];

/// The prefix length of the IPv6 block ONE subnet is given: "the CIDR block must have a prefix
/// length of /64" (`CreateSubnetRequest$Ipv6CidrBlock`).
const SUBNET_IPV6_PREFIX_LENGTH: u8 = 64;

/// The id the DNS questions below carry, which a reply echoes.
const QUERY_ID: u16 = 0x5c0;

/// The `IpAddressType` values a row may carry, from the model's own enum
/// (`smithy_query(query="shape",shape="IpAddressType")`: `dualstack`,
/// `dualstack-without-public-ipv4`, `ipv4`).
const DUALSTACK: &str = "dualstack";
/// See [`DUALSTACK`].
const DUALSTACK_WITHOUT_PUBLIC_IPV4: &str = "dualstack-without-public-ipv4";
/// See [`DUALSTACK`].
const IPV4: &str = "ipv4";

/// One row: the load balancer to create, and whether its type gives its nodes IPv6 addresses.
struct Row {
    case: &'static str,
    name: &'static str,
    /// `CreateLoadBalancer$Type`, from the model's `LoadBalancerTypeEnum`.
    lb_type: &'static str,
    /// `CreateLoadBalancer$Scheme`, from the model's `LoadBalancerSchemeEnum`.
    scheme: &'static str,
    /// `CreateLoadBalancer$IpAddressType`, or `None` for a request that names none.
    ip_address_type: Option<&'static str>,
    /// How many of [`SUBNETS`] the load balancer is placed in — one node each.
    zones: usize,
    /// Whether each of its nodes then holds an IPv6 address of its own subnet.
    ipv6_nodes: bool,
}

const ROWS: &[Row] = &[
    Row {
        case: "a dualstack internet-facing application load balancer across two zones",
        name: "ds-alb-public",
        lb_type: "application",
        scheme: "internet-facing",
        ip_address_type: Some(DUALSTACK),
        zones: 2,
        ipv6_nodes: true,
    },
    Row {
        case: "an application load balancer without public IPv4, across two zones",
        name: "ds-alb-no-v4",
        lb_type: "application",
        scheme: "internet-facing",
        ip_address_type: Some(DUALSTACK_WITHOUT_PUBLIC_IPV4),
        zones: 2,
        ipv6_nodes: true,
    },
    Row {
        case: "a dualstack internal application load balancer across two zones",
        name: "ds-alb-internal",
        lb_type: "application",
        scheme: "internal",
        ip_address_type: Some(DUALSTACK),
        zones: 2,
        ipv6_nodes: true,
    },
    Row {
        case: "a dualstack network load balancer in one zone",
        name: "ds-nlb-one-zone",
        lb_type: "network",
        scheme: "internet-facing",
        ip_address_type: Some(DUALSTACK),
        zones: 1,
        ipv6_nodes: true,
    },
    Row {
        case: "an ipv4 internet-facing application load balancer across two zones",
        name: "ds-alb-ipv4",
        lb_type: "application",
        scheme: "internet-facing",
        ip_address_type: Some(IPV4),
        zones: 2,
        ipv6_nodes: false,
    },
    Row {
        // "Internal load balancers must use ipv4": a request that names no type at all is
        // served the member's own default, which gives its nodes no IPv6 address.
        case: "an application load balancer naming no address type",
        name: "ds-alb-default",
        lb_type: "application",
        scheme: "internet-facing",
        ip_address_type: None,
        zones: 2,
        ipv6_nodes: false,
    },
];

/// The account's network: the subnets every row is placed in, with the IPv6 block each one
/// holds, and the security group its load balancers are associated with.
struct Network {
    /// One entry per [`SUBNETS`] entry, in that order: the subnet's id and its IPv6 CIDR block.
    subnets: Vec<(String, String)>,
    security_group: String,
}

/// The IPv6 block of the subnet at `index`, cut out of the VPC's own block `vpc_block`.
///
/// An Amazon-provided VPC block is a `/56` and a subnet's is a `/64`
/// (`CreateVpcRequest$AmazonProvidedIpv6CidrBlock`, `CreateSubnetRequest$Ipv6CidrBlock`), so the
/// 256 subnet blocks of one VPC block differ in its EIGHTH octet — which is what `index` names.
fn subnet_ipv6_block(vpc_block: &str, index: u8) -> String {
    let base = vpc_block.split('/').next().unwrap_or_default();
    let mut octets = base
        .parse::<Ipv6Addr>()
        .unwrap_or_else(|error| panic!("the VPC block {vpc_block:?} names an address: {error}"))
        .octets();
    octets[7] = index;
    format!(
        "{}/{SUBNET_IPV6_PREFIX_LENGTH}",
        Ipv6Addr::from(octets)
    )
}

/// Make that network through Amazon EC2's own API: the VPC with an Amazon-provided IPv6 block,
/// the internet gateway a public placement needs, one dual-stack subnet per zone, and the
/// security group.
async fn seed_network(ec2: &::aws_sdk_ec2::Client) -> Network {
    let created = ec2
        .create_vpc()
        .cidr_block(VPC_CIDR)
        .amazon_provided_ipv6_cidr_block(true)
        .send()
        .await
        .expect("EC2 serves the create of a VPC");
    let vpc = created.vpc().expect("the create reports the VPC");
    let vpc_id = vpc.vpc_id().expect("the VPC carries an id").to_string();
    let vpc_block = vpc
        .ipv6_cidr_block_association_set()
        .first()
        .and_then(|association| association.ipv6_cidr_block())
        .expect("the VPC carries the Amazon-provided IPv6 block it asked for")
        .to_string();

    let gateway = ec2
        .create_internet_gateway()
        .send()
        .await
        .expect("EC2 serves the create of an internet gateway");
    let gateway_id = gateway
        .internet_gateway()
        .and_then(|gateway| gateway.internet_gateway_id())
        .expect("the create reports the gateway")
        .to_string();
    ec2.attach_internet_gateway()
        .internet_gateway_id(&gateway_id)
        .vpc_id(&vpc_id)
        .send()
        .await
        .expect("EC2 serves the attach of the gateway");

    let mut subnets: Vec<(String, String)> = Vec::new();
    for (index, (cidr, zone)) in SUBNETS.iter().enumerate() {
        let block = subnet_ipv6_block(&vpc_block, u8::try_from(index).expect("a few subnets"));
        let created = ec2
            .create_subnet()
            .vpc_id(&vpc_id)
            .cidr_block(*cidr)
            .ipv6_cidr_block(&block)
            .availability_zone(*zone)
            .send()
            .await
            .unwrap_or_else(|error| panic!("EC2 serves the create of a subnet: {error:?}"));
        let subnet = created.subnet().expect("the create reports the subnet");
        let reported = subnet
            .ipv6_cidr_block_association_set()
            .first()
            .and_then(|association| association.ipv6_cidr_block())
            .unwrap_or_else(|| panic!("the subnet must hold the IPv6 block {block:?} it asked for"))
            .to_string();
        subnets.push((
            subnet.subnet_id().expect("the subnet carries an id").to_string(),
            reported,
        ));
    }

    let created = ec2
        .create_security_group()
        .vpc_id(&vpc_id)
        .group_name("dualstack-node-group")
        .description("a group of this suite")
        .send()
        .await
        .expect("EC2 serves the create of a security group");
    Network {
        subnets,
        security_group: created
            .group_id()
            .expect("the create reports the group")
            .to_string(),
    }
}

/// What one row's load balancer published: its ARN, the VALUE the control plane published as its
/// `DNSName` — the one value a client is handed and then resolves — and the name Elastic Load
/// Balancing's own form gives it, which is kept beside that value. (The FORM of the published
/// value is `load_balancer_dns_name_form`'s and `published_dns_name_is_a_host_name`'s.)
struct Published {
    arn: String,
    /// `LoadBalancer$DNSName` exactly as the create answered it.
    dns_name: String,
    published_host: String,
}

/// Create the load balancer `row` describes and answer what it published.
async fn create(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    row: &Row,
    network: &Network,
) -> Published {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    form.push(p("Type", row.lb_type));
    form.push(p("Scheme", row.scheme));
    if let Some(ip_address_type) = row.ip_address_type {
        form.push(p("IpAddressType", ip_address_type));
    }
    for (index, (subnet_id, _block)) in network.subnets.iter().take(row.zones).enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet_id));
    }
    form.push(p("SecurityGroups.member.1", &network.security_group));
    let created = call(router, &form).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: expected CreateLoadBalancer to be served, got {} body {}",
        row.case, created.status, created.body
    );
    let dns_name = created
        .text("DNSName")
        .unwrap_or_else(|| panic!("case {:?}: no DNSName in {}", row.case, created.body));
    Published {
        arn: created
            .text("LoadBalancerArn")
            .unwrap_or_else(|| panic!("case {:?}: no LoadBalancerArn in {}", row.case, created.body)),
        published_host: crate::load_balancer_dns_name_form::published_host(engine, &dns_name),
        dns_name,
    }
}

/// The addresses the nodes of one load balancer hold, read off the interfaces EC2 reports: the
/// IPv4 addresses its scheme gives them, and their IPv6 addresses.
struct NodeAddresses {
    /// One entry per node interface: the IPv6 addresses it holds, with the subnet it sits in.
    per_node: Vec<(String, Vec<IpAddr>)>,
    ipv4: BTreeSet<IpAddr>,
    ipv6: BTreeSet<IpAddr>,
}

impl NodeAddresses {
    /// Every address those nodes hold, which is what a name of the whole load balancer resolves
    /// to.
    fn all(&self) -> BTreeSet<IpAddr> {
        self.ipv4.union(&self.ipv6).copied().collect()
    }
}

/// Read them back through `DescribeNetworkInterfaces`, the records a client reads a load
/// balancer's nodes from.
///
/// `public_nodes` is whether this load balancer's scheme gives its nodes public addresses —
/// "the nodes of an Internet-facing load balancer have public IP addresses … the nodes of an
/// internal load balancer have only private IP addresses" (`CreateLoadBalancerInput$Scheme`) —
/// which decides which IPv4 address of a node its name resolves to.
async fn node_addresses(
    ec2: &::aws_sdk_ec2::Client,
    case: &str,
    arn: &str,
    public_nodes: bool,
) -> NodeAddresses {
    let interfaces = node_interfaces(ec2, case, arn).await;
    let mut addresses = NodeAddresses {
        per_node: Vec::new(),
        ipv4: BTreeSet::new(),
        ipv6: BTreeSet::new(),
    };
    for interface in &interfaces {
        let held = match public_nodes {
            true => interface
                .association()
                .and_then(|association| association.public_ip())
                .map(str::to_string),
            false => interface.private_ip_address().map(str::to_string),
        };
        for address in held.into_iter().filter_map(|held| held.parse::<IpAddr>().ok()) {
            addresses.ipv4.insert(address);
        }
        let node_ipv6: Vec<IpAddr> = interface
            .ipv6_addresses()
            .iter()
            .filter_map(|held| held.ipv6_address())
            .filter_map(|held| held.parse::<IpAddr>().ok())
            .collect();
        for address in &node_ipv6 {
            addresses.ipv6.insert(*address);
        }
        addresses.per_node.push((
            interface.subnet_id().unwrap_or_default().to_string(),
            node_ipv6,
        ));
    }
    addresses
}

/// The register every resolver of this emulator answers a published name out of.
fn published_names(engine: &Arc<engine::InMemoryEngine>) -> PublishedResourceNameRegister {
    PublishedResourceNameRegister::of(&**engine).expect("the engine vends the register")
}

/// RULE: a load balancer whose address type gives it IPv6 addresses holds one per node, taken
/// out of that node's own subnet range, and every value it publishes resolves to exactly the
/// addresses of its nodes; a load balancer whose type gives it none holds none.
#[tokio::test]
async fn a_node_holds_one_ipv6_of_its_subnet_when_the_address_type_gives_it_one() {
    let (router, engine) = emulator_with_ec2_engine();
    let ec2 = ec2_client(&router);
    let network = seed_network(&ec2).await;
    let register = published_names(&engine);

    for row in ROWS {
        let publication = create(&router, &engine, row, &network).await;
        let public_nodes = row.scheme == "internet-facing";
        let addresses = node_addresses(&ec2, row.case, &publication.arn, public_nodes).await;
        assert_eq!(
            addresses.per_node.len(),
            row.zones,
            "case {:?}: expected one node interface per zone, got {:?}",
            row.case,
            addresses.per_node
        );
        let wanted_per_node = usize::from(row.ipv6_nodes);
        for (subnet_id, held) in &addresses.per_node {
            assert_eq!(
                held.len(),
                wanted_per_node,
                "case {:?}: expected the node in {subnet_id} to hold {wanted_per_node} IPv6 \
                 address, got {held:?}",
                row.case
            );
            let block = network
                .subnets
                .iter()
                .find(|(held_id, _block)| held_id == subnet_id)
                .map(|(_id, block)| block.clone())
                .unwrap_or_else(|| {
                    panic!("case {:?}: the node sits in a subnet of the suite", row.case)
                });
            let range: ::ipnet::Ipv6Net = block
                .parse()
                .unwrap_or_else(|error| panic!("the subnet block {block:?} is a range: {error}"));
            for address in held {
                let IpAddr::V6(address) = address else {
                    panic!(
                        "case {:?}: expected an IPv6 address of the node, got {address:?}",
                        row.case
                    )
                };
                assert!(
                    range.contains(address),
                    "case {:?}: expected the node address {address} to lie inside its subnet's \
                     range {block}",
                    row.case
                );
            }
        }
        // One address per node, so a load balancer with IPv6 nodes has as many distinct IPv6
        // addresses as it has nodes.
        assert_eq!(
            addresses.ipv6.len(),
            row.zones * wanted_per_node,
            "case {:?}: expected one distinct IPv6 address per node, got {:?}",
            row.case,
            addresses.ipv6
        );

        // And every NAME the load balancer publishes resolves to exactly those addresses,
        // whichever spelling a client holds. The `DNSName` the control plane handed the client
        // is the address this emulator serves the load balancer AT — a `host:port` a client
        // dials as it stands — so it is no name any resolver answers.
        for spelling in [
            publication.published_host.clone(),
            format!("{}.", publication.published_host),
            publication.published_host.to_ascii_uppercase(),
        ] {
            let answered: BTreeSet<IpAddr> =
                register.addresses_of(&spelling).into_iter().collect();
            assert_eq!(
                answered,
                addresses.all(),
                "case {:?}: expected {spelling} to resolve to the addresses of every node, got \
                 {answered:?}",
                row.case
            );
        }
    }
}

/// RULE over the wire, from where a client sits: the NAME the load balancer published answers
/// `A` with the IPv4 addresses of its nodes and `AAAA` with their IPv6 addresses, each record
/// under the name that was asked about and of the asked type alone.
///
/// The exchange is a real DNS message, answered by the resolver an execution environment
/// publishes to the programs that run in it — the server a program reads out of its own
/// resolver configuration — so what is asserted is the answer a client gets rather than a
/// reading this emulator agreed with itself.
#[tokio::test]
async fn the_published_value_answers_a_with_node_ipv4_and_aaaa_with_node_ipv6() {
    use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::environment_resolver;

    let (router, engine) = emulator_with_ec2_engine();
    let ec2 = ec2_client(&router);
    let network = seed_network(&ec2).await;
    let plane = ::service_common::authoritative_dns::AuthoritativeDnsPlane::of(&*engine)
        .expect("the engine vends the register of published names");

    let row = &ROWS[0];
    let publication = create(&router, &engine, row, &network).await;
    let addresses = node_addresses(&ec2, row.case, &publication.arn, true).await;
    assert!(
        !addresses.ipv6.is_empty() && !addresses.ipv4.is_empty(),
        "case {:?}: a dualstack load balancer's nodes must hold both families, got {:?} and {:?}",
        row.case,
        addresses.ipv4,
        addresses.ipv6
    );

    // The NAME a client resolves: the one Elastic Load Balancing's own form gives the load
    // balancer. The `DNSName` beside it carries the port this emulator serves the load balancer
    // at, so it is dialled rather than asked about.
    for asked in [publication.published_host.clone()] {
        for (kind, expected) in [
            (TYPE::A, addresses.ipv4.clone()),
            (TYPE::AAAA, addresses.ipv6.clone()),
        ] {
            let reply =
                environment_resolver::reply(None, Some(&plane), &query(&asked, QTYPE::TYPE(kind)))
                    .unwrap_or_else(|| {
                        panic!("case {:?}: the resolver answers the query for {asked:?}", row.case)
                    });
            let (code, answers) = answered(&reply);
            assert_eq!(
                code,
                RCODE::NoError,
                "case {:?}: expected NOERROR for {asked:?} type {kind:?}, got {code:?}",
                row.case
            );
            let kinds: BTreeSet<u16> = answers.iter().map(|answer| u16::from(answer.kind)).collect();
            assert_eq!(
                kinds,
                BTreeSet::from([u16::from(kind)]),
                "case {:?}: expected only records of type {kind:?} for {asked:?}, got {answers:?}",
                row.case
            );
            for answer in &answers {
                assert!(
                    answer.name.eq_ignore_ascii_case(&asked),
                    "case {:?}: expected every answer to be owned by {asked:?}, got {:?}",
                    row.case,
                    answer.name
                );
            }
            let answered: BTreeSet<IpAddr> =
                answers.iter().filter_map(|answer| answer.address).collect();
            assert_eq!(
                answered, expected,
                "case {:?}: expected the type {kind:?} answer for {asked:?} to carry the node \
                 addresses {expected:?}, got {answered:?}",
                row.case
            );
        }
    }
}

/// RULE over the value the control plane really PUBLISHED: `LoadBalancer$DNSName` is "the public
/// DNS name of the load balancer" — the ONE value a client is handed and then RESOLVES — so the
/// value the create answered, in whatever spelling this emulator publishes it, answers `A` with
/// the IPv4 addresses of that load balancer's own nodes and `AAAA` with their IPv6 addresses,
/// each record owned by the value asked about and of the asked type alone.
///
/// The rows are [`ROWS`], so the case spans what the rule generalises over: the `IpAddressType`
/// (a type that gives the nodes IPv6 addresses and one that gives them none), the SCHEME that
/// decides which IPv4 address a node answers at, the FAMILY and how many zones the load balancer
/// has a node in. The answer is read both at the seam every resolver of this emulator asks and
/// over a real DNS exchange with the resolver an execution environment publishes, which is how a
/// client that was handed the value observes it.
#[tokio::test]
async fn the_published_dns_name_resolves_to_its_own_nodes() {
    use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::environment_resolver;

    let (router, engine) = emulator_with_ec2_engine();
    let ec2 = ec2_client(&router);
    let network = seed_network(&ec2).await;
    let register = published_names(&engine);
    let plane = ::service_common::authoritative_dns::AuthoritativeDnsPlane::of(&*engine)
        .expect("the engine vends the register of published names");

    for row in ROWS {
        let publication = create(&router, &engine, row, &network).await;
        let public_nodes = row.scheme == "internet-facing";
        let addresses = node_addresses(&ec2, row.case, &publication.arn, public_nodes).await;
        assert!(
            !addresses.ipv4.is_empty(),
            "case {:?}: every node answers at an address of its scheme's family, got {:?}",
            row.case,
            addresses.ipv4
        );

        // At the seam every resolver of this emulator asks: the published value stands for every
        // node the load balancer has.
        let asked = &publication.dns_name;
        let resolved: BTreeSet<IpAddr> = register.addresses_of(asked).into_iter().collect();
        assert_eq!(
            resolved,
            addresses.all(),
            "case {:?}: expected the published value {asked} to resolve to the addresses of every \
             node, got {resolved:?}",
            row.case
        );

        // And over the wire, one family at a time, as a client that was handed the value asks.
        for (kind, expected) in [
            (TYPE::A, addresses.ipv4.clone()),
            (TYPE::AAAA, addresses.ipv6.clone()),
        ] {
            let reply =
                environment_resolver::reply(None, Some(&plane), &query(asked, QTYPE::TYPE(kind)))
                    .unwrap_or_else(|| {
                        panic!("case {:?}: the resolver answers the query for {asked:?}", row.case)
                    });
            let (code, answers) = answered(&reply);
            assert_eq!(
                code,
                RCODE::NoError,
                "case {:?}: expected NOERROR for {asked:?} type {kind:?}, got {code:?}",
                row.case
            );
            let kinds: BTreeSet<u16> = answers.iter().map(|answer| u16::from(answer.kind)).collect();
            assert!(
                kinds.iter().all(|held| *held == u16::from(kind)),
                "case {:?}: expected only records of type {kind:?} for {asked:?}, got {answers:?}",
                row.case
            );
            for answer in &answers {
                assert!(
                    answer.name.eq_ignore_ascii_case(asked),
                    "case {:?}: expected every answer to be owned by {asked:?}, got {:?}",
                    row.case,
                    answer.name
                );
            }
            let carried: BTreeSet<IpAddr> =
                answers.iter().filter_map(|answer| answer.address).collect();
            assert_eq!(
                carried, expected,
                "case {:?}: expected the type {kind:?} answer for {asked:?} to carry the node \
                 addresses {expected:?}, got {carried:?}",
                row.case
            );
        }
    }
}

/// RULE, over a type set AFTER the create: a `SetIpAddressType` that gives a load balancer IPv6
/// addresses gives each of its nodes one out of its own subnet, and one that takes the type back
/// to `ipv4` leaves its nodes with none — so what its published values resolve to follows the
/// type it carries now.
#[tokio::test]
async fn setting_the_address_type_later_changes_what_the_nodes_hold() {
    let case = "an application load balancer whose address type is set after the create";
    let (router, engine) = emulator_with_ec2_engine();
    let ec2 = ec2_client(&router);
    let network = seed_network(&ec2).await;
    let register = published_names(&engine);

    let row = Row {
        case,
        name: "ds-alb-retyped",
        lb_type: "application",
        scheme: "internet-facing",
        ip_address_type: Some(IPV4),
        zones: 2,
        ipv6_nodes: false,
    };
    let publication = create(&router, &engine, &row, &network).await;

    // (the type set, how many IPv6 addresses each node then holds)
    for (ip_address_type, per_node) in [
        (DUALSTACK, 1_usize),
        (DUALSTACK_WITHOUT_PUBLIC_IPV4, 1),
        (IPV4, 0),
    ] {
        let mut form = action("SetIpAddressType");
        form.push(p("LoadBalancerArn", &publication.arn));
        form.push(p("IpAddressType", ip_address_type));
        let set = call(&router, &form).await;
        assert_eq!(
            set.status, 200,
            "case {case:?}: expected SetIpAddressType {ip_address_type} to be served, got {} \
             body {}",
            set.status, set.body
        );
        assert_eq!(
            set.text("IpAddressType").as_deref(),
            Some(ip_address_type),
            "case {case:?}: expected the load balancer to report the type it now carries, got {}",
            set.body
        );

        let addresses = node_addresses(&ec2, case, &publication.arn, true).await;
        for (subnet_id, held) in &addresses.per_node {
            assert_eq!(
                held.len(),
                per_node,
                "case {case:?}: expected the node in {subnet_id} to hold {per_node} IPv6 address \
                 at {ip_address_type}, got {held:?}"
            );
        }
        assert_eq!(
            addresses.ipv6.len(),
            row.zones * per_node,
            "case {case:?}: expected one distinct IPv6 address per node at {ip_address_type}, \
             got {:?}",
            addresses.ipv6
        );
        let answered: BTreeSet<IpAddr> = register
            .addresses_of(&publication.published_host)
            .into_iter()
            .collect();
        assert_eq!(
            answered,
            addresses.all(),
            "case {case:?}: expected the published name to resolve to the nodes' addresses at \
             {ip_address_type}, got {answered:?}"
        );
    }
}

/// One DNS QUERY message for `name` of type `kind`, as a client frames one on the wire:
/// one question, with recursion desired, which is what a stub resolver asks its nameserver.
///
/// Framed by the maintained message crate this workspace already writes and reads DNS with —
/// the one the server side of this very exchange is written by
/// (`service_common::dns_record_wire`) and the one the sibling Rust suites that ask a name
/// server a question use (`service-com-amazonaws-acm-certificatemanager`,
/// `service-com-amazonaws-amplify-amplify`).
fn query(name: &str, kind: QTYPE) -> Vec<u8> {
    let mut packet = Packet::new_query(QUERY_ID);
    packet.set_flags(PacketFlag::RECURSION_DESIRED);
    packet.questions.push(Question::new(
        Name::new(name).expect("a well-formed name"),
        kind,
        QCLASS::CLASS(::simple_dns::CLASS::IN),
        false,
    ));
    packet.build_bytes_vec().expect("the query encodes")
}

/// One record of an answer section, reduced to what these rows assert on: the name that OWNS
/// it, its type, and the address it carries for the two types that carry one.
#[derive(Debug)]
struct Answer {
    name: String,
    kind: TYPE,
    address: Option<IpAddr>,
}

/// The response code of `message` and the records of its answer section, read by the same
/// crate that framed the question.
fn answered(message: &[u8]) -> (RCODE, Vec<Answer>) {
    let parsed = Packet::parse(message).expect("the reply parses");
    let answers = parsed
        .answers
        .iter()
        .map(|record| Answer {
            name: record.name.to_string(),
            kind: record.rdata.type_code(),
            address: match &record.rdata {
                RData::A(held) => Some(IpAddr::from(::std::net::Ipv4Addr::from(held.address))),
                RData::AAAA(held) => Some(IpAddr::from(Ipv6Addr::from(held.address))),
                _other => None,
            },
        })
        .collect();
    (parsed.rcode(), answers)
}

/// This service, Amazon EC2 and Lambda over ONE shared engine: the rule below is observed from
/// inside a RUNNING function, which is where a client of this emulator sits, and the nodes it is
/// compared against are EC2's records.
fn emulator_with_a_relay() -> (MultiServiceRouter, Arc<engine::InMemoryEngine>) {
    let (mut router, engine) = emulator_with_ec2_engine();
    router.register_service(
        ::service_com_amazonaws_lambda_awsgirapiservice::EmulatedService::new(Arc::clone(&engine)),
    );
    (router, engine)
}

/// The handler the relay runs: it reads the NAMESERVER out of the resolver configuration every
/// POSIX environment publishes — the only conforming way a program asks a question of its own —
/// and exchanges one DNS message with it ON A CONNECTION, where "the message is prefixed with a
/// two byte length field which gives the message length" (RFC 1035 §4.2.2), reporting the
/// response code and the records the answer carried.
///
/// Everything is framed and read by the client, so what the rows assert is a real exchange; an
/// error the sandbox raised is reported instead of a reply, so an assertion can quote it.
const RELAY_SOURCE: &str = r#"
import socket
import struct

# How long one exchange waits for its reply. Generous for an answer served in this same
# process, and nothing here measures a span: the invocation's own Timeout bounds every wait.
WAIT = 30

# The port DNS is served at.
DNS_PORT = 53

# Where a POSIX environment publishes its resolver configuration.
RESOLV_CONF = "/etc/resolv.conf"


def _nameserver():
    with open(RESOLV_CONF, "r") as published:
        for line in published:
            fields = line.split()
            if len(fields) >= 2 and fields[0] == "nameserver":
                return fields[1]
    raise OSError("the resolver configuration names no nameserver")


def _name_bytes(name):
    labels = [label for label in name.rstrip(".").split(".") if label]
    return b"".join(bytes([len(label)]) + label.encode("ascii") for label in labels) + b"\x00"


def _query(name, kind, qid):
    return (
        struct.pack(">HHHHHH", qid, 0x0100, 1, 0, 0, 0)
        + _name_bytes(name)
        + struct.pack(">HH", kind, 1)
    )


def _read_name(data, at):
    labels = []
    while True:
        length = data[at]
        if length == 0:
            at += 1
            break
        if length & 0xC0 == 0xC0:
            pointer = ((length & 0x3F) << 8) | data[at + 1]
            labels.extend(_read_name(data, pointer)[0])
            at += 2
            break
        at += 1
        labels.append(data[at : at + length].decode("ascii"))
        at += length
    return labels, at


def _value(data, kind, start, length):
    if kind == 1:
        return ".".join(str(octet) for octet in data[start : start + 4])
    if kind == 28:
        groups = [data[at] * 256 + data[at + 1] for at in range(start, start + 16, 2)]
        return ":".join("%04x" % group for group in groups)
    return data[start : start + length].hex()


def _records(data, at, count):
    read = []
    for _ in range(count):
        name, at = _read_name(data, at)
        kind = int.from_bytes(data[at : at + 2], "big")
        length = int.from_bytes(data[at + 8 : at + 10], "big")
        start = at + 10
        at = start + length
        read.append({"name": ".".join(name), "type": kind, "value": _value(data, kind, start, length)})
    return read, at


def _exchanged(sock, asked):
    sock.sendall(struct.pack(">H", len(asked)) + asked)
    prefix = b""
    while len(prefix) < 2:
        more = sock.recv(2 - len(prefix))
        if not more:
            raise OSError("the resolver closed the connection before its reply")
        prefix += more
    expected = struct.unpack(">H", prefix)[0]
    reply = b""
    while len(reply) < expected:
        more = sock.recv(expected - len(reply))
        if not more:
            raise OSError("the resolver closed the connection inside its reply")
        reply += more
    return reply


def _asked(name, kind, qid):
    try:
        server = _nameserver()
    except OSError as failed:
        return {"ok": False, "error": "%s: %s" % (type(failed).__name__, failed)}
    sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    sock.settimeout(WAIT)
    try:
        sock.connect((server, DNS_PORT))
        reply = _exchanged(sock, _query(name, kind, qid))
    except OSError as failed:
        return {"ok": False, "error": "%s: %s" % (type(failed).__name__, failed)}
    finally:
        sock.close()
    at = 12
    for _ in range(int.from_bytes(reply[4:6], "big")):
        at = _read_name(reply, at)[1] + 4
    answers, _at = _records(reply, at, int.from_bytes(reply[6:8], "big"))
    return {"ok": True, "server": server, "rcode": reply[3] & 0x0F, "answers": answers}


def handler(event, context):
    return {
        "replies": [
            _asked(probe["name"], int(probe["type"]), 0x5c0 + index)
            for index, probe in enumerate(event.get("probes", []))
        ]
    }
"#;

/// The name of the relay, and what it is created with.
const RELAY: &str = "dualstack-dns-relay";
/// See [`RELAY`]: the same relay, attached to the load balancer's own VPC.
const RELAY_IN_VPC: &str = "dualstack-dns-relay-in-vpc";
/// See [`RELAY`].
const RELAY_ROLE: &str = "arn:aws:iam::000000000000:role/dualstack-dns-relay";
/// See [`RELAY`].
const RELAY_RUNTIME: &str = "python3.12";
/// See [`RELAY`]. The entry point of the package written below.
const RELAY_HANDLER: &str = "lambda_function.handler";
/// See [`RELAY`]. Generous: nothing here measures a span, and this is the only bound on the
/// handler's own waits.
const RELAY_TIMEOUT: u64 = 60;

/// The response code a served query is answered with (RFC 1035 §4.1.1).
const RCODE_NOERROR: u64 = 0;

/// Create the relay through Lambda's own API, ready to be invoked — attached to the subnets
/// `vpc_subnets` names, and to no VPC at all when that is empty.
async fn create_relay(
    router: &MultiServiceRouter,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    vpc_subnets: &[String],
    security_group: &str,
) {
    let mut buffer = ::std::io::Cursor::new(Vec::new());
    {
        let mut writer = ::zip::ZipWriter::new(&mut buffer);
        let options: ::zip::write::FileOptions<'_, '_, ()> = ::zip::write::FileOptions::default();
        writer
            .start_file("lambda_function.py", options)
            .expect("the entry starts");
        ::std::io::Write::write_all(&mut writer, RELAY_SOURCE.as_bytes())
            .expect("the entry's bytes");
        writer.finish().expect("a finished archive");
    }
    let mut request = ::serde_json::json!({
        "FunctionName": name,
        "Role": RELAY_ROLE,
        "Runtime": RELAY_RUNTIME,
        "Handler": RELAY_HANDLER,
        "Timeout": RELAY_TIMEOUT,
        "Code": { "ZipFile": ::aws_smithy_types::base64::encode(buffer.into_inner()) },
    });
    if !vpc_subnets.is_empty() {
        request["VpcConfig"] = ::serde_json::json!({
            "SubnetIds": vpc_subnets,
            "SecurityGroupIds": [security_group],
        });
    }
    let (status, created) = crate::alb_lambda_target_published_address::lambda(
        router,
        "POST",
        "/2015-03-31/functions",
        request,
    )
    .await;
    assert_eq!(
        status, 201,
        "setup CreateFunction: expected 201, got {status} {created}"
    );
    // The activation span Lambda owes a freshly created function, placed rather than slept for.
    crate::alb_lambda_target_published_address::activate_functions(engine);
}

/// Ask the relay for `name` of each type in `kinds` and answer the reply it reported for each.
async fn relayed(
    router: &MultiServiceRouter,
    case: &str,
    relay: &str,
    name: &str,
    kinds: &[u16],
) -> Vec<::serde_json::Value> {
    let probes: Vec<::serde_json::Value> = kinds
        .iter()
        .map(|kind| ::serde_json::json!({ "name": name, "type": kind }))
        .collect();
    let (status, answered) = crate::alb_lambda_target_published_address::lambda(
        router,
        "POST",
        &format!("/2015-03-31/functions/{relay}/invocations"),
        ::serde_json::json!({ "probes": probes }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected the invocation to be served, got {status} {answered}"
    );
    assert!(
        answered.get("errorMessage").is_none(),
        "case {case:?}: expected the handler to run to completion, got {answered}"
    );
    let replies: Vec<::serde_json::Value> = answered["replies"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected one reply per probe, got {answered}"))
        .clone();
    assert_eq!(
        replies.len(),
        kinds.len(),
        "case {case:?}: expected one reply per probe, got {answered}"
    );
    for reply in &replies {
        assert_eq!(
            reply["ok"].as_bool(),
            Some(true),
            "case {case:?}: expected the relay to exchange the query rather than fail before it \
             is sent, got {reply}"
        );
    }
    replies
}

/// The records of one relayed reply that carry an address of `kind`, as `(owner name, value)`.
fn relayed_records(reply: &::serde_json::Value, kind: u16) -> Vec<(String, String)> {
    reply["answers"]
        .as_array()
        .map(|records| {
            records
                .iter()
                .filter(|record| record["type"].as_u64() == Some(u64::from(kind)))
                .map(|record| {
                    (
                        record["name"].as_str().unwrap_or_default().to_string(),
                        record["value"].as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// RULE over the WIRE, from where a client sits: a program inside this emulator that resolves the
/// value the control plane PUBLISHED as a dualstack load balancer's `DNSName` — read through the
/// nameserver its own environment publishes, on a CONNECTION — is answered `A` with the IPv4
/// addresses of that load balancer's nodes and `AAAA` with their IPv6 addresses, every record
/// owned by the value it asked about.
///
/// This is the same rule [`the_published_dns_name_resolves_to_its_own_nodes`] reads at the
/// register seam, observed the only way a client can: the handler reads `/etc/resolv.conf`,
/// frames the query itself and reads the reply off the wire, so a value the resolvers of this
/// emulator do not answer fails here however the register is read. Both kinds of client are
/// asked, because the rule is the same for either: a program attached to NO VPC, and one
/// attached to the very subnets the load balancer's nodes sit in.
#[tokio::test]
async fn a_relay_resolves_the_published_value_to_both_families() {
    let (router, engine) = emulator_with_a_relay();
    let ec2 = ec2_client(&router);
    let network = seed_network(&ec2).await;

    let row = &ROWS[0];
    let publication = create(&router, &engine, row, &network).await;
    let addresses = node_addresses(&ec2, row.case, &publication.arn, true).await;
    assert!(
        !addresses.ipv4.is_empty() && !addresses.ipv6.is_empty(),
        "case {:?}: a dualstack load balancer's nodes must hold both families, got {:?} and {:?}",
        row.case,
        addresses.ipv4,
        addresses.ipv6
    );
    let subnets: Vec<String> = network
        .subnets
        .iter()
        .map(|(subnet_id, _block)| subnet_id.clone())
        .collect();

    // (how the row names the client, the relay's own name, the subnets it is attached to)
    let clients: [(&str, &str, &[String]); 2] = [
        ("a program attached to no VPC", RELAY, &[]),
        ("a program inside the load balancer's own VPC", RELAY_IN_VPC, &subnets),
    ];
    for (client, relay, attached) in clients {
        let case = format!("{} resolved by {client}", row.case);
        create_relay(&router, &engine, relay, attached, &network.security_group).await;

        // The value the control plane handed the client, asked about for each family in one
        // invocation: type 1 (`A`) and type 28 (`AAAA`), as RFC 1035 §3.2.2 numbers them.
        let asked = &publication.dns_name;
        let kinds: [u16; 2] = [u16::from(TYPE::A), u16::from(TYPE::AAAA)];
        let replies = relayed(&router, &case, relay, asked, &kinds).await;
        for ((kind, reply), expected) in kinds
            .iter()
            .zip(&replies)
            .zip([addresses.ipv4.clone(), addresses.ipv6.clone()])
        {
            assert_eq!(
                reply["rcode"].as_u64(),
                Some(RCODE_NOERROR),
                "case {case:?}: expected the query for {asked:?} type {kind} to be answered, got \
                 {reply}"
            );
            let records = relayed_records(reply, *kind);
            let carried: BTreeSet<IpAddr> = records
                .iter()
                .filter_map(|(_owner, value)| value.parse::<IpAddr>().ok())
                .collect();
            assert_eq!(
                carried, expected,
                "case {case:?}: expected the type {kind} answer for {asked:?} to carry the node \
                 addresses {expected:?}, got {records:?}"
            );
            for (owner, _value) in &records {
                assert!(
                    owner.eq_ignore_ascii_case(asked),
                    "case {case:?}: expected every answer to be owned by {asked:?}, got {owner:?}"
                );
            }
        }
    }
}
