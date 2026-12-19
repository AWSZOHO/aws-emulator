// SPDX-License-Identifier: CC0-1.0

//! What a TRANSIT GATEWAY does with a packet one of its attachments sends it, driven over the
//! wire the service speaks (`ec2Query`, through the crate's shared [`super::ec2_query`] harness)
//! and read back through the ONE reading of "the network carries this packet"
//! ([`ec2::state::ComAmazonawsEc2Amazonec2State::route_delivering_to_address`]) — the reading the
//! path a Reachability Analyzer analysis walks and the connection a guest's own program opens
//! both ask.
//!
//! RULE under test: a VPC route whose target is a transit gateway delivers a packet only where
//! the gateway itself forwards it — the route table the SENDING VPC's attachment is associated
//! with has to hold a route for the destination that is carrying traffic to an attachment, the
//! most specific matching route deciding — so a blackholed route, a destination the table holds
//! no route for and an attachment associated with no table at all all carry the packet no
//! further than the gateway, whatever the VPC's own route table says.
//!
//! The rows differ along what the rule generalises over: whether the matching route FORWARDS or
//! drops, whether the table holds a matching route at all, WHICH of the two directions the route
//! is missing from, how SPECIFIC the matching routes are (a narrow blackhole beside a wide
//! forwarding route, and the other way round), how the matching route REACHED the table (a create,
//! and an attachment's own propagation), and whether the sending attachment is associated with a
//! route table at all.
//!
//! Nothing here waits a fixed time: the gateway's move to `available` and each attachment's are
//! stored due instants, so each step looks again until the condition holds or [`DEADLINE`]
//! passes, and no assertion is made about elapsed time.

use std::sync::Arc;
use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, elements};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The two networks the gateway joins, a subnet each, and the address in each that the other
/// side's packets are addressed to.
const LEFT_VPC_CIDR: &str = "10.60.0.0/16";
const LEFT_SUBNET_CIDR: &str = "10.60.1.0/24";
const LEFT_ADDRESS: &str = "10.60.1.10";
const RIGHT_VPC_CIDR: &str = "10.61.0.0/16";
const RIGHT_SUBNET_CIDR: &str = "10.61.1.0/24";
const RIGHT_ADDRESS: &str = "10.61.1.10";

/// A range INSIDE the right-hand VPC's, for the rows about which matching route wins: it
/// contains [`RIGHT_ADDRESS`] and is more specific than [`RIGHT_VPC_CIDR`].
const RIGHT_SPECIFIC_CIDR: &str = "10.61.1.0/24";

/// How long a step is given for a condition the store's own clock owes, and how often it looks
/// again. Generous on purpose: every span is a stored due instant and nothing sleeps for one, so
/// all this bound is for is that a move that never comes fails instead of hanging.
const DEADLINE: Duration = Duration::from_secs(120);
const POLL: Duration = Duration::from_millis(25);

/// A `(key, value)` request parameter.
fn p(key: &str, value: impl Into<String>) -> (String, String) {
    (key.to_string(), value.into())
}

/// One `action` call that must be served, answered as the response body.
async fn ok(router: &MultiServiceRouter, case: &str, action: &str, params: &[(String, String)]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: {action} must succeed, got {status}: {body}"
    );
    body
}

/// The first `<name>` element of `body`, or a panic naming the case.
fn only(case: &str, action: &str, body: &str, name: &str) -> String {
    elements(body, name)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: {action} must report <{name}>, got {body}"))
}

/// One side of the gateway as this suite drives it.
struct Side {
    /// How assertions name it.
    name: &'static str,
    /// Its subnet, whose route table the packets leave through.
    subnet: String,
    /// The VPC that subnet is in.
    vpc: String,
    /// Its attachment on the gateway, which a forwarding route names as its target.
    attachment: String,
}

/// The estate the rows are observed over.
struct Estate {
    router: MultiServiceRouter,
    engine: Arc<engine::InMemoryEngine>,
    /// The gateway's default association route table, which both attachments are associated
    /// with and which every row writes its routes into.
    route_table: String,
    left: Side,
    right: Side,
}

/// Build it: two VPCs with a subnet and a route table each, a transit gateway with an attachment
/// per VPC, a static route per VPC range in the gateway's association route table, and a route in
/// each VPC's own table sending the peer's range to the gateway.
async fn estate(case: &str) -> Estate {
    let (router, engine) = super::ec2_query::emulator();
    let gateway = only(
        case,
        "CreateTransitGateway",
        &ok(
            &router,
            case,
            "CreateTransitGateway",
            &[
                p("Description", "the forwarding cases"),
                // Automatic propagation OFF, so the table holds only what this suite writes into
                // it: a row about a destination the table holds NO route for would otherwise be
                // matched by the prefix each attachment propagates. One row below turns
                // propagation on for an attachment, which is how that reading is covered.
                p("Options.DefaultRouteTablePropagation", "disable"),
            ],
        )
        .await,
        "transitGatewayId",
    );
    let route_table = settled_gateway(&router, case, &gateway).await;

    let mut sides = Vec::new();
    for (name, vpc_cidr, subnet_cidr) in [
        ("the left side", LEFT_VPC_CIDR, LEFT_SUBNET_CIDR),
        ("the right side", RIGHT_VPC_CIDR, RIGHT_SUBNET_CIDR),
    ] {
        let vpc = only(
            case,
            "CreateVpc",
            &ok(&router, case, "CreateVpc", &[p("CidrBlock", vpc_cidr)]).await,
            "vpcId",
        );
        let subnet = only(
            case,
            "CreateSubnet",
            &ok(
                &router,
                case,
                "CreateSubnet",
                &[
                    p("VpcId", vpc.clone()),
                    p("CidrBlock", subnet_cidr),
                    p("AvailabilityZone", format!("{REGION}a")),
                ],
            )
            .await,
            "subnetId",
        );
        let table = only(
            case,
            "CreateRouteTable",
            &ok(
                &router,
                case,
                "CreateRouteTable",
                &[p("VpcId", vpc.clone())],
            )
            .await,
            "routeTableId",
        );
        ok(
            &router,
            case,
            "AssociateRouteTable",
            &[p("RouteTableId", table.clone()), p("SubnetId", subnet.clone())],
        )
        .await;
        let attachment = settled_attachment(&router, case, &gateway, &vpc, &subnet, &route_table).await;
        // The VPC's own table sends the PEER's range to the gateway. Written for the other
        // side's range, which is the range this side has no local route for.
        let peer_cidr = if vpc_cidr == LEFT_VPC_CIDR {
            RIGHT_VPC_CIDR
        } else {
            LEFT_VPC_CIDR
        };
        ok(
            &router,
            case,
            "CreateRoute",
            &[
                p("RouteTableId", table.clone()),
                p("DestinationCidrBlock", peer_cidr),
                p("TransitGatewayId", gateway.clone()),
            ],
        )
        .await;
        sides.push(Side {
            name,
            subnet,
            vpc,
            attachment,
        });
    }
    let right = sides.pop().expect("the right side");
    let left = sides.pop().expect("the left side");

    // The gateway's own static routes: each VPC's range forwarded to that VPC's attachment.
    for (destination, attachment) in [
        (LEFT_VPC_CIDR, &left.attachment),
        (RIGHT_VPC_CIDR, &right.attachment),
    ] {
        ok(
            &router,
            case,
            "CreateTransitGatewayRoute",
            &[
                p("TransitGatewayRouteTableId", route_table.clone()),
                p("DestinationCidrBlock", destination),
                p("TransitGatewayAttachmentId", attachment.clone()),
            ],
        )
        .await;
    }

    Estate {
        router,
        engine,
        route_table,
        left,
        right,
    }
}

/// Look until the gateway reports `available` with a default association route table, and answer
/// that table's id.
async fn settled_gateway(router: &MultiServiceRouter, case: &str, gateway: &str) -> String {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = ok(
            router,
            case,
            "DescribeTransitGateways",
            &[p("TransitGatewayIds.1", gateway)],
        )
        .await;
        let state = elements(&body, "state").into_iter().next().unwrap_or_default();
        let table = elements(&body, "associationDefaultRouteTableId")
            .into_iter()
            .next()
            .unwrap_or_default();
        if state == "available" && !table.is_empty() {
            return table;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the gateway to settle available with an association route \
             table, got state {state:?} and table {table:?}: {body}"
        );
        tokio::time::sleep(POLL).await;
    }
}

/// Attach `vpc` to the gateway and look until that attachment reports `available` and
/// `associated` with `route_table`; answer the attachment id.
async fn settled_attachment(
    router: &MultiServiceRouter,
    case: &str,
    gateway: &str,
    vpc: &str,
    subnet: &str,
    route_table: &str,
) -> String {
    let attachment = only(
        case,
        "CreateTransitGatewayVpcAttachment",
        &ok(
            router,
            case,
            "CreateTransitGatewayVpcAttachment",
            &[
                p("TransitGatewayId", gateway),
                p("VpcId", vpc),
                p("SubnetIds.1", subnet),
            ],
        )
        .await,
        "transitGatewayAttachmentId",
    );
    let deadline = Instant::now() + DEADLINE;
    loop {
        let body = ok(
            router,
            case,
            "DescribeTransitGatewayAttachments",
            &[p("TransitGatewayAttachmentIds.1", attachment.clone())],
        )
        .await;
        // The attachment's own state comes first and its association's second, as
        // `TransitGatewayAttachment` lays its members out.
        let states = elements(&body, "state");
        let associated = elements(&body, "transitGatewayRouteTableId")
            .into_iter()
            .next()
            .unwrap_or_default();
        if states.first().map(String::as_str) == Some("available")
            && states.get(1).map(String::as_str) == Some("associated")
            && associated == route_table
        {
            return attachment;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the attachment of {vpc} to settle available and associated \
             with {route_table}, got {states:?} and {associated:?}: {body}"
        );
        tokio::time::sleep(POLL).await;
    }
}

impl Estate {
    /// Whether the network carries a packet `side` sends to `address`, asked the ONE way this
    /// crate asks it.
    fn carries(&self, side: &Side, address: &str) -> bool {
        let state = ec2::state::service_state(&*self.engine).expect("the EC2 store");
        let mut store = state.lock();
        // The clock-owed moves first, exactly as every reader of this store applies them before
        // reading: the answer is about the state the store is in NOW.
        store.materialize_due_transitions();
        store
            .route_delivering_to_address(&side.subnet, &side.vpc, address)
            .is_some()
    }

    /// Point the gateway's route for `destination` at `attachment` — the gateway forwarding that
    /// range. `action` is the write a client makes: a CREATE for a destination the table holds no
    /// route for, a REPLACE for one it does.
    async fn forward(&self, case: &str, action: &str, destination: &str, attachment: &str) {
        ok(
            &self.router,
            case,
            action,
            &[
                p("TransitGatewayRouteTableId", self.route_table.clone()),
                p("DestinationCidrBlock", destination),
                p("TransitGatewayAttachmentId", attachment),
            ],
        )
        .await;
    }

    /// Point it at a BLACKHOLE instead, so the gateway drops what it matches, through the same
    /// two writes.
    async fn blackhole(&self, case: &str, action: &str, destination: &str) {
        ok(
            &self.router,
            case,
            action,
            &[
                p("TransitGatewayRouteTableId", self.route_table.clone()),
                p("DestinationCidrBlock", destination),
                p("Blackhole", "true"),
            ],
        )
        .await;
    }

    /// Take the gateway's route for `destination` out of the table altogether.
    async fn drop_route(&self, case: &str, destination: &str) {
        ok(
            &self.router,
            case,
            "DeleteTransitGatewayRoute",
            &[
                p("TransitGatewayRouteTableId", self.route_table.clone()),
                p("DestinationCidrBlock", destination),
            ],
        )
        .await;
    }
}

/// The write that points a route the table ALREADY holds somewhere else, and the one that adds a
/// route for a destination it holds none for.
const REPLACE: &str = "ReplaceTransitGatewayRoute";
const CREATE: &str = "CreateTransitGatewayRoute";

/// RULE: the packet goes only where the gateway's own route table forwards it, the most specific
/// matching route deciding — so a blackholed route, a range the table holds no route for and an
/// attachment associated with no table carry it no further than the gateway, and each direction
/// is decided on its own.
#[tokio::test]
async fn a_transit_gateway_delivers_only_what_its_route_table_forwards() {
    let case = "the gateway route table";
    let estate = estate(case).await;

    // With both static routes forwarding, both directions carry.
    assert!(
        estate.carries(&estate.left, RIGHT_ADDRESS),
        "case {case:?}: {} must reach {RIGHT_ADDRESS} while both routes forward",
        estate.left.name
    );
    assert!(
        estate.carries(&estate.right, LEFT_ADDRESS),
        "case {case:?}: {} must reach {LEFT_ADDRESS} while both routes forward",
        estate.right.name
    );

    // 1. The route for the right-hand range pointed at a blackhole: the left side's packets are
    //    dropped, the right side's answer is unaffected — each direction is its own lookup.
    estate
        .blackhole("a blackholed forward route", REPLACE, RIGHT_VPC_CIDR)
        .await;
    assert!(
        !estate.carries(&estate.left, RIGHT_ADDRESS),
        "case \"a blackholed forward route\": a blackholed route must carry nothing"
    );
    assert!(
        estate.carries(&estate.right, LEFT_ADDRESS),
        "case \"a blackholed forward route\": the other direction's own route still forwards"
    );
    estate
        .forward(
            "the forward route restored",
            REPLACE,
            RIGHT_VPC_CIDR,
            &estate.right.attachment,
        )
        .await;
    assert!(
        estate.carries(&estate.left, RIGHT_ADDRESS),
        "case \"the forward route restored\": restoring the route must resume the traffic"
    );

    // 2. The same route taken out of the table: a destination the table holds no route for is
    //    carried no further than a blackholed one.
    estate.drop_route("the forward route deleted", RIGHT_VPC_CIDR).await;
    assert!(
        !estate.carries(&estate.left, RIGHT_ADDRESS),
        "case \"the forward route deleted\": a range the table holds no route for must carry \
         nothing"
    );

    // 2a. ... and a matching route the table holds because the far ATTACHMENT propagates its own
    //     prefix into it forwards the packet exactly as a created one does: how the route reached
    //     the table is not what decides, the route itself is.
    ok(
        &estate.router,
        "a propagated route",
        "EnableTransitGatewayRouteTablePropagation",
        &[
            p("TransitGatewayRouteTableId", estate.route_table.clone()),
            p("TransitGatewayAttachmentId", estate.right.attachment.clone()),
        ],
    )
    .await;
    let deadline = Instant::now() + DEADLINE;
    while !estate.carries(&estate.left, RIGHT_ADDRESS) {
        assert!(
            Instant::now() < deadline,
            "case \"a propagated route\": expected the propagated prefix to forward the packet \
             once the propagation is in force"
        );
        tokio::time::sleep(POLL).await;
    }
    ok(
        &estate.router,
        "a propagation taken away",
        "DisableTransitGatewayRouteTablePropagation",
        &[
            p("TransitGatewayRouteTableId", estate.route_table.clone()),
            p("TransitGatewayAttachmentId", estate.right.attachment.clone()),
        ],
    )
    .await;
    let deadline = Instant::now() + DEADLINE;
    while estate.carries(&estate.left, RIGHT_ADDRESS) {
        assert!(
            Instant::now() < deadline,
            "case \"a propagation taken away\": expected the table to hold no matching route \
             again once the propagation is gone"
        );
        tokio::time::sleep(POLL).await;
    }

    estate
        .forward(
            "the deleted route created again",
            CREATE,
            RIGHT_VPC_CIDR,
            &estate.right.attachment,
        )
        .await;
    assert!(
        estate.carries(&estate.left, RIGHT_ADDRESS),
        "case \"the deleted route created again\": the traffic must resume"
    );

    // 3. Only the RETURN route blackholed: the direction whose route was stopped carries
    //    nothing, and the forward one still does.
    estate
        .blackhole("a blackholed return route", REPLACE, LEFT_VPC_CIDR)
        .await;
    assert!(
        !estate.carries(&estate.right, LEFT_ADDRESS),
        "case \"a blackholed return route\": the return lookup must carry nothing"
    );
    assert!(
        estate.carries(&estate.left, RIGHT_ADDRESS),
        "case \"a blackholed return route\": the forward lookup is unaffected"
    );
    estate
        .forward(
            "the return route restored",
            REPLACE,
            LEFT_VPC_CIDR,
            &estate.left.attachment,
        )
        .await;
    assert!(
        estate.carries(&estate.right, LEFT_ADDRESS),
        "case \"the return route restored\": restoring the route must resume the traffic"
    );

    // 4. A MORE SPECIFIC blackhole beside the wide forwarding route: "we use the route with the
    //    most specific match", so the narrow one decides and the packet is dropped.
    estate
        .blackhole("a narrower blackhole route", CREATE, RIGHT_SPECIFIC_CIDR)
        .await;
    assert!(
        !estate.carries(&estate.left, RIGHT_ADDRESS),
        "case \"a narrower blackhole route\": the most specific match must decide"
    );

    // 5. ... and the other way round: the narrow route forwarding beside a wide blackhole.
    estate
        .forward(
            "a narrower forwarding route",
            REPLACE,
            RIGHT_SPECIFIC_CIDR,
            &estate.right.attachment,
        )
        .await;
    estate
        .blackhole("a narrower forwarding route", REPLACE, RIGHT_VPC_CIDR)
        .await;
    assert!(
        estate.carries(&estate.left, RIGHT_ADDRESS),
        "case \"a narrower forwarding route\": the most specific match forwards, so the wider \
         blackhole decides nothing"
    );
    estate
        .drop_route("a narrower forwarding route", RIGHT_SPECIFIC_CIDR)
        .await;
    estate
        .forward(
            "both routes forwarding again",
            REPLACE,
            RIGHT_VPC_CIDR,
            &estate.right.attachment,
        )
        .await;
    assert!(
        estate.carries(&estate.left, RIGHT_ADDRESS),
        "case \"both routes forwarding again\": the traffic must resume"
    );

    // 6. The sending attachment associated with NO route table: the gateway has no routes to
    //    route that VPC's packets by at all, however its tables are written.
    ok(
        &estate.router,
        "an attachment associated with no table",
        "DisassociateTransitGatewayRouteTable",
        &[
            p("TransitGatewayRouteTableId", estate.route_table.clone()),
            p("TransitGatewayAttachmentId", estate.left.attachment.clone()),
        ],
    )
    .await;
    let deadline = Instant::now() + DEADLINE;
    loop {
        if !estate.carries(&estate.left, RIGHT_ADDRESS) {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "case \"an attachment associated with no table\": expected the disassociated \
             attachment to carry nothing once the disassociation is in force"
        );
        tokio::time::sleep(POLL).await;
    }
    // The side still associated is unaffected: its own lookup still finds its own table.
    assert!(
        estate.carries(&estate.right, LEFT_ADDRESS),
        "case \"an attachment associated with no table\": {} is still associated, so its own \
         lookup still finds its table",
        estate.right.name
    );
}
