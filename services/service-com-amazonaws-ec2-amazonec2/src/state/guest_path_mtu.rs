// SPDX-License-Identifier: CC0-1.0

//! The MTU of the PATH a packet of this account's own network crosses — the largest payload a
//! program inside a guest can send to an address without the network having to break it up.
//!
//! # Why a guest needs it
//!
//! "The maximum transmission unit (MTU) of a network connection is the size, in bytes, of the
//! largest permissible packet that can be passed over the connection" (Amazon EC2 User Guide,
//! "Network maximum transmission unit (MTU) for your EC2 instance"), and what a client measures
//! from inside an instance is not the MTU of its own interface: it is the SMALLEST MTU of the
//! links the packet crosses on the way to that address. The guide states which links those are:
//! jumbo frames of 9001 bytes are carried "within a single VPC", while "traffic outside of a
//! single VPC is limited to 1500 MTU" — so the same interface that carries an unfragmented
//! 8972-byte payload to a machine of its own VPC carries only 1472 bytes of one through a
//! gateway to the internet. A transit gateway states its own: "transit gateways support an MTU
//! of 8500 bytes for traffic between VPCs", below the 9001 a VPC carries and far above the 1500
//! the internet does.
//!
//! A program that measures the path — `ping -M do -s <size>`, which asks the network to drop
//! rather than fragment, and `tracepath`, which reports the MTU it discovered
//! ([`super::guest_network_probes`]) — therefore answers out of this: the ROUTE the sending
//! subnet holds for the address, and what the link that route's target names carries.
//!
//! # What is real here
//!
//! The route is the one a packet really follows, read through the one reader of that question
//! this crate has ([`ComAmazonawsEc2Amazonec2State::route_delivering_to_address`]): the most
//! specific match whose target is available and can deliver the address. So a path a describe
//! reports as a blackhole has no MTU here either, and the MTU a program reports changes exactly
//! when the route a client wrote changes. Nothing here opens a socket or reaches a host.

use super::guest_network_devices::GUEST_INTERFACE_MTU;
use super::ComAmazonawsEc2Amazonec2State;
use crate::ops::types::Route;

/// What a packet that stays INSIDE one VPC may carry: "jumbo frames ... within a single VPC"
/// (Amazon EC2 User Guide, "Network maximum transmission unit (MTU) for your EC2 instance"),
/// which is the MTU the interfaces of these machines are configured with
/// ([`GUEST_INTERFACE_MTU`]) — so a packet between two machines of one VPC is held by the
/// interfaces alone and not by anything between them.
///
/// A VPC PEERING CONNECTION inside one Region carries the same: the guide's own exception is
/// stated for traffic that leaves the Region, so a peering between two VPCs of this Region —
/// which is every peering this emulator holds — carries the frames a VPC does.
pub const WITHIN_A_VPC_MTU: u32 = GUEST_INTERFACE_MTU;

/// What a TRANSIT GATEWAY carries: "transit gateways support an MTU of 8500 bytes for traffic
/// between VPCs" (Amazon VPC Transit Gateways, "Quotas"), which is below the frames a VPC
/// carries, so a packet crossing one is held to this however large the two VPCs' own frames are.
pub const TRANSIT_GATEWAY_MTU: u32 = 8_500;

/// What a packet that LEAVES the VPC by a gateway carries: "traffic outside of a single VPC is
/// limited to 1500 MTU" (the same guide), which is the Ethernet MTU the internet carries — so a
/// payload a machine sends to its peer's PUBLIC address through an internet gateway is held to
/// this, whatever the two interfaces carry between their private addresses.
pub const OUTSIDE_A_VPC_MTU: u32 = 1_500;

/// The id prefix a VPC endpoint carries, whose link is inside the VPC: a route naming one sends
/// the packets to an endpoint interface of this account's own network
/// (`CreateRouteRequest$VpcEndpointId`), which is a hop of the VPC rather than a way out of it.
const VPC_ENDPOINT_ID_PREFIX: &str = "vpce-";

impl ComAmazonawsEc2Amazonec2State {
    /// The MTU of the path from the subnet `subnet_id` to `address`, or `None` when nothing
    /// carries a packet there at all.
    ///
    /// A READ: nothing of any route table, gateway or attachment moves. The route is the one the
    /// packet follows ([`Self::route_delivering_to_address`]), so a destination the subnet
    /// forwards through nothing — and one whose route points at a target that cannot deliver it
    /// — has no path and therefore no MTU, which is the same answer a connection to it gets.
    #[must_use]
    pub fn path_mtu_to_address(
        &self,
        subnet_id: &str,
        vpc_id: &str,
        address: &str,
    ) -> Option<u32> {
        let (_, route) = self.route_delivering_to_address(subnet_id, vpc_id, address)?;
        Some(self.route_link_mtu(&route))
    }

    /// What the LINK one route's target carries: the frames of a VPC where the packet stays in
    /// one, the transit gateway's own where it crosses one, and the 1500 bytes the internet
    /// carries where it leaves the VPC by a gateway.
    ///
    /// Which class a target belongs to is read off the MEMBER the route names it in, and — for
    /// the one member that carries targets of both classes — off what that target is:
    /// `Route$GatewayId` carries the VPC's own local route, an internet gateway, a virtual
    /// private gateway and a VPC endpoint alike, and only the first and the last of those keep
    /// the packet inside the VPC.
    #[must_use]
    pub fn route_link_mtu(&self, route: &Route) -> u32 {
        let names = |target: Option<&str>| target.is_some_and(|target| !target.is_empty());
        // A transit gateway is asked FIRST: a route may name both a gateway member and the
        // gateway it crosses, and the attachment's own MTU is the one the packet is held to.
        if names(route.transit_gateway_id.as_deref()) {
            return TRANSIT_GATEWAY_MTU;
        }
        // The hops that keep the packet inside the account's own VPC space: its own VPC's local
        // route, an appliance or endpoint interface in the path, and a peering connection of
        // this Region.
        if super::route_is_local(route)
            || names(route.vpc_peering_connection_id.as_deref())
            || names(route.network_interface_id.as_deref())
            || names(route.instance_id.as_deref())
            || route
                .gateway_id
                .as_deref()
                .is_some_and(|target| target.starts_with(VPC_ENDPOINT_ID_PREFIX))
        {
            return WITHIN_A_VPC_MTU;
        }
        OUTSIDE_A_VPC_MTU
    }

    /// Whether `route`'s target sends the packet TOWARDS THE INTERNET: an internet gateway, an
    /// egress-only internet gateway, a NAT gateway or a carrier gateway.
    ///
    /// The ONE reading of that class, so the two questions it decides cannot drift apart: what
    /// such a target can DELIVER ([`Self::route_target_delivers_to`] — nothing addressed to a
    /// space the internet does not carry) and what the link past it CARRIES (the 1500 bytes
    /// outside a VPC, above). Which gateway a `Route$GatewayId` names is asked of the store
    /// ([`Self::route_next_hop_is_internet_gateway`]): that member carries an internet gateway, a
    /// virtual private gateway and a VPC endpoint alike, so the class of the next hop is a fact
    /// of what the account holds the id as rather than of how the id is spelled.
    #[must_use]
    pub fn route_target_is_internet_facing(&self, route: &Route) -> bool {
        [
            route.egress_only_internet_gateway_id.as_deref(),
            route.nat_gateway_id.as_deref(),
            route.carrier_gateway_id.as_deref(),
        ]
        .into_iter()
        .flatten()
        .any(|target| !target.is_empty())
            || self.route_next_hop_is_internet_gateway(route)
    }

    /// The routes of the subnet `subnet_id`'s own table, as the path to an address is read off
    /// them: `(the range it matches, the MTU of its target's link, whether that target carries a
    /// PRIVATE address at all)`.
    ///
    /// What a guest is handed so a program of it can measure the path to an address NO machine of
    /// the account answers at ([`super::guest_network_paths::GuestNetworkView`]): a packet to
    /// such an address still leaves the VPC by whichever route matches it, and the hop that route
    /// names is what answers for one too large to carry. Only the routes that CARRY TRAFFIC are
    /// in it, asked the one way a report of the route asks it
    /// ([`Self::route_carries_traffic`]), so a blackhole is absent here exactly as it is absent
    /// from every other reading of the table.
    #[must_use]
    pub fn routed_path_mtus(&self, subnet_id: &str, vpc_id: &str) -> Vec<(String, u32, bool)> {
        let Some(route_table_id) = self.subnet_route_table(subnet_id, vpc_id) else {
            return Vec::new();
        };
        let Some(route_table) = self.route_tables.get(&route_table_id) else {
            return Vec::new();
        };
        route_table
            .routes
            .iter()
            .flatten()
            .filter(|route| self.route_carries_traffic(route_table.vpc_id.as_deref(), route))
            .filter_map(|route| {
                let destination = route.destination_cidr_block.clone()?;
                Some((
                    destination,
                    self.route_link_mtu(route),
                    !self.route_target_is_internet_facing(route),
                ))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One route naming its target in the member `member`.
    fn route(member: &str, target: &str) -> Route {
        let mut route = Route {
            destination_cidr_block: Some("0.0.0.0/0".to_string()),
            ..Route::default()
        };
        match member {
            "gateway" => route.gateway_id = Some(target.to_string()),
            "transit" => route.transit_gateway_id = Some(target.to_string()),
            "peering" => route.vpc_peering_connection_id = Some(target.to_string()),
            "interface" => route.network_interface_id = Some(target.to_string()),
            "instance" => route.instance_id = Some(target.to_string()),
            "nat" => route.nat_gateway_id = Some(target.to_string()),
            "egress-only" => route.egress_only_internet_gateway_id = Some(target.to_string()),
            "carrier" => route.carrier_gateway_id = Some(target.to_string()),
            other => panic!("no route member {other}"),
        }
        route
    }

    /// RULE: the MTU of a route's link is the one the class of its target carries — the frames of
    /// a VPC where the packet stays inside one, the transit gateway's 8500 where it crosses one,
    /// and 1500 where it leaves the VPC by a gateway.
    ///
    /// The rows span what the rule generalises over: each MEMBER a route can name its target in,
    /// and both classes of gateway the one gateway member carries.
    #[test]
    fn the_link_of_a_route_carries_what_its_target_class_does() {
        let state = ComAmazonawsEc2Amazonec2State::default();
        for (case, route, expected) in [
            ("the VPC's own local route", route("gateway", "local"), WITHIN_A_VPC_MTU),
            (
                "a peering connection of this Region",
                route("peering", "pcx-00000000000000001"),
                WITHIN_A_VPC_MTU,
            ),
            (
                "an appliance interface in the path",
                route("interface", "eni-00000000000000001"),
                WITHIN_A_VPC_MTU,
            ),
            (
                "an appliance instance in the path",
                route("instance", "i-00000000000000001"),
                WITHIN_A_VPC_MTU,
            ),
            (
                "a VPC endpoint in the path",
                route("gateway", "vpce-00000000000000001"),
                WITHIN_A_VPC_MTU,
            ),
            (
                "a transit gateway",
                route("transit", "tgw-00000000000000001"),
                TRANSIT_GATEWAY_MTU,
            ),
            (
                "an internet gateway",
                route("gateway", "igw-00000000000000001"),
                OUTSIDE_A_VPC_MTU,
            ),
            (
                "a NAT gateway",
                route("nat", "nat-00000000000000001"),
                OUTSIDE_A_VPC_MTU,
            ),
            (
                "an egress-only internet gateway",
                route("egress-only", "eigw-00000000000000001"),
                OUTSIDE_A_VPC_MTU,
            ),
            (
                "a carrier gateway",
                route("carrier", "cagw-00000000000000001"),
                OUTSIDE_A_VPC_MTU,
            ),
        ] {
            let measured = state.route_link_mtu(&route);
            assert_eq!(
                measured, expected,
                "case {case:?}: expected an MTU of {expected}, got {measured}"
            );
        }
    }
}
