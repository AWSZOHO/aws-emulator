// SPDX-License-Identifier: CC0-1.0

//! The ASSEMBLED emulator carries a CloudFormation stack that declares an
//! `AWS::EC2::VPNConnection` beside the gateways it runs between, and the connection is CREATED
//! in Amazon EC2 itself.
//!
//! The rule under test: **a stack resource of a type an emulated service owns is created in that
//! service by that service's own create call, so the physical id the stack publishes is the
//! identifier the service minted and the resource reads back through that service's own API,
//! carrying the tags the stack propagated.** Here that is `CreateVpnConnection`: a stack that
//! reaches `CREATE_COMPLETE` leaves Amazon EC2 holding one connection between the declared
//! customer gateway and the declared Amazon-side gateway, in the one connection type that service
//! offers, settled in `available`; the stack's `Ref` hands back the `vpn-…` id that service
//! minted, so a describe BY THAT ID resolves and a describe filtered by the stack's own tag
//! selects exactly it; and the stack's deletion deletes the connection there.
//!
//! Two crates have to agree for that to hold — CloudFormation drives the phases and makes the
//! calls, Amazon EC2 owns the connection, the customer gateway and both kinds of Amazon-side
//! gateway — so the suite lives here.
//!
//! The rows differ along what the rule generalises over: which Amazon-side gateway the connection
//! terminates on (a transit gateway or a virtual private gateway), whether the connection-level
//! options are declared or left to their published defaults, and whether the declaration states
//! per-tunnel options.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use super::query_wire::{element, elements, form_encode, opt_element, outputs_of};

/// The region every request here is signed for, and so the region the stack's resources belong
/// to.
const REGION: &str = "us-east-1";

/// How long the suite is willing to wait for one stack phase to settle, and how often it looks
/// again. Generous, and it waits for the CONDITION — the stack resting in a status that is not in
/// progress — rather than for a fixed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(120);
const LOOK_AGAIN_AFTER: Duration = Duration::from_millis(50);

/// The terminal stack statuses the two phases of the round trip have to reach.
const CREATE_COMPLETE: &str = "CREATE_COMPLETE";
const DELETE_COMPLETE: &str = "DELETE_COMPLETE";

/// "The type of VPN connection (ipsec.1)" (`CreateVpnConnectionRequest$Type`) — the one type
/// Amazon EC2 offers, which is what every row declares and what every connection reports.
const CONNECTION_TYPE: &str = "ipsec.1";

/// The `VpnState` members this suite reads a connection's life by
/// (`smithy_query(query="shape",shape="VpnState")`).
const STATE_AVAILABLE: &str = "available";
const STATE_DELETED: &str = "deleted";

/// The id prefixes Amazon EC2 mints each of these resources with, which is what each type's `Ref`
/// returns.
const VPN_CONNECTION_ID_PREFIX: &str = "vpn-";
const CUSTOMER_GATEWAY_ID_PREFIX: &str = "cgw-";

/// The key of the stack-level tag each row is created with, which CloudFormation propagates to
/// every taggable resource of the stack — the filter a client then narrows Amazon EC2's own
/// describe by (`DescribeVpnConnectionsRequest$Filters` documents `tag:<key>`).
const STACK_TAG_KEY: &str = "suite";

/// The emulator with the two services this suite exercises, mounted on ONE engine exactly as
/// `core/router/src/lib.rs` mounts them.
fn build_router() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(
        service_com_amazonaws_cloudformation_cloudformation::EmulatedService::new(Arc::clone(
            &engine,
        )),
    );
    router.register_service(service_com_amazonaws_ec2_amazonec2::EmulatedService::new(
        engine,
    ));
    router
}

/// A SigV4 `Authorization` header whose credential scope names `service`, which is what routes the
/// request. The signature is never checked: request authentication is off.
fn authorization(service: &str) -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIAIOSFODNN7EXAMPLE/20260101/{REGION}/{service}/aws4_request, \
         SignedHeaders=host, Signature=0000000000000000000000000000000000000000000000000000000000000000"
    )
}

/// Call one action over a query-protocol wire of `service`, with `version` as that service's own
/// API version.
async fn query(
    router: &MultiServiceRouter,
    service: &str,
    version: &str,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    let mut body = format!("Action={action}&Version={version}");
    for (key, value) in members {
        body.push('&');
        body.push_str(&form_encode(key));
        body.push('=');
        body.push_str(&form_encode(value));
    }
    let request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("{service}.{REGION}.amazonaws.com"))
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(service))
        .body(Bytes::from(body))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    (status, String::from_utf8_lossy(response.body()).to_string())
}

/// Call one CloudFormation action over its awsQuery wire.
async fn cloudformation(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(router, "cloudformation", "2010-05-15", action, members).await
}

/// Call one Amazon EC2 action over its own ec2Query wire — the service that OWNS the connection,
/// asked directly so what the stack claims is checked against that service's own answer.
async fn ec2(
    router: &MultiServiceRouter,
    action: &str,
    members: &[(&str, &str)],
) -> (u16, String) {
    query(router, "ec2", "2016-11-15", action, members).await
}

/// The `DescribeStacks` body once the stack rests in a status that is not in progress, or the last
/// one read when the deadline passes. The stack is addressed by the id `CreateStack` answered, the
/// only name a stack keeps through its own deletion.
async fn settled_stack(router: &MultiServiceRouter, case: &str, stack_id: &str) -> String {
    let deadline = Instant::now() + SETTLE_DEADLINE;
    loop {
        let (status, body) =
            cloudformation(router, "DescribeStacks", &[("StackName", stack_id)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DescribeStacks, got {status} with body {body}"
        );
        let settled = opt_element(&body, "StackStatus")
            .is_some_and(|stack_status| !stack_status.ends_with("_IN_PROGRESS"));
        if settled || Instant::now() >= deadline {
            return body;
        }
        tokio::time::sleep(LOOK_AGAIN_AFTER).await;
    }
}

/// The status the stack settled in, asserted to be `expected`, with the stack's own events quoted
/// when it is not: that is where the per-resource failure reason lives.
async fn settles_in(
    router: &MultiServiceRouter,
    case: &str,
    phase: &str,
    stack_id: &str,
    expected: &str,
) -> String {
    let body = settled_stack(router, case, stack_id).await;
    let reported = opt_element(&body, "StackStatus");
    if reported.as_deref() != Some(expected) {
        let (_, events) =
            cloudformation(router, "DescribeStackEvents", &[("StackName", stack_id)]).await;
        panic!(
            "case {case:?}: expected the {phase} to settle in {expected}, got {reported:?} in \
             {body} with the events {events}"
        );
    }
    body
}

/// The `Outputs` of a settled stack, as the key-to-value map a client reads them as.
fn published(body: &str, case: &str, key: &str) -> String {
    outputs_of(body)
        .get(key)
        .unwrap_or_else(|| panic!("case {case:?}: no {key} output in {body}"))
        .clone()
}

/// What Amazon EC2 answers for the connections carrying this row's stack tag: the describe
/// narrowed by the `tag:<key>` filter that service documents for a VPN connection.
async fn connections_tagged(router: &MultiServiceRouter, stack_name: &str) -> (u16, String) {
    ec2(
        router,
        "DescribeVpnConnections",
        &[
            ("Filter.1.Name", &format!("tag:{STACK_TAG_KEY}")),
            ("Filter.1.Value.1", stack_name),
        ],
    )
    .await
}

/// What that service answers for one connection named BY ITS ID — the value the stack published,
/// which has to be an id that service knows the connection by.
async fn connection_by_id(router: &MultiServiceRouter, vpn_connection_id: &str) -> (u16, String) {
    ec2(
        router,
        "DescribeVpnConnections",
        &[("VpnConnectionId.1", vpn_connection_id)],
    )
    .await
}

/// Which Amazon-side gateway a row's connection terminates on: the two the API offers, and only
/// one of which a request may name ("you must specify either `VpnGatewayId` or
/// `TransitGatewayId`, but not both").
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum AmazonSide {
    TransitGateway,
    VpnGateway,
}

/// One row of the table.
struct Row {
    case: &'static str,
    stack_name: &'static str,
    amazon_side: AmazonSide,
    /// "For devices that support BGP, the customer gateway's BGP ASN"
    /// (`CreateCustomerGatewayRequest$BgpAsn`).
    bgp_asn: u32,
    /// The internet-routable address of the customer gateway's outside interface.
    ip_address: &'static str,
    /// Whether the declaration states `StaticRoutesOnly`, which travels as the create's own
    /// `Options.StaticRoutesOnly`; `None` leaves the option at the default its documentation
    /// publishes (`false`).
    static_routes_only: Option<bool>,
    /// The per-tunnel options one tunnel is declared with, as the `(PreSharedKey,
    /// TunnelInsideCidr)` pair a `VpnTunnelOptionsSpecifications` entry states; `None` for a
    /// declaration that names none and lets that service mint both.
    tunnel: Option<(&'static str, &'static str)>,
}

/// The connections the rule is written against. They differ along the Amazon-side gateway, the
/// customer gateway's ASN and address, whether the connection-level option is declared, and
/// whether per-tunnel options are stated.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a transit gateway connection with every option defaulted",
            stack_name: "vpn-connection-over-a-transit-gateway",
            amazon_side: AmazonSide::TransitGateway,
            bgp_asn: 65_000,
            ip_address: "203.0.113.1",
            static_routes_only: None,
            tunnel: None,
        },
        Row {
            case: "a virtual private gateway connection with static routes and one declared tunnel",
            stack_name: "vpn-connection-over-a-vpn-gateway",
            amazon_side: AmazonSide::VpnGateway,
            bgp_asn: 64_512,
            ip_address: "198.51.100.7",
            static_routes_only: Some(true),
            tunnel: Some(("presharedkey1", "169.254.100.0/30")),
        },
    ]
}

/// The template one row deploys: the customer gateway the connection terminates at, the
/// Amazon-side gateway it runs to, and the connection itself, with every identifier published as
/// an output.
fn template(row: &Row) -> String {
    let mut connection = json!({
        "Type": CONNECTION_TYPE,
        "CustomerGatewayId": {"Ref": "Cgw"},
    });
    match row.amazon_side {
        AmazonSide::TransitGateway => {
            connection["TransitGatewayId"] = json!({"Ref": "AmazonSide"});
        }
        AmazonSide::VpnGateway => {
            connection["VpnGatewayId"] = json!({"Ref": "AmazonSide"});
        }
    }
    if let Some(static_routes_only) = row.static_routes_only {
        connection["StaticRoutesOnly"] = json!(static_routes_only);
    }
    if let Some((pre_shared_key, inside_cidr)) = row.tunnel {
        connection["VpnTunnelOptionsSpecifications"] = json!([{
            "PreSharedKey": pre_shared_key,
            "TunnelInsideCidr": inside_cidr,
        }]);
    }
    let amazon_side = match row.amazon_side {
        AmazonSide::TransitGateway => json!({
            "Type": "AWS::EC2::TransitGateway",
            "Properties": {"Description": "the Amazon side of the suite's VPN"},
        }),
        AmazonSide::VpnGateway => json!({
            "Type": "AWS::EC2::VPNGateway",
            "Properties": {"Type": CONNECTION_TYPE},
        }),
    };

    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {
            "AmazonSide": amazon_side,
            "Cgw": {
                "Type": "AWS::EC2::CustomerGateway",
                "Properties": {
                    "Type": CONNECTION_TYPE,
                    "BgpAsn": row.bgp_asn,
                    "IpAddress": row.ip_address,
                },
            },
            "VpnConn": {"Type": "AWS::EC2::VPNConnection", "Properties": connection},
        },
        "Outputs": {
            "VpnConnId": {"Value": {"Ref": "VpnConn"}},
            "CgwId": {"Value": {"Ref": "Cgw"}},
            "AmazonSideId": {"Value": {"Ref": "AmazonSide"}},
        },
    })
    .to_string()
}

/// The round trip: the create settles in `CREATE_COMPLETE` publishing the `vpn-…` id Amazon EC2
/// minted, that service reports exactly one connection for the stack's own tag — between the
/// declared gateways, of the one connection type, settled `available` — the published id resolves
/// on a describe by id, and the stack's deletion leaves that service reporting the connection
/// deleted.
#[tokio::test]
async fn a_declared_vpn_connection_is_created_in_amazon_ec2() {
    for row in rows() {
        let case = row.case;
        let router = build_router();

        // ---- create ----------------------------------------------------------------------
        let (status, created) = cloudformation(
            &router,
            "CreateStack",
            &[
                ("StackName", row.stack_name),
                ("TemplateBody", &template(&row)),
                ("Tags.member.1.Key", STACK_TAG_KEY),
                ("Tags.member.1.Value", row.stack_name),
            ],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from CreateStack, got {status} with body {created}"
        );
        let stack_id = element(&created, "StackId");

        let settled = settles_in(&router, case, "create", &stack_id, CREATE_COMPLETE).await;
        let vpn_connection_id = published(&settled, case, "VpnConnId");
        let customer_gateway_id = published(&settled, case, "CgwId");
        let amazon_side_id = published(&settled, case, "AmazonSideId");
        assert!(
            vpn_connection_id.starts_with(VPN_CONNECTION_ID_PREFIX),
            "case {case:?}: expected the id Amazon EC2 mints a VPN connection with, got \
             {vpn_connection_id:?}"
        );
        assert!(
            customer_gateway_id.starts_with(CUSTOMER_GATEWAY_ID_PREFIX),
            "case {case:?}: expected the id Amazon EC2 mints a customer gateway with, got \
             {customer_gateway_id:?}"
        );

        // ---- the read-back, against the owning service's own report -----------------------
        let (status, tagged) = connections_tagged(&router, row.stack_name).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from the tag-filtered describe, got {status} with \
             body {tagged}"
        );
        assert_eq!(
            elements(&tagged, "vpnConnectionId"),
            vec![vpn_connection_id.clone()],
            "case {case:?}: expected the stack's tag to select exactly the connection the stack \
             published, got {tagged}"
        );
        assert_eq!(
            elements(&tagged, "customerGatewayId"),
            vec![customer_gateway_id.clone()],
            "case {case:?}: expected the connection to terminate at the declared customer \
             gateway, got {tagged}"
        );
        let gateway_member = match row.amazon_side {
            AmazonSide::TransitGateway => "transitGatewayId",
            AmazonSide::VpnGateway => "vpnGatewayId",
        };
        assert_eq!(
            elements(&tagged, gateway_member),
            vec![amazon_side_id.clone()],
            "case {case:?}: expected the connection to run to the declared {gateway_member}, got \
             {tagged}"
        );
        assert_eq!(
            elements(&tagged, "type"),
            vec![CONNECTION_TYPE.to_string()],
            "case {case:?}: expected the one connection type that service offers, got {tagged}"
        );
        assert_eq!(
            elements(&tagged, "state"),
            vec![STATE_AVAILABLE.to_string()],
            "case {case:?}: expected the connection to have settled available, got {tagged}"
        );
        assert_eq!(
            elements(&tagged, "staticRoutesOnly"),
            vec![row.static_routes_only.unwrap_or(false).to_string()],
            "case {case:?}: expected the connection-level option in force, got {tagged}"
        );
        if let Some((_, inside_cidr)) = row.tunnel {
            assert!(
                elements(&tagged, "tunnelInsideCidr").contains(&inside_cidr.to_string()),
                "case {case:?}: expected the declared tunnel's inside block to be in force, got \
                 {tagged}"
            );
        }

        // The id the stack published is one that service knows the connection by, which is what a
        // later call naming it depends on.
        let (status, by_id) = connection_by_id(&router, &vpn_connection_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the published id to resolve in Amazon EC2, got {status} with \
             body {by_id}"
        );
        assert_eq!(
            elements(&by_id, "vpnConnectionId"),
            vec![vpn_connection_id.clone()],
            "case {case:?}: expected the describe by id to report that connection, got {by_id}"
        );

        // ---- the teardown -----------------------------------------------------------------
        let (status, deleted) =
            cloudformation(&router, "DeleteStack", &[("StackName", &stack_id)]).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteStack, got {status} with body {deleted}"
        );
        settles_in(&router, case, "delete", &stack_id, DELETE_COMPLETE).await;

        let (status, after) = connection_by_id(&router, &vpn_connection_id).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected Amazon EC2 to report the connection after the teardown, got \
             {status} with body {after}"
        );
        assert_eq!(
            elements(&after, "state"),
            vec![STATE_DELETED.to_string()],
            "case {case:?}: expected the stack's deletion to have deleted the connection in \
             Amazon EC2, got {after}"
        );
    }
}

/// The TEMPLATE each row deploys names the type under test and the gateway its row asked for, so a
/// row cannot silently stop declaring the connection the assertions are about. Read off the
/// document rather than restated, which is what makes it a check on the template builder.
#[test]
fn every_row_declares_the_connection_and_its_two_gateways() {
    for row in rows() {
        let case = row.case;
        let declared: Value = serde_json::from_str(&template(&row)).expect("a JSON template");
        let resources = &declared["Resources"];
        assert_eq!(
            resources["VpnConn"]["Type"].as_str(),
            Some("AWS::EC2::VPNConnection"),
            "case {case:?}: expected the row to declare the connection, got {resources}"
        );
        let connection = &resources["VpnConn"]["Properties"];
        let (named, absent) = match row.amazon_side {
            AmazonSide::TransitGateway => ("TransitGatewayId", "VpnGatewayId"),
            AmazonSide::VpnGateway => ("VpnGatewayId", "TransitGatewayId"),
        };
        assert_eq!(
            connection[named]["Ref"].as_str(),
            Some("AmazonSide"),
            "case {case:?}: expected the connection to name the row's {named}, got {connection}"
        );
        assert!(
            connection.get(absent).is_none(),
            "case {case:?}: expected only one Amazon-side gateway to be named, got {connection}"
        );
    }
}
