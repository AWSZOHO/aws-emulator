// SPDX-License-Identifier: CC0-1.0

//! The identifier an IPAM pool CIDR is minted with, driven over the wire the service actually
//! speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose body carries
//! `Action=<Operation>`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! THE RULE under test: a CIDR provisioned to an IPAM pool is a record INSIDE that pool rather
//! than a resource a request names by id, and IPAM reports such a record by an OPAQUE
//! identifier — the `ipam-pool-cidr` prefix, a hyphen and exactly [`POOL_CIDR_ID_DIGITS`]
//! lowercase hexadecimal digits that carry NO ordinal: the n-th id of a store is not the number
//! n written out, two ids minted one after the other are not two consecutive numbers, and no id
//! is mostly leading zeros. Every id is unique within the store and is the same on every read
//! back.
//!
//! The rows differ along what the rule generalises over: the address family of the pool, the
//! size and spelling of the ranges provisioned, how many of them there are, and — the second
//! writer of this id — whether the provision SETTLES as a success or as a failure, a record
//! that carries an id of exactly the same form.
//!
//! Nothing here waits a fixed time for a state the clock owes: each look is taken again until
//! the read reports what the clock owed, or a deadline far past the service's own transition
//! span passes.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use ec2::state::{
    ADDRESS_FAMILY_IPV4, ADDRESS_FAMILY_IPV6, IPAM_POOL_CIDR_ID_PREFIX,
    IPAM_POOL_CIDR_STATE_FAILED_PROVISION, IPAM_POOL_CIDR_STATE_PROVISIONED, TRANSITION_DELAY,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, emulator};
use super::wire::{Param, child_text, document, param};

/// The Region every call here is signed for, which is therefore each pool's locale.
const REGION: &str = "us-east-1";

/// How many hexadecimal digits an `IpamPoolCidr$IpamPoolCidrId` carries after its prefix:
/// written out here rather than read off the service's own constant, so a change to the width
/// the service mints fails this suite instead of being re-asserted by it.
const POOL_CIDR_ID_DIGITS: usize = 33;

/// The longest run of leading zeros an opaque identifier of that width may open with: an id
/// drawn from a counter is almost all zeros (a width of digits with an ordinal at the end), so a
/// run anywhere near the full width is the counter shape itself rather than hexadecimal digits
/// that happen to start low.
const MOST_LEADING_ZEROS: usize = POOL_CIDR_ID_DIGITS / 4;

/// The deadline the polls below give up at: a large multiple of the service's own transition
/// span, so an assertion is about the state the clock owes and never about how fast the host
/// runs.
fn settle_deadline() -> Duration {
    TRANSITION_DELAY * 60
}

/// How long one look waits before looking again — a fraction of that span, so a poll inside the
/// deadline above costs many looks rather than one.
fn poll_interval() -> Duration {
    TRANSITION_DELAY / 10
}

/// One call of `action` requiring success, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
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

/// Whether `id` is the `ipam-pool-cidr` prefix, a hyphen and exactly
/// [`POOL_CIDR_ID_DIGITS`] lowercase hexadecimal digits.
fn is_pool_cidr_id(id: &str) -> bool {
    pool_cidr_id_digits(id).is_some_and(|digits| {
        digits.len() == POOL_CIDR_ID_DIGITS
            && digits
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

/// The digits of `id` after the prefix and its hyphen, when it carries them at all.
fn pool_cidr_id_digits(id: &str) -> Option<&str> {
    id.strip_prefix(IPAM_POOL_CIDR_ID_PREFIX)
        .and_then(|rest| rest.strip_prefix('-'))
}

/// The low 64 bits of the id's digits, as the number a counter-shaped id would carry there.
fn low_bits(id: &str) -> u64 {
    let digits = pool_cidr_id_digits(id).unwrap_or_default();
    let low = digits.get(digits.len().saturating_sub(16)..).unwrap_or(digits);
    u64::from_str_radix(low, 16).unwrap_or_default()
}

/// Hold one minted id to the rule: the form, no ordinal of its own, and none of the ids minted
/// before it.
fn assert_opaque_id(case: &str, id: &str, ordinal: usize, minted: &[String]) {
    assert!(
        is_pool_cidr_id(id),
        "case {case:?}: expected the {IPAM_POOL_CIDR_ID_PREFIX} prefix and \
         {POOL_CIDR_ID_DIGITS} hexadecimal digits, got {id:?}"
    );
    let digits = pool_cidr_id_digits(id).unwrap_or_default();
    let width = POOL_CIDR_ID_DIGITS;
    assert_ne!(
        digits,
        format!("{ordinal:0width$x}"),
        "case {case:?}: expected an identifier rather than the count of records minted so far, \
         got {id:?} for record {ordinal}"
    );
    let leading_zeros = digits.len() - digits.trim_start_matches('0').len();
    assert!(
        leading_zeros <= MOST_LEADING_ZEROS,
        "case {case:?}: expected hexadecimal digits rather than an ordinal padded out to the \
         width, got {id:?} with {leading_zeros} leading zeros"
    );
    assert!(
        !minted.contains(&id.to_string()),
        "case {case:?}: expected a fresh id, got {id:?} which this store had already minted \
         ({minted:?})"
    );
    if let Some(previous) = minted.last() {
        assert_ne!(
            low_bits(id).wrapping_sub(low_bits(previous)),
            1,
            "case {case:?}: expected the next id to be no successor of {previous:?}, got {id:?}"
        );
    }
}

/// Every `(ipamPoolCidrId, state)` the pool reports, in the order the read reports them.
async fn reported(
    case: &str,
    router: &MultiServiceRouter,
    pool_id: &str,
) -> Vec<(String, String)> {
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
        .map(|node| {
            (
                child_text(node, "ipamPoolCidrId").unwrap_or_default(),
                child_text(node, "state").unwrap_or_default(),
            )
        })
        .collect()
}

/// Look at the pool's CIDRs AGAIN until every record it reports has settled — no state of the
/// catalog's `pending-` kind left — or a deadline far past the service's own span passes.
async fn poll_until_settled(
    case: &str,
    router: &MultiServiceRouter,
    pool_id: &str,
    expected_records: usize,
) -> Vec<(String, String)> {
    let deadline = Instant::now() + settle_deadline();
    loop {
        let records = reported(case, router, pool_id).await;
        if records.len() == expected_records
            && records.iter().all(|(_, state)| !state.starts_with("pending-"))
        {
            return records;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected {expected_records} settled record(s) for the pool \
             {pool_id}, got {records:?}"
        );
        tokio::time::sleep(poll_interval()).await;
    }
}

/// Create one IPAM and answer its private default scope.
async fn private_scope(case: &str, router: &MultiServiceRouter) -> String {
    let body = ok(
        case,
        router,
        "CreateIpam",
        &[param("OperatingRegion.1.RegionName", REGION)],
    )
    .await;
    member(case, &body, "privateDefaultScopeId")
}

/// Create one pool of `family` in `scope_id`, drawing on `source` when there is one.
async fn create_pool(
    case: &str,
    router: &MultiServiceRouter,
    scope_id: &str,
    family: &str,
    source: Option<&str>,
) -> String {
    let mut params = vec![
        param("IpamScopeId", scope_id),
        param("AddressFamily", family),
        param("Locale", REGION),
    ];
    if let Some(source_pool_id) = source {
        params.push(param("SourceIpamPoolId", source_pool_id));
    }
    let body = ok(case, router, "CreateIpamPool", &params).await;
    member(case, &body, "ipamPoolId")
}

/// The rule for the provisions that SUCCEED: each range is answered by an opaque id of the one
/// form, and a read back reports exactly the ids the provisions answered.
///
/// The rows differ along the address family, and along the size, the spelling and the number of
/// the ranges provisioned — none of which the id's form may depend on.
#[tokio::test]
async fn every_provisioned_range_is_answered_by_an_opaque_pool_cidr_id() {
    let rows: [(&str, &str, &[&str]); 3] = [
        (
            "two IPv4 ranges of different sizes",
            ADDRESS_FAMILY_IPV4,
            &["10.40.0.0/16", "192.0.2.0/24"],
        ),
        (
            "one IPv6 range",
            ADDRESS_FAMILY_IPV6,
            &["2001:db8:1234::/48"],
        ),
        (
            "four IPv4 ranges, the last spelled with host bits set",
            ADDRESS_FAMILY_IPV4,
            &["10.41.0.0/16", "10.42.0.0/24", "10.43.0.0/22", "10.44.0.9/24"],
        ),
    ];

    for (case, family, ranges) in rows {
        let (router, _engine) = emulator();
        let scope = private_scope(case, &router).await;
        let pool_id = create_pool(case, &router, &scope, family, None).await;

        let mut minted: Vec<String> = Vec::new();
        for (index, range) in ranges.iter().enumerate() {
            let body = ok(
                case,
                &router,
                "ProvisionIpamPoolCidr",
                &[param("IpamPoolId", &pool_id), param("Cidr", range)],
            )
            .await;
            let id = member(case, &body, "ipamPoolCidrId");
            assert_opaque_id(&format!("{case}: {range}"), &id, index + 1, &minted);
            minted.push(id);
        }

        // Every record the pool reports is one of the ids the provisions answered, so a client
        // that kept one can still find its range — and the ids do not move between reads.
        let settled = poll_until_settled(case, &router, &pool_id, ranges.len()).await;
        for (id, state) in &settled {
            assert_eq!(
                state, IPAM_POOL_CIDR_STATE_PROVISIONED,
                "case {case:?}: expected every range of this pool to settle provisioned, got \
                 {settled:?}"
            );
            assert!(
                minted.contains(id),
                "case {case:?}: expected the read to report a minted id, got {id:?} against \
                 {minted:?}"
            );
        }
        let again = reported(case, &router, &pool_id).await;
        assert_eq!(
            again, settled,
            "case {case:?}: expected a second read to report the same ids, got {again:?} against \
             {settled:?}"
        );
        let distinct: BTreeSet<&String> = settled.iter().map(|(id, _)| id).collect();
        assert_eq!(
            distinct.len(),
            ranges.len(),
            "case {case:?}: expected one id per range, got {settled:?}"
        );
    }
}

/// The rule for the provisions that settle as FAILURES: the other writer of this id mints it the
/// same way, so a pool holding both kinds of record reports ids of one form and no two alike.
///
/// The rows differ along the address family and the source pool's space, and inside each row
/// along the size asked for — the sizes the source pool holds no block of settle as failures,
/// the one it does settles provisioned.
#[tokio::test]
async fn a_failed_provision_carries_a_pool_cidr_id_of_the_same_form() {
    // (case, family, the source pool's space, sizes it holds no free block of, the size it does)
    let rows: [(&str, &str, &str, &[&str], &str); 2] = [
        (
            "an IPv4 source pool holding a /24",
            ADDRESS_FAMILY_IPV4,
            "10.90.0.0/24",
            &["8", "16", "23"],
            "24",
        ),
        (
            "an IPv6 source pool holding a /48",
            ADDRESS_FAMILY_IPV6,
            "2001:db8:abcd::/48",
            &["32", "47"],
            "48",
        ),
    ];

    for (case, family, source_space, failing_lengths, fitting_length) in rows {
        let (router, _engine) = emulator();
        let scope = private_scope(case, &router).await;
        let source = create_pool(case, &router, &scope, family, None).await;
        ok(
            case,
            &router,
            "ProvisionIpamPoolCidr",
            &[param("IpamPoolId", &source), param("Cidr", source_space)],
        )
        .await;
        let child_pool = create_pool(case, &router, &scope, family, Some(source.as_str())).await;

        let mut minted: Vec<String> = Vec::new();
        for (index, netmask_length) in failing_lengths
            .iter()
            .chain(std::iter::once(&fitting_length))
            .enumerate()
        {
            let body = ok(
                case,
                &router,
                "ProvisionIpamPoolCidr",
                &[
                    param("IpamPoolId", &child_pool),
                    param("NetmaskLength", netmask_length),
                ],
            )
            .await;
            let id = member(case, &body, "ipamPoolCidrId");
            assert_opaque_id(
                &format!("{case}: /{netmask_length}"),
                &id,
                index + 1,
                &minted,
            );
            minted.push(id);
        }

        let settled = poll_until_settled(case, &router, &child_pool, minted.len()).await;
        let failures = settled
            .iter()
            .filter(|(_, state)| state == IPAM_POOL_CIDR_STATE_FAILED_PROVISION)
            .count();
        assert_eq!(
            failures,
            failing_lengths.len(),
            "case {case:?}: expected the sizes with no free block to settle \
             {IPAM_POOL_CIDR_STATE_FAILED_PROVISION:?}, got {settled:?}"
        );
        for (id, _) in &settled {
            assert!(
                is_pool_cidr_id(id),
                "case {case:?}: expected every record — failed or provisioned — to carry an id \
                 of the one form, got {id:?} in {settled:?}"
            );
            assert!(
                minted.contains(id),
                "case {case:?}: expected the read to report a minted id, got {id:?} against \
                 {minted:?}"
            );
        }
    }
}
