// SPDX-License-Identifier: CC0-1.0

//! WHAT A `CreateVpc` THAT NAMES BOTH AN IPAM POOL AND THE RANGE IT WANTS OUT OF IT IS ANSWERED
//! WITH WHEN THE POOL CANNOT HAND THAT RANGE OUT, driven over `ec2Query` (README.md /
//! OPERATIONS.md "Wire protocol").
//!
//! THE RULE: a VPC takes space out of an IPAM pool by being created on it, and a range the
//! request NAMES is space the pool has to hold — it has to sit inside something provisioned to
//! the pool ("the locale is the Amazon Web Services Region where this IPAM pool is available for
//! allocations", and a pool hands out only what was provisioned to it) and may meet nothing
//! already assigned out of it, because "in IPAM, an allocation is a CIDR assignment from an IPAM
//! pool to another IPAM pool or to a resource" (`IpamPoolAllocation`) and two assignments of the
//! same addresses would hand them out twice. A range failing either way is refused HTTP 400
//! `InvalidParameterValue` with ONE sentence that states both ways and names nothing of the
//! request: the create asked the pool for space it does not have to give, and which of the two
//! reasons it was is not what the sentence says.
//!
//! Why it matters: a client that asks a pool for a particular range and is refused retries with
//! another range. It can only do that if the refusal is about the RANGE — so a request this
//! emulator refuses for some reason of its own, or answers as something it does not implement,
//! leaves that client unable to tell a range it should move off from a surface that serves
//! nothing.
//!
//! The rows differ along what the rule generalises over: HOW the named range relates to the
//! pool's space (outside everything provisioned to it, exactly a range already assigned, inside
//! one, around one, meeting a range a VPC of the account already holds, meeting several at once)
//! and WHICH FAMILY's space it is (both members that name a pool go through the one resolution).
//! A range the pool really can hand out is a row too, so the sentence is not what the operation
//! answers for everything.

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, emulator, error_code, error_message};
use super::wire::{param, Param};

/// The Region every call here is signed for, which is therefore each pool's locale.
const REGION: &str = "us-east-1";

/// The IPv4 space provisioned to the pool the rows allocate out of.
const IPV4_POOL_SPACE: &str = "10.200.0.0/16";

/// The IPv6 space provisioned to the IPv6 pool.
const IPV6_POOL_SPACE: &str = "2001:db8::/48";

/// The range a caller RESERVED out of the IPv4 pool with `AllocateIpamPoolCidr`, which is then
/// space the pool has already assigned.
const IPV4_RESERVED: &str = "10.200.0.0/24";

/// The range a VPC of the account already holds out of the same pool.
const IPV4_HELD_BY_A_VPC: &str = "10.200.1.0/24";

/// The range a caller reserved out of the IPv6 pool.
const IPV6_RESERVED: &str = "2001:db8::/56";

/// The status EC2 answers a refused request with.
const REFUSED: u16 = 400;

/// The whole sentence such a refusal carries — fixed text, with nothing of the request, the pool
/// or the range it asked for in it.
const CIDR_NOT_AVAILABLE: &str = "The provided cidr either overlaps with an existing allocation \
                                  or is not a subnet of any pool cidrs in the pool.";

/// One call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// An IPAM with one pool of `family`, `space` provisioned to it and `reserved` assigned out of
/// it by a caller: the router and the pool id.
async fn pool_holding(
    case: &str,
    family: &str,
    space: &str,
    reserved: &str,
) -> (MultiServiceRouter, String) {
    let (router, _engine) = emulator();
    let ipam = ok(
        case,
        &router,
        "CreateIpam",
        &[param("OperatingRegions.1.RegionName", REGION)],
    )
    .await;
    let scope_id = member(case, &ipam, "privateDefaultScopeId");
    let created = ok(
        case,
        &router,
        "CreateIpamPool",
        &[
            param("IpamScopeId", &scope_id),
            param("AddressFamily", family),
            param("Locale", REGION),
        ],
    )
    .await;
    let pool_id = member(case, &created, "ipamPoolId");
    ok(
        case,
        &router,
        "ProvisionIpamPoolCidr",
        &[param("IpamPoolId", &pool_id), param("Cidr", space)],
    )
    .await;
    ok(
        case,
        &router,
        "AllocateIpamPoolCidr",
        &[param("IpamPoolId", &pool_id), param("Cidr", reserved)],
    )
    .await;
    (router, pool_id)
}

/// Assert that `CreateVpc` carrying `members` is refused with the one sentence.
async fn refused_for_the_range(case: &str, router: &MultiServiceRouter, members: &[Param]) {
    let (status, body) = call(router, REGION, "CreateVpc", members).await;
    assert_eq!(
        status, REFUSED,
        "case {case:?}: expected HTTP {REFUSED}, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body).as_str(),
        ec2::state::INVALID_PARAMETER_VALUE,
        "case {case:?}: expected the parameter-value class, got {body}"
    );
    assert_eq!(
        error_message(&body),
        CIDR_NOT_AVAILABLE,
        "case {case:?}: expected the sentence a pool that cannot hand the range out carries, got \
         {body}"
    );
}

/// THE RULE over the IPv4 member pair, across the ways a named range can be space the pool does
/// not have to give.
#[tokio::test]
async fn a_vpc_on_a_range_an_ipam_pool_cannot_hand_out_is_refused_for_that_range() {
    let case = "a pool holding a reservation and a VPC's range";
    let (router, pool_id) = pool_holding(
        case,
        ec2::state::ADDRESS_FAMILY_IPV4,
        IPV4_POOL_SPACE,
        IPV4_RESERVED,
    )
    .await;
    // ... and a VPC of the account created on another range out of the same pool, which is the
    // other kind of assignment the pool holds.
    ok(
        case,
        &router,
        "CreateVpc",
        &[
            param("Ipv4IpamPoolId", &pool_id),
            param("CidrBlock", IPV4_HELD_BY_A_VPC),
        ],
    )
    .await;

    // (case, the range the create asks the pool for)
    let rows: [(&str, &str); 6] = [
        (
            "a range inside nothing provisioned to the pool",
            "10.210.1.0/24",
        ),
        ("exactly a range the pool has already assigned", IPV4_RESERVED),
        ("a range inside one the pool has assigned", "10.200.0.0/26"),
        ("a range an assigned one sits inside", "10.200.0.0/22"),
        ("a range a VPC of the account already holds", IPV4_HELD_BY_A_VPC),
        (
            "a range meeting every assignment the pool holds",
            IPV4_POOL_SPACE,
        ),
    ];

    for (row, requested) in rows {
        refused_for_the_range(
            row,
            &router,
            &[
                param("Ipv4IpamPoolId", &pool_id),
                param("CidrBlock", requested),
            ],
        )
        .await;
    }

    // ... and a range the pool really does have to give is served, so the sentence above is
    // about the RANGE rather than about asking a pool for one.
    let case = "a free range inside the pool's own space";
    let served = ok(
        case,
        &router,
        "CreateVpc",
        &[
            param("Ipv4IpamPoolId", &pool_id),
            param("CidrBlock", "10.200.9.0/24"),
        ],
    )
    .await;
    assert_eq!(
        member(case, &served, "cidrBlock"),
        "10.200.9.0/24",
        "case {case:?}: expected the VPC to cover the range it asked the pool for, got {served}"
    );
}

/// THE SAME RULE over the IPv6 member pair: both members that name a pool are settled by one
/// resolution, so a range of the other family that the pool cannot hand out carries the same
/// sentence.
#[tokio::test]
async fn a_vpc_on_an_ipv6_range_an_ipam_pool_cannot_hand_out_is_refused_for_that_range() {
    let case = "an IPv6 pool holding a reservation";
    let (router, pool_id) = pool_holding(
        case,
        ec2::state::ADDRESS_FAMILY_IPV6,
        IPV6_POOL_SPACE,
        IPV6_RESERVED,
    )
    .await;

    // (case, the IPv6 range the create asks the pool for)
    let rows: [(&str, &str); 3] = [
        (
            "an IPv6 range inside nothing provisioned to the pool",
            "2001:db9::/56",
        ),
        (
            "exactly an IPv6 range the pool has already assigned",
            IPV6_RESERVED,
        ),
        (
            "an IPv6 range an assigned one sits inside",
            "2001:db8::/52",
        ),
    ];

    for (row, requested) in rows {
        refused_for_the_range(
            row,
            &router,
            &[
                // The VPC's own IPv4 range, which every create states one way or another: this
                // row is about the IPv6 range it asks the pool for.
                param("CidrBlock", "10.1.0.0/16"),
                param("Ipv6IpamPoolId", &pool_id),
                param("Ipv6CidrBlock", requested),
            ],
        )
        .await;
    }
}
