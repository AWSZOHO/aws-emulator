// SPDX-License-Identifier: CC0-1.0

//! The rule: the all-protocol OUTBOUND rules a NEW security group is seeded with follow the
//! ADDRESS FAMILIES OF ITS VPC — one rule per family the VPC carries, and no inbound rule at
//! all.
//!
//! "Allow all outbound IPv4 traffic" is always one of them, while "allow all outbound IPv6
//! traffic" is a rule of a new group only "if the VPC has an associated IPv6 CIDR block"
//! (Amazon VPC User Guide, "Default security groups for your VPCs"), so a group in a
//! dual-stack VPC comes with `('-1', '0.0.0.0/0')` AND `('-1', '::/0')` while a group in an
//! IPv4-only VPC comes with the first alone. The rows below differ along what that
//! generalises over: which VPC the group is created in, WHEN the IPv6 block was associated
//! (at the VPC's create or afterwards), which writer seeded the group (`CreateSecurityGroup`
//! or the default group a VPC comes with), and whether the block is one Amazon chose or one
//! the request brought.
//!
//! Two consequences of the same rule are pinned beside it: an explicit
//! `AuthorizeSecurityGroupEgress` of `::/0` on such a group is the DUPLICATE of a rule it
//! already has, and a group in an IPv4-only VPC takes that same grant.
//!
//! Driven over the wire the service actually speaks: `ec2Query` — an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=<Operation>`, answered
//! with XML.

use std::collections::BTreeSet;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code, filters};
use super::wire::{child_text, document, param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The IPv6 block one row brings itself, so a block this emulator did not mint is a row too:
/// a `/56` out of the documentation range.
const BROUGHT_IPV6_BLOCK: &str = "2001:db8:1f00::/56";

/// The EC2 address pool a brought block is declared to come out of ("You must also specify
/// Ipv6Pool in the request", `CreateVpcRequest$Ipv6CidrBlock`).
const IPV6_POOL: &str = "ipv6pool-ec2-0123456789abcdef0";

/// One outbound rule as the rules report it: its protocol and the one destination it names.
type Destination = (String, String);

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn op(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    super::ec2_query::call(router, REGION, action, params).await
}

/// One `action` call that must succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = op(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// `CreateVpc` with `params` beside the IPv4 block, answering the `VpcId` it minted.
async fn create_vpc(case: &str, router: &MultiServiceRouter, cidr: &str, extra: &[Param]) -> String {
    let mut params = vec![param("CidrBlock", cidr)];
    params.extend_from_slice(extra);
    let body = ok(case, router, "CreateVpc", &params).await;
    element(&body, "vpcId").unwrap_or_else(|| panic!("case {case:?}: no <vpcId> in {body}"))
}

/// `CreateSecurityGroup` in `vpc_id`, answering the `GroupId` it minted.
async fn create_group(
    case: &str,
    router: &MultiServiceRouter,
    vpc_id: &str,
    group_name: &str,
) -> String {
    let body = ok(
        case,
        router,
        "CreateSecurityGroup",
        &[
            param("VpcId", vpc_id),
            param("GroupName", group_name),
            param("GroupDescription", "a group of the families of its VPC"),
        ],
    )
    .await;
    element(&body, "groupId").unwrap_or_else(|| panic!("case {case:?}: no <groupId> in {body}"))
}

/// The `GroupId` of the default group of `vpc_id`, read through the describe that selects a
/// group by the VPC it is in.
async fn default_group_of(case: &str, router: &MultiServiceRouter, vpc_id: &str) -> String {
    let params = filters(&[
        ("vpc-id", &[vpc_id]),
        ("group-name", &[ec2::state::DEFAULT_SECURITY_GROUP_NAME]),
    ]);
    let body = ok(case, router, "DescribeSecurityGroups", &params).await;
    element(&body, "groupId")
        .unwrap_or_else(|| panic!("case {case:?}: no default group of {vpc_id} in {body}"))
}

/// The rules `DescribeSecurityGroupRules` reports for `group_id`, split by direction: the
/// `(protocol, destination)` of each, where the destination is the IPv4 or IPv6 block the rule
/// names.
async fn reported_rules(
    case: &str,
    router: &MultiServiceRouter,
    group_id: &str,
) -> (BTreeSet<Destination>, BTreeSet<Destination>) {
    let body = ok(
        case,
        router,
        "DescribeSecurityGroupRules",
        &filters(&[("group-id", &[group_id])]),
    )
    .await;
    let parsed = document(case, &body);
    let set = parsed
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name() == "securityGroupRuleSet")
        .unwrap_or_else(|| panic!("case {case:?}: no <securityGroupRuleSet> in {body}"));
    let mut inbound: BTreeSet<Destination> = BTreeSet::new();
    let mut outbound: BTreeSet<Destination> = BTreeSet::new();
    for item in set
        .children()
        .filter(|node| node.is_element() && node.tag_name().name() == "item")
    {
        let protocol = child_text(item, "ipProtocol").unwrap_or_default();
        let destination = child_text(item, "cidrIpv4")
            .or_else(|| child_text(item, "cidrIpv6"))
            .or_else(|| child_text(item, "prefixListId"))
            .unwrap_or_default();
        let entry = (protocol, destination);
        if child_text(item, "isEgress").as_deref() == Some("true") {
            outbound.insert(entry);
        } else {
            inbound.insert(entry);
        }
    }
    (inbound, outbound)
}

/// The outbound rule set a group of an IPv4-only VPC carries.
fn ipv4_only() -> BTreeSet<Destination> {
    BTreeSet::from([(
        ec2::state::ALL_IP_PROTOCOLS.to_string(),
        ec2::state::ALL_IPV4_ADDRESSES.to_string(),
    )])
}

/// The outbound rule set a group of a DUAL-STACK VPC carries: one all-protocol rule per
/// family.
fn dual_stack() -> BTreeSet<Destination> {
    let mut expected = ipv4_only();
    expected.insert((
        ec2::state::ALL_IP_PROTOCOLS.to_string(),
        ec2::state::ALL_IPV6_ADDRESSES.to_string(),
    ));
    expected
}

/// The rule, over every way a VPC comes to carry a family and both writers that seed a group.
#[tokio::test]
async fn a_new_group_carries_one_all_protocol_egress_rule_per_family_of_its_vpc() {
    let (router, _engine) = super::ec2_query::emulator();

    // An IPv4-only VPC, a dual-stack one whose block Amazon chose at the create, a dual-stack
    // one whose block the request brought at the create, and one that became dual-stack
    // AFTERWARDS through `AssociateVpcCidrBlock`.
    let ipv4_only_vpc = create_vpc("an IPv4-only VPC", &router, "10.11.0.0/16", &[]).await;
    let amazon_dual = create_vpc(
        "a dual-stack VPC Amazon chose the block for",
        &router,
        "10.12.0.0/16",
        &[param("AmazonProvidedIpv6CidrBlock", "true")],
    )
    .await;
    let brought_dual = create_vpc(
        "a dual-stack VPC whose block the request brought",
        &router,
        "10.13.0.0/16",
        &[
            param("Ipv6CidrBlock", BROUGHT_IPV6_BLOCK),
            param("Ipv6Pool", IPV6_POOL),
        ],
    )
    .await;
    let associated_later = create_vpc("a VPC that gains IPv6 later", &router, "10.14.0.0/16", &[]).await;
    ok(
        "associating the block afterwards",
        &router,
        "AssociateVpcCidrBlock",
        &[
            param("VpcId", &associated_later),
            param("AmazonProvidedIpv6CidrBlock", "true"),
        ],
    )
    .await;

    // (case, the VPC, the outbound rules a group created in it must carry)
    let rows: Vec<(&str, &str, BTreeSet<Destination>)> = vec![
        ("an IPv4-only VPC", ipv4_only_vpc.as_str(), ipv4_only()),
        (
            "a dual-stack VPC, block chosen by Amazon",
            amazon_dual.as_str(),
            dual_stack(),
        ),
        (
            "a dual-stack VPC, block brought by the request",
            brought_dual.as_str(),
            dual_stack(),
        ),
        (
            "a VPC that gained its IPv6 block after the create",
            associated_later.as_str(),
            dual_stack(),
        ),
    ];

    for (index, (case, vpc_id, expected)) in rows.iter().enumerate() {
        let group_id = create_group(case, &router, vpc_id, &format!("seeded-{index}")).await;
        let (inbound, outbound) = reported_rules(case, &router, &group_id).await;
        assert!(
            inbound.is_empty(),
            "case {case:?}: a new group has no inbound rules, got {inbound:?}"
        );
        assert_eq!(
            &outbound, expected,
            "case {case:?}: expected the egress rules {expected:?}, got {outbound:?}"
        );
    }

    // The SAME seeding through the other writer: the default group a VPC comes with, for the
    // same VPCs — the families of the VPC decide its rules too, so the two writers cannot
    // disagree about what a new group's outbound rules are.
    for (case, vpc_id, expected) in &rows {
        // The VPC that gained its block afterwards had its default group seeded BEFORE that
        // association, so its default group is the IPv4-only one: a later association does not
        // rewrite the rules of a group that already exists.
        let expected = if *vpc_id == associated_later.as_str() {
            ipv4_only()
        } else {
            expected.clone()
        };
        let group_id = default_group_of(case, &router, vpc_id).await;
        let (_, outbound) = reported_rules(case, &router, &group_id).await;
        assert_eq!(
            outbound, expected,
            "case {case:?}: expected the default group's egress rules {expected:?}, \
             got {outbound:?}"
        );
    }
}

/// The consequence a client sees: the IPv6 rule a dual-stack group already has cannot be
/// authorized a second time, while the same grant on an IPv4-only group is new.
#[tokio::test]
async fn authorizing_the_ipv6_egress_a_dual_stack_group_already_has_is_a_duplicate() {
    let (router, _engine) = super::ec2_query::emulator();
    let dual = create_vpc(
        "the dual-stack VPC",
        &router,
        "10.21.0.0/16",
        &[param("AmazonProvidedIpv6CidrBlock", "true")],
    )
    .await;
    let single = create_vpc("the IPv4-only VPC", &router, "10.22.0.0/16", &[]).await;

    // (case, the VPC the group is in, the HTTP status the grant earns, the error code)
    let rows: [(&str, &str, u16, &str); 2] = [
        (
            "a group of a dual-stack VPC already has ::/0 outbound",
            dual.as_str(),
            400,
            "InvalidPermission.Duplicate",
        ),
        (
            "a group of an IPv4-only VPC does not",
            single.as_str(),
            200,
            "",
        ),
    ];

    for (index, (case, vpc_id, expected_status, expected_code)) in rows.into_iter().enumerate() {
        let group_id = create_group(case, &router, vpc_id, &format!("authorized-{index}")).await;
        let (status, body) = op(
            &router,
            "AuthorizeSecurityGroupEgress",
            &[
                param("GroupId", &group_id),
                param("IpPermissions.1.IpProtocol", ec2::state::ALL_IP_PROTOCOLS),
                param(
                    "IpPermissions.1.Ipv6Ranges.1.CidrIpv6",
                    ec2::state::ALL_IPV6_ADDRESSES,
                ),
            ],
        )
        .await;
        assert_eq!(
            status, expected_status,
            "case {case:?}: expected HTTP {expected_status}, got {status} with body {body}"
        );
        if !expected_code.is_empty() {
            let code = error_code(&body);
            assert_eq!(
                code, expected_code,
                "case {case:?}: expected the code {expected_code:?}, got {code:?} in {body}"
            );
        }
        // Either way the group ends up with exactly the two families' outbound rules: the
        // refusal added nothing, and the grant that was new added the rule it asked for.
        let (_, outbound) = reported_rules(case, &router, &group_id).await;
        assert_eq!(
            outbound,
            dual_stack(),
            "case {case:?}: expected both families outbound after the call, got {outbound:?}"
        );
    }
}
