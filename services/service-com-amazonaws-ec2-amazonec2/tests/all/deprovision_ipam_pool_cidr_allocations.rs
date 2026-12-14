// SPDX-License-Identifier: CC0-1.0

//! WHAT a `DeprovisionIpamPoolCidr` settles as when space is still drawn from the range it
//! takes back — driven over `ec2Query` (README.md / OPERATIONS.md "Wire protocol").
//!
//! One rule: a pool cannot give back space something is still drawing from, so a deprovision of
//! a range an allocation sits inside settles at the `IpamPoolCidrState` member
//! `failed-deprovision` carrying a `failureReason` that says why, and leaves the range, the
//! allocation and the resource holding it exactly as they were — where a deprovision of a range
//! nothing draws from settles at that catalog's `deprovisioned`. Either way the call itself is
//! SERVED and the range is left in the transient `pending-deprovision` state with the clock
//! owing the outcome, so a caller polling the record finds out which of the two it reached.
//!
//! The rows differ along what the rule generalises over: WHAT holds the space (a VPC created
//! from the pool, an allocation a caller asked for by size, an allocation a caller named a range
//! for, and a pool created within this one), the size of what it holds, and whether the holder
//! is released before the release is asked for again.
//!
//! [`super::deprovision_ipam_pool_cidr`] owns the other half of this operation's contract — the
//! ranges it acts on at all, and the refusal for a range the pool does not hold — and every one
//! of its rows is a range nothing draws from.
//!
//! The suite keeps its own `call`/`ok`/`member` wrappers over the shared [`super::ec2_query`]
//! harness, which is how every other suite in this crate is arranged.

use std::time::{Duration, Instant};

use ec2::state::{
    ADDRESS_FAMILY_IPV4, IPAM_POOL_ALLOCATION_RESOURCE_TYPE_CUSTOM,
    IPAM_POOL_ALLOCATION_RESOURCE_TYPE_IPAM_POOL, IPAM_POOL_ALLOCATION_RESOURCE_TYPE_VPC,
    IPAM_POOL_CIDR_STATE_DEPROVISIONED, IPAM_POOL_CIDR_STATE_FAILED_DEPROVISION,
    IPAM_POOL_CIDR_STATE_PENDING_DEPROVISION, TRANSITION_DELAY, VPC_STATE_AVAILABLE,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, emulator};
use super::wire::{Param, child, child_text, document, param};

/// The Region every call here is signed for, and the locale of the pool a VPC of this Region
/// takes its block out of.
const REGION: &str = "us-east-1";

/// The space provisioned to the pool whose release every row asks for.
const POOL_SPACE: &str = "10.200.0.0/16";

/// The sentence the service reports beside a release that could not take: written out here
/// rather than read off the service's own constant, so a change to the wording fails this suite
/// instead of being re-asserted by it. Fixed text with no variable part — WHICH allocations
/// still hold the range is what `GetIpamPoolAllocations` answers.
const BLOCKED_MESSAGE: &str = "The request to deprovision the CIDR was not successful. Ensure \
                               that all allocations from the CIDR have been released and try \
                               again.";

/// The deadline a poll gives up at: a large multiple of the service's own transition span, so an
/// assertion is about the state the clock owes and never about how fast the host runs.
fn settle_deadline() -> Duration {
    TRANSITION_DELAY * 60
}

/// How long one look waits before looking again — a fraction of that span, so a poll inside the
/// deadline above costs many looks rather than one.
fn poll_interval() -> Duration {
    TRANSITION_DELAY / 10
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

/// One element of a response body, or a panic naming the case and showing the body.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// One record of the pool's CIDRs, as `GetIpamPoolCidrs` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReportedCidr {
    /// The range the record is for.
    cidr: String,
    /// The `IpamPoolCidrState` member it is in.
    state: String,
    /// The `failureReason`'s `code`, for a record whose work settled as a failure.
    failure_code: Option<String>,
    /// The `failureReason`'s `message`, for the same.
    failure_message: Option<String>,
}

/// Every CIDR the pool reports, read out of the store the service answers its own reads from.
async fn held(case: &str, router: &MultiServiceRouter, pool_id: &str) -> Vec<ReportedCidr> {
    let body = ok(
        case,
        router,
        "GetIpamPoolCidrs",
        &[param("IpamPoolId", pool_id)],
    )
    .await;
    let parsed = document(case, &body);
    parsed
        .descendants()
        .filter(|node| node.is_element() && child_text(*node, "ipamPoolCidrId").is_some())
        .map(|node| ReportedCidr {
            cidr: child_text(node, "cidr").unwrap_or_default(),
            state: child_text(node, "state").unwrap_or_default(),
            failure_code: child(node, "failureReason")
                .and_then(|reason| child_text(reason, "code")),
            failure_message: child(node, "failureReason")
                .and_then(|reason| child_text(reason, "message")),
        })
        .collect()
}

/// Look at the pool's CIDRs AGAIN until the record for `cidr` is in a state that is not a
/// transient `pending-` one, and answer it as it then stands.
///
/// The CONDITION is what is waited for, never a span of wall clock: the outcome is one the clock
/// owes, so a loaded host costs more looks rather than a different answer.
async fn settled(
    case: &str,
    router: &MultiServiceRouter,
    pool_id: &str,
    cidr: &str,
) -> ReportedCidr {
    let deadline = Instant::now() + settle_deadline();
    loop {
        let reported = held(case, router, pool_id).await;
        let record = reported.iter().find(|record| record.cidr == cidr).cloned();
        if let Some(record) = record {
            if !record.state.starts_with("pending-") {
                return record;
            }
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: the range {cidr:?} of the pool {pool_id} never left its transient \
             state; last seen {reported:?}"
        );
        tokio::time::sleep(poll_interval()).await;
    }
}

/// Every allocation `GetIpamPoolAllocations` reports for `pool_id`, as `(cidr, resourceType)`
/// sorted by range.
async fn allocations(
    case: &str,
    router: &MultiServiceRouter,
    pool_id: &str,
) -> Vec<(String, String)> {
    let body = ok(
        case,
        router,
        "GetIpamPoolAllocations",
        &[param("IpamPoolId", pool_id)],
    )
    .await;
    let parsed = document(case, &body);
    let mut reported: Vec<(String, String)> = parsed
        .descendants()
        .filter(|node| node.is_element() && child_text(*node, "ipamPoolAllocationId").is_some())
        .map(|node| {
            (
                child_text(node, "cidr").unwrap_or_default(),
                child_text(node, "resourceType").unwrap_or_default(),
            )
        })
        .collect();
    reported.sort();
    reported
}

/// One IPAM pool of this Region with [`POOL_SPACE`] provisioned to it: the router, the scope the
/// pool lives in, and the pool id.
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

/// Ask for the release of [`POOL_SPACE`] and assert the call is SERVED with the transient state:
/// what the range settles as is the clock's to decide, not this call's.
async fn deprovision(case: &str, router: &MultiServiceRouter, pool_id: &str) {
    let body = ok(
        case,
        router,
        "DeprovisionIpamPoolCidr",
        &[param("IpamPoolId", pool_id), param("Cidr", POOL_SPACE)],
    )
    .await;
    assert_eq!(
        element(&body, "state").as_deref(),
        Some(IPAM_POOL_CIDR_STATE_PENDING_DEPROVISION),
        "case {case:?}: expected the release to be accepted with the transient state, got {body}"
    );
}

/// WHAT each row draws space out of the pool with, performed against a pool that already holds
/// [`POOL_SPACE`], and answered with what the test then expects to still be allocated.
async fn draw_space(
    case: &str,
    router: &MultiServiceRouter,
    scope_id: &str,
    pool_id: &str,
    holder: Holder,
) -> Vec<(String, String)> {
    match holder {
        Holder::Vpc(netmask_length) => {
            let body = ok(
                case,
                router,
                "CreateVpc",
                &[
                    param("Ipv4IpamPoolId", pool_id),
                    param("Ipv4NetmaskLength", &netmask_length.to_string()),
                ],
            )
            .await;
            let block = member(case, &body, "cidrBlock");
            vec![(block, IPAM_POOL_ALLOCATION_RESOURCE_TYPE_VPC.to_string())]
        }
        Holder::AllocationOfSize(netmask_length) => {
            let body = ok(
                case,
                router,
                "AllocateIpamPoolCidr",
                &[
                    param("IpamPoolId", pool_id),
                    param("NetmaskLength", &netmask_length.to_string()),
                ],
            )
            .await;
            let block = member(case, &body, "cidr");
            vec![(block, IPAM_POOL_ALLOCATION_RESOURCE_TYPE_CUSTOM.to_string())]
        }
        Holder::AllocationOfRange(cidr) => {
            let body = ok(
                case,
                router,
                "AllocateIpamPoolCidr",
                &[param("IpamPoolId", pool_id), param("Cidr", cidr)],
            )
            .await;
            let block = member(case, &body, "cidr");
            vec![(block, IPAM_POOL_ALLOCATION_RESOURCE_TYPE_CUSTOM.to_string())]
        }
        Holder::PoolWithin(cidr) => {
            let created = ok(
                case,
                router,
                "CreateIpamPool",
                &[
                    param("IpamScopeId", scope_id),
                    param("AddressFamily", ADDRESS_FAMILY_IPV4),
                    param("Locale", REGION),
                    param("SourceIpamPoolId", pool_id),
                ],
            )
            .await;
            let child_pool = member(case, &created, "ipamPoolId");
            ok(
                case,
                router,
                "ProvisionIpamPoolCidr",
                &[param("IpamPoolId", &child_pool), param("Cidr", cidr)],
            )
            .await;
            vec![(
                cidr.to_string(),
                IPAM_POOL_ALLOCATION_RESOURCE_TYPE_IPAM_POOL.to_string(),
            )]
        }
    }
}

/// What holds space out of the pool in one row.
#[derive(Debug, Clone, Copy)]
enum Holder {
    /// A VPC created from the pool, of this netmask length.
    Vpc(u8),
    /// An allocation a caller asked for by size.
    AllocationOfSize(u8),
    /// An allocation a caller named the range of.
    AllocationOfRange(&'static str),
    /// A pool created within this one, provisioned this range out of it.
    PoolWithin(&'static str),
}

/// THE RULE: a release of a range something is still drawing from settles `failed-deprovision`
/// with a reason, and leaves the allocation and its holder untouched.
#[tokio::test]
async fn a_release_of_a_range_something_still_draws_from_settles_as_a_failure() {
    // (case, what draws the space)
    let rows: [(&str, Holder); 4] = [
        ("a VPC created from the pool", Holder::Vpc(24)),
        (
            "an allocation a caller asked for by size",
            Holder::AllocationOfSize(28),
        ),
        (
            "an allocation a caller named the range of",
            Holder::AllocationOfRange("10.200.7.0/24"),
        ),
        (
            "a pool created within this one",
            Holder::PoolWithin("10.200.128.0/20"),
        ),
    ];

    for (case, holder) in rows {
        let (router, scope_id, pool_id) = pool_with_space(case).await;
        let expected = draw_space(case, &router, &scope_id, &pool_id, holder).await;

        deprovision(case, &router, &pool_id).await;

        let record = settled(case, &router, &pool_id, POOL_SPACE).await;
        assert_eq!(
            record.state, IPAM_POOL_CIDR_STATE_FAILED_DEPROVISION,
            "case {case:?}: expected the release to settle as a failure, got {record:?}"
        );
        assert_eq!(
            record.failure_message.as_deref(),
            Some(BLOCKED_MESSAGE),
            "case {case:?}: expected the failure to say why, got {record:?}"
        );
        assert!(
            record.failure_code.is_none(),
            "case {case:?}: the published failure codes name no such class, so none is \
             reported, got {record:?}"
        );

        // The space was never given back: what held it still holds it.
        let still = allocations(case, &router, &pool_id).await;
        assert_eq!(
            still, expected,
            "case {case:?}: expected the allocations to be untouched, got {still:?}"
        );

        // And the range is the pool's still, so the release can be asked for again — and
        // settles the same way while the same thing holds the space.
        deprovision(case, &router, &pool_id).await;
        let again = settled(case, &router, &pool_id, POOL_SPACE).await;
        assert_eq!(
            again, record,
            "case {case:?}: expected a second release to settle the same way, got {again:?}"
        );
    }
}

/// A VPC created from the pool stays available across the failed release, and reports the block
/// it was given: the release took nothing back from under it.
#[tokio::test]
async fn the_resource_holding_the_space_is_left_as_it_was() {
    let case = "a VPC holding a /24 of the pool's space";
    let (router, _scope_id, pool_id) = pool_with_space(case).await;
    let created = ok(
        case,
        &router,
        "CreateVpc",
        &[
            param("Ipv4IpamPoolId", &pool_id),
            param("Ipv4NetmaskLength", "24"),
        ],
    )
    .await;
    let vpc_id = member(case, &created, "vpcId");
    let block = member(case, &created, "cidrBlock");

    deprovision(case, &router, &pool_id).await;
    let record = settled(case, &router, &pool_id, POOL_SPACE).await;
    assert_eq!(
        record.state, IPAM_POOL_CIDR_STATE_FAILED_DEPROVISION,
        "case {case:?}: expected the release to settle as a failure, got {record:?}"
    );

    let described = ok(
        case,
        &router,
        "DescribeVpcs",
        &[param("VpcId.1", &vpc_id)],
    )
    .await;
    let parsed = document(case, &described);
    let reported = parsed
        .descendants()
        .find(|node| node.is_element() && child_text(*node, "vpcId").is_some())
        .unwrap_or_else(|| panic!("case {case:?}: no VPC in {described}"));
    assert_eq!(
        child_text(reported, "cidrBlock").as_deref(),
        Some(block.as_str()),
        "case {case:?}: expected the VPC to keep its block, got {described}"
    );
    assert_eq!(
        child_text(reported, "state").as_deref(),
        Some(VPC_STATE_AVAILABLE),
        "case {case:?}: expected the VPC to stay available, got {described}"
    );
}

/// RELEASING what holds the space is what lets the range go: the same call that settled as a
/// failure settles `deprovisioned` once nothing draws from the range any more.
#[tokio::test]
async fn releasing_the_allocation_lets_the_range_be_given_back() {
    let case = "an allocation released after the first attempt failed";
    let (router, _scope_id, pool_id) = pool_with_space(case).await;
    let allocated = ok(
        case,
        &router,
        "AllocateIpamPoolCidr",
        &[param("IpamPoolId", &pool_id), param("NetmaskLength", "24")],
    )
    .await;
    let allocation_id = member(case, &allocated, "ipamPoolAllocationId");
    let block = member(case, &allocated, "cidr");

    deprovision(case, &router, &pool_id).await;
    let blocked = settled(case, &router, &pool_id, POOL_SPACE).await;
    assert_eq!(
        blocked.state, IPAM_POOL_CIDR_STATE_FAILED_DEPROVISION,
        "case {case:?}: expected the first release to settle as a failure, got {blocked:?}"
    );

    ok(
        case,
        &router,
        "ReleaseIpamPoolAllocation",
        &[
            param("IpamPoolId", &pool_id),
            param("IpamPoolAllocationId", &allocation_id),
            param("Cidr", &block),
        ],
    )
    .await;
    assert!(
        allocations(case, &router, &pool_id).await.is_empty(),
        "case {case:?}: expected the release to have cleared the allocation"
    );

    deprovision(case, &router, &pool_id).await;
    let given_back = settled(case, &router, &pool_id, POOL_SPACE).await;
    assert_eq!(
        given_back.state, IPAM_POOL_CIDR_STATE_DEPROVISIONED,
        "case {case:?}: expected the second release to settle as a success, got {given_back:?}"
    );
    assert!(
        given_back.failure_message.is_none(),
        "case {case:?}: a release that took carries no failure, got {given_back:?}"
    );
}
