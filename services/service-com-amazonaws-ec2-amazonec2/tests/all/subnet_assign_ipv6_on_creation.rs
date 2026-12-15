// SPDX-License-Identifier: CC0-1.0

//! The rule: a network interface created in a subnet whose `AssignIpv6AddressOnCreation` is
//! set RECEIVES AN IPv6 ADDRESS out of that subnet's own IPv6 range — "indicates whether a
//! network interface created in this subnet (including a network interface created by
//! `RunInstances`) receives an IPv6 address" (`Subnet$AssignIpv6AddressOnCreation`) — so the
//! attribute decides for every creator of an interface in that subnet, and a request that asks
//! for IPv6 space of its own keeps exactly what it asked for.
//!
//! The rows span what that generalises over: which call creates the interface
//! (`CreateNetworkInterface` and the primary interface a `RunInstances` mints), whether the
//! attribute is set, whether the request asks for IPv6 space itself and how much, and a subnet
//! whose attribute was turned back off — and every address handed out has to come out of the
//! subnet's block and be one no other interface of the account holds.
//!
//! Driven over the wire the service actually speaks: `ec2Query` — an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=<Operation>`, answered
//! with XML.

use std::collections::BTreeSet;

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, elements, filters};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// An AMI id of the form EC2 issues, which is all a launch needs of one here.
const AMI: &str = "ami-0123456789abcdef0";

/// The instance type every launch here asks for.
const INSTANCE_TYPE: &str = "m5.4xlarge";

/// The IPv6 block the fixture VPC brings, out of the documentation range.
const VPC_IPV6_BLOCK: &str = "2001:db8:c000::/40";

/// The EC2 address pool the brought block is declared to come out of.
const IPV6_POOL: &str = "ipv6pool-ec2-0123456789abcdef0";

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

/// One element of a response body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// A dual-stack VPC and a subnet of it carrying `ipv6_block`, as `(vpc_id, subnet_id)`.
async fn dual_stack_subnet(
    case: &str,
    router: &MultiServiceRouter,
    ipv4_block: &str,
    ipv6_block: &str,
) -> (String, String) {
    let body = ok(
        case,
        router,
        "CreateVpc",
        &[
            param("CidrBlock", ipv4_block),
            param("Ipv6CidrBlock", VPC_IPV6_BLOCK),
            param("Ipv6Pool", IPV6_POOL),
        ],
    )
    .await;
    let vpc_id = member(case, &body, "vpcId");
    let body = ok(
        case,
        router,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", ipv4_block),
            param("Ipv6CidrBlock", ipv6_block),
        ],
    )
    .await;
    let subnet_id = member(case, &body, "subnetId");
    (vpc_id, subnet_id)
}

/// Turn the subnet's `AssignIpv6AddressOnCreation` attribute to `value`.
async fn set_assign_on_creation(
    case: &str,
    router: &MultiServiceRouter,
    subnet_id: &str,
    value: bool,
) {
    ok(
        case,
        router,
        "ModifySubnetAttribute",
        &[
            param("SubnetId", subnet_id),
            param(
                "AssignIpv6AddressOnCreation.Value",
                if value { "true" } else { "false" },
            ),
        ],
    )
    .await;
}

/// The IPv6 addresses `DescribeNetworkInterfaces` reports for `network_interface_id`.
async fn interface_ipv6(
    case: &str,
    router: &MultiServiceRouter,
    network_interface_id: &str,
) -> Vec<String> {
    let body = ok(
        case,
        router,
        "DescribeNetworkInterfaces",
        &[param("NetworkInterfaceId.1", network_interface_id)],
    )
    .await;
    elements(&body, "ipv6Address")
}

/// The IPv6 addresses `DescribeInstances` reports on the interfaces of `instance_id`.
async fn instance_ipv6(case: &str, router: &MultiServiceRouter, instance_id: &str) -> Vec<String> {
    let body = ok(
        case,
        router,
        "DescribeInstances",
        &[param("InstanceId.1", instance_id)],
    )
    .await;
    elements(&body, "ipv6Address")
}

/// Whether `address` sits inside the `/64` block `block` — the test's own arithmetic, written
/// from the block rather than read off the service.
fn inside_block(block: &str, address: &str) -> bool {
    let prefix = block
        .split_once("::/")
        .map(|(head, _)| head.to_string())
        .unwrap_or_default();
    let parsed: std::net::Ipv6Addr = address.parse().expect("the service reports an IPv6 address");
    let expected: std::net::Ipv6Addr = format!("{prefix}::")
        .parse()
        .expect("a /64 block's base address");
    // A `/64` fixes the first four 16-bit groups.
    parsed.segments()[..4] == expected.segments()[..4]
}

/// THE RULE through `CreateNetworkInterface`: the subnet's attribute decides, and a request
/// that asks for its own IPv6 space keeps what it asked for.
#[tokio::test]
async fn an_interface_created_in_the_subnet_gets_the_ipv6_address_the_subnet_assigns() {
    let (router, _engine) = super::ec2_query::emulator();
    let block = "2001:db8:c000:1::/64";
    let (_, subnet_id) =
        dual_stack_subnet("the fixture", &router, "10.60.0.0/16", block).await;

    // (case, whether the attribute is set, the IPv6 space the request asks for, how many
    // addresses the interface must hold)
    let rows: Vec<(&str, bool, Vec<Param>, usize)> = vec![
        ("the attribute unset, asking for nothing", false, Vec::new(), 0),
        (
            "the attribute unset, asking for one",
            false,
            vec![param("Ipv6AddressCount", "1")],
            1,
        ),
        ("the attribute set, asking for nothing", true, Vec::new(), 1),
        (
            "the attribute set, asking for two",
            true,
            vec![param("Ipv6AddressCount", "2")],
            2,
        ),
        (
            "the attribute turned back off, asking for nothing",
            false,
            Vec::new(),
            0,
        ),
    ];

    let mut seen: BTreeSet<String> = BTreeSet::new();
    for (case, attribute, asked, expected) in rows {
        set_assign_on_creation(case, &router, &subnet_id, attribute).await;
        let mut params = vec![param("SubnetId", &subnet_id)];
        params.extend(asked);
        let body = ok(case, &router, "CreateNetworkInterface", &params).await;
        let network_interface_id = member(case, &body, "networkInterfaceId");
        let addresses = interface_ipv6(case, &router, &network_interface_id).await;
        assert_eq!(
            addresses.len(),
            expected,
            "case {case:?}: expected {expected} IPv6 address(es), got {addresses:?}"
        );
        for address in addresses {
            assert!(
                inside_block(block, &address),
                "case {case:?}: expected {address:?} to come out of {block}"
            );
            assert!(
                seen.insert(address.clone()),
                "case {case:?}: {address:?} was already handed to another interface"
            );
        }
    }
}

/// THE SAME RULE through the primary interface a launch mints: an instance launched into such
/// a subnet reports exactly one IPv6 address, out of the subnet's block, and one launched into
/// a subnet whose attribute is unset reports none.
#[tokio::test]
async fn a_launched_instance_gets_the_ipv6_address_its_subnet_assigns() {
    let (router, _engine) = super::ec2_query::emulator();
    let assigning_block = "2001:db8:c000:2::/64";
    let plain_block = "2001:db8:c000:3::/64";
    let (_, assigning) =
        dual_stack_subnet("the assigning subnet", &router, "10.61.0.0/16", assigning_block).await;
    let (_, plain) =
        dual_stack_subnet("the plain subnet", &router, "10.62.0.0/16", plain_block).await;
    set_assign_on_creation("the assigning subnet", &router, &assigning, true).await;

    // (case, the subnet launched into, its block, how many IPv6 addresses the instance holds)
    let rows: [(&str, &str, &str, usize); 2] = [
        (
            "a subnet that assigns an IPv6 address on creation",
            assigning.as_str(),
            assigning_block,
            1,
        ),
        (
            "a subnet that does not",
            plain.as_str(),
            plain_block,
            0,
        ),
    ];

    for (case, subnet_id, block, expected) in rows {
        let body = ok(
            case,
            &router,
            "RunInstances",
            &[
                param("ImageId", AMI),
                param("InstanceType", INSTANCE_TYPE),
                param("MinCount", "1"),
                param("MaxCount", "1"),
                param("SubnetId", subnet_id),
            ],
        )
        .await;
        let instance_id = member(case, &body, "instanceId");
        let addresses = instance_ipv6(case, &router, &instance_id).await;
        assert_eq!(
            addresses.len(),
            expected,
            "case {case:?}: expected {expected} IPv6 address(es) on {instance_id}, got \
             {addresses:?}"
        );
        for address in &addresses {
            assert!(
                inside_block(block, address),
                "case {case:?}: expected {address:?} to come out of {block}"
            );
        }
        // The same address the instance reports is the one its interface holds: one record,
        // read through both describes.
        let interfaces = ok(
            case,
            &router,
            "DescribeNetworkInterfaces",
            &filters(&[("attachment.instance-id", &[instance_id.as_str()])]),
        )
        .await;
        assert_eq!(
            elements(&interfaces, "ipv6Address"),
            addresses,
            "case {case:?}: the interface and the instance must report one set of addresses, \
             got {interfaces}"
        );
    }
}
