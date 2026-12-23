// SPDX-License-Identifier: CC0-1.0

//! The load balancer's OWN elastic network interfaces, in the inventory EC2 holds.
//!
//! A load balancer is reached at an ADDRESS inside the VPC it is placed in: Elastic Load
//! Balancing puts one service-managed elastic network interface in each subnet the load
//! balancer is attached to, takes a private address of that subnet for it — and, for a load
//! balancer whose nodes carry public addresses, a PUBLIC address of that node's own beside it,
//! one per node and none shared ([`node_public_address`], every one of them an address a client
//! of this emulator reaches that load balancer's listeners at), plus an IPv6
//! address out of that subnet's own IPv6 range for a load balancer whose `IpAddressType`
//! gives it IPv6 addresses ([`node_ipv6_address`]) — so the value the load balancer publishes
//! resolves to as many addresses as it has nodes ([`super::published_names`]) — and those
//! interfaces are ordinary describable EC2 network
//! interfaces — the model itself carries the
//! `NetworkInterfaceType` values a load balancer's interface is of
//! (`smithy_query(query="shape",shape="NetworkInterfaceType")`: `load_balancer`,
//! `network_load_balancer`) and marks one a service created and manages through
//! `NetworkInterface$RequesterId` / `NetworkInterface$RequesterManaged`. So a client doing an
//! address-level diagnosis of its VPC — which interface is the load balancer, which address
//! belongs to it — finds them with `DescribeNetworkInterfaces`.
//!
//! Those interfaces are not this service's records: they live in the account's EC2 inventory,
//! the one `DescribeNetworkInterfaces` answers from, so they are written there — exactly as
//! another service's endpoint addresses are — rather than kept in a copy of this store that
//! no reader of that inventory can see. [`release_load_balancer_interfaces`] is the exact
//! reverse: the interfaces carry the load balancer's traffic, so they do not outlive it.
//!
//! LOCKING. The EC2 store lock is taken for one placement or release and dropped before
//! returning. The caller may hold this service's own store, so the order is always this
//! service and then EC2; EC2 never reaches this service, so no cycle exists.

use ::std::collections::BTreeSet;

use ::service_com_amazonaws_ec2_amazonec2::ops::types as ec2_types;
use ::service_com_amazonaws_ec2_amazonec2::state as ec2;

use super::host_counts::load_balancer_dimension_value;
use super::{load_balancer_type_code, LoadBalancerRecord};

/// "The alias or Amazon Web Services account ID of the principal or service that created the
/// network interface" (`NetworkInterface$RequesterId`) for an interface Elastic Load
/// Balancing created: the alias the service is published under, which is also what the
/// `requester-id` filter of a describe selects it by.
pub const SERVICE_REQUESTER: &str = "amazon-elb";

/// The `NetworkInterfaceType` of an Application Load Balancer's own interfaces, from the
/// modelled enum's `load_balancer` member.
pub const INTERFACE_TYPE_APPLICATION: &str = "load_balancer";

/// The `NetworkInterfaceType` of a Network Load Balancer's own interfaces, from the same
/// enum's `network_load_balancer` member.
pub const INTERFACE_TYPE_NETWORK: &str = "network_load_balancer";

/// The `NetworkInterfaceType` of a Gateway Load Balancer's own interfaces, from the same
/// enum's `gateway_load_balancer` member.
pub const INTERFACE_TYPE_GATEWAY: &str = "gateway_load_balancer";

/// Which of those types the interfaces of a load balancer of `lb_type` are of — one per
/// FAMILY, as the enum names them.
#[must_use]
pub fn interface_type(lb_type: &str) -> &'static str {
    match load_balancer_type_code(lb_type) {
        "net" => INTERFACE_TYPE_NETWORK,
        "gwy" => INTERFACE_TYPE_GATEWAY,
        _ => INTERFACE_TYPE_APPLICATION,
    }
}

/// How the account's EC2 inventory describes an interface carrying the traffic of the load
/// balancer `record`, so a caller reading that inventory can tell which load balancer an
/// interface belongs to: `ELB` and the load balancer's own `<family>/<name>/<id>`.
#[must_use]
pub fn interface_description(record: &LoadBalancerRecord) -> String {
    format!("ELB {}", load_balancer_dimension_value(record))
}

/// The address this emulator SERVES the load balancer `record` at — the address a client the
/// control plane handed its published value dials — or `None` for a load balancer this emulator
/// serves at no address of its own, which is one of an engine that vends no listeners.
///
/// `LoadBalancer$DNSName` is the value a client is handed, and for every load balancer of this
/// emulator it is the socket opened for it, recorded beside the name as the record's
/// `served_authority` ([`super::load_balancer_endpoint`]). The port that value carries belongs
/// to the socket and not to the node, so what is read off it here is the HOST: the interface
/// this emulator answers that load balancer on, which is where its nodes' own public addresses
/// are taken from ([`node_public_address`]).
#[must_use]
pub fn served_node_address(record: &LoadBalancerRecord) -> Option<String> {
    let host = ::service_common::data_plane_addressing::host_only(&record.served_authority);
    host.parse::<::std::net::Ipv4Addr>()
        .ok()
        .map(|address| address.to_string())
}

/// The PUBLIC IPv4 address ONE node of `record` announces, free of every public address the
/// account's interfaces already hold — or `None` for a load balancer this emulator serves at no
/// address of its own, whose nodes then take an address out of Amazon's own pool as any other
/// interface of the account does.
///
/// "The nodes of an Internet-facing load balancer have public IP addresses. … The DNS name of an
/// Internet-facing load balancer is publicly resolvable to the public IP addresses of the nodes"
/// (`CreateLoadBalancerInput$Scheme`) — the addresses, PLURAL, one per node: each node of such a
/// load balancer announces an address of ITS OWN, and no two of them announce one, so the name
/// resolves to as many addresses as the load balancer has nodes. That is what this answers, and
/// it is why the address is taken per interface rather than read off the load balancer once.
///
/// WHICH addresses those are is this emulator's, and every one it announces for a resource is an
/// address a client of this emulator really REACHES that resource at. They are the addresses of
/// the LOOPBACK interface the core binds its listeners on: the one this load balancer's own socket
/// answers on ([`served_node_address`]) and the further addresses of that same interface. A client
/// INSIDE the emulated network — the only client that resolves a name or a value this emulator
/// published at all — opens its connection through the register of the planes this emulator serves,
/// which resolves EVERY loopback spelling of that interface on the plane's own port
/// (`::service_common::dialable_data_planes::DialablePlanes::dialable`), so a connection to any
/// node's announced address on the load balancer's port reaches that load balancer's listeners; a
/// client outside this process is handed the socket's own `host:port` instead
/// ([`super::load_balancer_endpoint`]) and dials that. So the FIRST node announces the very address
/// the load balancer is served at and each further node the next address of that interface that
/// nothing else holds.
fn node_public_address(
    store: &ec2::ComAmazonawsEc2Amazonec2State,
    record: &LoadBalancerRecord,
) -> Option<String> {
    let served: ::std::net::Ipv4Addr = served_node_address(record)?.parse().ok()?;
    let held: BTreeSet<String> = store
        .network_interfaces
        .values()
        .filter_map(|interface| {
            interface
                .association
                .as_ref()
                .and_then(|association| association.public_ip.clone())
        })
        .collect();
    // The interface's own addresses, walked from the one this load balancer is served at: the
    // search is bounded by the span of that interface's range, so a store that somehow held
    // every one of them answers no address rather than looping.
    (0..NODE_ADDRESSES_PER_INTERFACE)
        .map(|step| ::std::net::Ipv4Addr::from(u32::from(served).wrapping_add(step)).to_string())
        .filter(|candidate| {
            ::service_common::data_plane_addressing::names_the_loopback_interface(candidate)
        })
        .find(|candidate| !held.contains(candidate))
}

/// How many addresses of the interface this emulator answers on [`node_public_address`] walks
/// before giving up: far more than the nodes one account's load balancers hold, and bounded so
/// one placement cannot walk a whole address range.
const NODE_ADDRESSES_PER_INTERFACE: u32 = 4096;

/// How many IPv6 addresses ONE node of a load balancer holds: `IpAddressType`'s `dualstack`
/// is "(IPv4 and IPv6 addresses)" — one address of each family per node — so a name of the
/// load balancer answers one IPv6 address per node it names, the way it answers one IPv4
/// address per node.
const IPV6_ADDRESSES_PER_NODE: usize = 1;

/// The IPv6 address the node a load balancer puts in the subnet `subnet_id` holds, or `None`
/// when that subnet has no IPv6 range of its own and there is therefore no address to take.
///
/// A node is reached at an address OF the subnet it sits in, so its IPv6 address comes out of
/// that subnet's own IPv6 CIDR block
/// ([`ec2::ComAmazonawsEc2Amazonec2State::subnet_ipv6_cidr_block`]) and out of EC2's one
/// choice-and-take of a free address in it ([`ec2::free_subnet_ipv6_addresses`], judged
/// against every address and prefix the account's interfaces already hold) — so no two
/// resources of a subnet can be handed the same address, and an address a load balancer holds
/// cannot be handed to anything else.
///
/// Nothing is minted here: an address this emulator could not take out of the subnet's range
/// leaves the node with none rather than carrying an invented one.
fn node_ipv6_address(
    store: &ec2::ComAmazonawsEc2Amazonec2State,
    subnet_id: &str,
) -> Option<String> {
    let block = store.subnet_ipv6_cidr_block(subnet_id)?;
    let taken_addresses = store.assigned_ipv6_addresses();
    let taken_prefixes = store.assigned_ipv6_prefixes();
    ec2::free_subnet_ipv6_addresses(
        &block,
        &taken_addresses,
        &taken_prefixes,
        IPV6_ADDRESSES_PER_NODE,
    )?
    .into_iter()
    .next()
}

/// Make the IPv6 addresses the interfaces `network_interface_ids` hold agree with the address
/// type `record` carries NOW, inside an inventory guard the caller already holds.
///
/// A load balancer whose `IpAddressType` gives it IPv6 addresses
/// ([`crate::state::carries_ipv6_node_addresses`]) is reached over IPv6 at its nodes, so each
/// of its node interfaces holds one address out of the IPv6 range of its own subnet
/// ([`node_ipv6_address`]); one whose type gives it none holds none, so the addresses go back
/// to the subnets they came out of. An interface that already holds one keeps it — the node
/// never stopped being reachable there — so only the delta moves, exactly as
/// [`reconcile_load_balancer_interfaces`] moves only the interfaces themselves.
fn reconcile_node_ipv6(
    store: &mut ec2::ComAmazonawsEc2Amazonec2State,
    record: &LoadBalancerRecord,
    network_interface_ids: &[String],
) {
    let carries_ipv6 = crate::state::carries_ipv6_node_addresses(&record.ip_address_type);
    for network_interface_id in network_interface_ids {
        let Some(interface) = store.network_interfaces.get(network_interface_id) else {
            continue;
        };
        let held = interface.ipv6_addresses.iter().flatten().count();
        if !carries_ipv6 {
            if held > 0 {
                if let Some(interface) = store.network_interfaces.get_mut(network_interface_id) {
                    interface.ipv6_addresses = Some(Vec::new());
                }
            }
            continue;
        }
        if held >= IPV6_ADDRESSES_PER_NODE {
            continue;
        }
        let subnet_id = interface.subnet_id.clone().unwrap_or_default();
        // The address is chosen with the inventory read-only, and written through the guard
        // afterwards, so each node's address is judged against the ones already handed out.
        let Some(address) = node_ipv6_address(store, &subnet_id) else {
            continue;
        };
        if let Some(interface) = store.network_interfaces.get_mut(network_interface_id) {
            interface
                .ipv6_addresses
                .get_or_insert_with(Vec::new)
                .push(node_ipv6_record(address));
        }
    }
}

/// How the account's inventory carries ONE IPv6 address of a load balancer's node interface:
/// the address itself, as `NetworkInterface$Ipv6Addresses` reports it.
///
/// Neither of the other two members is one this service turns on: `IsPrimaryIpv6` belongs to
/// an interface whose primary IPv6 has been enabled (`EnablePrimaryIpv6`), and
/// `PublicIpv6DnsName` to one with public DNS names.
fn node_ipv6_record(address: String) -> ec2_types::NetworkInterfaceIpv6Address {
    ec2_types::NetworkInterfaceIpv6Address {
        ipv6_address: Some(address),
        is_primary_ipv6: None,
        public_ipv6_dns_name: None,
    }
}

/// Put one service-managed interface in each subnet `record` is attached to, and answer the
/// `NetworkInterfaceId` of each one placed.
///
/// Each interface takes a private address out of its own subnet's range through the EC2
/// store's one choice-and-take, so no two resources of a subnet can be handed the same
/// address and no address a load balancer holds can be handed to anything else. A subnet the
/// inventory does not hold, and one whose range has no free address left, place no interface
/// rather than one carrying an invented address.
///
/// Nothing is placed on an engine that holds no such inventory: the interfaces are that
/// service's records, and this path never makes a second home for them.
pub fn place_load_balancer_interfaces<Eng: Send + Sync + 'static>(
    engine: &Eng,
    record: &LoadBalancerRecord,
) -> Vec<String> {
    let Some(state) = ec2::service_state(engine) else {
        return Vec::new();
    };
    let zones: Vec<&super::AvailabilityZoneRecord> = record.availability_zones.iter().collect();
    let mut store = state.lock();
    place_in_subnets(&mut store, record, &zones)
}

/// Make the interfaces `record` holds agree with the subnets it is attached to NOW, and
/// answer the `NetworkInterfaceId` of each one it holds afterwards.
///
/// A subnet the call RETAINED keeps the interface already in it, address and id and all — the
/// load balancer never stopped being reachable there — so only the delta moves: an interface
/// in a subnet the load balancer has left is given back, and a subnet it has just been
/// attached to gets one of its own ([`place_load_balancer_interfaces`]).
///
/// `held` is what the record held before the call. On an engine with no inventory to read
/// nothing is reconciled and `held` stands, so a call cannot drop a reference to an interface
/// it could not resolve.
pub fn reconcile_load_balancer_interfaces<Eng: Send + Sync + 'static>(
    engine: &Eng,
    record: &LoadBalancerRecord,
    held: &[String],
) -> Vec<String> {
    let Some(state) = ec2::service_state(engine) else {
        return held.to_vec();
    };
    let mut store = state.lock();
    let subnet_of = |store: &ec2::ComAmazonawsEc2Amazonec2State, id: &String| -> Option<String> {
        store
            .network_interfaces
            .get(id)
            .and_then(|interface| interface.subnet_id.clone())
    };
    let attached: BTreeSet<&str> = record
        .availability_zones
        .iter()
        .map(|zone| zone.subnet_id.as_str())
        .collect();
    let mut kept: Vec<String> = Vec::with_capacity(held.len());
    let mut covered: BTreeSet<String> = BTreeSet::new();
    for id in held {
        match subnet_of(&store, id).filter(|subnet| attached.contains(subnet.as_str())) {
            Some(subnet) => {
                covered.insert(subnet);
                kept.push(id.clone());
            }
            // An interface in a subnet this load balancer has left, and one the inventory no
            // longer holds, are both references it does not keep.
            None => {
                let _removed = store.remove_network_interface(id);
            }
        }
    }
    let opening: Vec<&super::AvailabilityZoneRecord> = record
        .availability_zones
        .iter()
        .filter(|zone| !covered.contains(&zone.subnet_id))
        .collect();
    kept.extend(place_in_subnets(&mut store, record, &opening));
    // And the addresses each interface holds are made to agree with the load balancer as it
    // stands now: its `IpAddressType` decides whether its nodes are reached over IPv6 as well,
    // and a call that changed that type leaves the interfaces it RETAINED to be reconciled
    // ([`reconcile_node_ipv6`]) — a freshly placed one was given its addresses above.
    reconcile_node_ipv6(&mut store, record, &kept);
    kept
}

/// Place one interface of `record` in each subnet `zones` names, inside an inventory guard
/// the caller already holds.
///
/// The one placement both [`place_load_balancer_interfaces`] and
/// [`reconcile_load_balancer_interfaces`] perform, so a load balancer's first interfaces and
/// the ones a later subnet change opens are stored identically.
fn place_in_subnets(
    store: &mut ec2::ComAmazonawsEc2Amazonec2State,
    record: &LoadBalancerRecord,
    zones: &[&super::AvailabilityZoneRecord],
) -> Vec<String> {
    let interface_type = interface_type(&record.lb_type);
    let description = interface_description(record);
    // Whether this load balancer's NODES carry public addresses, which is the one reading of
    // that scheme rule ([`super::internet_facing_placement::placement_needs_internet_gateway`],
    // which refuses such a placement in a VPC whose public addresses route nowhere).
    let public_nodes = super::internet_facing_placement::placement_needs_internet_gateway(
        record.family(),
        record.scheme.as_deref().unwrap_or_default(),
    );
    // And WHICH public address such a node carries: an address of its OWN, taken per interface
    // out of the interface this emulator answers this load balancer on
    // ([`node_public_address`]) — so a client that resolves the value the control plane published
    // and a client that reads the nodes' addresses out of the EC2 inventory are pointed at the
    // same addresses, one per node, and every one of them names this process.
    // Whether this load balancer's nodes are reached over IPv6 as well, which is its
    // `IpAddressType`'s to decide ([`crate::state::carries_ipv6_node_addresses`], this
    // crate's one reading of that pairing).
    let carries_ipv6 = crate::state::carries_ipv6_node_addresses(&record.ip_address_type);
    // The groups the load balancer carries govern traffic to its network interfaces
    // (`CreateLoadBalancer$SecurityGroups`), so they are the groups of those interfaces.
    let groups: Vec<ec2_types::GroupIdentifier> = record
        .security_groups
        .iter()
        .map(|group_id| ec2_types::GroupIdentifier {
            group_id: Some(group_id.clone()),
            group_name: None,
        })
        .collect();
    let mut placed: Vec<String> = Vec::with_capacity(zones.len());
    for zone in zones {
        let Some(subnet) = store.subnets.get(&zone.subnet_id) else {
            continue;
        };
        let (vpc_id, availability_zone, availability_zone_id, cidr_block) = (
            subnet.vpc_id.clone().unwrap_or_default(),
            subnet
                .availability_zone
                .clone()
                .unwrap_or_else(|| zone.zone_name.clone()),
            subnet.availability_zone_id.clone().unwrap_or_default(),
            subnet.cidr_block.clone(),
        );
        let Some(cidr_block) = cidr_block else {
            continue;
        };
        let Some(address) = store.mint_private_ip_in_cidr(&vpc_id, &cidr_block) else {
            continue;
        };
        // And the IPv6 address this node holds, for a load balancer whose address type gives
        // it IPv6 addresses: one out of the IPv6 range of THIS subnet ([`node_ipv6_address`]),
        // which is the range a node sitting in it is reached at.
        let ipv6_addresses: Vec<String> = match carries_ipv6 {
            true => node_ipv6_address(store, &zone.subnet_id).into_iter().collect(),
            false => Vec::new(),
        };
        let spec = ec2::NetworkInterfaceSpec {
            subnet_id: zone.subnet_id.clone(),
            vpc_id: vpc_id.clone(),
            availability_zone,
            availability_zone_id,
            region: record.region.clone(),
            description: description.clone(),
            interface_type: interface_type.to_string(),
            private_ip_addresses: vec![address.clone()],
            groups: groups.clone(),
            // A load balancer's interface is attached to no instance of the account: the
            // load balancer itself holds it, which is what `RequesterManaged` reports.
            attachment: None,
            requester: Some(SERVICE_REQUESTER.to_string()),
            // The load balancer carries the create's tags; its interfaces are not the
            // resource the request tagged.
            tags: Vec::new(),
            // The IPv6 address the node is reached at, and none at all for a load balancer
            // whose address type gives it none — which is every interface of an IPv4-only
            // placement.
            ipv6_addresses,
            ..Default::default()
        };
        match store.insert_network_interface(spec) {
            Some(network_interface_id) => {
                // "The nodes of an Internet-facing load balancer have public IP addresses.
                // The DNS name of an Internet-facing load balancer is publicly resolvable to
                // the public IP addresses of the nodes" (`CreateLoadBalancerInput$Scheme`),
                // and a node IS one of these interfaces — so each interface of such a load
                // balancer holds, beside its private address, a public address of its OWN
                // ([`node_public_address`], one per node and none shared), written through
                // EC2's own one place an Amazon-assigned public address of an interface comes
                // from. An internal load balancer's nodes "have only private IP addresses", so
                // theirs hold none, and a Gateway Load Balancer carries no scheme at all.
                if public_nodes {
                    let chosen = node_public_address(store, record);
                    let _assigned = match &chosen {
                        Some(address) => {
                            store.assign_public_ipv4_address(&network_interface_id, address)
                        }
                        None => store.assign_amazon_public_ipv4(&network_interface_id),
                    };
                }
                placed.push(network_interface_id);
            }
            None => {
                // The inventory holds no more interfaces, so the address this one would
                // have held goes back to the subnet it came out of.
                store.release_private_ip(&vpc_id, &address);
            }
        }
    }
    placed
}

/// Give the interfaces `network_interface_ids` names the security groups `group_ids`, which
/// is what a change to the load balancer's groups changes about them.
///
/// A load balancer's groups govern traffic to its network interfaces
/// (`SetSecurityGroups$SecurityGroups`), so the groups those interfaces report are the groups
/// the load balancer carries now — the interfaces themselves are not replaced, so each keeps
/// the address it holds. An interface the inventory no longer holds is left alone.
///
/// LOCKING: as [`place_load_balancer_interfaces`].
pub fn apply_load_balancer_security_groups<Eng: Send + Sync + 'static>(
    engine: &Eng,
    network_interface_ids: &[String],
    group_ids: &[String],
) {
    if network_interface_ids.is_empty() {
        return;
    }
    let Some(state) = ec2::service_state(engine) else {
        return;
    };
    let groups: Vec<ec2_types::GroupIdentifier> = group_ids
        .iter()
        .map(|group_id| ec2_types::GroupIdentifier {
            group_id: Some(group_id.clone()),
            group_name: None,
        })
        .collect();
    let mut store = state.lock();
    for network_interface_id in network_interface_ids {
        if let Some(interface) = store.network_interfaces.get_mut(network_interface_id) {
            interface.groups = Some(groups.clone());
        }
    }
}

/// Take the interfaces `network_interface_ids` names back out of the account's EC2 inventory
/// — the exact reverse of [`place_load_balancer_interfaces`], so the addresses they held can
/// be handed out again.
pub fn release_load_balancer_interfaces<Eng: Send + Sync + 'static>(
    engine: &Eng,
    network_interface_ids: &[String],
) {
    if network_interface_ids.is_empty() {
        return;
    }
    let Some(state) = ec2::service_state(engine) else {
        return;
    };
    let mut store = state.lock();
    for network_interface_id in network_interface_ids {
        let _removed = store.remove_network_interface(network_interface_id);
    }
}
