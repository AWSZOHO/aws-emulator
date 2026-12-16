// SPDX-License-Identifier: CC0-1.0

//! The rule: a subnet CIDR block that OVERLAPS a block a subnet of the same VPC already holds
//! is refused `InvalidSubnet.Conflict`, and WHICH of EC2's two sentences it carries is a fact of
//! the OPERATION that was given the block — the CREATE of a subnet names the address family of
//! an IPv6 block it refuses ("The IPv6 CIDR '<block>' conflicts with another subnet", beside
//! "The CIDR '<block>' conflicts with another subnet" for an IPv4 one), while the association
//! that gives an EXISTING subnet a block carries the family-neutral sentence, with the block
//! taken from the request.
//!
//! A create carries a block of each family at once, so the qualifier is what tells a client
//! which of the two conflicted; a call given ONE block has already said which family it means.
//! The rows span what that generalises over: the address family, the shape of the overlap (the
//! identical block, one inside the held block, one that contains it), the block sizes involved,
//! and WHICH operation gives the subnet its block — `CreateSubnet` for either family and
//! `AssociateSubnetCidrBlock` for the IPv6 one.
//!
//! Driven over the wire the service actually speaks: `ec2Query` — an
//! `application/x-www-form-urlencoded` POST whose body carries `Action=<Operation>`, answered
//! with XML.

use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-east-1";

/// The code EC2 refuses an overlapping subnet block with.
const INVALID_SUBNET_CONFLICT: &str = "InvalidSubnet.Conflict";

/// The IPv6 block the fixture VPC brings, wide enough to carve every row's block out of.
const VPC_IPV6_BLOCK: &str = "2001:db8:ab00::/40";

/// The EC2 address pool the brought block is declared to come out of ("You must also specify
/// Ipv6Pool in the request", `CreateVpcRequest$Ipv6CidrBlock`).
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

/// A dual-stack VPC carrying [`VPC_IPV6_BLOCK`] and `cidr_block`, as its id.
async fn dual_stack_vpc(case: &str, router: &MultiServiceRouter, cidr_block: &str) -> String {
    let body = ok(
        case,
        router,
        "CreateVpc",
        &[
            param("CidrBlock", cidr_block),
            param("Ipv6CidrBlock", VPC_IPV6_BLOCK),
            param("Ipv6Pool", IPV6_POOL),
        ],
    )
    .await;
    member(case, &body, "vpcId")
}

/// One row: the case, the IPv4 block the request names, the IPv6 block it names (if any), and
/// the message the refusal must carry.
struct Row {
    case: &'static str,
    cidr_block: &'static str,
    ipv6_cidr_block: Option<&'static str>,
    expected_message: String,
}

/// The sentence EC2 words for an overlap of `family` ("" for IPv4, "IPv6 " for IPv6) naming
/// `block` — written out here rather than imported, so the suite pins the text a client reads.
fn conflict_sentence(family: &str, block: &str) -> String {
    format!("The {family}CIDR '{block}' conflicts with another subnet")
}

/// THE RULE through `CreateSubnet`: each family's overlap is refused with that family's
/// sentence, naming the block the request sent.
#[tokio::test]
async fn create_subnet_names_the_family_of_the_block_that_conflicts() {
    let (router, _engine) = super::ec2_query::emulator();
    let vpc_id = dual_stack_vpc("the fixture VPC", &router, "10.90.0.0/16").await;
    // The subnet every row below overlaps: an IPv4 /24 and an IPv6 /64 of the VPC's blocks.
    ok(
        "the held subnet",
        &router,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", "10.90.1.0/24"),
            param("Ipv6CidrBlock", "2001:db8:ab00:1::/64"),
        ],
    )
    .await;

    let rows: Vec<Row> = vec![
        Row {
            case: "the IPv4 block the subnet holds",
            cidr_block: "10.90.1.0/24",
            ipv6_cidr_block: None,
            expected_message: conflict_sentence("", "10.90.1.0/24"),
        },
        Row {
            case: "an IPv4 block inside the one the subnet holds",
            cidr_block: "10.90.1.64/28",
            ipv6_cidr_block: None,
            expected_message: conflict_sentence("", "10.90.1.64/28"),
        },
        Row {
            case: "an IPv4 block that contains the one the subnet holds",
            cidr_block: "10.90.0.0/16",
            ipv6_cidr_block: None,
            expected_message: conflict_sentence("", "10.90.0.0/16"),
        },
        Row {
            case: "the IPv6 block the subnet holds",
            // A free IPv4 block, so the refusal can only be about the IPv6 one.
            cidr_block: "10.90.2.0/24",
            ipv6_cidr_block: Some("2001:db8:ab00:1::/64"),
            expected_message: conflict_sentence("IPv6 ", "2001:db8:ab00:1::/64"),
        },
        Row {
            case: "an IPv6 block that contains the one the subnet holds",
            cidr_block: "10.90.3.0/24",
            ipv6_cidr_block: Some("2001:db8:ab00::/56"),
            expected_message: conflict_sentence("IPv6 ", "2001:db8:ab00::/56"),
        },
    ];

    for row in rows {
        let case = row.case;
        let mut params = vec![param("VpcId", &vpc_id), param("CidrBlock", row.cidr_block)];
        if let Some(block) = row.ipv6_cidr_block {
            params.push(param("Ipv6CidrBlock", block));
        }
        let (status, body) = op(&router, "CreateSubnet", &params).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body}"
        );
        let code = error_code(&body);
        assert_eq!(
            code, INVALID_SUBNET_CONFLICT,
            "case {case:?}: expected {INVALID_SUBNET_CONFLICT}, got {code:?} in {body}"
        );
        let message = error_message(&body);
        assert_eq!(
            message, row.expected_message,
            "case {case:?}: expected {:?}, got {message:?}",
            row.expected_message
        );
    }
}

/// THE SAME RULE through the operation that gives a subnet its IPv6 block afterwards: a call
/// given ONE block has already said which family it means, so this refusal carries EC2's
/// family-NEUTRAL sentence.
#[tokio::test]
async fn associating_an_overlapping_block_states_no_address_family() {
    let (router, _engine) = super::ec2_query::emulator();
    let vpc_id = dual_stack_vpc("the fixture VPC", &router, "10.91.0.0/16").await;
    let held = "2001:db8:ab00:5::/64";
    ok(
        "the held subnet",
        &router,
        "CreateSubnet",
        &[
            param("VpcId", &vpc_id),
            param("CidrBlock", "10.91.1.0/24"),
            param("Ipv6CidrBlock", held),
        ],
    )
    .await;

    // Each row needs a subnet of its own, a subnet holding at most one IPv6 block.
    for (index, (case, block)) in [
        ("the block the neighbour holds", held),
        ("a block that contains it", "2001:db8:ab00::/60"),
    ]
    .into_iter()
    .enumerate()
    {
        let body = ok(
            case,
            &router,
            "CreateSubnet",
            &[
                param("VpcId", &vpc_id),
                param("CidrBlock", &format!("10.91.{}.0/24", index + 10)),
            ],
        )
        .await;
        let subnet_id = member(case, &body, "subnetId");
        let (status, body) = op(
            &router,
            "AssociateSubnetCidrBlock",
            &[
                param("SubnetId", &subnet_id),
                param("Ipv6CidrBlock", block),
            ],
        )
        .await;
        assert_eq!(
            (status, error_code(&body).as_str()),
            (400, INVALID_SUBNET_CONFLICT),
            "case {case:?}: expected {INVALID_SUBNET_CONFLICT}, got {status} with body {body}"
        );
        let expected = conflict_sentence("", block);
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }
}
