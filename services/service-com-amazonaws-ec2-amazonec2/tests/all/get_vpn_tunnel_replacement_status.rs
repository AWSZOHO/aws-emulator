// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `GetVpnTunnelReplacementStatus`, and for the `ReplaceVpnTunnel` that
//! applies the maintenance it reports, driven over the wire the service actually speaks:
//! `ec2Query`, an `application/x-www-form-urlencoded` POST whose body carries `Action=…`,
//! answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rules under test:
//!
//! 1. THE REPORT IS READ OFF THE CONNECTION AND THE TUNNEL THE STORE HOLDS: the connection's own
//!    id, the customer gateway device it runs to, whichever Amazon-side gateway it terminates on
//!    — a virtual private gateway or a transit gateway, never both — and the outside address of
//!    the tunnel the request named, which is that tunnel's own and not the connection's other
//!    one. Every one of them is what `DescribeVpnConnections` reports for the same connection.
//! 2. MAINTENANCE IS REPORTED ONLY WHERE SOMETHING APPLIED IT: nothing here plans maintenance, so
//!    every tunnel reports no maintenance waiting and no instant one would be applied at, and a
//!    tunnel nothing has replaced reports no maintenance applied either. A `ReplaceVpnTunnel`
//!    applies maintenance to the ONE tunnel it names: that tunnel reports the instant from then
//!    on, the connection's other tunnel is untouched, a replacement of the same tunnel again
//!    reports no earlier instant, and the tunnel's options are exactly as they were.
//! 3. A REQUEST THAT NAMES NO TUNNEL OF A CONNECTION IS REFUSED, not answered with a report: an
//!    id the account holds no connection for, an outside address that is another connection's,
//!    nothing's, or no address at all, and an empty field in either member. A connection whose
//!    tunnels are being torn down has no tunnel endpoint left to REPLACE, while the report about
//!    it is still answered.
//! 4. THE REPORT CHANGES NOTHING: two calls report the same thing, the connection reads back
//!    through `DescribeVpnConnections` as it did, and `DryRun` reports the outcome of either
//!    operation without reporting details or applying maintenance.
//!
//! Each table row is a distinct input along what those rules generalise over: which Amazon-side
//! gateway the connection terminates on, which of its two tunnels the request names, which
//! address family the tunnels process, how many times a tunnel is replaced, and which form the
//! value that names no tunnel takes.

use std::collections::BTreeMap;

use ec2::state::{
    DRY_RUN_OPERATION, INCORRECT_STATE, INVALID_PARAMETER_VALUE, INVALID_VPN_CONNECTION_ID,
    MISSING_PARAMETER, PENDING_MAINTENANCE_NOT_AVAILABLE,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{as_timestamp, call, element, error_code, error_message};
use super::wire::{Param, child, child_text, document, param, set_items};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The BGP ASN of the customer gateway device every connection here runs to, inside the range
/// `CreateCustomerGatewayRequest$BgpAsn` publishes.
const CUSTOMER_GATEWAY_BGP_ASN: &str = "65001";

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn invoke(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// The text of the first element named `name` anywhere in `body`.
fn first_text(case: &str, body: &str, name: &str) -> String {
    let parsed = document(case, body);
    parsed
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == name)
        .and_then(|node| node.text().map(str::to_string))
        .unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// One create of another resource this suite needs, requiring success, answering the id it
/// reported under `id_member`.
async fn create_resource(
    case: &str,
    router: &MultiServiceRouter,
    action: &str,
    params: &[Param],
    id_member: &str,
) -> String {
    let (status, body) = invoke(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    first_text(case, &body, id_member)
}

/// How many connections this suite has created, so each one runs to a customer gateway device of
/// its own: a create naming a pair of gateways a connection already runs between is answered with
/// THAT connection ("this is an idempotent operation", `CreateVpnConnection`), which would hand
/// two rows one connection.
static CREATED: ::std::sync::atomic::AtomicUsize = ::std::sync::atomic::AtomicUsize::new(0);

/// The outside address of the next customer gateway device. It comes from the documentation range
/// `TEST-NET-3` (RFC 5737), so no row names a routable address.
fn next_customer_gateway_address() -> String {
    let index = CREATED.fetch_add(1, ::std::sync::atomic::Ordering::Relaxed);
    format!("203.0.113.{}", 1 + index % 250)
}

/// Which Amazon-side gateway a connection terminates on: "the ID of the virtual private gateway"
/// or "the ID of the transit gateway" (`CreateVpnConnectionRequest$VpnGatewayId`,
/// `$TransitGatewayId`), one connection having exactly one of the two.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AmazonSide {
    VirtualPrivateGateway,
    TransitGateway,
}

/// A Site-to-Site VPN connection of this account, as the create reported it.
#[derive(Debug, Clone)]
struct Connection {
    /// The connection's own id.
    vpn_connection_id: String,
    /// The device at the customer end.
    customer_gateway_id: String,
    /// The virtual private gateway it terminates on, for a connection that terminates on one.
    vpn_gateway_id: Option<String>,
    /// The transit gateway it terminates on, for a connection that terminates on one.
    transit_gateway_id: Option<String>,
    /// The outside addresses of its two tunnels, in the order the create reported them.
    tunnels: Vec<String>,
}

/// One `CreateVpnConnection` terminating on `amazon_side` and carrying the extra fields `extra`,
/// requiring success.
async fn create_connection(
    case: &str,
    router: &MultiServiceRouter,
    amazon_side: AmazonSide,
    extra: &[Param],
) -> Connection {
    let customer_gateway_id = create_resource(
        case,
        router,
        "CreateCustomerGateway",
        &[
            param("Type", ec2::state::GATEWAY_TYPE_IPSEC_1),
            param("IpAddress", &next_customer_gateway_address()),
            param("BgpAsn", CUSTOMER_GATEWAY_BGP_ASN),
        ],
        "customerGatewayId",
    )
    .await;
    let mut params = vec![
        param("CustomerGatewayId", &customer_gateway_id),
        param("Type", ec2::state::GATEWAY_TYPE_IPSEC_1),
    ];
    let (vpn_gateway_id, transit_gateway_id) = match amazon_side {
        AmazonSide::VirtualPrivateGateway => {
            let vpn_gateway_id = create_resource(
                case,
                router,
                "CreateVpnGateway",
                &[param("Type", ec2::state::GATEWAY_TYPE_IPSEC_1)],
                "vpnGatewayId",
            )
            .await;
            params.push(param("VpnGatewayId", &vpn_gateway_id));
            (Some(vpn_gateway_id), None)
        }
        AmazonSide::TransitGateway => {
            let transit_gateway_id =
                create_resource(case, router, "CreateTransitGateway", &[], "transitGatewayId")
                    .await;
            params.push(param("TransitGatewayId", &transit_gateway_id));
            (None, Some(transit_gateway_id))
        }
    };
    params.extend(extra.iter().cloned());
    let (status, body) = invoke(router, "CreateVpnConnection", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from CreateVpnConnection, got {status} with body {body}"
    );
    let vpn_connection_id = first_text(case, &body, "vpnConnectionId");
    let tunnels = tunnel_addresses(case, &body);
    assert_eq!(
        tunnels.len(),
        2,
        "case {case:?}: a Site-to-Site VPN connection is brought up with two tunnels, got \
         {tunnels:?} from {body}"
    );
    Connection {
        vpn_connection_id,
        customer_gateway_id,
        vpn_gateway_id,
        transit_gateway_id,
        tunnels,
    }
}

/// The connection element of a body that carries one.
fn connection_node<'a, 'i>(
    case: &str,
    parsed: &'a roxmltree::Document<'i>,
) -> roxmltree::Node<'a, 'i> {
    parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "vpnConnectionId").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no VPN connection in the body"))
}

/// The `<item>`s of the tunnel options of the connection a body carries — "the tunnel options for
/// the VPN connection" (`VpnConnectionOptions$TunnelOptions`), one per tunnel.
fn tunnel_items<'a, 'i>(
    case: &str,
    parsed: &'a roxmltree::Document<'i>,
) -> Vec<roxmltree::Node<'a, 'i>> {
    child(connection_node(case, parsed), "options")
        .map(|options| set_items(options, "tunnelOptionSet"))
        .unwrap_or_default()
}

/// The outside addresses of the tunnels a body's connection was brought up with, in document
/// order.
fn tunnel_addresses(case: &str, body: &str) -> Vec<String> {
    let parsed = document(case, body);
    tunnel_items(case, &parsed)
        .into_iter()
        .map(|item| child_text(item, "outsideIpAddress").unwrap_or_default())
        .collect()
}

/// Every member of one element, by member name — the one way this suite compares a tunnel's
/// options before and after a call.
fn members(node: roxmltree::Node<'_, '_>) -> BTreeMap<String, String> {
    node.children()
        .filter(roxmltree::Node::is_element)
        .map(|member| {
            (
                member.tag_name().name().to_string(),
                member.text().unwrap_or_default().to_string(),
            )
        })
        .collect()
}

/// The options the tunnel of `body`'s connection addressed `address` is running with.
fn tunnel_view(case: &str, body: &str, address: &str) -> BTreeMap<String, String> {
    let parsed = document(case, body);
    let item = tunnel_items(case, &parsed)
        .into_iter()
        .find(|item| child_text(*item, "outsideIpAddress").as_deref() == Some(address))
        .unwrap_or_else(|| panic!("case {case:?}: no tunnel at {address} in {body}"));
    members(item)
}

/// The connection as `DescribeVpnConnections` reports it, requiring success.
async fn described(case: &str, router: &MultiServiceRouter, vpn_connection_id: &str) -> String {
    let (status, body) = invoke(
        router,
        "DescribeVpnConnections",
        &[param("VpnConnectionId.1", vpn_connection_id)],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeVpnConnections, got {status} with body \
         {body}"
    );
    body
}

/// One `GetVpnTunnelReplacementStatus` call, as its HTTP status and XML body.
async fn get_replacement_status(
    router: &MultiServiceRouter,
    vpn_connection_id: &str,
    vpn_tunnel_outside_ip_address: &str,
    extra: &[Param],
) -> (u16, String) {
    let mut params = vec![
        param("VpnConnectionId", vpn_connection_id),
        param("VpnTunnelOutsideIpAddress", vpn_tunnel_outside_ip_address),
    ];
    params.extend(extra.iter().cloned());
    invoke(router, "GetVpnTunnelReplacementStatus", &params).await
}

/// One `ReplaceVpnTunnel` call, as its HTTP status and XML body.
async fn replace_tunnel(
    router: &MultiServiceRouter,
    vpn_connection_id: &str,
    vpn_tunnel_outside_ip_address: &str,
    extra: &[Param],
) -> (u16, String) {
    let mut params = vec![
        param("VpnConnectionId", vpn_connection_id),
        param("VpnTunnelOutsideIpAddress", vpn_tunnel_outside_ip_address),
    ];
    params.extend(extra.iter().cloned());
    invoke(router, "ReplaceVpnTunnel", &params).await
}

/// One `ReplaceVpnTunnel` that must be confirmed.
async fn replace_tunnel_ok(
    case: &str,
    router: &MultiServiceRouter,
    vpn_connection_id: &str,
    address: &str,
) {
    let (status, body) = replace_tunnel(router, vpn_connection_id, address, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from ReplaceVpnTunnel for {address}, got {status} with \
         body {body}"
    );
    let confirmation = element(&body, "return");
    assert_eq!(
        confirmation.as_deref(),
        Some("true"),
        "case {case:?}: a replacement that was carried out is confirmed, got {body}"
    );
}

/// What one tunnel reports about itself and the maintenance of its endpoint.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Report {
    vpn_connection_id: Option<String>,
    customer_gateway_id: Option<String>,
    vpn_gateway_id: Option<String>,
    transit_gateway_id: Option<String>,
    outside_ip_address: Option<String>,
    pending_maintenance: Option<String>,
    maintenance_auto_applied_after: Option<String>,
    last_maintenance_applied: Option<String>,
}

/// The report for one tunnel, requiring success.
async fn report_of(
    case: &str,
    router: &MultiServiceRouter,
    vpn_connection_id: &str,
    address: &str,
) -> Report {
    let (status, body) = get_replacement_status(router, vpn_connection_id, address, &[]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetVpnTunnelReplacementStatus for {address}, got \
         {status} with body {body}"
    );
    let parsed = document(case, &body);
    let details = parsed
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "maintenanceDetails")
        .unwrap_or_else(|| panic!("case {case:?}: no <maintenanceDetails> in {body}"));
    Report {
        vpn_connection_id: element(&body, "vpnConnectionId"),
        customer_gateway_id: element(&body, "customerGatewayId"),
        vpn_gateway_id: element(&body, "vpnGatewayId"),
        transit_gateway_id: element(&body, "transitGatewayId"),
        outside_ip_address: element(&body, "vpnTunnelOutsideIpAddress"),
        pending_maintenance: child_text(details, "pendingMaintenance"),
        maintenance_auto_applied_after: child_text(details, "maintenanceAutoAppliedAfter"),
        last_maintenance_applied: child_text(details, "lastMaintenanceApplied"),
    }
}

/// The instant a reported timestamp names, as the seconds it is, failing the case when the member
/// is missing or is not a timestamp.
fn reported_instant(case: &str, member: &str, value: &Option<String>) -> f64 {
    let text = value
        .as_deref()
        .unwrap_or_else(|| panic!("case {case:?}: expected a {member}, got none"));
    as_timestamp(text)
        .unwrap_or_else(|| panic!("case {case:?}: {member} {text:?} is not a timestamp"))
}

// ---------------------------------------------------------------------------
// RULE 1: the report is read off the connection and the tunnel the store holds
// ---------------------------------------------------------------------------

/// One row of the identity table: how the connection was brought up, and which of its two tunnels
/// the request names.
struct IdentityCase {
    /// What makes this row a different input.
    case: &'static str,
    /// The Amazon-side gateway the connection terminates on.
    amazon_side: AmazonSide,
    /// The extra `CreateVpnConnection` fields.
    extra: Vec<Param>,
    /// Which of the connection's two tunnels the request names.
    tunnel_index: usize,
}

/// The rows: each Amazon-side gateway a connection can terminate on, each of the two tunnels of
/// one connection, and tunnels that process IPv6 traffic rather than IPv4.
fn identity_cases() -> Vec<IdentityCase> {
    vec![
        IdentityCase {
            case: "a connection to a virtual private gateway, its first tunnel",
            amazon_side: AmazonSide::VirtualPrivateGateway,
            extra: Vec::new(),
            tunnel_index: 0,
        },
        IdentityCase {
            case: "a connection to a virtual private gateway, its second tunnel",
            amazon_side: AmazonSide::VirtualPrivateGateway,
            extra: Vec::new(),
            tunnel_index: 1,
        },
        IdentityCase {
            case: "a connection to a transit gateway, its first tunnel",
            amazon_side: AmazonSide::TransitGateway,
            extra: Vec::new(),
            tunnel_index: 0,
        },
        IdentityCase {
            case: "a connection to a transit gateway, its second tunnel",
            amazon_side: AmazonSide::TransitGateway,
            extra: Vec::new(),
            tunnel_index: 1,
        },
        IdentityCase {
            case: "a connection whose tunnels process IPv6 traffic",
            amazon_side: AmazonSide::VirtualPrivateGateway,
            extra: vec![param(
                "Options.TunnelInsideIpVersion",
                ec2::state::TUNNEL_INSIDE_IP_VERSION_IPV6,
            )],
            tunnel_index: 1,
        },
        IdentityCase {
            case: "a connection carrying only static routes, its first tunnel",
            amazon_side: AmazonSide::VirtualPrivateGateway,
            extra: vec![param("Options.StaticRoutesOnly", "true")],
            tunnel_index: 0,
        },
    ]
}

#[tokio::test]
async fn the_report_names_the_tunnel_and_the_connection_the_store_holds() {
    for IdentityCase {
        case,
        amazon_side,
        extra,
        tunnel_index,
    } in identity_cases()
    {
        let (router, _engine) = super::ec2_query::emulator();
        let connection = create_connection(case, &router, amazon_side, &extra).await;
        let address = connection.tunnels[tunnel_index].clone();
        let other = connection.tunnels[1 - tunnel_index].clone();

        let report = report_of(case, &router, &connection.vpn_connection_id, &address).await;
        assert_eq!(
            report.vpn_connection_id.as_deref(),
            Some(connection.vpn_connection_id.as_str()),
            "case {case:?}: the report is about the connection the request named, got {report:?}"
        );
        assert_eq!(
            report.customer_gateway_id.as_deref(),
            Some(connection.customer_gateway_id.as_str()),
            "case {case:?}: the report names the device at the customer end, got {report:?}"
        );
        assert_eq!(
            report.vpn_gateway_id, connection.vpn_gateway_id,
            "case {case:?}: the report names the virtual private gateway the connection \
             terminates on, got {report:?}"
        );
        assert_eq!(
            report.transit_gateway_id, connection.transit_gateway_id,
            "case {case:?}: the report names the transit gateway the connection terminates on, \
             got {report:?}"
        );
        assert_eq!(
            report.outside_ip_address.as_deref(),
            Some(address.as_str()),
            "case {case:?}: the report is about the tunnel at {address}, got {report:?}"
        );
        assert_ne!(
            report.outside_ip_address.as_deref(),
            Some(other.as_str()),
            "case {case:?}: the report must not be about the connection's other tunnel, got \
             {report:?}"
        );

        // Every id in it is what the account's own record of the connection reports.
        let body = described(case, &router, &connection.vpn_connection_id).await;
        for member in [
            "vpnConnectionId",
            "customerGatewayId",
            "vpnGatewayId",
            "transitGatewayId",
        ] {
            let parsed = document(case, &body);
            let held = child_text(connection_node(case, &parsed), member);
            let reported = match member {
                "vpnConnectionId" => report.vpn_connection_id.clone(),
                "customerGatewayId" => report.customer_gateway_id.clone(),
                "vpnGatewayId" => report.vpn_gateway_id.clone(),
                _ => report.transit_gateway_id.clone(),
            };
            assert_eq!(
                reported, held,
                "case {case:?}: the report's {member} must be the one \
                 DescribeVpnConnections reports, got {reported:?} against {held:?}"
            );
        }
        assert!(
            tunnel_addresses(case, &body).contains(&address),
            "case {case:?}: the address the report names must be a tunnel the connection holds, \
             got {body}"
        );
    }
}

// ---------------------------------------------------------------------------
// RULE 2: maintenance is reported only where something applied it
// ---------------------------------------------------------------------------

#[tokio::test]
async fn a_tunnel_reports_the_maintenance_applied_to_it_and_no_other() {
    let case = "two tunnels of one connection, replaced one at a time";
    let (router, _engine) = super::ec2_query::emulator();
    let connection = create_connection(
        case,
        &router,
        AmazonSide::VirtualPrivateGateway,
        &[],
    )
    .await;
    let [first, second] = [
        connection.tunnels[0].clone(),
        connection.tunnels[1].clone(),
    ];
    let id = connection.vpn_connection_id.as_str();

    // Nothing here plans maintenance, so neither tunnel has any waiting for it, and neither has
    // had any applied.
    for address in [&first, &second] {
        let report = report_of(case, &router, id, address).await;
        assert_eq!(
            report.pending_maintenance.as_deref(),
            Some(PENDING_MAINTENANCE_NOT_AVAILABLE),
            "case {case:?}: no maintenance is waiting for the tunnel at {address}, got {report:?}"
        );
        assert_eq!(
            report.maintenance_auto_applied_after, None,
            "case {case:?}: a tunnel with no maintenance waiting has no instant one would be \
             applied at, got {report:?}"
        );
        assert_eq!(
            report.last_maintenance_applied, None,
            "case {case:?}: nothing has applied maintenance to the tunnel at {address}, got \
             {report:?}"
        );
    }

    // The options the first tunnel is running with, so the replacement can be shown to move
    // nothing but the maintenance it applies.
    let before = described(case, &router, id).await;
    let options_before = tunnel_view(case, &before, &first);

    replace_tunnel_ok(case, &router, id, &first).await;

    let replaced = report_of(case, &router, id, &first).await;
    let applied = reported_instant(case, "lastMaintenanceApplied", &replaced.last_maintenance_applied);
    assert_eq!(
        replaced.pending_maintenance.as_deref(),
        Some(PENDING_MAINTENANCE_NOT_AVAILABLE),
        "case {case:?}: applying maintenance leaves none waiting, got {replaced:?}"
    );
    assert_eq!(
        replaced.maintenance_auto_applied_after, None,
        "case {case:?}: with no maintenance waiting there is no instant one would be applied at, \
         got {replaced:?}"
    );

    // The connection's OTHER tunnel is untouched: maintenance was applied to the one tunnel the
    // request named.
    let untouched = report_of(case, &router, id, &second).await;
    assert_eq!(
        untouched.last_maintenance_applied, None,
        "case {case:?}: the tunnel at {second} was not the one replaced, got {untouched:?}"
    );

    // Reading again reports the same instant: the report is of a stored fact, not of the read.
    let again = report_of(case, &router, id, &first).await;
    assert_eq!(
        again, replaced,
        "case {case:?}: two reads of one tunnel report the same maintenance, got {again:?} after \
         {replaced:?}"
    );

    // And the tunnel is running with exactly the options it was.
    let after = described(case, &router, id).await;
    assert_eq!(
        tunnel_view(case, &after, &first),
        options_before,
        "case {case:?}: a replacement moves the tunnel's maintenance and nothing else"
    );

    // The other tunnel, replaced in its turn: each tunnel carries its own.
    replace_tunnel_ok(case, &router, id, &second).await;
    let second_report = report_of(case, &router, id, &second).await;
    let second_applied = reported_instant(
        case,
        "lastMaintenanceApplied",
        &second_report.last_maintenance_applied,
    );
    assert!(
        second_applied >= applied,
        "case {case:?}: the second tunnel was replaced after the first, got {second_applied} \
         against {applied}"
    );

    // Replacing the same tunnel AGAIN reports the LAST maintenance applied to it, never an
    // earlier one.
    replace_tunnel_ok(case, &router, id, &first).await;
    let twice = report_of(case, &router, id, &first).await;
    let reapplied = reported_instant(case, "lastMaintenanceApplied", &twice.last_maintenance_applied);
    assert!(
        reapplied >= applied,
        "case {case:?}: the instant reported must be the last maintenance applied, got \
         {reapplied} against {applied}"
    );
}

// ---------------------------------------------------------------------------
// RULE 3: what the operations refuse
// ---------------------------------------------------------------------------

/// One row of the refusal table: the two members as the request sends them, and the EC2 code it
/// must be refused with.
struct RefusalCase {
    /// What makes this row a different input.
    case: &'static str,
    /// `VpnConnectionId` as the request sends it — the held connection's id when `None`.
    vpn_connection_id: Option<&'static str>,
    /// `VpnTunnelOutsideIpAddress` as the request sends it — the held tunnel's address when
    /// `None`.
    outside_ip_address: Option<&'static str>,
    /// The `<Code>` EC2 answers.
    code: &'static str,
}

/// The rows: every form a value that names no tunnel of a connection of the account can take, in
/// either member, plus the empty field in each, which names nothing at all.
fn refusal_cases() -> Vec<RefusalCase> {
    vec![
        RefusalCase {
            case: "a long-form connection id nothing holds",
            vpn_connection_id: Some("vpn-0ffffffffffffffff"),
            outside_ip_address: None,
            code: INVALID_VPN_CONNECTION_ID,
        },
        RefusalCase {
            case: "a short-form connection id nothing holds",
            vpn_connection_id: Some("vpn-0abcd123"),
            outside_ip_address: None,
            code: INVALID_VPN_CONNECTION_ID,
        },
        RefusalCase {
            case: "a connection id of another resource kind",
            vpn_connection_id: Some("vgw-0123456789abcdef0"),
            outside_ip_address: None,
            code: INVALID_VPN_CONNECTION_ID,
        },
        RefusalCase {
            case: "an empty connection id",
            vpn_connection_id: Some(""),
            outside_ip_address: None,
            code: MISSING_PARAMETER,
        },
        RefusalCase {
            case: "an outside address no tunnel of the account has",
            vpn_connection_id: None,
            outside_ip_address: Some("198.51.100.77"),
            code: INVALID_PARAMETER_VALUE,
        },
        RefusalCase {
            case: "an IPv6 outside address on a connection whose tunnels are addressed IPv4",
            vpn_connection_id: None,
            outside_ip_address: Some("2001:db8::1"),
            code: INVALID_PARAMETER_VALUE,
        },
        RefusalCase {
            case: "an outside address that is no address at all",
            vpn_connection_id: None,
            outside_ip_address: Some("the first tunnel"),
            code: INVALID_PARAMETER_VALUE,
        },
        RefusalCase {
            case: "an empty outside address",
            vpn_connection_id: None,
            outside_ip_address: Some(""),
            code: MISSING_PARAMETER,
        },
    ]
}

#[tokio::test]
async fn a_request_that_names_no_tunnel_of_a_connection_is_refused() {
    let case = "the connection the refusals are asked against";
    let (router, _engine) = super::ec2_query::emulator();
    let held = create_connection(case, &router, AmazonSide::VirtualPrivateGateway, &[]).await;
    let held_address = held.tunnels[0].clone();
    // A second connection of the same account, so "an address of another connection's tunnel" is
    // a row about resolution rather than about an address nothing has.
    let other = create_connection(
        "another connection",
        &router,
        AmazonSide::VirtualPrivateGateway,
        &[],
    )
    .await;
    let other_address = other.tunnels[0].clone();

    for RefusalCase {
        case,
        vpn_connection_id,
        outside_ip_address,
        code,
    } in refusal_cases()
    {
        let requested_id = vpn_connection_id.unwrap_or(&held.vpn_connection_id);
        let requested_address = outside_ip_address.unwrap_or(&held_address);
        let expected = if requested_id.is_empty() {
            "The request must contain the parameter vpnConnectionId".to_string()
        } else if requested_address.is_empty() {
            "The request must contain the parameter vpnTunnelOutsideIpAddress".to_string()
        } else if code == INVALID_VPN_CONNECTION_ID {
            format!(
                "The specified VpnConnection ({requested_id}) for owner ({owner}) does not \
                 exist",
                owner = ::engine::emulator_account_id(),
            )
        } else {
            format!(
                "Value ({requested_address}) for parameter vpnTunnelOutsideIpAddress is \
                 invalid. Expected: the outside IP address of a tunnel of the VPN connection \
                 {requested_id}."
            )
        };
        // The report and the replacement resolve the pair the same way, so each row is asked of
        // both.
        for action in ["GetVpnTunnelReplacementStatus", "ReplaceVpnTunnel"] {
            let (status, body) = if action == "ReplaceVpnTunnel" {
                replace_tunnel(&router, requested_id, requested_address, &[]).await
            } else {
                get_replacement_status(&router, requested_id, requested_address, &[]).await
            };
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
            );
            let actual = error_code(&body);
            assert_eq!(
                actual, code,
                "case {case:?}: expected the code {code} from {action}, got {actual} in {body}"
            );
            let actual = error_message(&body);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected the message {expected:?} from {action}, got {actual:?} \
                 in {body}"
            );
        }
    }

    // The tunnel of ANOTHER connection of the account: the address exists, but not on the
    // connection the request named, so it names no tunnel of it either.
    let case = "the outside address of another connection's tunnel";
    let (status, body) =
        get_replacement_status(&router, &held.vpn_connection_id, &other_address, &[]).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with body {body}"
    );
    let actual = error_code(&body);
    assert_eq!(
        actual, INVALID_PARAMETER_VALUE,
        "case {case:?}: expected the code {INVALID_PARAMETER_VALUE}, got {actual} in {body}"
    );

    // And the pair that does resolve is still answered after all those refusals.
    let report = report_of(case, &router, &held.vpn_connection_id, &held_address).await;
    assert_eq!(
        report.outside_ip_address.as_deref(),
        Some(held_address.as_str()),
        "case {case:?}: expected the tunnel at {held_address}, got {report:?}"
    );
}

#[tokio::test]
async fn a_connection_being_torn_down_has_no_tunnel_to_replace() {
    let case = "a tunnel of a connection a delete is taking away";
    let (router, _engine) = super::ec2_query::emulator();
    let connection =
        create_connection(case, &router, AmazonSide::VirtualPrivateGateway, &[]).await;
    let address = connection.tunnels[0].clone();
    let id = connection.vpn_connection_id.as_str();

    replace_tunnel_ok(case, &router, id, &address).await;
    let before = report_of(case, &router, id, &address).await;

    let (status, body) = invoke(&router, "DeleteVpnConnection", &[param("VpnConnectionId", id)])
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DeleteVpnConnection, got {status} with body {body}"
    );

    // There is no endpoint left to replace.
    let (status, body) = replace_tunnel(&router, id, &address, &[]).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 from ReplaceVpnTunnel once the tunnels are being torn \
         down, got {status} with body {body}"
    );
    let actual = error_code(&body);
    assert_eq!(
        actual, INCORRECT_STATE,
        "case {case:?}: expected the code {INCORRECT_STATE}, got {actual} in {body}"
    );

    // The report about it is still answered, with the maintenance the tunnel was left with: the
    // refused replacement wrote nothing.
    let after = report_of(case, &router, id, &address).await;
    assert_eq!(
        after, before,
        "case {case:?}: a refused replacement leaves the tunnel's maintenance exactly as it was, \
         got {after:?} after {before:?}"
    );
}

// ---------------------------------------------------------------------------
// RULE 4: the report changes nothing
// ---------------------------------------------------------------------------

#[tokio::test]
async fn the_report_changes_nothing_a_later_caller_sees() {
    let case = "two reads of one tunnel";
    let (router, _engine) = super::ec2_query::emulator();
    let connection =
        create_connection(case, &router, AmazonSide::VirtualPrivateGateway, &[]).await;
    let address = connection.tunnels[0].clone();
    let id = connection.vpn_connection_id.as_str();

    /// The connection as `DescribeVpnConnections` reports it, as one comparable text.
    async fn connection_text(case: &str, router: &MultiServiceRouter, id: &str) -> String {
        let body = described(case, router, id).await;
        let parsed = document(case, &body);
        connection_node(case, &parsed)
            .descendants()
            .filter(|node| node.is_element())
            .map(|node| {
                format!(
                    "{}={};",
                    node.tag_name().name(),
                    node.text().unwrap_or_default()
                )
            })
            .collect()
    }

    let before = connection_text(case, &router, id).await;
    let first = report_of(case, &router, id, &address).await;
    let second = report_of(case, &router, id, &address).await;
    assert_eq!(
        first, second,
        "case {case:?}: two reads of one tunnel report the same thing, got {first:?} then \
         {second:?}"
    );
    let after = connection_text(case, &router, id).await;
    assert_eq!(
        after, before,
        "case {case:?}: the report must leave the connection exactly as it was"
    );

    // "Checks whether you have the required permissions for the action, without actually making
    // the request" (`DryRun`): the outcome, never a report.
    let case = "a dry run of a report that would have succeeded";
    let (status, body) =
        get_replacement_status(&router, id, &address, &[param("DryRun", "true")]).await;
    assert_eq!(
        status, 412,
        "case {case:?}: expected HTTP 412, got {status} with body {body}"
    );
    let actual = error_code(&body);
    assert_eq!(
        actual, DRY_RUN_OPERATION,
        "case {case:?}: expected the code {DRY_RUN_OPERATION}, got {actual} in {body}"
    );
    assert!(
        !body.contains("maintenanceDetails"),
        "case {case:?}: a dry run answers no details, got {body}"
    );

    // And a dry run of the REPLACEMENT applies no maintenance: the tunnel reports none after it.
    let case = "a dry run of a replacement";
    let (status, body) = replace_tunnel(
        &router,
        id,
        &address,
        &[
            param("DryRun", "true"),
            param("ApplyPendingMaintenance", "true"),
        ],
    )
    .await;
    assert_eq!(
        status, 412,
        "case {case:?}: expected HTTP 412, got {status} with body {body}"
    );
    let actual = error_code(&body);
    assert_eq!(
        actual, DRY_RUN_OPERATION,
        "case {case:?}: expected the code {DRY_RUN_OPERATION}, got {actual} in {body}"
    );
    let actual = report_of(case, &router, id, &address).await;
    assert_eq!(
        actual, first,
        "case {case:?}: a dry run writes nothing, got {actual:?} after {first:?}"
    );

    // A replacement that is carried out, with the pending maintenance the request asks to apply:
    // nothing here plans maintenance, so the replacement is what gets applied.
    let case = "a replacement asked to apply pending maintenance";
    let (status, body) = replace_tunnel(
        &router,
        id,
        &address,
        &[param("ApplyPendingMaintenance", "true")],
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200, got {status} with body {body}"
    );
    assert_eq!(
        element(&body, "return").as_deref(),
        Some("true"),
        "case {case:?}: the replacement was carried out, got {body}"
    );
    let applied = report_of(case, &router, id, &address).await;
    reported_instant(case, "lastMaintenanceApplied", &applied.last_maintenance_applied);
}
