// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHICH refusal a `CreateRoute` gets when the route table it names
//! already routes IPv6.
//!
//! The rule under test, one level above the single case it was filed for: **a route table's
//! IPv6 traffic leaves through ONE class of next hop, so once any IPv6 route in a table has an
//! egress-only internet gateway as its next hop, a further IPv6 route in that table through an
//! internet gateway is refused for the conflicting CLASS — and the reverse — whatever the
//! destinations involved: HTTP 400 `OperationNotPermitted` with the fixed sentence naming the
//! class the table ALREADY routes through, while a destination already routed within the SAME
//! class keeps the duplicate-destination refusal `RouteAlreadyExists`.** An internet gateway
//! carries IPv6 traffic in both directions and an egress-only internet gateway "allows outbound
//! communication over IPv6 … and prevents hosts outside of your VPC from initiating an IPv6
//! connection with your instance" (Amazon VPC User Guide, "Enable outbound IPv6 traffic using
//! an egress-only internet gateway"), so a table cannot serve both, and the two refusals tell a
//! caller apart "remove the route of the other class" from "this destination is already
//! programmed". EC2 models no error shapes at all
//! (`smithy_query(query="operation",operation="CreateRoute")` reports `errors: []`), so the
//! wire code and sentence are the whole contract a client can branch on.
//!
//! The rows span what the rule generalises over: which class the table already routes IPv6
//! through, which class the second request names, whether the two name the SAME IPv6
//! destination or different ones, the destinations themselves (the default route and narrower
//! blocks), and the address FAMILY of the second request — an IPv4 route through the internet
//! gateway is untouched by the rule, whichever class carries the table's IPv6. The refused call
//! has to leave the table exactly as it was, and once the blocking route is deleted the
//! identical request must be served and read back with its own target, `Origin` `CreateRoute`
//! and `State` `active`.

use super::ec2_query::{error_code, error_message};
use super::wire::{child_text, document, param, set_items, Param};
use smithy_server_runtime::MultiServiceRouter;

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The code EC2 refuses the conflicting next-hop class with.
const OPERATION_NOT_PERMITTED: &str = "OperationNotPermitted";

/// The code EC2 refuses a destination the table already routes within the same class with.
const ROUTE_ALREADY_EXISTS: &str = "RouteAlreadyExists";

/// The whole sentence a table that already routes IPv6 through an INTERNET GATEWAY refuses the
/// other class with — fixed text, naming neither the table, the destination nor either gateway.
const EXISTING_IPV6_INTERNET_GATEWAY_ROUTES: &str =
    "There are existing ipv6 routes with next hop as internet Gateway.";

/// The same sentence from the other side: what a table that already routes IPv6 through an
/// EGRESS-ONLY internet gateway refuses an internet-gateway IPv6 route with.
const EXISTING_IPV6_EGRESS_ONLY_ROUTES: &str =
    "There are existing ipv6 routes with next hop as Egress Only Internet Gateway.";

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn call(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a response body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    super::ec2_query::element(body, name)
        .unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// The VPC, its attached internet gateway, its egress-only internet gateway, a NAT gateway in
/// one of its subnets, and a fresh route table of it — every id the one EC2 MINTED.
struct Network {
    internet_gateway_id: String,
    egress_only_internet_gateway_id: String,
    nat_gateway_id: String,
    route_table_id: String,
    vpc_id: String,
}

/// Build [`Network`] with the address range `10.<octet>.0.0/16`.
async fn network(case: &str, router: &MultiServiceRouter, octet: u8) -> Network {
    let body = ok(
        case,
        router,
        "CreateVpc",
        &[param("CidrBlock", &format!("10.{octet}.0.0/16"))],
    )
    .await;
    let vpc_id = member(case, &body, "vpcId");
    let body = ok(
        case,
        router,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", &format!("10.{octet}.1.0/24")),
        ],
    )
    .await;
    let subnet_id = member(case, &body, "subnetId");
    let body = ok(case, router, "CreateInternetGateway", &[]).await;
    let internet_gateway_id = member(case, &body, "internetGatewayId");
    ok(
        case,
        router,
        "AttachInternetGateway",
        &[
            param("InternetGatewayId", &internet_gateway_id),
            param("VpcId", &vpc_id),
        ],
    )
    .await;
    let body = ok(
        case,
        router,
        "CreateEgressOnlyInternetGateway",
        &[param("VpcId", &vpc_id)],
    )
    .await;
    let egress_only_internet_gateway_id = member(case, &body, "egressOnlyInternetGatewayId");
    // "You cannot specify an Elastic IP address with a private NAT gateway"
    // (`CreateNatGatewayRequest$AllocationId`), so the private form needs no address.
    let body = ok(
        case,
        router,
        "CreateNatGateway",
        &[
            param("SubnetId", &subnet_id),
            param("ConnectivityType", "private"),
        ],
    )
    .await;
    let nat_gateway_id = member(case, &body, "natGatewayId");
    let route_table_id = fresh_route_table(case, router, &vpc_id).await;
    Network {
        internet_gateway_id,
        egress_only_internet_gateway_id,
        nat_gateway_id,
        route_table_id,
        vpc_id,
    }
}

/// A route table of `vpc_id` holding nothing but the local routes it comes with.
async fn fresh_route_table(case: &str, router: &MultiServiceRouter, vpc_id: &str) -> String {
    let body = ok(case, router, "CreateRouteTable", &[param("VpcId", vpc_id)]).await;
    member(case, &body, "routeTableId")
}

/// The member a destination of this family travels in.
fn destination_member(destination: &str) -> &'static str {
    if destination.contains(':') {
        "DestinationIpv6CidrBlock"
    } else {
        "DestinationCidrBlock"
    }
}

/// One `CreateRoute` call: the destination in the member its family belongs in, and the target
/// in the member its kind belongs in.
async fn create_route(
    router: &MultiServiceRouter,
    route_table_id: &str,
    destination: &str,
    target_member: &str,
    target: &str,
) -> (u16, String) {
    call(
        router,
        "CreateRoute",
        &[
            param("RouteTableId", route_table_id),
            param(destination_member(destination), destination),
            param(target_member, target),
        ],
    )
    .await
}

/// Every route the table `route_table_id` reports, as
/// `(destination, target, origin, state)` — the whole reading a caller gets of it.
async fn reported_routes(
    case: &str,
    router: &MultiServiceRouter,
    route_table_id: &str,
) -> Vec<(String, String, String, String)> {
    let body = ok(
        case,
        router,
        "DescribeRouteTables",
        &[param("RouteTableId.1", route_table_id)],
    )
    .await;
    let parsed = document(case, &body);
    let table = parsed
        .descendants()
        .find(|node| {
            node.is_element()
                && node.tag_name().name() == "item"
                && child_text(*node, "routeTableId").as_deref() == Some(route_table_id)
        })
        .unwrap_or_else(|| panic!("case {case:?}: no <item> for {route_table_id} in {body}"));
    let mut routes: Vec<(String, String, String, String)> = set_items(table, "routeSet")
        .into_iter()
        .map(|route| {
            let destination = ["destinationCidrBlock", "destinationIpv6CidrBlock"]
                .into_iter()
                .find_map(|name| child_text(route, name))
                .unwrap_or_default();
            // Whichever target member the route carries, reported under its own name so a
            // reading names the next hop's KIND as well as its id.
            let target = [
                "gatewayId",
                "natGatewayId",
                "egressOnlyInternetGatewayId",
                "networkInterfaceId",
                "instanceId",
                "transitGatewayId",
                "vpcPeeringConnectionId",
            ]
            .into_iter()
            .find_map(|name| child_text(route, name).map(|value| format!("{name}={value}")))
            .unwrap_or_default();
            (
                destination,
                target,
                child_text(route, "origin").unwrap_or_default(),
                child_text(route, "state").unwrap_or_default(),
            )
        })
        .collect();
    routes.sort();
    routes
}

/// One row of the exclusive-class rule: the IPv6 route the table already holds, the route the
/// second request asks for, and the sentence that request is refused with — `None` when the
/// rule does not reach it and the request is served.
struct Exclusive {
    case: &'static str,
    /// The destination and next hop of the route created FIRST.
    held: (&'static str, NextHop),
    /// The destination and next hop the second request names.
    asked: (&'static str, NextHop),
    /// The sentence the second request is refused with, or `None` when it is served.
    expected_message: Option<&'static str>,
}

/// RULE: a route table routes IPv6 through ONE class of next hop — an internet gateway or an
/// egress-only internet gateway, never both — so the second request is refused
/// `OperationNotPermitted` naming the class the table ALREADY routes through, whichever
/// direction the conflict runs in and whether or not the two destinations are the same, while a
/// second route of the SAME class and an IPv4 route through the internet gateway are served.
/// A refused call leaves the table exactly as it was.
#[tokio::test]
async fn a_route_table_routes_ipv6_through_one_class_of_next_hop() {
    let (router, _engine) = super::ec2_query::emulator();
    let net = network("the network the rows route for", &router, 20).await;

    let rows = [
        Exclusive {
            case: "an egress-only gateway for the IPv6 destination the internet gateway carries",
            held: ("::/0", NextHop::Internet),
            asked: ("::/0", NextHop::EgressOnly),
            expected_message: Some(EXISTING_IPV6_INTERNET_GATEWAY_ROUTES),
        },
        Exclusive {
            case: "an egress-only gateway for another IPv6 destination while the internet \
                   gateway carries one",
            held: ("::/0", NextHop::Internet),
            asked: ("2001:db8:1234::/48", NextHop::EgressOnly),
            expected_message: Some(EXISTING_IPV6_INTERNET_GATEWAY_ROUTES),
        },
        Exclusive {
            case: "the internet gateway for another IPv6 destination while an egress-only \
                   gateway carries one",
            held: ("::/0", NextHop::EgressOnly),
            asked: ("2001:db8::/32", NextHop::Internet),
            expected_message: Some(EXISTING_IPV6_EGRESS_ONLY_ROUTES),
        },
        Exclusive {
            case: "the internet gateway for the IPv6 destination an egress-only gateway carries",
            held: ("::/0", NextHop::EgressOnly),
            asked: ("::/0", NextHop::Internet),
            expected_message: Some(EXISTING_IPV6_EGRESS_ONLY_ROUTES),
        },
        Exclusive {
            case: "a narrower IPv6 block through the internet gateway while an egress-only \
                   gateway carries a single address",
            held: ("2001:db8::1/128", NextHop::EgressOnly),
            asked: ("2001:db8:5::/48", NextHop::Internet),
            expected_message: Some(EXISTING_IPV6_EGRESS_ONLY_ROUTES),
        },
        Exclusive {
            case: "a second IPv6 destination within the egress-only class",
            held: ("::/0", NextHop::EgressOnly),
            asked: ("2001:db8:99::/48", NextHop::EgressOnly),
            expected_message: None,
        },
        Exclusive {
            case: "a second IPv6 destination within the internet-gateway class",
            held: ("::/0", NextHop::Internet),
            asked: ("2001:db8:99::/48", NextHop::Internet),
            expected_message: None,
        },
        Exclusive {
            case: "the IPv4 default route through the internet gateway while an egress-only \
                   gateway carries IPv6",
            held: ("::/0", NextHop::EgressOnly),
            asked: ("0.0.0.0/0", NextHop::Internet),
            expected_message: None,
        },
        Exclusive {
            case: "the IPv4 default route through the internet gateway while that same gateway \
                   carries IPv6",
            held: ("::/0", NextHop::Internet),
            asked: ("0.0.0.0/0", NextHop::Internet),
            expected_message: None,
        },
    ];

    for row in rows {
        let case = row.case;
        // Each row in its own table, so the rows cannot see each other's routes.
        let route_table_id = fresh_route_table(case, &router, &net.vpc_id).await;
        let (status, body) = create_route(
            &router,
            &route_table_id,
            row.held.0,
            row.held.1.member(),
            &row.held.1.id(&net),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the route held first must be served, got {status} with body {body}"
        );

        let before = reported_routes(case, &router, &route_table_id).await;
        let (status, body) = create_route(
            &router,
            &route_table_id,
            row.asked.0,
            row.asked.1.member(),
            &row.asked.1.id(&net),
        )
        .await;
        let after = reported_routes(case, &router, &route_table_id).await;
        match row.expected_message {
            Some(expected_message) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400 for the conflicting next hop, got {status} \
                     with body {body}"
                );
                assert_eq!(
                    error_code(&body),
                    OPERATION_NOT_PERMITTED,
                    "case {case:?}: expected {OPERATION_NOT_PERMITTED}, got body {body}"
                );
                assert_eq!(
                    error_message(&body),
                    expected_message,
                    "case {case:?}: expected {expected_message:?}, got body {body}"
                );
                assert_eq!(
                    after, before,
                    "case {case:?}: the refused create must leave the table's routes untouched"
                );
            }
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: the request must be served, got {status} with body {body}"
                );
                let expected = (
                    row.asked.0.to_string(),
                    row.asked.1.reported(&net),
                    "CreateRoute".to_string(),
                    "active".to_string(),
                );
                assert!(
                    after.contains(&expected),
                    "case {case:?}: expected {expected:?} among the reported routes, got {after:?}"
                );
            }
        }
    }
}

/// RULE, continued: the refusal is about the route the table HOLDS, so once that route is
/// deleted the identical request is served and reads back with its own target, `Origin`
/// `CreateRoute` and `State` `active`.
#[tokio::test]
async fn the_conflicting_class_is_served_once_the_blocking_route_is_deleted() {
    let (router, _engine) = super::ec2_query::emulator();
    let net = network("the network the rows route for", &router, 23).await;

    // The destinations span the IPv6 default route the issue was filed for and two narrower
    // blocks, so the rule is asserted over the destination rather than over one value.
    for destination in ["::/0", "2001:db8:1234::/48", "2001:db8::1/128"] {
        let case = destination;
        let route_table_id = fresh_route_table(case, &router, &net.vpc_id).await;
        let (status, body) = create_route(
            &router,
            &route_table_id,
            destination,
            "GatewayId",
            &net.internet_gateway_id,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the internet gateway route must be served, got {status} with body \
             {body}"
        );
        let (status, body) = create_route(
            &router,
            &route_table_id,
            destination,
            "EgressOnlyInternetGatewayId",
            &net.egress_only_internet_gateway_id,
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, OPERATION_NOT_PERMITTED),
            "case {case:?}: expected the conflicting class to be refused, got body {body}"
        );

        // Once the blocking internet-gateway route is gone, the identical request is served.
        let (status, body) = call(
            &router,
            "DeleteRoute",
            &[
                param("RouteTableId", &route_table_id),
                param(destination_member(destination), destination),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: deleting the blocking route must be served, got {status} with body \
             {body}"
        );
        let (status, body) = create_route(
            &router,
            &route_table_id,
            destination,
            "EgressOnlyInternetGatewayId",
            &net.egress_only_internet_gateway_id,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the egress-only route must be served once nothing blocks it, got \
             {status} with body {body}"
        );
        assert!(
            body.contains("<return>true</return>"),
            "case {case:?}: expected the create to report true, got {body}"
        );
        let routes = reported_routes(case, &router, &route_table_id).await;
        let expected = (
            destination.to_string(),
            format!(
                "egressOnlyInternetGatewayId={}",
                net.egress_only_internet_gateway_id
            ),
            "CreateRoute".to_string(),
            "active".to_string(),
        );
        assert!(
            routes.contains(&expected),
            "case {case:?}: expected {expected:?} among the reported routes, got {routes:?}"
        );
    }
}

/// One row of the duplicate-destination rule: what the table already routes, and the second
/// request made for that same destination.
struct Duplicate {
    case: &'static str,
    /// The destination both requests name.
    destination: &'static str,
    /// The member and target of the route created first.
    held: (&'static str, NextHop),
    /// The member and target the second request names.
    asked: (&'static str, NextHop),
    /// The code the second request is due: `None` when it asks for the route that is already
    /// there, which is served.
    expected_code: Option<&'static str>,
}

/// Which of the network's resources a row points a route at — named indirectly, because the
/// ids are the ones EC2 minted for this run.
#[derive(Debug, Clone, Copy)]
enum NextHop {
    /// The VPC's attached internet gateway.
    Internet,
    /// Its egress-only internet gateway.
    EgressOnly,
    /// The NAT gateway in its subnet.
    Nat,
}

impl NextHop {
    /// The id of this next hop in `net`.
    fn id(self, net: &Network) -> String {
        match self {
            NextHop::Internet => net.internet_gateway_id.clone(),
            NextHop::EgressOnly => net.egress_only_internet_gateway_id.clone(),
            NextHop::Nat => net.nat_gateway_id.clone(),
        }
    }

    /// The request member a target of this kind travels in.
    fn member(self) -> &'static str {
        match self {
            NextHop::Internet => "GatewayId",
            NextHop::EgressOnly => "EgressOnlyInternetGatewayId",
            NextHop::Nat => "NatGatewayId",
        }
    }

    /// How [`reported_routes`] renders a route pointing at this next hop.
    fn reported(self, net: &Network) -> String {
        let member = match self {
            NextHop::Internet => "gatewayId",
            NextHop::EgressOnly => "egressOnlyInternetGatewayId",
            NextHop::Nat => "natGatewayId",
        };
        format!("{member}={}", self.id(net))
    }
}

/// RULE: only a CONFLICTING IPv6 class is refused `OperationNotPermitted` — a destination the
/// table already routes is otherwise the duplicate-destination refusal `RouteAlreadyExists`
/// naming that destination, whichever address family and next-hop kinds are involved, and a
/// request that re-asserts the route already there is served.
#[tokio::test]
async fn a_destination_already_routed_within_its_class_keeps_the_duplicate_refusal() {
    let (router, _engine) = super::ec2_query::emulator();
    let net = network("the network the rows route for", &router, 21).await;

    let rows = [
        Duplicate {
            case: "an IPv4 destination an internet gateway carries, asked for a NAT gateway",
            destination: "0.0.0.0/0",
            held: ("GatewayId", NextHop::Internet),
            asked: ("NatGatewayId", NextHop::Nat),
            expected_code: Some(ROUTE_ALREADY_EXISTS),
        },
        Duplicate {
            case: "an IPv6 destination a NAT gateway carries, asked for the internet gateway",
            destination: "2001:db8:7::/48",
            held: ("NatGatewayId", NextHop::Nat),
            asked: ("GatewayId", NextHop::Internet),
            expected_code: Some(ROUTE_ALREADY_EXISTS),
        },
        Duplicate {
            case: "an IPv6 destination the internet gateway carries, re-asserted as it stands",
            destination: "2001:db8:5::/48",
            held: ("GatewayId", NextHop::Internet),
            asked: ("GatewayId", NextHop::Internet),
            expected_code: None,
        },
        Duplicate {
            case: "an IPv6 destination an egress-only gateway carries, re-asserted as it stands",
            destination: "2001:db8:6::/48",
            held: ("EgressOnlyInternetGatewayId", NextHop::EgressOnly),
            asked: ("EgressOnlyInternetGatewayId", NextHop::EgressOnly),
            expected_code: None,
        },
    ];

    for row in rows {
        let case = row.case;
        let route_table_id = fresh_route_table(case, &router, &net.vpc_id).await;
        let (status, body) = create_route(
            &router,
            &route_table_id,
            row.destination,
            row.held.0,
            &row.held.1.id(&net),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the route held first must be served, got {status} with body {body}"
        );

        let before = reported_routes(case, &router, &route_table_id).await;
        let (status, body) = create_route(
            &router,
            &route_table_id,
            row.destination,
            row.asked.0,
            &row.asked.1.id(&net),
        )
        .await;
        match row.expected_code {
            None => {
                assert_eq!(
                    status, 200,
                    "case {case:?}: re-asserting the route that is there must be served, got \
                     {status} with body {body}"
                );
                assert!(
                    body.contains("<return>true</return>"),
                    "case {case:?}: expected the create to report true, got {body}"
                );
            }
            Some(expected) => {
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} with body {body}"
                );
                assert_eq!(
                    error_code(&body),
                    expected,
                    "case {case:?}: expected {expected}, got body {body}"
                );
                let destination = row.destination;
                let expected_message = format!("The route identified by {destination} already exists.");
                assert_eq!(
                    error_message(&body),
                    expected_message,
                    "case {case:?}: expected {expected_message:?}, got body {body}"
                );
            }
        }
        let after = reported_routes(case, &router, &route_table_id).await;
        assert_eq!(
            after, before,
            "case {case:?}: neither a refusal nor a re-assertion may change the table's routes"
        );
    }
}

/// RULE, from the other side: the IPv4 side of a table is untouched by the IPv6 class rule, so
/// the IPv4 default route through the internet gateway stands unchanged while the table's IPv6
/// goes through an egress-only internet gateway — and a `ReplaceRoute` that would mix the two
/// classes is refused on the same terms a create is.
#[tokio::test]
async fn the_ipv4_default_route_stands_while_ipv6_leaves_through_the_egress_only_gateway() {
    let (router, _engine) = super::ec2_query::emulator();
    let net = network("the network the route goes in", &router, 22).await;
    let case = "an egress-only IPv6 table with an IPv4 default route";

    for (destination, target_member, target) in [
        (
            "0.0.0.0/0",
            "GatewayId",
            net.internet_gateway_id.clone(),
        ),
        (
            "::/0",
            "EgressOnlyInternetGatewayId",
            net.egress_only_internet_gateway_id.clone(),
        ),
    ] {
        let (status, body) = create_route(
            &router,
            &net.route_table_id,
            destination,
            target_member,
            &target,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: the {destination} route must be served, got {status} with body {body}"
        );
    }

    // The IPv6 route of the other class is refused, for this destination and for an unrelated
    // one, and the IPv4 default route is left exactly as it was.
    let before = reported_routes(case, &router, &net.route_table_id).await;
    for destination in ["::/0", "2001:db8::/32"] {
        let (status, body) = create_route(
            &router,
            &net.route_table_id,
            destination,
            "GatewayId",
            &net.internet_gateway_id,
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, OPERATION_NOT_PERMITTED),
            "case {case:?}: expected {destination} through the internet gateway to be refused, \
             got body {body}"
        );
        assert_eq!(
            error_message(&body),
            EXISTING_IPV6_EGRESS_ONLY_ROUTES,
            "case {case:?}: expected {EXISTING_IPV6_EGRESS_ONLY_ROUTES:?}, got body {body}"
        );
    }

    // A replacement runs into the same rule: re-pointing the IPv6 default route at the internet
    // gateway is refused, because the table would then route another IPv6 destination through
    // the other class — here the narrower block added below.
    let (status, body) = create_route(
        &router,
        &net.route_table_id,
        "2001:db8:42::/48",
        "EgressOnlyInternetGatewayId",
        &net.egress_only_internet_gateway_id,
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: a second egress-only route must be served, got {status} with body {body}"
    );
    let (status, body) = call(
        &router,
        "ReplaceRoute",
        &[
            param("RouteTableId", &net.route_table_id),
            param("DestinationIpv6CidrBlock", "::/0"),
            param("GatewayId", &net.internet_gateway_id),
        ],
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, OPERATION_NOT_PERMITTED),
        "case {case:?}: expected the replacement to be refused for the conflicting class, got \
         body {body}"
    );

    let after = reported_routes(case, &router, &net.route_table_id).await;
    let expected_ipv4 = (
        "0.0.0.0/0".to_string(),
        format!("gatewayId={}", net.internet_gateway_id),
        "CreateRoute".to_string(),
        "active".to_string(),
    );
    assert!(
        after.contains(&expected_ipv4),
        "case {case:?}: expected the IPv4 default route {expected_ipv4:?} to stand, got {after:?}"
    );
    let expected_ipv6 = (
        "::/0".to_string(),
        format!(
            "egressOnlyInternetGatewayId={}",
            net.egress_only_internet_gateway_id
        ),
        "CreateRoute".to_string(),
        "active".to_string(),
    );
    assert!(
        after.contains(&expected_ipv6),
        "case {case:?}: expected the IPv6 default route {expected_ipv6:?} to stand, got {after:?}"
    );
    assert!(
        before.iter().all(|route| after.contains(route)),
        "case {case:?}: the refusals must leave every route that was there, got {after:?}"
    );
}
