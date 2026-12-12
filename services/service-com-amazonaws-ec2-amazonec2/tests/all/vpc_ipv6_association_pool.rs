// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for the ADDRESS POOL a VPC's IPv6 CIDR block association reports, driven
//! over the wire the service actually speaks, `ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness.
//!
//! The rule under test is that AN IPv6 CIDR BLOCK ASSOCIATION REPORTS WHERE ITS BLOCK CAME
//! FROM: "the ID of the IPv6 address pool from which the IPv6 CIDR block is allocated"
//! (`VpcIpv6CidrBlockAssociation$Ipv6Pool`) — Amazon's own pool, which EC2 names `Amazon`,
//! for a block `AmazonProvidedIpv6CidrBlock` asked for, and the account's own
//! `ipv6pool-ec2-` pool for a block it brought — beside the source that allocated the space
//! (`$IpSource`) and whether that space is advertised on the internet
//! (`$Ipv6AddressAttribute`). Those three are facts of the BLOCK, so every call that reports
//! an association reports them identically, and a SUBNET block cut out of the VPC's reports
//! the source and the attribute of the block it was cut from.
//!
//! The rows differ along what the rule generalises over: which call made the association
//! (`CreateVpc` or `AssociateVpcCidrBlock`), where the block came from (Amazon-provided or
//! brought by the caller), and which call reports it (the create, the read-back, a read
//! narrowed by the pool filter).

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, filters, indexed};
use super::wire::{child, child_text, document, param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The IPv6 address pool the account's own blocks below are brought from.
const IPV6_POOL: &str = "ipv6pool-ec2-0123456789abcdef0";

/// One `action` call carrying `params`, as its HTTP status and XML body.
async fn op(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = op(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a response body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// A member of the one IPv6 CIDR block association a body carries — its own member, or one
/// inside its `ipv6CidrBlockState`.
///
/// Beside [`super::wire::ipv6_association`], which reads the `ipv6CidrBlockAssociationSet` of
/// the VPC a body reports: this suite also reads the SINGLE `ipv6CidrBlockAssociation` member
/// `AssociateVpcCidrBlock` answers, which is no set at all — so the association is found by
/// the member every form of it carries, the block itself, and both forms are read one way.
fn association_member(case: &str, body: &str, name: &str) -> String {
    let parsed = document(case, body);
    let association = parsed
        .descendants()
        .find(|node| node.is_element() && child_text(*node, "ipv6CidrBlock").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no IPv6 CIDR association in {body}"));
    child_text(association, name)
        .or_else(|| {
            child(association, "ipv6CidrBlockState")
                .and_then(|state| child_text(state, name))
        })
        .unwrap_or_else(|| {
            panic!("case {case:?}: no <{name}> on the IPv6 association in {body}")
        })
}

/// What one row asks for and what the association it makes must report.
struct Row {
    /// The case name every assertion of the row carries.
    case: &'static str,
    /// The VPC's IPv4 block, so each row has a VPC of its own.
    cidr_block: &'static str,
    /// Whether the row asks Amazon to provide the block, rather than naming one of its own.
    amazon_provided: bool,
    /// The block the row brings, where it brings one.
    brought_block: Option<&'static str>,
    /// Whether the row associates the block with `AssociateVpcCidrBlock` after the create,
    /// rather than at the create itself.
    associated_afterwards: bool,
    /// The `Ipv6Pool` the association must report.
    expected_pool: &'static str,
    /// The `IpSource` it must report.
    expected_source: &'static str,
}

/// THE RULE: every row's association reports the pool its block came out of, with the source
/// and the address attribute of that space — in the answer of the call that made it, in the
/// read-back through `DescribeVpcs`, and in a read narrowed by the pool filter.
#[tokio::test]
async fn an_ipv6_association_reports_the_pool_its_block_came_from() {
    let (router, _engine) = super::ec2_query::emulator();

    let rows = [
        Row {
            case: "an Amazon-provided block at the create",
            cidr_block: "10.180.0.0/16",
            amazon_provided: true,
            brought_block: None,
            associated_afterwards: false,
            expected_pool: ec2::state::IPV6_POOL_AMAZON,
            expected_source: ec2::state::IP_SOURCE_AMAZON,
        },
        Row {
            case: "a brought block at the create",
            cidr_block: "10.181.0.0/16",
            amazon_provided: false,
            brought_block: Some("2001:db8:180::/56"),
            associated_afterwards: false,
            expected_pool: IPV6_POOL,
            expected_source: ec2::state::IP_SOURCE_BYOIP,
        },
        Row {
            case: "an Amazon-provided block associated afterwards",
            cidr_block: "10.182.0.0/16",
            amazon_provided: true,
            brought_block: None,
            associated_afterwards: true,
            expected_pool: ec2::state::IPV6_POOL_AMAZON,
            expected_source: ec2::state::IP_SOURCE_AMAZON,
        },
        Row {
            case: "a brought block associated afterwards",
            cidr_block: "10.183.0.0/16",
            amazon_provided: false,
            brought_block: Some("2001:db8:280::/56"),
            associated_afterwards: true,
            expected_pool: IPV6_POOL,
            expected_source: ec2::state::IP_SOURCE_BYOIP,
        },
    ];

    for row in rows {
        let case = row.case;
        // The IPv6 members the row's block needs, whichever call carries them.
        let mut ipv6_params = Vec::new();
        if row.amazon_provided {
            ipv6_params.push(param("AmazonProvidedIpv6CidrBlock", "true"));
        }
        if let Some(block) = row.brought_block {
            ipv6_params.push(param("Ipv6CidrBlock", block));
            ipv6_params.push(param("Ipv6Pool", IPV6_POOL));
        }

        let mut create_params = vec![param("CidrBlock", row.cidr_block)];
        if !row.associated_afterwards {
            create_params.extend(ipv6_params.iter().cloned());
        }
        let created = ok(case, &router, "CreateVpc", &create_params).await;
        let vpc_id = member(case, &created, "vpcId");

        let answered = if row.associated_afterwards {
            let mut params = vec![param("VpcId", &vpc_id)];
            params.extend(ipv6_params);
            ok(case, &router, "AssociateVpcCidrBlock", &params).await
        } else {
            created
        };

        // The association as the call that made it answered it, and as the read-back
        // reports it: the same three facts both times.
        let described = ok(
            case,
            &router,
            "DescribeVpcs",
            &indexed("VpcId", &[vpc_id.as_str()]),
        )
        .await;
        for (source_of_the_body, body) in [("the call", &answered), ("DescribeVpcs", &described)] {
            for (name, expected) in [
                ("ipv6Pool", row.expected_pool),
                ("ipSource", row.expected_source),
                (
                    "ipv6AddressAttribute",
                    ec2::state::IPV6_ADDRESS_PUBLIC,
                ),
            ] {
                let reported = association_member(case, body, name);
                assert_eq!(
                    reported, expected,
                    "case {case:?}: {source_of_the_body} reported {name} {reported:?}, \
                     expected {expected:?} in {body}"
                );
            }
        }

        // And the pool is what a read NARROWED by it finds, so the value the association
        // reports is the value the store holds rather than one written on the way out.
        let filtered = ok(
            case,
            &router,
            "DescribeVpcs",
            &filters(&[(
                "ipv6-cidr-block-association.ipv6-pool",
                &[row.expected_pool],
            )]),
        )
        .await;
        assert!(
            filtered.contains(&vpc_id),
            "case {case:?}: a read narrowed by the pool {pool:?} must find {vpc_id}, got \
             {filtered}",
            pool = row.expected_pool,
        );
    }
}

/// The same facts one resource down: a SUBNET's IPv6 association reports the source and the
/// attribute of the VPC block its own block was cut out of, whichever pool that block came
/// from.
#[tokio::test]
async fn a_subnet_association_reports_the_source_of_the_vpc_block_it_was_cut_from() {
    let (router, _engine) = super::ec2_query::emulator();

    // (case, the VPC's IPv4 block, the IPv6 members, the subnet's IPv4 block, the expected
    //  source)
    let rows: Vec<(&str, &str, Vec<Param>, &str, &str)> = vec![
        (
            "a block of an Amazon-provided VPC block",
            "10.190.0.0/16",
            vec![param("AmazonProvidedIpv6CidrBlock", "true")],
            "10.190.1.0/24",
            ec2::state::IP_SOURCE_AMAZON,
        ),
        (
            "a block of a brought VPC block",
            "10.191.0.0/16",
            vec![
                param("Ipv6CidrBlock", "2001:db8:380::/56"),
                param("Ipv6Pool", IPV6_POOL),
            ],
            "10.191.1.0/24",
            ec2::state::IP_SOURCE_BYOIP,
        ),
    ];

    for (case, vpc_block, ipv6_params, subnet_block, expected_source) in rows {
        let mut params = vec![param("CidrBlock", vpc_block)];
        params.extend(ipv6_params);
        let created = ok(case, &router, "CreateVpc", &params).await;
        let vpc_id = member(case, &created, "vpcId");
        // The VPC's own block, so the subnet's is cut out of the block the VPC really holds
        // rather than out of a value this suite wrote down.
        let vpc_ipv6_block = association_member(case, &created, "ipv6CidrBlock");

        let subnet = ok(
            case,
            &router,
            "CreateSubnet",
            &[
                param("VpcId", &vpc_id),
                param("CidrBlock", subnet_block),
                // The whole block the VPC holds is of a published subnet block size, so a
                // subnet may take it as it stands.
                param("Ipv6CidrBlock", &vpc_ipv6_block),
            ],
        )
        .await;
        let subnet_id = member(case, &subnet, "subnetId");
        let described = ok(
            case,
            &router,
            "DescribeSubnets",
            &indexed("SubnetId", &[subnet_id.as_str()]),
        )
        .await;
        for body in [&subnet, &described] {
            let reported = association_member(case, body, "ipSource");
            assert_eq!(
                reported, expected_source,
                "case {case:?}: expected the source of the VPC block it was cut from, \
                 got {reported:?} in {body}"
            );
            let attribute = association_member(case, body, "ipv6AddressAttribute");
            assert_eq!(
                attribute,
                ec2::state::IPV6_ADDRESS_PUBLIC,
                "case {case:?}: expected the attribute of the VPC block it was cut from, \
                 got {attribute:?} in {body}"
            );
            let block = association_member(case, body, "ipv6CidrBlock");
            assert_eq!(
                block, vpc_ipv6_block,
                "case {case:?}: expected the subnet to hold {vpc_ipv6_block:?}, got {block:?}"
            );
        }
    }
}
