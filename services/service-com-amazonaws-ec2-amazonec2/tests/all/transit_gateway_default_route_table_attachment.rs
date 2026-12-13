// SPDX-License-Identifier: CC0-1.0

//! What creating a RESOURCE ATTACHMENT on a transit gateway does to that gateway's DEFAULT
//! route tables, driven over the wire the service actually speaks: `ec2Query` — an
//! `application/x-www-form-urlencoded` POST answered with XML (README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! RULE: "resource attachments are automatically associated with the default association route
//! table" (`TransitGatewayOptions$DefaultRouteTableAssociation`) and "automatically propagate
//! routes to the default propagation route table" (`$DefaultRouteTablePropagation`), both
//! enabled by default — so creating an attachment on such a gateway is what WRITES the
//! association and the propagation a client then reads back out of that table
//! (`GetTransitGatewayRouteTableAssociations`, `GetTransitGatewayRouteTablePropagations` and
//! the `Association` view of `DescribeTransitGatewayAttachments`), each answered transiently
//! with the clock owing it its terminal state; a gateway whose role is DISABLED names no table
//! for that role and takes its new attachments on in neither way.
//!
//! The rows differ along what the rule generalises over: which of the two default roles the
//! gateway has enabled, and which KIND of resource attachment is created (a VPC attachment, a
//! Connect attachment over one). The last test closes the loop on the record that write makes:
//! it is the very record the explicit calls write, so an attachment the gateway has already
//! associated is refused a second association ("you can associate only one route table with an
//! attachment", `AssociateTransitGatewayRouteTable`) and takes one once it has been
//! disassociated.

use std::time::Duration;

use ec2::state::{
    PROPAGATION_STATE_ENABLED, TRANSIT_GATEWAY_ASSOCIATION_STATE_ASSOCIATED,
    TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements, error_code, filters};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// Long enough past the span a clock-owed move takes that it is certainly overdue: the
/// deadline the polls below give up at. Generous, because what is under test is the state a
/// resource SETTLES in rather than how fast it gets there.
const MOVE_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll below waits between two looks at a resource.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The word the two default-role options take to turn a role off.
const DISABLE: &str = "disable";

/// One `action` call signed for the Region above.
async fn invoke(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// The same call, requiring HTTP 200, and the body it answered.
async fn invoke_ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = invoke(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The text of `name` in `body`, or a panic naming the case when the answer carries none.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name)
        .unwrap_or_else(|| panic!("case {case:?}: the answer must carry {name}, got {body}"))
}

/// A transit gateway created with `options`, as `(its id, the body the create answered)`.
async fn transit_gateway(
    case: &str,
    router: &MultiServiceRouter,
    options: &[Param],
) -> (String, String) {
    let body = invoke_ok(case, router, "CreateTransitGateway", options).await;
    (member(case, &body, "transitGatewayId"), body)
}

/// A VPC with one subnet in it, as `(vpc id, subnet id)`.
///
/// `nth` picks the CIDR, so every network of a run is distinct: one VPC attaches to one
/// transit gateway once.
async fn network(case: &str, router: &MultiServiceRouter, nth: u8) -> (String, String) {
    let body = invoke_ok(
        case,
        router,
        "CreateVpc",
        &[param("CidrBlock", &format!("10.{nth}.0.0/16"))],
    )
    .await;
    let vpc_id = member(case, &body, "vpcId");
    let body = invoke_ok(
        case,
        router,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", &format!("10.{nth}.1.0/24")),
            param("AvailabilityZone", &format!("{REGION}a")),
        ],
    )
    .await;
    (vpc_id, member(case, &body, "subnetId"))
}

/// One VPC attachment of `transit_gateway_id`, made through the wire on a network of its own,
/// as its id.
async fn vpc_attachment(
    case: &str,
    router: &MultiServiceRouter,
    transit_gateway_id: &str,
    nth: u8,
) -> String {
    let (vpc_id, subnet_id) = network(case, router, nth).await;
    let body = invoke_ok(
        case,
        router,
        "CreateTransitGatewayVpcAttachment",
        &[
            param("TransitGatewayId", transit_gateway_id),
            param("VpcId", &vpc_id),
            param("SubnetIds.1", &subnet_id),
        ],
    )
    .await;
    member(case, &body, "transitGatewayAttachmentId")
}

/// Which report of a route table a poll below is reading.
#[derive(Clone, Copy)]
enum Report {
    /// `GetTransitGatewayRouteTableAssociations`.
    Associations,
    /// `GetTransitGatewayRouteTablePropagations`.
    Propagations,
}

impl Report {
    /// The `Action` this report is read with.
    fn action(self) -> &'static str {
        match self {
            Self::Associations => "GetTransitGatewayRouteTableAssociations",
            Self::Propagations => "GetTransitGatewayRouteTablePropagations",
        }
    }
}

/// The `(attachment id, state)` pairs one report lists for `route_table_id`, in the order it
/// lists them.
async fn reported(
    case: &str,
    router: &MultiServiceRouter,
    report: Report,
    route_table_id: &str,
) -> Vec<(String, String)> {
    let body = invoke_ok(
        case,
        router,
        report.action(),
        &[param("TransitGatewayRouteTableId", route_table_id)],
    )
    .await;
    elements(&body, "transitGatewayAttachmentId")
        .into_iter()
        .zip(elements(&body, "state"))
        .collect()
}

/// Look again until one report lists `attachment_id` in `wanted`, or a generous deadline
/// passes.
///
/// The CONDITION is what is waited for, never a span of the clock, so no row depends on how
/// fast the host applies a move the clock owes.
async fn poll_until_reported(
    case: &str,
    router: &MultiServiceRouter,
    report: Report,
    route_table_id: &str,
    attachment_id: &str,
    wanted: &str,
) {
    let deadline = tokio::time::Instant::now() + MOVE_DEADLINE;
    loop {
        let listed = reported(case, router, report, route_table_id).await;
        if listed
            .iter()
            .any(|(listed_id, state)| listed_id == attachment_id && state == wanted)
        {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: {} must list {attachment_id} in {wanted:?}, and it listed {listed:?}",
            report.action()
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Look again until `DescribeTransitGatewayAttachments` reports `attachment_id` in `wanted`,
/// or a generous deadline passes.
async fn poll_until_attachment_state(
    case: &str,
    router: &MultiServiceRouter,
    attachment_id: &str,
    wanted: &str,
) {
    let deadline = tokio::time::Instant::now() + MOVE_DEADLINE;
    loop {
        let body = invoke_ok(
            case,
            router,
            "DescribeTransitGatewayAttachments",
            &[param("TransitGatewayAttachmentIds.1", attachment_id)],
        )
        .await;
        let states = elements(&body, "state");
        if states.iter().any(|state| state == wanted) {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: {attachment_id} must reach {wanted:?}, and it reported {states:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The attachment ids `DescribeTransitGatewayAttachments` reports for the attachments its
/// `association.transit-gateway-route-table-id` filter selects — the association VIEW of an
/// attachment, asked the way a client narrows a describe to one route table's attachments.
async fn attachments_associated_with(
    case: &str,
    router: &MultiServiceRouter,
    route_table_id: &str,
) -> Vec<String> {
    let body = invoke_ok(
        case,
        router,
        "DescribeTransitGatewayAttachments",
        &filters(&[(
            "association.transit-gateway-route-table-id",
            &[route_table_id],
        )]),
    )
    .await;
    elements(&body, "transitGatewayAttachmentId")
}

/// One row: the options the gateway is created with, and what its new attachment must then be
/// reported in.
struct Row {
    case: &'static str,
    /// The `Options` members the create carries.
    options: Vec<Param>,
    /// Whether the gateway names a default ASSOCIATION route table, and so associates its new
    /// attachments.
    associates: bool,
    /// Whether it names a default PROPAGATION route table, and so propagates their routes.
    propagates: bool,
}

/// RULE: a resource attachment created on a transit gateway is taken on by that gateway's
/// default route tables exactly as far as its own options ask.
#[tokio::test]
async fn a_new_attachment_is_taken_on_by_the_gateways_default_route_tables() {
    let rows = [
        Row {
            // "Enabled by default" for both roles: a create that names no options at all.
            case: "a gateway created with the documented defaults",
            options: Vec::new(),
            associates: true,
            propagates: true,
        },
        Row {
            case: "a gateway whose default association role is disabled",
            options: vec![param("Options.DefaultRouteTableAssociation", DISABLE)],
            associates: false,
            propagates: true,
        },
        Row {
            case: "a gateway whose default propagation role is disabled",
            options: vec![param("Options.DefaultRouteTablePropagation", DISABLE)],
            associates: true,
            propagates: false,
        },
        Row {
            case: "a gateway with neither default role, which has no default table at all",
            options: vec![
                param("Options.DefaultRouteTableAssociation", DISABLE),
                param("Options.DefaultRouteTablePropagation", DISABLE),
            ],
            associates: false,
            propagates: false,
        },
    ];

    let (router, _engine) = super::ec2_query::emulator();
    // One network per attachment: one VPC attaches to one transit gateway once.
    let mut nth: u8 = 0;

    for row in rows {
        let Row {
            case,
            options,
            associates,
            propagates,
        } = row;
        let (gateway, created) = transit_gateway(case, &router, &options).await;
        let association_table = element(&created, "associationDefaultRouteTableId");
        let propagation_table = element(&created, "propagationDefaultRouteTableId");
        assert_eq!(
            association_table.is_some(),
            associates,
            "case {case:?}: a gateway names a default association route table exactly while \
             that role is enabled, got {association_table:?}"
        );
        assert_eq!(
            propagation_table.is_some(),
            propagates,
            "case {case:?}: a gateway names a default propagation route table exactly while \
             that role is enabled, got {propagation_table:?}"
        );

        nth += 1;
        let attachment = vpc_attachment(case, &router, &gateway, nth).await;

        match association_table.as_deref() {
            Some(route_table_id) => {
                poll_until_reported(
                    case,
                    &router,
                    Report::Associations,
                    route_table_id,
                    &attachment,
                    TRANSIT_GATEWAY_ASSOCIATION_STATE_ASSOCIATED,
                )
                .await;
                // ... and the same association read the other way round: the describe of the
                // attachment itself carries it, which is what the filter selects on.
                let selected = attachments_associated_with(case, &router, route_table_id).await;
                assert_eq!(
                    selected,
                    vec![attachment.clone()],
                    "case {case:?}: the attachment's own association view must name \
                     {route_table_id}, and the describe selected {selected:?}"
                );
            }
            // A gateway with no association role has no table to be associated with, so the
            // attachment's association view carries nothing — and the propagation table it may
            // have is not an association either.
            None => {
                let selected = match propagation_table.as_deref() {
                    Some(route_table_id) => {
                        attachments_associated_with(case, &router, route_table_id).await
                    }
                    None => Vec::new(),
                };
                assert!(
                    selected.is_empty(),
                    "case {case:?}: a gateway with no default association role must associate \
                     nothing, and the describe selected {selected:?}"
                );
            }
        }

        match propagation_table.as_deref() {
            Some(route_table_id) => {
                poll_until_reported(
                    case,
                    &router,
                    Report::Propagations,
                    route_table_id,
                    &attachment,
                    PROPAGATION_STATE_ENABLED,
                )
                .await;
            }
            None => {
                // The only table such a gateway can have is its association table, and a
                // propagation is not written into it.
                if let Some(route_table_id) = association_table.as_deref() {
                    let listed =
                        reported(case, &router, Report::Propagations, route_table_id).await;
                    assert!(
                        listed.is_empty(),
                        "case {case:?}: a gateway with no default propagation role must \
                         propagate nothing, and {route_table_id} listed {listed:?}"
                    );
                }
            }
        }
    }
}

/// RULE, for the other KIND of resource attachment: a Connect attachment created over a VPC
/// attachment of the same gateway is taken on by that gateway's default tables the same way.
#[tokio::test]
async fn a_connect_attachment_is_taken_on_the_same_way() {
    let case = "a Connect attachment over a VPC attachment of the same gateway";
    let (router, _engine) = super::ec2_query::emulator();
    let (gateway, created) = transit_gateway(case, &router, &[]).await;
    let route_table_id = member(case, &created, "associationDefaultRouteTableId");
    let transport = vpc_attachment(case, &router, &gateway, 7).await;
    // A Connect attachment is a GRE tunnel over the transport attachment, so the transport has
    // to be in service before one can be created over it.
    poll_until_attachment_state(
        case,
        &router,
        &transport,
        TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE,
    )
    .await;
    let body = invoke_ok(
        case,
        &router,
        "CreateTransitGatewayConnect",
        &[
            param("TransportTransitGatewayAttachmentId", &transport),
            param("Options.Protocol", "gre"),
        ],
    )
    .await;
    let connect = elements(&body, "transitGatewayAttachmentId")
        .into_iter()
        .find(|attachment_id| attachment_id != &transport)
        .unwrap_or_else(|| panic!("case {case:?}: the create must report its own id, got {body}"));
    poll_until_reported(
        case,
        &router,
        Report::Associations,
        &route_table_id,
        &connect,
        TRANSIT_GATEWAY_ASSOCIATION_STATE_ASSOCIATED,
    )
    .await;
    poll_until_reported(
        case,
        &router,
        Report::Propagations,
        &route_table_id,
        &connect,
        PROPAGATION_STATE_ENABLED,
    )
    .await;
}

/// RULE: the association the create writes is the very record the explicit calls act on — so a
/// second association of the same attachment is refused while it is there, and the explicit
/// association succeeds once the attachment has been disassociated.
#[tokio::test]
async fn the_association_a_create_writes_is_the_one_the_explicit_calls_act_on() {
    let case = "an attachment the gateway has already associated";
    let (router, _engine) = super::ec2_query::emulator();
    let (gateway, created) = transit_gateway(case, &router, &[]).await;
    let default_table = member(case, &created, "associationDefaultRouteTableId");
    let attachment = vpc_attachment(case, &router, &gateway, 9).await;
    let own_table = {
        let body = invoke_ok(
            case,
            &router,
            "CreateTransitGatewayRouteTable",
            &[param("TransitGatewayId", &gateway)],
        )
        .await;
        member(case, &body, "transitGatewayRouteTableId")
    };

    // "You can associate only one route table with an attachment": the attachment the create
    // associated is refused a second association, and the table that asked for it holds none.
    let association = vec![
        param("TransitGatewayRouteTableId", &own_table),
        param("TransitGatewayAttachmentId", &attachment),
    ];
    let (status, body) = invoke(&router, "AssociateTransitGatewayRouteTable", &association).await;
    assert_eq!(
        status, 400,
        "case {case:?}: a second association must be refused, got {status} with body {body}"
    );
    let code = error_code(&body);
    assert_eq!(
        code, "Resource.AlreadyAssociated",
        "case {case:?}: expected the code an attachment that already has one carries, got \
         {code:?} in {body}"
    );
    let listed = reported(case, &router, Report::Associations, &own_table).await;
    assert!(
        listed.is_empty(),
        "case {case:?}: the refused association must have written nothing, and {own_table} \
         listed {listed:?}"
    );

    // ... and once the association the create made is taken down, the explicit one is admitted
    // and the table that asked for it holds it.
    poll_until_reported(
        case,
        &router,
        Report::Associations,
        &default_table,
        &attachment,
        TRANSIT_GATEWAY_ASSOCIATION_STATE_ASSOCIATED,
    )
    .await;
    invoke_ok(
        case,
        &router,
        "DisassociateTransitGatewayRouteTable",
        &[
            param("TransitGatewayRouteTableId", &default_table),
            param("TransitGatewayAttachmentId", &attachment),
        ],
    )
    .await;
    let deadline = tokio::time::Instant::now() + MOVE_DEADLINE;
    loop {
        let listed = reported(case, &router, Report::Associations, &default_table).await;
        if listed.is_empty() {
            break;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: the disassociation must take the record away, and {default_table} \
             listed {listed:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
    invoke_ok(
        case,
        &router,
        "AssociateTransitGatewayRouteTable",
        &association,
    )
    .await;
    poll_until_reported(
        case,
        &router,
        Report::Associations,
        &own_table,
        &attachment,
        TRANSIT_GATEWAY_ASSOCIATION_STATE_ASSOCIATED,
    )
    .await;
}
