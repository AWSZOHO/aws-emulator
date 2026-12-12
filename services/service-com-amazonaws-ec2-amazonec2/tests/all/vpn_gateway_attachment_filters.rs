// SPDX-License-Identifier: CC0-1.0

//! The virtual private gateway read a client resolving a VPC's network walks:
//! `DescribeVpnGateways` narrowed by the attachment filters the operation documents, driven
//! over the wire the service speaks — `ec2Query`, an `application/x-www-form-urlencoded`
//! POST whose body carries `Action=<Operation>`, answered with XML (README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! THE RULE UNDER TEST: **`DescribeVpnGateways` answers with exactly the virtual private
//! gateways of the account whose STORED state satisfies every filter of the request at the
//! instant of the call** — the two attachment filters comparing against the gateway's own
//! VPC attachments (`attachment.vpc-id` is "the ID of an attached VPC" and
//! `attachment.state` "the current state of the attachment between the gateway and the VPC",
//! `DescribeVpnGatewaysRequest$Filters`), `state` against the gateway's own state, and every
//! filter joined with the others ("If you specify multiple filters, the filters are joined
//! with an AND", `Filter`) while a filter's own values are joined with OR. So the
//! conjunction a client sends to resolve ONE VPC's gateway — that VPC's id, an attachment in
//! force, and a gateway in service — answers that one gateway, answers an empty set for a
//! VPC nothing attaches, and answers an empty set again once the attachment has been taken
//! down; a gateway attached to no VPC at all matches NEITHER attachment filter while still
//! being reported by its own id, because a filter naming an attribute a record does not
//! carry compares against no value rather than against anything.
//!
//! The rows span what that rule generalises over: which VPC the read names (two VPCs each
//! with a gateway of its own, and one nothing attaches), how many filters are combined (one,
//! two, the three-way conjunction) and how a filter names its values (one value, two values
//! in one filter), which attachment state is asked for (`attached` and `detached`), and
//! whether the gateway the read selects is attached, unattached, or attached and then
//! detached again. The id and the state of a gateway are never written down here: every
//! expectation is an id the service itself minted.
//!
//! Why this suite is in the EC2 crate: every call is EC2's own, so the rule is pinned where
//! the operation lives rather than on the assembled router.

use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, filters};
use super::wire::{child_text, document, param, set_items, Param};

/// The Region every call here is signed for.
const REGION: &str = "eu-central-1";

/// The two members of `AttachmentStatus` this suite asks for by name: an attachment in force
/// and one that has been taken down (`smithy_query(query="shape",shape="AttachmentStatus")`,
/// whose members are `attaching`, `attached`, `detaching` and `detached`).
const ATTACHED: &str = "attached";
const DETACHED: &str = "detached";

/// How often the polls below look again, and how long they keep looking: a move the clock
/// owes falls due [`ec2::state::TRANSITION_DELAY`] after the call that started it, and the
/// deadline is far past it so that a loaded host fails no case.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// A deadline generous beside the service's own transition span — the CONDITION is what the
/// polls wait for, never a span slept out.
fn poll_deadline() -> Duration {
    ec2::state::TRANSITION_DELAY * 40 + Duration::from_secs(10)
}

/// The emulator the tests drive, as [`super::ec2_query::emulator`] builds it. The store is
/// reached only over the wire here, so the engine handle is not needed.
fn emulator() -> MultiServiceRouter {
    super::ec2_query::emulator().0
}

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

/// A VPC with `cidr_block`, as the id the service minted for it.
async fn create_vpc(case: &str, router: &MultiServiceRouter, cidr_block: &str) -> String {
    let body = ok(case, router, "CreateVpc", &[param("CidrBlock", cidr_block)]).await;
    element(&body, "vpcId").unwrap_or_else(|| panic!("case {case:?}: no <vpcId> in {body}"))
}

/// A virtual private gateway of the one type the operation supports, as the id the service
/// minted for it ("Currently the only supported type is `ipsec.1`",
/// `DescribeVpnGatewaysRequest$Filters`).
async fn create_vpn_gateway(case: &str, router: &MultiServiceRouter) -> String {
    let body = ok(
        case,
        router,
        "CreateVpnGateway",
        &[param("Type", ec2::state::GATEWAY_TYPE_IPSEC_1)],
    )
    .await;
    element(&body, "vpnGatewayId")
        .unwrap_or_else(|| panic!("case {case:?}: no <vpnGatewayId> in {body}"))
}

/// One filter of a read under test: the name the operation documents and the values asked
/// for, owned so a table of rows can name ids the service minted.
type FilterRow = (&'static str, Vec<String>);

/// One [`FilterRow`], as a row spells it: the values are taken from the ids the service
/// minted (`&String`) as readily as from a word the model publishes (`&str`).
fn filter<S: AsRef<str>>(name: &'static str, values: &[S]) -> FilterRow {
    (
        name,
        values
            .iter()
            .map(|value| value.as_ref().to_string())
            .collect(),
    )
}

/// The ids `DescribeVpnGateways` reports for the filter list `entries`, sorted, so a case
/// compares WHICH gateways were selected rather than the order they came in.
async fn selected(case: &str, router: &MultiServiceRouter, entries: &[FilterRow]) -> Vec<String> {
    let values: Vec<(&str, Vec<&str>)> = entries
        .iter()
        .map(|(name, values)| (*name, values.iter().map(String::as_str).collect()))
        .collect();
    let asked: Vec<(&str, &[&str])> = values
        .iter()
        .map(|(name, values)| (*name, values.as_slice()))
        .collect();
    let body = ok(case, router, "DescribeVpnGateways", &filters(&asked)).await;
    let mut reported = elements(&body, "vpnGatewayId");
    reported.sort();
    reported
}

/// The attachments `DescribeVpnGateways` reports for `vpn_gateway_id`, each as the VPC it
/// names and the state it is in — read off the gateway's own `attachments` list
/// (`VpnGateway$VpcAttachments`, `xmlName` `attachments`), so an attachment's `state` is
/// never confused with the gateway's.
async fn reported_attachments(
    case: &str,
    router: &MultiServiceRouter,
    vpn_gateway_id: &str,
) -> Vec<(String, String)> {
    let body = ok(
        case,
        router,
        "DescribeVpnGateways",
        &[param("VpnGatewayId.1", vpn_gateway_id)],
    )
    .await;
    let parsed = document(case, &body);
    let gateway = parsed
        .descendants()
        .find(|node| node.is_element() && child_text(*node, "vpnGatewayId").is_some())
        .unwrap_or_else(|| {
            panic!("case {case:?}: no gateway reported for {vpn_gateway_id} in {body}")
        });
    set_items(gateway, "attachments")
        .into_iter()
        .map(|attachment| {
            (
                child_text(attachment, "vpcId").unwrap_or_default(),
                child_text(attachment, "state").unwrap_or_default(),
            )
        })
        .collect()
}

/// Look again until the gateway is reported in service by the very read under test — the
/// `vpn-gateway-id` and `state` filters together — or a deadline far past the service's
/// transition span passes.
///
/// A create answers a gateway in the non-terminal `pending` state the clock then owes
/// `available`, so a case about the conjunction a lookup sends waits for the CONDITION it
/// needs rather than for a span, and passes however fast the host runs.
async fn poll_until_available(case: &str, router: &MultiServiceRouter, vpn_gateway_id: &str) {
    let deadline = Instant::now() + poll_deadline();
    loop {
        let reported = selected(
            case,
            router,
            &[
                filter("vpn-gateway-id", &[vpn_gateway_id]),
                filter("state", &[ec2::state::VPN_GATEWAY_STATE_AVAILABLE]),
            ],
        )
        .await;
        if reported == vec![vpn_gateway_id.to_string()] {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {vpn_gateway_id} to reach \
             {state:?}, the state filter last selected {reported:?}",
            state = ec2::state::VPN_GATEWAY_STATE_AVAILABLE
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// `vec!["vgw-…".to_string(), …]`, sorted, for the ids a case expects.
fn expect<S: AsRef<str>>(ids: &[S]) -> Vec<String> {
    let mut expected: Vec<String> = ids.iter().map(|id| id.as_ref().to_string()).collect();
    expected.sort();
    expected
}

/// RULE: the attachment filters compare against the attachments the gateway really holds, so
/// a read narrowed by them answers the gateway of the VPC it names — and nothing for a VPC
/// nothing attaches, nor for a gateway attached to no VPC at all.
#[tokio::test]
async fn the_attachment_filters_select_the_gateway_of_the_vpc_the_read_names() {
    let router = emulator();

    let vpc_a = create_vpc("the first VPC", &router, "10.60.0.0/16").await;
    let vpc_b = create_vpc("the second VPC", &router, "10.61.0.0/16").await;
    let vpc_c = create_vpc("a VPC nothing attaches", &router, "10.62.0.0/16").await;

    let gateway_a = create_vpn_gateway("the first VPC's gateway", &router).await;
    let gateway_b = create_vpn_gateway("the second VPC's gateway", &router).await;
    let unattached = create_vpn_gateway("a gateway attached to nothing", &router).await;

    for (case, gateway, vpc) in [
        ("the first VPC's gateway", &gateway_a, &vpc_a),
        ("the second VPC's gateway", &gateway_b, &vpc_b),
    ] {
        ok(
            case,
            &router,
            "AttachVpnGateway",
            &[param("VpnGatewayId", gateway), param("VpcId", vpc)],
        )
        .await;
        // The attach reads back through the describe that owns the member: the attachment is
        // the VPC the request named, in force.
        assert_eq!(
            reported_attachments(case, &router, gateway).await,
            vec![(vpc.clone(), ATTACHED.to_string())],
            "case {case:?}: expected {gateway} to report {vpc} attached"
        );
    }

    for (case, gateway) in [
        ("the first VPC's gateway", &gateway_a),
        ("the second VPC's gateway", &gateway_b),
        ("a gateway attached to nothing", &unattached),
    ] {
        poll_until_available(case, &router, gateway).await;
    }

    // (case, the filters the read carries, the gateways it must select)
    let rows: Vec<(&str, Vec<FilterRow>, Vec<String>)> = vec![
        (
            "the VPC one gateway attaches",
            vec![filter("attachment.vpc-id", &[&vpc_a])],
            expect(&[&gateway_a]),
        ),
        (
            "the other VPC",
            vec![filter("attachment.vpc-id", &[&vpc_b])],
            expect(&[&gateway_b]),
        ),
        (
            "a VPC nothing attaches",
            vec![filter("attachment.vpc-id", &[&vpc_c])],
            expect::<&str>(&[]),
        ),
        (
            "both VPCs as two values of one filter",
            vec![filter("attachment.vpc-id", &[&vpc_a, &vpc_b])],
            expect(&[&gateway_a, &gateway_b]),
        ),
        (
            "every attachment in force",
            vec![filter("attachment.state", &[ATTACHED])],
            expect(&[&gateway_a, &gateway_b]),
        ),
        (
            "an attachment taken down, of which there is none yet",
            vec![filter("attachment.state", &[DETACHED])],
            expect::<&str>(&[]),
        ),
        (
            "the conjunction a lookup of one VPC sends",
            vec![
                filter("attachment.vpc-id", &[&vpc_a]),
                filter("attachment.state", &[ATTACHED]),
                filter("state", &[ec2::state::VPN_GATEWAY_STATE_AVAILABLE]),
            ],
            expect(&[&gateway_a]),
        ),
        (
            "the same conjunction for a VPC nothing attaches",
            vec![
                filter("attachment.vpc-id", &[&vpc_c]),
                filter("attachment.state", &[ATTACHED]),
                filter("state", &[ec2::state::VPN_GATEWAY_STATE_AVAILABLE]),
            ],
            expect::<&str>(&[]),
        ),
        (
            "one VPC's attachment and the other's gateway id, joined with AND",
            vec![
                filter("attachment.vpc-id", &[&vpc_a]),
                filter("vpn-gateway-id", &[&gateway_b]),
            ],
            expect::<&str>(&[]),
        ),
        (
            "a gateway attached to nothing, named by its own id",
            vec![filter("vpn-gateway-id", &[&unattached])],
            expect(&[&unattached]),
        ),
        (
            "a gateway attached to nothing, asked for by an attachment state",
            vec![
                filter("vpn-gateway-id", &[&unattached]),
                filter("attachment.state", &[ATTACHED]),
            ],
            expect::<&str>(&[]),
        ),
    ];

    for (case, entries, expected) in &rows {
        let reported = selected(case, &router, entries).await;
        assert_eq!(
            &reported, expected,
            "case {case:?}: expected the filters {entries:?} to select {expected:?}, got \
             {reported:?}"
        );
    }
}

/// RULE: the filters are decided on the state the store holds AT THE INSTANT OF THE CALL, so
/// taking an attachment down changes which gateway the same read selects — the detached
/// gateway leaves the `attached` selection and joins the `detached` one — and leaves every
/// other VPC's gateway reported exactly as before.
#[tokio::test]
async fn a_detach_moves_the_gateway_from_one_attachment_state_to_the_other() {
    let router = emulator();

    let vpc_a = create_vpc("the detached VPC", &router, "10.70.0.0/16").await;
    let vpc_b = create_vpc("the untouched VPC", &router, "10.71.0.0/16").await;
    let gateway_a = create_vpn_gateway("the detached VPC's gateway", &router).await;
    let gateway_b = create_vpn_gateway("the untouched VPC's gateway", &router).await;

    for (case, gateway, vpc) in [
        ("the detached VPC's gateway", &gateway_a, &vpc_a),
        ("the untouched VPC's gateway", &gateway_b, &vpc_b),
    ] {
        ok(
            case,
            &router,
            "AttachVpnGateway",
            &[param("VpnGatewayId", gateway), param("VpcId", vpc)],
        )
        .await;
        poll_until_available(case, &router, gateway).await;
    }

    assert_eq!(
        selected(
            "before the detach",
            &router,
            &[
                filter("attachment.vpc-id", &[&vpc_a]),
                filter("attachment.state", &[ATTACHED]),
            ],
        )
        .await,
        expect(&[&gateway_a]),
        "case \"before the detach\": expected {gateway_a} selected as the attachment in force \
         of {vpc_a}"
    );

    ok(
        "the detach",
        &router,
        "DetachVpnGateway",
        &[param("VpnGatewayId", &gateway_a), param("VpcId", &vpc_a)],
    )
    .await;

    // (case, the filters, what the read must select now)
    let rows: Vec<(&str, Vec<FilterRow>, Vec<String>)> = vec![
        (
            "the detached VPC, asked for an attachment in force",
            vec![
                filter("attachment.vpc-id", &[&vpc_a]),
                filter("attachment.state", &[ATTACHED]),
            ],
            expect::<&str>(&[]),
        ),
        (
            "the detached VPC, asked for an attachment taken down",
            vec![
                filter("attachment.vpc-id", &[&vpc_a]),
                filter("attachment.state", &[DETACHED]),
            ],
            expect(&[&gateway_a]),
        ),
        (
            "the conjunction a lookup of the detached VPC sends",
            vec![
                filter("attachment.vpc-id", &[&vpc_a]),
                filter("attachment.state", &[ATTACHED]),
                filter("state", &[ec2::state::VPN_GATEWAY_STATE_AVAILABLE]),
            ],
            expect::<&str>(&[]),
        ),
        (
            "every attachment still in force",
            vec![filter("attachment.state", &[ATTACHED])],
            expect(&[&gateway_b]),
        ),
        (
            "the conjunction a lookup of the untouched VPC sends",
            vec![
                filter("attachment.vpc-id", &[&vpc_b]),
                filter("attachment.state", &[ATTACHED]),
                filter("state", &[ec2::state::VPN_GATEWAY_STATE_AVAILABLE]),
            ],
            expect(&[&gateway_b]),
        ),
    ];

    for (case, entries, expected) in &rows {
        let reported = selected(case, &router, entries).await;
        assert_eq!(
            &reported, expected,
            "case {case:?}: expected the filters {entries:?} to select {expected:?}, got \
             {reported:?}"
        );
    }

    // The detached gateway still REPORTS its attachment, in the state the detach left it in:
    // what moved is the state of the record, not the record.
    assert_eq!(
        reported_attachments("after the detach", &router, &gateway_a).await,
        vec![(vpc_a.clone(), DETACHED.to_string())],
        "case \"after the detach\": expected {gateway_a} to report {vpc_a} detached"
    );
    assert_eq!(
        reported_attachments("the untouched gateway", &router, &gateway_b).await,
        vec![(vpc_b.clone(), ATTACHED.to_string())],
        "case \"the untouched gateway\": expected {gateway_b} to still report {vpc_b} attached"
    );
}
