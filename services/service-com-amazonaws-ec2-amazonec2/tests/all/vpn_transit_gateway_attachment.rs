// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the transit gateway ATTACHMENT a Site-to-Site VPN connection that
//! terminates on a transit gateway is joined to that gateway by, driven over the wire the
//! service actually speaks: `ec2Query`, an `application/x-www-form-urlencoded` POST whose body
//! carries `Action=…`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: a resource a transit gateway is attached to is represented by a
//! transit gateway attachment of that gateway, of the
//! `TransitGatewayAttachmentResourceType` of the attached resource and naming it as its
//! `ResourceId`, which `DescribeTransitGatewayAttachments` reports from the moment the
//! resource is created — in the non-terminal state the clock owes `available` — until after it
//! has been deleted, the attachment then being reported through the transient `deleting` into
//! the terminal `deleted` the `TransitGatewayAttachmentState` catalog publishes for it. Here
//! that resource is a VPN connection, whose resource type is `vpn`
//! (`smithy_query(query="shape",shape="TransitGatewayAttachmentResourceType")`, whose values
//! are `vpc | vpn | vpn-concentrator | direct-connect-gateway | connect | peering |
//! tgw-peering | network-function | client-vpn | sse-connect`).
//!
//! Each table row is a distinct input along what that generalises over: which Amazon-side
//! gateway kind the connection terminates on (a connection on a virtual private gateway is
//! attached to no transit gateway at all, so it adds no attachment), how many connections one
//! gateway carries, which address family the tunnels are brought up in, whether the create
//! carried tags, and — for the teardown — which state the connection is deleted in and whether
//! the delete is repeated. The recorded case this issue was filed about is the teardown that
//! polls the listing for an attachment reaching `deleted`, one row of
//! [`deleting_the_connection_takes_its_attachment_through_deleting_to_deleted`].

use std::time::Duration;

use ec2::state::{
    TRANSIT_GATEWAY_ATTACHMENT_RESOURCE_TYPE_VPN, TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE,
    TRANSIT_GATEWAY_ATTACHMENT_STATE_DELETED, TRANSIT_GATEWAY_ATTACHMENT_STATE_DELETING,
    TRANSIT_GATEWAY_ATTACHMENT_STATE_PENDING,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, filters};
use super::wire::{Param, child_text, document, param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// How long a poll for a clock-owed move waits for the condition before giving up. Generous
/// against the span the store records those moves at, so a loaded host cannot fail a row: the
/// loop below watches for the STATE rather than for a span of time to pass.
const POLL_BUDGET: Duration = Duration::from_secs(60);

/// How long the poll loop waits between looks.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The BGP ASN of every customer gateway device here, inside the range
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

/// A customer gateway of the account, as `CreateCustomerGateway` makes one. Each row's
/// connections run to a device of their own, the outside addresses coming out of the
/// documentation range `TEST-NET-3` (RFC 5737) so no row names a routable address.
async fn customer_gateway(case: &str, router: &MultiServiceRouter, last_octet: u8) -> String {
    create_resource(
        case,
        router,
        "CreateCustomerGateway",
        &[
            param("Type", ec2::state::GATEWAY_TYPE_IPSEC_1),
            param("IpAddress", &format!("203.0.113.{last_octet}")),
            param("BgpAsn", CUSTOMER_GATEWAY_BGP_ASN),
        ],
        "customerGatewayId",
    )
    .await
}

/// A transit gateway of the account, as `CreateTransitGateway` makes one.
async fn transit_gateway(case: &str, router: &MultiServiceRouter) -> String {
    create_resource(case, router, "CreateTransitGateway", &[], "transitGatewayId").await
}

/// A virtual private gateway of the account, as `CreateVpnGateway` makes one.
async fn vpn_gateway(case: &str, router: &MultiServiceRouter) -> String {
    create_resource(
        case,
        router,
        "CreateVpnGateway",
        &[param("Type", ec2::state::GATEWAY_TYPE_IPSEC_1)],
        "vpnGatewayId",
    )
    .await
}

/// One `CreateVpnConnection` between `customer_gateway_id` and the Amazon-side gateway
/// `amazon_side` (keyed by the member it is named in), with `extra` beside them, answering the
/// `VpnConnectionId` it reported.
async fn create_connection(
    case: &str,
    router: &MultiServiceRouter,
    customer_gateway_id: &str,
    amazon_side: (&str, &str),
    extra: &[Param],
) -> String {
    let mut params = vec![
        param("CustomerGatewayId", customer_gateway_id),
        param("Type", ec2::state::GATEWAY_TYPE_IPSEC_1),
        param(amazon_side.0, amazon_side.1),
    ];
    params.extend(extra.iter().cloned());
    create_resource(
        case,
        router,
        "CreateVpnConnection",
        &params,
        "vpnConnectionId",
    )
    .await
}

/// One reported `TransitGatewayAttachment`, read out of the XML by the document rather than by
/// string surgery. An absent member is the empty string.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Reported {
    attachment_id: String,
    transit_gateway_id: String,
    transit_gateway_owner_id: String,
    resource_owner_id: String,
    resource_type: String,
    resource_id: String,
    state: String,
    creation_time: String,
    tag_count: usize,
}

/// Every attachment a `DescribeTransitGatewayAttachments` response reports, in document order.
fn reported(case: &str, body: &str) -> Vec<Reported> {
    let parsed = document(case, body);
    let Some(set) = parsed
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "transitGatewayAttachments")
    else {
        return Vec::new();
    };
    set.children()
        .filter(|node| node.is_element() && node.tag_name().name() == "item")
        .map(|item| Reported {
            attachment_id: child_text(item, "transitGatewayAttachmentId").unwrap_or_default(),
            transit_gateway_id: child_text(item, "transitGatewayId").unwrap_or_default(),
            transit_gateway_owner_id: child_text(item, "transitGatewayOwnerId").unwrap_or_default(),
            resource_owner_id: child_text(item, "resourceOwnerId").unwrap_or_default(),
            resource_type: child_text(item, "resourceType").unwrap_or_default(),
            resource_id: child_text(item, "resourceId").unwrap_or_default(),
            state: child_text(item, "state").unwrap_or_default(),
            creation_time: child_text(item, "creationTime").unwrap_or_default(),
            tag_count: item
                .children()
                .filter(|node| node.is_element() && node.tag_name().name() == "tagSet")
                .flat_map(|tag_set| tag_set.children())
                .filter(|node| node.is_element() && node.tag_name().name() == "item")
                .count(),
        })
        .collect()
}

/// `DescribeTransitGatewayAttachments` carrying `params`, requiring success, answering every
/// attachment it reported.
async fn describe(case: &str, router: &MultiServiceRouter, params: &[Param]) -> Vec<Reported> {
    let (status, body) = invoke(router, "DescribeTransitGatewayAttachments", params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeTransitGatewayAttachments, got {status} \
         with body {body}"
    );
    reported(case, &body)
}

/// The one attachment of the unfiltered listing whose `ResourceId` is `vpn_connection_id`, or
/// `None` when the listing reports none for it.
async fn attachment_of(
    case: &str,
    router: &MultiServiceRouter,
    vpn_connection_id: &str,
) -> Option<Reported> {
    describe(case, router, &[])
        .await
        .into_iter()
        .find(|attachment| attachment.resource_id == vpn_connection_id)
}

/// The attachment of `vpn_connection_id`, requiring the listing to report one.
async fn require_attachment(
    case: &str,
    router: &MultiServiceRouter,
    vpn_connection_id: &str,
) -> Reported {
    let listed = describe(case, router, &[]).await;
    listed
        .iter()
        .find(|attachment| attachment.resource_id == vpn_connection_id)
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected the listing to report an attachment whose resourceId is \
                 {vpn_connection_id}, got {listed:?}"
            )
        })
}

/// Look at the listing until the attachment of `vpn_connection_id` reports `expected`, or
/// until [`POLL_BUDGET`] has passed — the move is one the clock owes, so what is waited for is
/// the STATE, never a span of time.
async fn poll_until_state(
    case: &str,
    router: &MultiServiceRouter,
    vpn_connection_id: &str,
    expected: &str,
) -> Reported {
    let deadline = tokio::time::Instant::now() + POLL_BUDGET;
    let mut last = require_attachment(case, router, vpn_connection_id).await;
    while last.state != expected {
        assert!(
            tokio::time::Instant::now() < deadline,
            "case {case:?}: expected the attachment of {vpn_connection_id} to reach the state \
             {expected:?}, got {last:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
        last = require_attachment(case, router, vpn_connection_id).await;
    }
    last
}

/// The account `DescribeTransitGateways` reports as the owner of `transit_gateway_id`, which a
/// report of an attachment onto it must name as its `TransitGatewayOwnerId`.
async fn gateway_owner(case: &str, router: &MultiServiceRouter, transit_gateway_id: &str) -> String {
    let params = vec![param("TransitGatewayIds.1", transit_gateway_id)];
    let (status, body) = invoke(router, "DescribeTransitGateways", &params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from DescribeTransitGateways, got {status} with body \
         {body}"
    );
    first_text(case, &body, "ownerId")
}

// ---------------------------------------------------------------------------
// The attachment a create makes
// ---------------------------------------------------------------------------

/// One row of the create table: what makes it a different input.
struct CreateCase {
    /// What makes this row a different input.
    case: &'static str,
    /// Whether the connections terminate on a TRANSIT gateway — and so are attached to it — or
    /// on a virtual private gateway, which is no transit gateway and carries no attachment.
    on_transit_gateway: bool,
    /// How many connections the row creates on that one gateway.
    connections: usize,
    /// Extra fields every connection of the row is created with.
    extra: Vec<Param>,
    /// How many tags a report of the row's attachment must carry: the tags a create carries
    /// are the CONNECTION's, so an attachment carries none whatever the create was tagged with.
    expected_tag_count: usize,
}

/// The rows: a connection on a transit gateway, two connections on one gateway, a connection
/// whose tunnels are brought up in the other address family, a create carrying tags, and a
/// connection on a virtual private gateway instead.
fn create_cases() -> Vec<CreateCase> {
    vec![
        CreateCase {
            case: "one connection on a transit gateway",
            on_transit_gateway: true,
            connections: 1,
            extra: Vec::new(),
            expected_tag_count: 0,
        },
        CreateCase {
            case: "two connections on one transit gateway",
            on_transit_gateway: true,
            connections: 2,
            extra: Vec::new(),
            expected_tag_count: 0,
        },
        CreateCase {
            case: "a connection whose tunnels are brought up over IPv6",
            on_transit_gateway: true,
            connections: 1,
            extra: vec![
                param("Options.TunnelInsideIpVersion", "ipv6"),
                param("Options.LocalIpv6NetworkCidr", "2001:db8:1::/64"),
                param("Options.RemoteIpv6NetworkCidr", "2001:db8:2::/64"),
            ],
            expected_tag_count: 0,
        },
        CreateCase {
            case: "a tagged create",
            on_transit_gateway: true,
            connections: 1,
            extra: vec![
                param("TagSpecification.1.ResourceType", "vpn-connection"),
                param("TagSpecification.1.Tag.1.Key", "Name"),
                param("TagSpecification.1.Tag.1.Value", "branch-office"),
            ],
            expected_tag_count: 0,
        },
        CreateCase {
            case: "a connection on a virtual private gateway",
            on_transit_gateway: false,
            connections: 1,
            extra: Vec::new(),
            expected_tag_count: 0,
        },
    ]
}

#[tokio::test]
async fn a_vpn_connection_on_a_transit_gateway_is_reported_as_a_vpn_attachment_of_it() {
    for CreateCase {
        case,
        on_transit_gateway,
        connections,
        extra,
        expected_tag_count,
    } in create_cases()
    {
        let (router, _engine) = super::ec2_query::emulator();
        // A transit gateway exists in every row, so a row that expects NO attachment is about
        // the connection rather than about a store with no gateway to attach anything to.
        let transit_gateway_id = transit_gateway(case, &router).await;
        let owner = gateway_owner(case, &router, &transit_gateway_id).await;
        let amazon_side = if on_transit_gateway {
            ("TransitGatewayId", transit_gateway_id.clone())
        } else {
            ("VpnGatewayId", vpn_gateway(case, &router).await)
        };

        let mut created: Vec<String> = Vec::with_capacity(connections);
        for index in 0..connections {
            let last_octet = 10 + u8::try_from(index).expect("a small row index");
            let customer_gateway_id = customer_gateway(case, &router, last_octet).await;
            created.push(
                create_connection(
                    case,
                    &router,
                    &customer_gateway_id,
                    (amazon_side.0, amazon_side.1.as_str()),
                    &extra,
                )
                .await,
            );
        }

        if !on_transit_gateway {
            // A connection on a virtual private gateway is attached to no transit gateway, so
            // nothing is attached to the gateway the row did create.
            let listed = describe(case, &router, &[]).await;
            assert!(
                listed.is_empty(),
                "case {case:?}: a connection on a virtual private gateway attaches nothing to a \
                 transit gateway, got {listed:?}"
            );
            continue;
        }

        // One attachment per connection, and nothing else.
        let listed = describe(case, &router, &[]).await;
        assert_eq!(
            listed.len(),
            connections,
            "case {case:?}: expected {connections} attachment(s), got {listed:?}"
        );

        for vpn_connection_id in &created {
            // Straight after the create: the attachment is REPORTED, in the non-terminal state
            // the clock then owes `available` — the span is never zero, so a caller reading at
            // once still sees it coming up.
            let actual = require_attachment(case, &router, vpn_connection_id).await;
            assert_eq!(
                actual.state, TRANSIT_GATEWAY_ATTACHMENT_STATE_PENDING,
                "case {case:?}: expected the attachment of {vpn_connection_id} to be reported in \
                 {TRANSIT_GATEWAY_ATTACHMENT_STATE_PENDING:?}, got {actual:?}"
            );
            assert_eq!(
                actual.resource_type, TRANSIT_GATEWAY_ATTACHMENT_RESOURCE_TYPE_VPN,
                "case {case:?}: expected the resource type \
                 {TRANSIT_GATEWAY_ATTACHMENT_RESOURCE_TYPE_VPN:?}, got {actual:?}"
            );
            assert_eq!(
                actual.transit_gateway_id, transit_gateway_id,
                "case {case:?}: expected the attachment to name the gateway \
                 {transit_gateway_id:?}, got {actual:?}"
            );
            assert_eq!(
                actual.transit_gateway_owner_id, owner,
                "case {case:?}: expected the gateway owner {owner:?}, got {actual:?}"
            );
            assert_eq!(
                actual.resource_owner_id, owner,
                "case {case:?}: the account that holds the connection owns the resource the \
                 attachment attaches, expected {owner:?}, got {actual:?}"
            );
            assert!(
                actual.attachment_id.starts_with("tgw-attach-"),
                "case {case:?}: expected an attachment id of the one attachment id space, got \
                 {actual:?}"
            );
            assert!(
                !actual.creation_time.is_empty(),
                "case {case:?}: expected the attachment to report when it was created, got \
                 {actual:?}"
            );
            assert_eq!(
                actual.tag_count, expected_tag_count,
                "case {case:?}: expected {expected_tag_count} tag(s) on the attachment, got \
                 {actual:?}"
            );

            // The documented filters select it: `resource-type`, `resource-id`, `state` and
            // `transit-gateway-id` (`DescribeTransitGatewayAttachmentsRequest$Filters`).
            for (name, value) in [
                ("resource-type", TRANSIT_GATEWAY_ATTACHMENT_RESOURCE_TYPE_VPN),
                ("resource-id", vpn_connection_id.as_str()),
                ("state", TRANSIT_GATEWAY_ATTACHMENT_STATE_PENDING),
                ("transit-gateway-id", transit_gateway_id.as_str()),
            ] {
                let selected = describe(case, &router, &filters(&[(name, &[value])])).await;
                assert!(
                    selected
                        .iter()
                        .any(|attachment| attachment.attachment_id == actual.attachment_id),
                    "case {case:?}: expected the filter {name}={value} to select \
                     {attachment_id:?}, got {selected:?}",
                    attachment_id = actual.attachment_id
                );
            }
        }

        // ... and each attachment reaches the terminal-for-a-create `available` on the clock,
        // with nothing but time having to happen.
        for vpn_connection_id in &created {
            let actual = poll_until_state(
                case,
                &router,
                vpn_connection_id,
                TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE,
            )
            .await;
            assert_eq!(
                actual.resource_id, *vpn_connection_id,
                "case {case:?}: the attachment that came into service must still attach the \
                 connection, got {actual:?}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The attachment a delete takes away
// ---------------------------------------------------------------------------

/// One row of the teardown table: what makes it a different input.
struct DeleteCase {
    /// What makes this row a different input.
    case: &'static str,
    /// Whether the connection is left to come into service before it is deleted, so the
    /// attachment is deleted out of `available` rather than out of `pending`.
    settle_first: bool,
    /// Whether the delete is asked for twice.
    twice: bool,
}

/// The rows: a connection deleted while it is still coming up, one deleted in service, and a
/// delete repeated on a connection already going away.
fn delete_cases() -> Vec<DeleteCase> {
    vec![
        DeleteCase {
            case: "a connection deleted while still coming up",
            settle_first: false,
            twice: false,
        },
        DeleteCase {
            case: "a connection deleted in service",
            settle_first: true,
            twice: false,
        },
        DeleteCase {
            case: "a delete repeated on a connection already going away",
            settle_first: true,
            twice: true,
        },
    ]
}

#[tokio::test]
async fn deleting_the_connection_takes_its_attachment_through_deleting_to_deleted() {
    for DeleteCase {
        case,
        settle_first,
        twice,
    } in delete_cases()
    {
        let (router, _engine) = super::ec2_query::emulator();
        let transit_gateway_id = transit_gateway(case, &router).await;
        let customer_gateway_id = customer_gateway(case, &router, 10).await;
        let vpn_connection_id = create_connection(
            case,
            &router,
            &customer_gateway_id,
            ("TransitGatewayId", transit_gateway_id.as_str()),
            &[],
        )
        .await;

        if settle_first {
            poll_until_state(
                case,
                &router,
                &vpn_connection_id,
                TRANSIT_GATEWAY_ATTACHMENT_STATE_AVAILABLE,
            )
            .await;
        }

        let before = require_attachment(case, &router, &vpn_connection_id).await;
        let delete = vec![param("VpnConnectionId", &vpn_connection_id)];
        let (status, body) = invoke(&router, "DeleteVpnConnection", &delete).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 from DeleteVpnConnection, got {status} with body \
             {body}"
        );

        // Straight after the delete: the attachment is still reported, in the transient state a
        // teardown leaves it in.
        let actual = require_attachment(case, &router, &vpn_connection_id).await;
        assert_eq!(
            actual.state, TRANSIT_GATEWAY_ATTACHMENT_STATE_DELETING,
            "case {case:?}: expected the attachment to be reported in \
             {TRANSIT_GATEWAY_ATTACHMENT_STATE_DELETING:?} after the delete, got {actual:?}"
        );
        assert_eq!(
            actual.attachment_id, before.attachment_id,
            "case {case:?}: the delete moves the attachment the create made rather than making \
             a second one, got {actual:?} where {before:?} was held"
        );

        if twice {
            let (status, body) = invoke(&router, "DeleteVpnConnection", &delete).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200 from the repeated DeleteVpnConnection, got \
                 {status} with body {body}"
            );
            let actual = require_attachment(case, &router, &vpn_connection_id).await;
            assert_eq!(
                actual.state, TRANSIT_GATEWAY_ATTACHMENT_STATE_DELETING,
                "case {case:?}: a repeat must leave the deleting attachment alone, got {actual:?}"
            );
        }

        // ... and the attachment reaches the TERMINAL state on the clock and stays reportable
        // in it, which is what a teardown polling for `deleted` observes.
        let actual = poll_until_state(
            case,
            &router,
            &vpn_connection_id,
            TRANSIT_GATEWAY_ATTACHMENT_STATE_DELETED,
        )
        .await;
        assert_eq!(
            actual.resource_type, TRANSIT_GATEWAY_ATTACHMENT_RESOURCE_TYPE_VPN,
            "case {case:?}: the deleted attachment still reports what it attached, got {actual:?}"
        );

        // The `state` filter selects it in that terminal state, which is how a client narrows
        // the listing to the attachment it is waiting out.
        let selected = describe(
            case,
            &router,
            &filters(&[
                ("resource-id", &[vpn_connection_id.as_str()]),
                ("state", &[TRANSIT_GATEWAY_ATTACHMENT_STATE_DELETED]),
            ]),
        )
        .await;
        let selected_ids: Vec<&str> = selected
            .iter()
            .map(|attachment| attachment.attachment_id.as_str())
            .collect();
        assert_eq!(
            selected_ids,
            vec![actual.attachment_id.as_str()],
            "case {case:?}: expected the deleted attachment to be selected by its resource id \
             and state, got {selected:?}"
        );

        // A read of the listing changes nothing: the attachment is still there, still deleted.
        let again = attachment_of(case, &router, &vpn_connection_id).await;
        assert_eq!(
            again.as_ref().map(|attachment| attachment.state.as_str()),
            Some(TRANSIT_GATEWAY_ATTACHMENT_STATE_DELETED),
            "case {case:?}: reading the listing must not take the attachment away, got {again:?}"
        );
    }
}
