// SPDX-License-Identifier: CC0-1.0

//! WHERE A DIRECTORY'S SERVERS SIT ON THE NETWORK: the subnets a create places them in, and
//! the address each one answers DNS at.
//!
//! `DirectoryVpcSettings$SubnetIds`' own documentation says "Directory Service creates a
//! directory server and a DNS server in each of these subnets", and
//! `DirectoryDescription$DnsIpAddrs` reports "the IP addresses of the DNS servers for the
//! directory" — for a Simple AD or a Managed Microsoft AD directory, the addresses of those
//! very servers. A server placed in a subnet holds an address OUT OF THAT SUBNET'S OWN CIDR
//! block, so the member cannot be answered from the request alone: the request names subnet
//! IDENTIFIERS, and which block each one carries is a fact of the account's network.
//!
//! A subnet is not a resource of this service: it is Amazon EC2's. So the ONE answer to what
//! block a subnet carries, which zone it sits in and whether the account has it at all is
//! EC2 — asked the way any emulated service reaches another, over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), so this crate names no other
//! service's crate and nothing leaves the process (`services/common/src/network.rs` states
//! that contract). [`super::ec2_subnets`] is that hop; this module is what a create KEEPS of
//! the answer and what it counts out of it.
//!
//! What a create keeps is [`SubnetNetwork`], one per subnet it could resolve, and every
//! address this service reports is counted out of those blocks ([`server_address`] out of the
//! subnet's IPv4 block, [`server_address_v6`] out of its IPv6 one) — so the addresses a
//! directory serves DNS at sit inside the subnets the caller chose, and the directory's
//! controllers, its Availability Zones and its DNS addresses all come from the one record.
//!
//! A subnet carries up to one block of each address family, and a server placed in it answers
//! at one address of each that its directory's `NetworkType` admits
//! ([`super::Directory::reports_ipv6_dns`]): `DirectoryDescription$DnsIpv6Addrs` is "the IPv6
//! addresses of the DNS servers for the directory", the IPv6 half of the same servers
//! `DnsIpAddrs` reports, so the two families are counted out of the one placement record the
//! same way.
//!
//! A hop that could NOT be made is evidence of nothing, and this one GATES no create: a
//! directory is stored with the `VpcSettings` the request named whatever EC2 says, because
//! this service reports that placement back as the request spelled it. An identifier EC2
//! reports no subnet for therefore simply contributes no block, and the directory serves no
//! address for it rather than one invented here.

/// One subnet of a directory's placement, as Amazon EC2 — the service that owns subnets —
/// reported it to the create that placed the directory's servers.
///
/// Only what this service REPORTS about the placement is kept: the block the servers'
/// addresses are counted out of and the zone the subnet sits in, which
/// `DirectoryVpcSettingsDescription$AvailabilityZones` ("the list of Availability Zones that
/// the directory is in") and `DomainController$AvailabilityZone` are. Nothing here is
/// derived from the Region name or from the request.
#[derive(Debug, Clone)]
pub struct SubnetNetwork {
    /// The subnet's own identifier, as EC2 reports it — the same identifier the create's
    /// settings block named it by.
    pub subnet_id: String,
    /// The subnet's IPv4 CIDR block, as EC2 reports it; `None` for a subnet it reports none
    /// for, whose servers then hold no IPv4 address.
    pub cidr_block: Option<String>,
    /// The subnet's IPv6 CIDR block, as EC2 reports it; `None` for a subnet it reports none
    /// for, whose servers then hold no IPv6 address.
    ///
    /// The block and not a flag, for the same reason the IPv4 one is kept: it is what a
    /// server's IPv6 address is counted out of ([`server_address_v6`]), so a directory whose
    /// `NetworkType` admits IPv6 answers DNS at addresses inside the very blocks the
    /// caller's subnets carry. Whether a subnet carries one at all is also the capability the
    /// `NetworkType` a create that named none reports is read from — "IPv4 or IPv6 based on
    /// the provided subnet capabilities" (that member's own documentation) — a fact of the
    /// account's network, read off the owner of subnets rather than decided here
    /// ([`super::Directory::reported_network_type`]).
    pub ipv6_cidr_block: Option<String>,
    /// The Availability Zone the subnet sits in, as EC2 reports it.
    pub availability_zone: Option<String>,
    /// The VPC the subnet belongs to, as EC2 reports it — the network the directory's
    /// servers are really on, which is not the same claim as the `VpcId` the create's
    /// settings block named.
    ///
    /// What it is for: the security group this service provisions for those servers is a
    /// group IN that VPC ([`super::ec2_security_groups`]), so the create reads the VPC off
    /// the subnets the owner of subnets resolved rather than off the request.
    pub vpc_id: Option<String>,
}

/// The `NetworkType` a directory whose create named none reports, from which address
/// families the subnets its servers were placed in carry.
///
/// `NetworkType`'s own documentation states the default: "The default value is IPv4 or IPv6
/// based on the provided subnet capabilities". It names the two SINGLE-family values and
/// nothing else, so a placement with IPv4 capability defaults to [`super::NETWORK_TYPE_IPV4`]
/// — whether or not those subnets ALSO carry IPv6 — and only an IPv6-only placement defaults
/// to [`super::NETWORK_TYPE_IPV6`]. [`super::NETWORK_TYPE_DUAL_STACK`] is never a default: a
/// directory carries it only because a request asked for it, at the create or through a
/// `NETWORK` `UpdateDirectorySetup`, which is what makes that upgrade observable at all.
///
/// `None` where the placement resolved to no subnet: there is no capability to read, and
/// nothing is invented for it.
#[must_use]
pub fn default_network_type(carries_ipv4: bool, carries_ipv6: bool) -> Option<&'static str> {
    match (carries_ipv4, carries_ipv6) {
        (true, _) => Some(super::NETWORK_TYPE_IPV4),
        (false, true) => Some(super::NETWORK_TYPE_IPV6),
        (false, false) => None,
    }
}

/// How many addresses at the START of a subnet's CIDR block carry no server of the account.
///
/// From AWS's own addressing rules for a VPC subnet: the first four addresses and the last
/// address of every subnet CIDR block are reserved, so the first address a resource of the
/// account can hold is the fifth one in the block. The leading four are reserved in a
/// subnet's IPv6 block as well, which has no last address to reserve.
const RESERVED_LEADING_ADDRESSES: u32 = 4;

/// The address the `ordinal`-th server a directory places in a subnet holds, counting from
/// `first` — the address the owner of network interfaces assigned that subnet's FIRST server
/// ([`super::ec2_network_interfaces`]).
///
/// The one place a server's address is counted from the address another service really
/// assigned, so a directory whose servers answer on interfaces EC2 holds reports exactly
/// those addresses and a second server of the same subnet still holds one of its own. Two
/// directories in one subnet therefore never report one address: the owner of network
/// interfaces hands each of them a free one.
///
/// `None` when `first` is not an IPv4 address, when `cidr_block` is not an IPv4 CIDR block, or
/// when the block has no such address — an address counted past the end of the block, or onto
/// one of the two addresses reserved at its ends, belongs to no server of that subnet.
#[must_use]
pub fn address_after(first: &str, ordinal: u32, cidr_block: &str) -> Option<String> {
    let block: ::ipnet::Ipv4Net = cidr_block.parse().ok()?;
    let first: ::std::net::Ipv4Addr = first.parse().ok()?;
    let candidate = ::std::net::Ipv4Addr::from(u32::from(first).checked_add(ordinal)?);
    if !block.contains(&candidate)
        || candidate == block.network()
        || candidate == block.broadcast()
    {
        return None;
    }
    Some(candidate.to_string())
}

/// The address the `ordinal`-th server a directory places in `cidr_block` holds, where the
/// owner of network interfaces assigned none: the `ordinal`-th assignable address of that
/// block.
///
/// THE one place this service turns a subnet's block into a server's address, so a
/// directory's DNS addresses and its domain controllers' addresses cannot disagree, and
/// every address reported sits inside the subnet the server was placed in. Counted from the
/// first assignable address of the block ([`RESERVED_LEADING_ADDRESSES`]), so two servers of
/// one directory in one subnet never share an address.
///
/// `None` when `cidr_block` is not an IPv4 CIDR block, or when the block has no `ordinal`-th
/// assignable address — a block too small to carry that many servers.
#[must_use]
pub fn server_address(cidr_block: &str, ordinal: u32) -> Option<String> {
    let block: ::ipnet::Ipv4Net = cidr_block.parse().ok()?;
    let first = u32::from(block.network()).checked_add(RESERVED_LEADING_ADDRESSES)?;
    let address = first.checked_add(ordinal)?;
    // The last address of the block is reserved too, so an address that reaches it is past
    // what the block can carry.
    if address >= u32::from(block.broadcast()) {
        return None;
    }
    Some(::std::net::Ipv4Addr::from(address).to_string())
}

/// The IPv6 address the `ordinal`-th server a directory places in `cidr_block` holds: the
/// `ordinal`-th assignable address of that subnet's IPv6 block.
///
/// The IPv6 twin of [`server_address`], counted the same way out of the subnet's own IPv6
/// block, so a directory whose `NetworkType` admits IPv6 answers DNS at an IPv6 address per
/// server inside the block its subnet really carries, and two servers of one directory in one
/// subnet never share one. From AWS's own addressing rules for a VPC subnet the leading
/// addresses of a subnet's IPv6 block are reserved as well ([`RESERVED_LEADING_ADDRESSES`]),
/// and an IPv6 subnet has no broadcast address to reserve at its end.
///
/// `None` when `cidr_block` is not an IPv6 CIDR block, or when the block has no `ordinal`-th
/// assignable address — a block too small to carry that many servers.
#[must_use]
pub fn server_address_v6(cidr_block: &str, ordinal: u32) -> Option<String> {
    let block: ::ipnet::Ipv6Net = cidr_block.parse().ok()?;
    let first = u128::from(block.network()).checked_add(u128::from(RESERVED_LEADING_ADDRESSES))?;
    let address = ::std::net::Ipv6Addr::from(first.checked_add(u128::from(ordinal))?);
    if !block.contains(&address) {
        return None;
    }
    Some(address.to_string())
}

impl super::Directory {
    /// Whether this directory's DNS servers answer on IPv6 at all: whether the `NetworkType`
    /// it reports ([`super::Directory::reported_network_type`]) admits that family.
    ///
    /// THE one place that question is decided, so what `DirectoryDescription$DnsIpv6Addrs`
    /// reports for the directory and what `DomainController$DnsIpv6Addr` reports for each of
    /// its servers cannot disagree. A directory on IPv4 alone answers at no IPv6 address
    /// however its subnets are blocked, and one moved to a type that admits IPv6 answers at
    /// one per server from the instant that move is in force.
    #[must_use]
    pub fn reports_ipv6_dns(&self) -> bool {
        self.reported_network_type().is_some_and(|network_type| {
            network_type == super::NETWORK_TYPE_DUAL_STACK
                || network_type == super::NETWORK_TYPE_IPV6
        })
    }

    /// The IPv6 address the `ordinal`-th server this directory places in the subnet
    /// `subnet_id` holds: the `ordinal`-th assignable address of THAT subnet's own IPv6 block
    /// ([`server_address_v6`]), counted exactly as its IPv4 address is counted out of the
    /// subnet's IPv4 block ([`super::Directory::server_address_in`]).
    ///
    /// `None` when the subnet was not resolved or the owner of subnets reports no IPv6 block
    /// for it — a server on a subnet carrying IPv4 alone answers at no IPv6 address, rather
    /// than at an invented one.
    #[must_use]
    pub fn server_ipv6_address_in(&self, subnet_id: Option<&str>, ordinal: u32) -> Option<String> {
        let network = self.subnet_network(subnet_id)?;
        server_address_v6(network.ipv6_cidr_block.as_deref()?, ordinal)
    }

    /// The IPv6 addresses of the servers this directory places ITSELF: one per subnet of its
    /// settings block that carries an IPv6 block, in the order the create named them.
    ///
    /// The IPv6 half of [`super::Directory::server_addresses`], for a directory whose servers
    /// this service runs but does not report one by one.
    #[must_use]
    pub fn server_ipv6_addresses(&self) -> Vec<String> {
        self.subnet_ids()
            .iter()
            .filter_map(|subnet_id| self.server_ipv6_address_in(Some(subnet_id), 0))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{NETWORK_TYPE_DUAL_STACK, NETWORK_TYPE_IPV4, NETWORK_TYPE_IPV6};

    /// RULE: a server's address is the `ordinal`-th ASSIGNABLE address of the block its subnet
    /// carries — counted past the addresses AWS reserves at the start of every subnet block,
    /// inside the block, and absent for a block that cannot carry that many servers — and the
    /// rule holds for a subnet's IPv6 block exactly as it does for its IPv4 one.
    ///
    /// The rows differ along what the rule generalises over: the address family, the prefix
    /// length (down to the smallest block a subnet can carry), the base address, and how far
    /// into the block the server is counted.
    #[test]
    fn a_server_address_is_counted_out_of_its_own_subnets_block() {
        // (case, block, ordinal, the address the block hands that server)
        let ipv6_rows = [
            ("the first server of a /64", "2001:db8::/64", 0, Some("2001:db8::4")),
            ("the second server of a /64", "2001:db8::/64", 1, Some("2001:db8::5")),
            (
                "a server far into a /64",
                "2001:db8:0:1::/64",
                250,
                Some("2001:db8:0:1::fe"),
            ),
            (
                "a block whose base is not the family's start",
                "fd00:1234:5678:9a00::/56",
                2,
                Some("fd00:1234:5678:9a00::6"),
            ),
            // A /126 carries four addresses, every one of them reserved, so no server of it
            // holds one.
            ("a block too small for any server", "2001:db8::/126", 0, None),
            ("a /125, whose fifth address is its last", "2001:db8::/125", 0, Some("2001:db8::4")),
            ("past the end of a /125", "2001:db8::/125", 4, None),
            ("an IPv4 block asked of the IPv6 counter", "10.0.0.0/24", 0, None),
            ("text that is no block at all", "not-a-block", 0, None),
        ];
        for (case, block, ordinal, expected) in ipv6_rows {
            let counted = server_address_v6(block, ordinal);
            assert_eq!(
                counted.as_deref(),
                expected,
                "case {case:?}: expected {expected:?} out of {block}, got {counted:?}"
            );
        }

        // The IPv4 twin counts the same way out of the other family's block, which is what
        // makes the two halves of a dual-stack directory's DNS agree.
        let ipv4_rows = [
            ("the first server of a /24", "10.168.1.0/24", 0, Some("10.168.1.4")),
            ("the second server of a /24", "10.168.1.0/24", 1, Some("10.168.1.5")),
            ("a /28, whose last address is reserved", "10.168.2.0/28", 10, Some("10.168.2.14")),
            ("past the end of a /28", "10.168.2.0/28", 11, None),
            ("an IPv6 block asked of the IPv4 counter", "2001:db8::/64", 0, None),
        ];
        for (case, block, ordinal, expected) in ipv4_rows {
            let counted = server_address(block, ordinal);
            assert_eq!(
                counted.as_deref(),
                expected,
                "case {case:?}: expected {expected:?} out of {block}, got {counted:?}"
            );
        }
    }

    /// RULE: where a create names no `NetworkType`, the directory's network type is the
    /// SINGLE-family default read from the capabilities of the subnets its servers were
    /// placed in — IPv4 wherever those subnets have IPv4 capability, IPv6 only where they are
    /// IPv6-only — and never the dual value, which only a request that asks for it reaches.
    #[test]
    fn the_default_network_type_is_single_family_whatever_the_subnets_carry() {
        // (case, IPv4 capability, IPv6 capability, the default that placement reports)
        let rows = [
            ("subnets carrying IPv4 alone", true, false, Some(NETWORK_TYPE_IPV4)),
            ("subnets carrying both families", true, true, Some(NETWORK_TYPE_IPV4)),
            ("subnets carrying IPv6 alone", false, true, Some(NETWORK_TYPE_IPV6)),
            ("a placement that resolved to no subnet", false, false, None),
        ];
        for (case, carries_ipv4, carries_ipv6, expected) in rows {
            let reported = default_network_type(carries_ipv4, carries_ipv6);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected the default {expected:?}, got {reported:?}"
            );
            assert!(
                reported != Some(NETWORK_TYPE_DUAL_STACK),
                "case {case:?}: expected no placement to default to \
                 {NETWORK_TYPE_DUAL_STACK}, got {reported:?}"
            );
        }
    }
}
