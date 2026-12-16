// SPDX-License-Identifier: CC0-1.0

//! The WIDTH and the spread of the identifier an IPAM pool allocation is minted with, driven
//! over `ec2Query` (README.md / OPERATIONS.md "Wire protocol").
//!
//! THE RULE: an `IpamPoolAllocationId` is an OPAQUE identifier — the literal prefix
//! `ipam-pool-alloc-` followed by exactly 33 lowercase hexadecimal digits drawn across the whole
//! width of the identifier space — and the same value is what a reported row carries under both
//! of the names it spells its id with. The model constrains neither the length nor the pattern
//! of `IpamPoolAllocationId` (`smithy_query(query="shape",shape="IpamPoolAllocationId")` is a
//! bare string), so the width is the one AWS hands out.
//!
//! This suite asserts the two halves of that rule the crate's other allocation suites cannot:
//!
//! 1. the WIDTH itself. [`super::get_ipam_pool_allocations`],
//!    [`super::allocate_ipam_pool_cidr`], [`super::ipam_pool_allocation_lifecycle`] and
//!    [`super::always_reported_response_members`] all assert the form through the crate's own
//!    `IPAM_POOL_ALLOCATION_ID_DIGITS`, so they hold for whatever width that constant names;
//!    here the prefix and the 33 digits are written out, so a change to that constant fails
//!    this test instead of being re-asserted by it. The rows are the four ways an allocation
//!    comes to be, because the id is the SHAPE's and not one handler's.
//! 2. the SPREAD across that width. The suites above rule out the one shape a rendered counter
//!    takes (a run of leading zeros); this one asserts the property behind it — two ids minted
//!    one after the other differ in their LEADING digits, where a count rendered in hexadecimal
//!    shares every digit but its last few with its neighbour.
//!
//! The suite keeps its own `call`/`ok`/`member` wrappers over the shared [`super::ec2_query`]
//! harness, which is how every other suite in this crate is arranged.

use ec2::state::{
    ADDRESS_FAMILY_IPV4, IPAM_POOL_ALLOCATION_ID_DIGITS, IPAM_POOL_ALLOCATION_ID_PREFIX,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, emulator};
use super::wire::{Param, child_text, document, is_hex_id, param};

/// The Region every call here is signed for, and the locale of every pool it creates: a pool a
/// VPC of this Region takes space out of has to name it (`AllocateIpamPoolCidr`).
const REGION: &str = "us-east-1";

/// The space provisioned to the pool every test here allocates out of.
const POOL_SPACE: &str = "10.123.0.0/16";

/// The per-pool read every allocation of this suite is proved through.
const GET: &str = "GetIpamPoolAllocations";

/// The literal prefix an `IpamPoolAllocationId` begins with, which is also how the id reads on
/// the wire: `ipam-pool-alloc-` and then the suffix below.
const MINTED_PREFIX: &str = "ipam-pool-alloc";

/// How many lowercase hexadecimal digits follow that prefix: 33, the width AWS hands an
/// allocation's id out at. Written out rather than read off the crate's own constant, so this
/// suite pins the WIDTH and not merely the crate's agreement with itself.
const MINTED_SUFFIX_DIGITS: usize = 33;

/// How many LEADING digits two ids minted one after the other may share before the suffix is
/// reading as a count rather than as an opaque identifier: a counter rendered in hexadecimal
/// shares every digit but its last few with its neighbour, so a generous bound well short of the
/// full width separates the two.
const MAX_SHARED_LEADING_DIGITS: usize = 8;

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

/// One element of a response body, or a panic naming the case and showing the body.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// One IPAM pool of this Region with [`POOL_SPACE`] provisioned to it: the router, the scope the
/// pool lives in and the pool id.
async fn pool_with_space(case: &str) -> (MultiServiceRouter, String, String) {
    let (router, _engine) = emulator();
    let ipam = ok(case, &router, "CreateIpam", &[]).await;
    let scope_id = member(case, &ipam, "privateDefaultScopeId");
    let created = ok(
        case,
        &router,
        "CreateIpamPool",
        &[
            param("IpamScopeId", &scope_id),
            param("AddressFamily", ADDRESS_FAMILY_IPV4),
            param("Locale", REGION),
        ],
    )
    .await;
    let pool_id = member(case, &created, "ipamPoolId");
    ok(
        case,
        &router,
        "ProvisionIpamPoolCidr",
        &[param("IpamPoolId", &pool_id), param("Cidr", POOL_SPACE)],
    )
    .await;
    (router, scope_id, pool_id)
}

/// The id of one reported allocation, under both of the names the row spells it with.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ReportedId {
    /// `ipamPoolAllocationId`, the modelled spelling.
    modelled: String,
    /// `allocationId`, the second spelling the live wire renders beside it.
    second: Option<String>,
}

/// Every allocation `body` reports, as the ids it carries, sorted so two reads of one store
/// compare equal whatever order they answered in.
fn reported_ids(case: &str, body: &str) -> Vec<ReportedId> {
    let parsed = document(case, body);
    let mut found: Vec<ReportedId> = parsed
        .descendants()
        .filter(|node| node.is_element() && child_text(*node, "ipamPoolAllocationId").is_some())
        .map(|node| ReportedId {
            modelled: child_text(node, "ipamPoolAllocationId").unwrap_or_default(),
            second: child_text(node, "allocationId"),
        })
        .collect();
    found.sort();
    found
}

/// What the per-pool read reports for `pool_id`.
async fn held(case: &str, router: &MultiServiceRouter, pool_id: &str) -> Vec<ReportedId> {
    let body = ok(case, router, GET, &[param("IpamPoolId", pool_id)]).await;
    reported_ids(case, &body)
}

/// Assert that `reported` carries the minted form under both of its names.
fn assert_minted_form(case: &str, row: &str, reported: &ReportedId) {
    let id = reported.modelled.as_str();
    assert!(
        is_hex_id(MINTED_PREFIX, id, MINTED_SUFFIX_DIGITS),
        "case {case:?}/{row:?}: expected {MINTED_PREFIX}- and {MINTED_SUFFIX_DIGITS} lowercase \
         hexadecimal digits, got {id:?}"
    );
    assert_eq!(
        reported.second.as_deref(),
        Some(id),
        "case {case:?}/{row:?}: both id members must carry one value, got {reported:?}"
    );
}

/// How many leading digits the suffixes of `left` and `right` have in common.
fn shared_leading_digits(left: &str, right: &str) -> usize {
    let suffix = |id: &str| {
        id.strip_prefix(MINTED_PREFIX)
            .and_then(|rest| rest.strip_prefix('-'))
            .unwrap_or_default()
            .to_string()
    };
    suffix(left)
        .chars()
        .zip(suffix(right).chars())
        .take_while(|(one, other)| one == other)
        .count()
}

// ---------------------------------------------------------------------------
// The width, over every way an allocation comes to be
// ---------------------------------------------------------------------------

/// How one allocation of the table below came to be.
#[derive(Debug, Clone, Copy)]
enum MadeBy {
    /// `AllocateIpamPoolCidr` naming the range itself.
    CallerNamingTheRange(&'static str),
    /// `AllocateIpamPoolCidr` naming only how large a range it wants.
    CallerNamingASize(&'static str),
    /// `CreateVpc` taking the VPC's CIDR block out of the pool.
    AVpc(&'static str),
    /// `CreateIpamPool` within the pool, with a range provisioned to it out of this pool's
    /// space — the other assignment `IpamPoolAllocation` names.
    APoolWithin(&'static str),
}

/// RULE 1: every allocation, however it came to be, is reported under an id of the literal
/// prefix and exactly 33 lowercase hexadecimal digits, under both of the names a row spells its
/// id with.
#[tokio::test]
async fn every_minted_allocation_id_is_the_prefix_and_33_hexadecimal_digits() {
    let case = "the minted width";

    // The crate's own width has to BE that width: the mint of an id and the reading of its form
    // both go through this constant, so a drift here would be invisible to every suite that
    // asserts the form through it.
    assert_eq!(
        IPAM_POOL_ALLOCATION_ID_DIGITS, MINTED_SUFFIX_DIGITS,
        "case {case:?}: expected the crate to mint {MINTED_SUFFIX_DIGITS} digits, got \
         {IPAM_POOL_ALLOCATION_ID_DIGITS}"
    );
    assert_eq!(
        IPAM_POOL_ALLOCATION_ID_PREFIX, MINTED_PREFIX,
        "case {case:?}: expected the prefix {MINTED_PREFIX:?}, got \
         {IPAM_POOL_ALLOCATION_ID_PREFIX:?}"
    );

    // (the row, how the allocation was made)
    let rows: [(&str, MadeBy); 4] = [
        (
            "a caller's allocation of a named range",
            MadeBy::CallerNamingTheRange("10.123.1.0/24"),
        ),
        (
            "a caller's allocation of a chosen range",
            MadeBy::CallerNamingASize("28"),
        ),
        ("the allocation a VPC holds", MadeBy::AVpc("20")),
        (
            "the allocation a pool within this one holds",
            MadeBy::APoolWithin("18"),
        ),
    ];

    for (row, made_by) in rows {
        let (router, scope_id, pool_id) = pool_with_space(case).await;
        match made_by {
            MadeBy::CallerNamingTheRange(cidr) => {
                let body = ok(
                    case,
                    &router,
                    "AllocateIpamPoolCidr",
                    &[param("IpamPoolId", &pool_id), param("Cidr", cidr)],
                )
                .await;
                // The rule reaches the operation that MAKES the allocation too: it reports the
                // same shape, so it reports an id of the same width.
                let answered = reported_ids(case, &body);
                assert_eq!(
                    answered.len(),
                    1,
                    "case {case:?}/{row:?}: expected one allocation in the answer, got \
                     {answered:?}"
                );
                assert_minted_form(case, row, &answered[0]);
            }
            MadeBy::CallerNamingASize(netmask_length) => {
                ok(
                    case,
                    &router,
                    "AllocateIpamPoolCidr",
                    &[
                        param("IpamPoolId", &pool_id),
                        param("NetmaskLength", netmask_length),
                    ],
                )
                .await;
            }
            MadeBy::AVpc(netmask_length) => {
                ok(
                    case,
                    &router,
                    "CreateVpc",
                    &[
                        param("Ipv4IpamPoolId", &pool_id),
                        param("Ipv4NetmaskLength", netmask_length),
                    ],
                )
                .await;
            }
            MadeBy::APoolWithin(netmask_length) => {
                let within = ok(
                    case,
                    &router,
                    "CreateIpamPool",
                    &[
                        param("IpamScopeId", &scope_id),
                        param("AddressFamily", ADDRESS_FAMILY_IPV4),
                        param("Locale", REGION),
                        param("SourceIpamPoolId", &pool_id),
                    ],
                )
                .await;
                let within_id = member(case, &within, "ipamPoolId");
                ok(
                    case,
                    &router,
                    "ProvisionIpamPoolCidr",
                    &[
                        param("IpamPoolId", &within_id),
                        param("NetmaskLength", netmask_length),
                    ],
                )
                .await;
            }
        }

        let reported = held(case, &router, &pool_id).await;
        assert_eq!(
            reported.len(),
            1,
            "case {case:?}/{row:?}: expected the pool to report one allocation, got {reported:?}"
        );
        assert_minted_form(case, row, &reported[0]);
    }
}

// ---------------------------------------------------------------------------
// The spread across that width
// ---------------------------------------------------------------------------

/// RULE 2: the ids of one pool's allocations differ across the WHOLE width — what makes them
/// opaque identifiers rather than a count rendered in hexadecimal, whose neighbours share every
/// digit but their last.
///
/// The rows differ along the size and the position of the range allocated, so no two ids are
/// minted for one shape of request.
#[tokio::test]
async fn minted_allocation_ids_differ_across_their_whole_width() {
    let case = "the spread across the width";
    let (router, _scope_id, pool_id) = pool_with_space(case).await;

    let ranges = [
        "10.123.1.0/24",
        "10.123.2.0/25",
        "10.123.3.0/26",
        "10.123.4.0/24",
    ];
    for cidr in ranges {
        ok(
            case,
            &router,
            "AllocateIpamPoolCidr",
            &[param("IpamPoolId", &pool_id), param("Cidr", cidr)],
        )
        .await;
    }

    let reported = held(case, &router, &pool_id).await;
    assert_eq!(
        reported.len(),
        ranges.len(),
        "case {case:?}: expected {} allocations, got {reported:?}",
        ranges.len()
    );

    for (index, one) in reported.iter().enumerate() {
        for other in reported.iter().skip(index + 1) {
            let shared = shared_leading_digits(&one.modelled, &other.modelled);
            assert!(
                shared <= MAX_SHARED_LEADING_DIGITS,
                "case {case:?}: two ids share {shared} leading digits, above the \
                 {MAX_SHARED_LEADING_DIGITS} an opaque identifier may share: {one:?} and \
                 {other:?}"
            );
        }
    }
}
