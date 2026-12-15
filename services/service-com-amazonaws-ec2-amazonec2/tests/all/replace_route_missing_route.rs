// SPDX-License-Identifier: CC0-1.0

//! WHICH REFUSAL `ReplaceRoute` answers for a destination its route table holds no route for,
//! driven over the wire the service speaks (`ec2Query`, a form-encoded POST answered with XML)
//! through the crate's shared [`super::ec2_query`] harness.
//!
//! RULE: a replacement is told WHICH route to re-point by the destination the request names —
//! "the value that you provide must match the CIDR of an existing route in the table"
//! (`ReplaceRouteRequest$DestinationCidrBlock`, and `$DestinationIpv6CidrBlock` says it again)
//! — so a destination the named table holds no route for is a value the CALLER got wrong
//! rather than a resource that has gone: EC2 refuses it `InvalidParameterValue` with "There is
//! no route defined for '<the destination the request sent>' in the route table. Use
//! CreateRoute instead.", naming the call that does hold for a destination with no route. The
//! missing-resource code `InvalidRoute.NotFound` belongs to the operations that TAKE a route
//! AWAY (`DeleteRoute` and its transit-gateway and local-gateway siblings), each on its own
//! recorded refusal, and [`super::delete_route`] pins that half.
//!
//! The rows differ along what the rule generalises over: which destination MEMBER addresses
//! the route (an IPv4 block, an IPv6 block, a managed prefix list id), how the value is
//! written (a canonical block, one with host bits set whose canonical form is also unheld, a
//! single address), and which target member the request pairs it with — the refusal is about
//! the destination, so none of those changes it.
//!
//! The suite closes on the other side of the same reading: the destination the table DOES hold
//! a route for is re-pointed and reads back through `DescribeRouteTables`, so a handler that
//! refused every replacement could not pass, and every refusal above left the table alone.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query;
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// EC2's code for a value a request got wrong (EC2 API "Error codes": `InvalidParameterValue`).
const INVALID_PARAMETER_VALUE: &str = "InvalidParameterValue";

/// The VPC every row's table routes for, and the subnet its interface sits in. Every
/// destination below is OUTSIDE this block, so no row is refused for pointing the VPC's own
/// address space out of the VPC.
const VPC_CIDR: &str = "10.90.0.0/16";
const SUBNET_CIDR: &str = "10.90.1.0/24";

/// The destination the table really does hold a route for.
const HELD_DESTINATION: &str = "0.0.0.0/0";

/// One row: what is notable about the destination, the member it is sent in, the value, and the
/// target member the request pairs it with.
struct Row {
    case: &'static str,
    member: &'static str,
    destination: &'static str,
    target_member: &'static str,
}

/// Source: `ReplaceRoute`'s own destination members
/// (`smithy_query(query="operation",operation="ReplaceRoute")` — `DestinationCidrBlock`,
/// `DestinationIpv6CidrBlock`, `DestinationPrefixListId`) against its target members.
const ROWS: &[Row] = &[
    Row {
        case: "an IPv4 block the table holds no route for",
        member: "DestinationCidrBlock",
        destination: "198.51.100.0/24",
        target_member: "GatewayId",
    },
    Row {
        case: "an IPv4 block written with host bits set, whose canonical form is unheld too",
        member: "DestinationCidrBlock",
        destination: "203.0.113.77/26",
        target_member: "GatewayId",
    },
    Row {
        case: "a single IPv4 address the table holds no route for",
        member: "DestinationCidrBlock",
        destination: "192.0.2.8/32",
        target_member: "NetworkInterfaceId",
    },
    Row {
        case: "an IPv6 block the table holds no route for",
        member: "DestinationIpv6CidrBlock",
        destination: "2001:db8:abcd::/48",
        target_member: "NetworkInterfaceId",
    },
    Row {
        case: "a managed prefix list the table holds no route for",
        member: "DestinationPrefixListId",
        destination: "pl-0123456789abcdef0",
        target_member: "NatGatewayId",
    },
];

/// The estate every row's replacement points at.
struct Estate {
    route_table_id: String,
    internet_gateway_id: String,
    network_interface_id: String,
    nat_gateway_id: String,
}

/// RULE: every destination the table holds no route for is refused as the value it is, in the
/// sentence EC2 words that class with — and the table is left exactly as it was.
#[tokio::test]
async fn replace_route_refuses_a_destination_with_no_route_as_a_bad_value() {
    let (router, _engine) = ec2_query::emulator();
    let estate = estate(&router).await;

    for row in ROWS {
        let params = vec![
            param("RouteTableId", &estate.route_table_id),
            param(row.member, row.destination),
            param(row.target_member, target(row, &estate)),
        ];
        let (status, body) = ec2_query::call(&router, REGION, "ReplaceRoute", &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}",
            case = row.case
        );
        let code = ec2_query::error_code(&body);
        assert_eq!(
            code, INVALID_PARAMETER_VALUE,
            "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {code:?} with body {body}",
            case = row.case
        );
        let message = ec2_query::error_message(&body);
        let expected = format!(
            "There is no route defined for '{destination}' in the route table. \
             Use CreateRoute instead.",
            destination = row.destination
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the message {expected:?}, got {message:?}",
            case = row.case
        );
    }

    // A DRY RUN of such a request earns what the request earned, not the dry run's own verdict:
    // `DryRunOperation` says "this would have succeeded", which naming no route would not.
    let (status, body) = ec2_query::call(
        &router,
        REGION,
        "ReplaceRoute",
        &[
            param("RouteTableId", &estate.route_table_id),
            param("DestinationCidrBlock", "198.51.100.0/24"),
            param("GatewayId", &estate.internet_gateway_id),
            param("DryRun", "true"),
        ],
    )
    .await;
    let case = "a dry run of a request that names no route";
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        ec2_query::error_code(&body),
        INVALID_PARAMETER_VALUE,
        "case {case:?}: expected {INVALID_PARAMETER_VALUE}, got {body}"
    );

    // The other side of the reading: the destination the table DOES hold a route for is
    // re-pointed, and the move reads back off the stored table — so the refusals above answer
    // the destination rather than the operation, and none of them wrote anything.
    let case = "the destination the table does hold a route for";
    let (status, body) = ec2_query::call(
        &router,
        REGION,
        "ReplaceRoute",
        &[
            param("RouteTableId", &estate.route_table_id),
            param("DestinationCidrBlock", HELD_DESTINATION),
            param("NetworkInterfaceId", &estate.network_interface_id),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    let described = describe(&router, case, &estate.route_table_id).await;
    assert_eq!(
        ec2_query::elements(&described, "destinationCidrBlock"),
        vec![VPC_CIDR.to_string(), HELD_DESTINATION.to_string()],
        "case {case:?}: expected the table to hold exactly the routes it started with, got \
         {described}"
    );
    assert_eq!(
        ec2_query::elements(&described, "networkInterfaceId"),
        vec![estate.network_interface_id.clone()],
        "case {case:?}: expected the held destination's route to be the one re-pointed, got \
         {described}"
    );
}

/// The target one row names, out of the estate.
fn target<'estate>(row: &Row, estate: &'estate Estate) -> &'estate str {
    match row.target_member {
        "GatewayId" => &estate.internet_gateway_id,
        "NetworkInterfaceId" => &estate.network_interface_id,
        _ => &estate.nat_gateway_id,
    }
}

/// One call that has to succeed, and the body it answered.
async fn served(router: &MultiServiceRouter, case: &str, action: &str, params: &[Param]) -> String {
    let (status, body) = ec2_query::call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    ec2_query::element(body, name)
        .unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// The `DescribeRouteTables` body for the one table `route_table_id` names.
async fn describe(router: &MultiServiceRouter, case: &str, route_table_id: &str) -> String {
    served(
        router,
        case,
        "DescribeRouteTables",
        &[param("RouteTableId.1", route_table_id)],
    )
    .await
}

/// The VPC, its subnet, the targets a row may name and one route table holding exactly one
/// route a replacement could address ([`HELD_DESTINATION`]).
async fn estate(router: &MultiServiceRouter) -> Estate {
    let case = "the estate the replacements point into";
    let vpc = served(router, case, "CreateVpc", &[param("CidrBlock", VPC_CIDR)]).await;
    let vpc_id = member(case, &vpc, "vpcId");
    let subnet = served(
        router,
        case,
        "CreateSubnet",
        &[param("VpcId", &vpc_id), param("CidrBlock", SUBNET_CIDR)],
    )
    .await;
    let subnet_id = member(case, &subnet, "subnetId");
    let gateway = served(router, case, "CreateInternetGateway", &[]).await;
    let internet_gateway_id = member(case, &gateway, "internetGatewayId");
    served(
        router,
        case,
        "AttachInternetGateway",
        &[
            param("InternetGatewayId", &internet_gateway_id),
            param("VpcId", &vpc_id),
        ],
    )
    .await;
    let interface = served(
        router,
        case,
        "CreateNetworkInterface",
        &[param("SubnetId", &subnet_id)],
    )
    .await;
    let network_interface_id = member(case, &interface, "networkInterfaceId");
    // A PRIVATE NAT gateway, the one form whose create states no Elastic IP address: "you
    // cannot specify an Elastic IP address with a private NAT gateway"
    // (`CreateNatGatewayRequest$AllocationId`).
    let nat = served(
        router,
        case,
        "CreateNatGateway",
        &[
            param("SubnetId", &subnet_id),
            param("ConnectivityType", "private"),
        ],
    )
    .await;
    let nat_gateway_id = member(case, &nat, "natGatewayId");
    let table = served(router, case, "CreateRouteTable", &[param("VpcId", &vpc_id)]).await;
    let route_table_id = member(case, &table, "routeTableId");
    served(
        router,
        case,
        "CreateRoute",
        &[
            param("RouteTableId", &route_table_id),
            param("DestinationCidrBlock", HELD_DESTINATION),
            param("GatewayId", &internet_gateway_id),
        ],
    )
    .await;
    Estate {
        route_table_id,
        internet_gateway_id,
        network_interface_id,
        nat_gateway_id,
    }
}
