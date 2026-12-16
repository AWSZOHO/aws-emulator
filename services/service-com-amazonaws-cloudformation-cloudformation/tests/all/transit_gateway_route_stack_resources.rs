// SPDX-License-Identifier: CC0-1.0

//! The Amazon EC2 transit gateway STATIC ROUTES a stack declares are CREATED IN AMAZON EC2 —
//! the entry that sends one destination prefix of one transit gateway route table to an
//! attachment, and the one that drops what matches it.
//!
//! RULE: **a declared resource of a type whose owning service this emulator serves is created
//! in that service**, so the route a template declares really holds there: Amazon EC2's own
//! `SearchTransitGatewayRoutes` reports the destination under the route table the template
//! named, in the state that service reports a route of that target in — and a stack that only
//! RECORDED the route would leave the table holding nothing, so nothing would forward across
//! the gateway the standard hub-and-spoke template builds.
//!
//! Amazon EC2 mints no identifier for a route, so what identifies one is the pair it names: the
//! resource's physical id — what `Ref` returns — is the route table and the destination joined
//! the way CloudFormation joins the parts of a composite identifier, and that is also what the
//! route's own removal takes it out by. The removal is part of the rule: a route the stack
//! reported deleted while that service still held it would leave the table forwarding traffic
//! no template declares any more.
//!
//! The rows differ along what the rule generalises over: whether the route forwards to an
//! attachment or drops the traffic, how many routes stand in one table, which of the two types
//! that spell an attachment the route points at, how the template reads the two ids a route
//! names (`Ref` and `Fn::GetAtt`), and which destination prefix it matches (a VPC-sized prefix,
//! a smaller one, and the default route).

use crate::stack_lifecycle::{
    call, create_stack, ec2, member, router, settled_stack, xml_text, xml_texts,
};

/// The `TransitGatewayRouteState` members a static route is reported in: `active` for one that
/// forwards the traffic it matches and `blackhole` for one that drops it, which are the two
/// terminal states a created route can be in
/// (`smithy_query(query="shape",shape="TransitGatewayRouteState")`).
const ACTIVE: &str = "active";
const BLACKHOLE: &str = "blackhole";

/// The `TransitGatewayRouteType` a route a caller created carries: "Creates a STATIC route for
/// the specified transit gateway route table" (`CreateTransitGatewayRoute`).
const STATIC: &str = "static";

/// The id prefix Amazon EC2 prints a transit gateway route table's identifier under, which is
/// the only form every operation of that family takes.
const ROUTE_TABLE_ID_PREFIX: &str = "tgw-rtb-";

/// A stack with TWO routes in one route table — one forwarding to the attachment and one
/// blackhole — whose attachment is spelled `AWS::EC2::TransitGatewayAttachment` and which reads
/// every id a route names through `Ref`.
const TWO_ROUTES: &str = r#"{"Resources":{
    "Vpc":{"Type":"AWS::EC2::VPC","Properties":{"CidrBlock":"10.82.0.0/16"}},
    "Subnet":{"Type":"AWS::EC2::Subnet","Properties":{
      "VpcId":{"Ref":"Vpc"},"CidrBlock":"10.82.0.0/20",
      "AvailabilityZone":{"Fn::Select":[0,{"Fn::GetAZs":""}]}}},
    "Gateway":{"Type":"AWS::EC2::TransitGateway","Properties":{
      "DefaultRouteTableAssociation":"disable","DefaultRouteTablePropagation":"disable"}},
    "RouteTable":{"Type":"AWS::EC2::TransitGatewayRouteTable","Properties":{
      "TransitGatewayId":{"Ref":"Gateway"}}},
    "Attachment":{"Type":"AWS::EC2::TransitGatewayAttachment","Properties":{
      "TransitGatewayId":{"Ref":"Gateway"},
      "VpcId":{"Ref":"Vpc"},"SubnetIds":[{"Ref":"Subnet"}]}},
    "ForwardedRoute":{"Type":"AWS::EC2::TransitGatewayRoute","Properties":{
      "TransitGatewayRouteTableId":{"Ref":"RouteTable"},
      "DestinationCidrBlock":"10.90.0.0/16",
      "TransitGatewayAttachmentId":{"Ref":"Attachment"}}},
    "DroppedRoute":{"Type":"AWS::EC2::TransitGatewayRoute","Properties":{
      "TransitGatewayRouteTableId":{"Ref":"RouteTable"},
      "DestinationCidrBlock":"192.168.42.0/24",
      "Blackhole":true}}},
  "Outputs":{
    "RouteTableId":{"Value":{"Ref":"RouteTable"}},
    "AttachmentId":{"Value":{"Ref":"Attachment"}},
    "ForwardedRouteId":{"Value":{"Ref":"ForwardedRoute"}},
    "DroppedRouteId":{"Value":{"Ref":"DroppedRoute"}}}}"#;

/// The same stack with the BLACKHOLE route taken out of the template, which is what an update
/// that drops one route of the table deploys.
const TWO_ROUTES_LESS_ONE: &str = r#"{"Resources":{
    "Vpc":{"Type":"AWS::EC2::VPC","Properties":{"CidrBlock":"10.82.0.0/16"}},
    "Subnet":{"Type":"AWS::EC2::Subnet","Properties":{
      "VpcId":{"Ref":"Vpc"},"CidrBlock":"10.82.0.0/20",
      "AvailabilityZone":{"Fn::Select":[0,{"Fn::GetAZs":""}]}}},
    "Gateway":{"Type":"AWS::EC2::TransitGateway","Properties":{
      "DefaultRouteTableAssociation":"disable","DefaultRouteTablePropagation":"disable"}},
    "RouteTable":{"Type":"AWS::EC2::TransitGatewayRouteTable","Properties":{
      "TransitGatewayId":{"Ref":"Gateway"}}},
    "Attachment":{"Type":"AWS::EC2::TransitGatewayAttachment","Properties":{
      "TransitGatewayId":{"Ref":"Gateway"},
      "VpcId":{"Ref":"Vpc"},"SubnetIds":[{"Ref":"Subnet"}]}},
    "ForwardedRoute":{"Type":"AWS::EC2::TransitGatewayRoute","Properties":{
      "TransitGatewayRouteTableId":{"Ref":"RouteTable"},
      "DestinationCidrBlock":"10.90.0.0/16",
      "TransitGatewayAttachmentId":{"Ref":"Attachment"}}}},
  "Outputs":{
    "RouteTableId":{"Value":{"Ref":"RouteTable"}},
    "AttachmentId":{"Value":{"Ref":"Attachment"}},
    "ForwardedRouteId":{"Value":{"Ref":"ForwardedRoute"}}}}"#;

/// A stack with ONE route — the DEFAULT route, which is what a hub-and-spoke template points at
/// its egress attachment — whose attachment is spelled `AWS::EC2::TransitGatewayVpcAttachment`
/// and which reads every id the route names through `Fn::GetAtt` instead of through `Ref`.
const DEFAULT_ROUTE: &str = r#"{"Resources":{
    "Vpc":{"Type":"AWS::EC2::VPC","Properties":{"CidrBlock":"10.83.0.0/16"}},
    "Subnet":{"Type":"AWS::EC2::Subnet","Properties":{
      "VpcId":{"Ref":"Vpc"},"CidrBlock":"10.83.0.0/20",
      "AvailabilityZone":{"Fn::Select":[0,{"Fn::GetAZs":""}]}}},
    "Gateway":{"Type":"AWS::EC2::TransitGateway","Properties":{
      "DefaultRouteTableAssociation":"disable","DefaultRouteTablePropagation":"disable"}},
    "RouteTable":{"Type":"AWS::EC2::TransitGatewayRouteTable","Properties":{
      "TransitGatewayId":{"Fn::GetAtt":["Gateway","Id"]}}},
    "Attachment":{"Type":"AWS::EC2::TransitGatewayVpcAttachment","Properties":{
      "TransitGatewayId":{"Fn::GetAtt":["Gateway","Id"]},
      "VpcId":{"Ref":"Vpc"},"SubnetIds":[{"Ref":"Subnet"}]}},
    "ForwardedRoute":{"Type":"AWS::EC2::TransitGatewayRoute","Properties":{
      "TransitGatewayRouteTableId":{
        "Fn::GetAtt":["RouteTable","TransitGatewayRouteTableId"]},
      "DestinationCidrBlock":"0.0.0.0/0",
      "TransitGatewayAttachmentId":{"Fn::GetAtt":["Attachment","Id"]}}}},
  "Outputs":{
    "RouteTableId":{"Value":{"Fn::GetAtt":["RouteTable","TransitGatewayRouteTableId"]}},
    "AttachmentId":{"Value":{"Fn::GetAtt":["Attachment","Id"]}},
    "ForwardedRouteId":{"Value":{"Ref":"ForwardedRoute"}}}}"#;

/// One declared route: the output its `Ref` is published under, the destination it matches, the
/// state Amazon EC2 must report it in, and whether it forwards to the stack's attachment.
struct Route {
    output: &'static str,
    destination: &'static str,
    state: &'static str,
    forwards: bool,
}

/// One deployment: the case, the stack name, the template and the routes it declares.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    routes: &'static [Route],
}

const ROWS: &[Row] = &[
    Row {
        case: "a forwarding route and a blackhole route in one table, read through Ref",
        stack: "transit-gateway-route-two-routes",
        template: TWO_ROUTES,
        routes: &[
            Route {
                output: "ForwardedRouteId",
                destination: "10.90.0.0/16",
                state: ACTIVE,
                forwards: true,
            },
            Route {
                output: "DroppedRouteId",
                destination: "192.168.42.0/24",
                state: BLACKHOLE,
                forwards: false,
            },
        ],
    },
    Row {
        case: "the default route to a VPC attachment, read through Fn::GetAtt",
        stack: "transit-gateway-route-default",
        template: DEFAULT_ROUTE,
        routes: &[Route {
            output: "ForwardedRouteId",
            destination: "0.0.0.0/0",
            state: ACTIVE,
            forwards: true,
        }],
    },
];

/// The output value of `key`, as the settled stack reported it.
fn published(case: &str, body: &str, key: &str) -> String {
    let keys = xml_texts(body, "OutputKey");
    let values = xml_texts(body, "OutputValue");
    keys.iter()
        .zip(values.iter())
        .find(|(name, _)| name.as_str() == key)
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| panic!("case {case:?}: the stack published no {key} in {body}"))
}

/// Every destination Amazon EC2 reports a route for in `route_table_id`, as that service's own
/// search of the table carries them — or `None` for a route table it no longer holds, which
/// holds no route either.
///
/// The ONE read of a table's routes in this suite, so the create assertions and the teardown
/// assertions ask that service the same question: the search is narrowed by the two states a
/// created route can be in, which is how a client reads the routes of a table back.
async fn reported_destinations(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    route_table_id: &str,
) -> Option<Vec<String>> {
    let (status, body) = ec2(
        router,
        "SearchTransitGatewayRoutes",
        &[
            ("TransitGatewayRouteTableId", route_table_id),
            ("Filter.1.Name", "state"),
            ("Filter.1.Value.1", ACTIVE),
            ("Filter.1.Value.2", BLACKHOLE),
        ],
    )
    .await;
    if status != 200 {
        // A route table that service no longer holds holds no route either, which is the same
        // answer an empty route set is.
        let code = xml_text(&body, "Code").unwrap_or_default();
        assert!(
            code.ends_with(".NotFound"),
            "case {case:?}: SearchTransitGatewayRoutes answered {status} with {body}"
        );
        return None;
    }
    Some(xml_texts(&body, "destinationCidrBlock"))
}

/// What Amazon EC2 reports about the ONE route of `route_table_id` for `destination`: its
/// state, its type and the attachments it forwards to.
///
/// The search is narrowed to that destination by the filter the operation publishes for it
/// ("route-search.exact-match — the exact match of the specified filter",
/// `smithy_query(query="doc",shape="SearchTransitGatewayRoutesRequest",member="Filters")`), so
/// the body carries that route alone and each member is read out of it rather than out of a set
/// of routes.
async fn reported_route(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    route_table_id: &str,
    destination: &str,
) -> (Option<String>, Option<String>, Vec<String>) {
    let (status, body) = ec2(
        router,
        "SearchTransitGatewayRoutes",
        &[
            ("TransitGatewayRouteTableId", route_table_id),
            ("Filter.1.Name", "route-search.exact-match"),
            ("Filter.1.Value.1", destination),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: SearchTransitGatewayRoutes answered {status} with {body}"
    );
    (
        xml_text(&body, "state"),
        xml_text(&body, "type"),
        xml_texts(&body, "transitGatewayAttachmentId"),
    )
}

/// Deploy one row and assert every route it declared really holds in Amazon EC2, published as
/// the pair that names it.
async fn the_routes_a_stack_declares_hold_in_ec2(row: &Row) {
    let case = row.case;
    let router = router();

    let (status, body) = create_stack(&router, row.stack, row.template, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack answered {status} with {body}"
    );
    let settled = settled_stack(&router, case, row.stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the deploy to complete, got {settled}"
    );

    // The table the routes are in is the one Amazon EC2 minted, which is what every call below
    // is made with: a stack that published a generated name here could address no route at all.
    let route_table_id = published(case, &settled, "RouteTableId");
    assert!(
        route_table_id.starts_with(ROUTE_TABLE_ID_PREFIX),
        "case {case:?}: expected the table's id to be the one Amazon EC2 minted, got \
         {route_table_id:?}"
    );
    let attachment_id = published(case, &settled, "AttachmentId");

    // Each route is PUBLISHED as the pair that names it — Amazon EC2 mints no identifier for
    // one — so its `Ref` is the route table and the destination joined, never a generated name.
    for route in row.routes {
        let identity = published(case, &settled, route.output);
        let destination = route.destination;
        assert_eq!(
            identity,
            format!("{route_table_id}|{destination}"),
            "case {case:?}: expected {output} to publish the pair that names the route, got \
             {identity:?}",
            output = route.output,
        );
        assert!(
            !identity.contains(row.stack),
            "case {case:?}: expected {output} to publish the pair rather than a generated \
             name, got {identity:?}",
            output = route.output,
        );
    }

    // The table really holds exactly the declared destinations, and nothing else: the stack
    // reached CREATE_COMPLETE, so no route of it may be missing.
    let declared: Vec<String> = row
        .routes
        .iter()
        .map(|route| route.destination.to_string())
        .collect();
    let reported = reported_destinations(&router, case, &route_table_id).await;
    let mut found = reported.clone().unwrap_or_default();
    found.sort();
    let mut expected = declared.clone();
    expected.sort();
    assert_eq!(
        found, expected,
        "case {case:?}: expected Amazon EC2 to report the declared routes of {route_table_id}, \
         got {reported:?}"
    );

    // Each route is the one its declaration asked for: the state its target decides, the
    // `static` type a create fixes, and the attachment it forwards to (none at all for one that
    // drops the traffic).
    for route in row.routes {
        let destination = route.destination;
        let (state, kind, attachments) =
            reported_route(&router, case, &route_table_id, destination).await;
        assert_eq!(
            state.as_deref(),
            Some(route.state),
            "case {case:?}: expected the route for {destination} to be reported {expected}, got \
             {state:?}",
            expected = route.state,
        );
        assert_eq!(
            kind.as_deref(),
            Some(STATIC),
            "case {case:?}: expected the route for {destination} to be a {STATIC} route, got \
             {kind:?}"
        );
        let expected_attachments: Vec<String> = if route.forwards {
            vec![attachment_id.clone()]
        } else {
            Vec::new()
        };
        assert_eq!(
            attachments, expected_attachments,
            "case {case:?}: expected the route for {destination} to forward to \
             {expected_attachments:?}, got {attachments:?}"
        );
    }

    // The teardown takes the routes away with the table they are in, which Amazon EC2 would
    // refuse to report anything for afterwards.
    let (status, body) = call(&router, "DeleteStack", &[member("StackName", row.stack)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: DeleteStack answered {status} with {body}"
    );
    let after = settled_stack(&router, case, row.stack).await;
    assert!(
        after.is_empty() || xml_text(&after, "StackStatus").as_deref() == Some("DELETE_COMPLETE"),
        "case {case:?}: expected the teardown to reach DELETE_COMPLETE, got {after}"
    );
    let left = reported_destinations(&router, case, &route_table_id).await;
    assert!(
        left.as_ref().is_none_or(Vec::is_empty),
        "case {case:?}: expected Amazon EC2 to report no route of {route_table_id} once the \
         stack was torn down, got {left:?}"
    );
}

/// RULE: the two routes a stack declares in ONE route table — one forwarding, one blackhole —
/// are created in Amazon EC2 and published as the pair that names each.
#[tokio::test]
async fn one_route_table_carries_the_routes_a_stack_declares() {
    the_routes_a_stack_declares_hold_in_ec2(&ROWS[0]).await;
}

/// RULE (the same rule over the other shape a declaration takes): the DEFAULT route to an
/// attachment spelled with the other of the two types, read through `Fn::GetAtt`, is created in
/// that service just the same.
#[tokio::test]
async fn the_default_route_a_stack_declares_is_created_too() {
    the_routes_a_stack_declares_hold_in_ec2(&ROWS[1]).await;
}

/// RULE (the removal half): a route the stack's own update drops is TAKEN OUT of the table in
/// Amazon EC2, while the table and the route the template still declares stay exactly as they
/// were — a route reported removed that service still held would leave the table forwarding
/// traffic no template declares.
#[tokio::test]
async fn a_route_an_update_drops_is_taken_out_of_the_table() {
    let case = "an update that drops the blackhole route";
    let stack = "transit-gateway-route-update";
    let router = router();

    let (status, body) = create_stack(&router, stack, TWO_ROUTES, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateStack answered {status} with {body}"
    );
    let settled = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&settled, "StackStatus").as_deref(),
        Some("CREATE_COMPLETE"),
        "case {case:?}: expected the deploy to complete, got {settled}"
    );
    let route_table_id = published(case, &settled, "RouteTableId");

    let (status, body) = call(
        &router,
        "UpdateStack",
        &[
            member("StackName", stack),
            member("TemplateBody", TWO_ROUTES_LESS_ONE),
        ],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: UpdateStack answered {status} with {body}"
    );
    let updated = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&updated, "StackStatus").as_deref(),
        Some("UPDATE_COMPLETE"),
        "case {case:?}: expected the update to complete, got {updated}"
    );

    let reported = reported_destinations(&router, case, &route_table_id).await;
    assert_eq!(
        reported.as_deref(),
        Some(["10.90.0.0/16".to_string()].as_slice()),
        "case {case:?}: expected Amazon EC2 to report only the route the template still \
         declares in {route_table_id}, got {reported:?}"
    );
}
