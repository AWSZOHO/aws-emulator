// SPDX-License-Identifier: CC0-1.0

//! What a `DeleteIpam` answers while the deletion it asks for is ALREADY under way, driven over
//! the wire the service actually speaks: `ec2Query` — an `application/x-www-form-urlencoded`
//! POST whose body carries `Action=DeleteIpam`, answered with XML (README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! THE RULE under test: a delete of an IPAM whose deletion has already been accepted is answered
//! exactly as the call that accepted it was — HTTP 200 with that IPAM reported in the transient
//! `delete-in-progress` state — for as long as the record is still there, rather than refused
//! for the state it is in; and the removal keeps the instant the FIRST delete recorded for it, so
//! repeating the call neither puts the removal off nor brings it forward. Once the removal has
//! fallen due the very same call answers the IPAM's own not-found refusal, and keeps answering
//! it.
//!
//! This is the teardown a client writes: a teardown loop that re-issues the delete it has
//! already issued — because it retried, because two steps of its own clean-up name the same
//! IPAM, or because it polls delete-until-success — must not be told the resource is in the
//! wrong state for the very delete that put it there.
//!
//! The rows differ along what the rule generalises over: what the IPAM still held when the first
//! delete arrived (nothing at all, a pool the caller took away first, pools the delete's own
//! `Cascade` took with it), and whether the repeat carries `Cascade` while the first call did
//! not, or the other way round.
//!
//! Nothing here waits a fixed time for a state the clock owes: the delete is issued again and
//! again until the IPAM stops resolving, or a deadline far past the service's own transition span
//! passes — so a repeat that restarted the clock on the removal would be caught by the loop
//! never ending, rather than by any assertion about how long a call took.

use std::time::{Duration, Instant};

use ec2::state::{
    ADDRESS_FAMILY_IPV4, INVALID_IPAM_ID_NOT_FOUND, IPAM_STATE_DELETE_IN_PROGRESS,
    TRANSITION_DELAY,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, emulator, error_code, error_message};
use super::wire::{Param, param};

/// The Region every call here is signed for, which is therefore each IPAM's home Region.
const REGION: &str = "us-east-1";

/// The HTTP status EC2 answers a refused request with.
const REFUSAL_STATUS: u16 = 400;

/// The operation under test.
const ACTION: &str = "DeleteIpam";

/// The deadline the loop below gives up at: a large multiple of the service's own transition
/// span, so an assertion is about the state the clock owes and never about how fast the host
/// runs.
fn settle_deadline() -> Duration {
    TRANSITION_DELAY * 60
}

/// How long one look waits before looking again — a fraction of that span, so a loop inside the
/// deadline above costs many looks rather than one.
fn poll_interval() -> Duration {
    TRANSITION_DELAY / 10
}

/// One call of `action` signed for the Region above, as its status and body.
async fn invoke(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One call of `action` requiring success, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = invoke(router, action, params).await;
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

/// What the IPAM of one row still holds when the first delete arrives.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Holds {
    /// Nothing at all: the IPAM has only the scopes it came up with.
    Nothing,
    /// A pool in a private default scope, which the caller deletes before the IPAM.
    PoolTakenAwayFirst,
    /// A pool with a range provisioned to it, which only a cascading delete clears.
    PoolClearedByCascade,
}

/// One row: what the IPAM holds, and whether each of the two deletes carries `Cascade`.
struct Row {
    /// What makes this row different from the ones beside it.
    case: &'static str,
    /// What the IPAM still holds when the first delete arrives.
    holds: Holds,
    /// Whether the FIRST delete asks for the cascade.
    first_cascade: bool,
    /// Whether the REPEAT asks for it.
    repeat_cascade: bool,
}

/// The rows of the table, differing along what the rule generalises over.
const ROWS: [Row; 4] = [
    Row {
        case: "an empty IPAM deleted twice",
        holds: Holds::Nothing,
        first_cascade: false,
        repeat_cascade: false,
    },
    Row {
        case: "an IPAM whose pool the caller took away first, repeated with Cascade",
        holds: Holds::PoolTakenAwayFirst,
        first_cascade: false,
        repeat_cascade: true,
    },
    Row {
        case: "an IPAM whose pool its own Cascade cleared, repeated with Cascade",
        holds: Holds::PoolClearedByCascade,
        first_cascade: true,
        repeat_cascade: true,
    },
    Row {
        case: "an IPAM whose pool its own Cascade cleared, repeated without Cascade",
        holds: Holds::PoolClearedByCascade,
        first_cascade: true,
        repeat_cascade: false,
    },
];

/// The members of a delete request: the IPAM, and `Cascade` when the row asks for it.
fn delete_params(ipam_id: &str, cascade: bool) -> Vec<Param> {
    let mut params = vec![param("IpamId", ipam_id)];
    if cascade {
        params.push(param("Cascade", "true"));
    }
    params
}

/// Build one row's IPAM and answer its id, with whatever it is to hold already in place.
async fn build(row: &Row, router: &MultiServiceRouter) -> String {
    let case = row.case;
    let created = ok(
        case,
        router,
        "CreateIpam",
        &[param("OperatingRegion.1.RegionName", REGION)],
    )
    .await;
    let ipam_id = member(case, &created, "ipamId");
    let scope_id = member(case, &created, "privateDefaultScopeId");
    match row.holds {
        Holds::Nothing => {}
        Holds::PoolTakenAwayFirst => {
            let pool = ok(
                case,
                router,
                "CreateIpamPool",
                &[
                    param("IpamScopeId", &scope_id),
                    param("AddressFamily", ADDRESS_FAMILY_IPV4),
                ],
            )
            .await;
            let pool_id = member(case, &pool, "ipamPoolId");
            ok(case, router, "DeleteIpamPool", &[param("IpamPoolId", &pool_id)]).await;
        }
        Holds::PoolClearedByCascade => {
            let pool = ok(
                case,
                router,
                "CreateIpamPool",
                &[
                    param("IpamScopeId", &scope_id),
                    param("AddressFamily", ADDRESS_FAMILY_IPV4),
                ],
            )
            .await;
            let pool_id = member(case, &pool, "ipamPoolId");
            ok(
                case,
                router,
                "ProvisionIpamPoolCidr",
                &[param("IpamPoolId", &pool_id), param("Cidr", "10.50.0.0/16")],
            )
            .await;
        }
    }
    ipam_id
}

/// The rule, over the whole table: the repeat is ACCEPTED while the record is there, refused as
/// absent once it is gone, and never refused for the state the first delete left the IPAM in.
#[tokio::test]
async fn a_delete_repeated_while_the_deletion_is_under_way_is_accepted() {
    for row in &ROWS {
        let case = row.case;
        let (router, _engine) = emulator();
        let ipam_id = build(row, &router).await;

        // The delete that starts it: the IPAM is answered in the transient state, which is what
        // the repeats below have to be answered with too.
        let accepted = ok(
            case,
            &router,
            ACTION,
            &delete_params(&ipam_id, row.first_cascade),
        )
        .await;
        assert_eq!(
            element(&accepted, "state").as_deref(),
            Some(IPAM_STATE_DELETE_IN_PROGRESS),
            "case {case:?}: expected the first delete to answer the transient state, got \
             {accepted}"
        );

        // The repeat, issued straight away — the span the service gives the removal is never
        // zero, so the record is still there and the call is answered as the first one was,
        // with the same IPAM.
        let (status, body) = invoke(&router, ACTION, &delete_params(&ipam_id, row.repeat_cascade))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the repeat of an accepted delete to be accepted too, got \
             {status} with body {body}"
        );
        assert_eq!(
            element(&body, "ipamId").as_deref(),
            Some(ipam_id.as_str()),
            "case {case:?}: expected the repeat to answer the same IPAM, got {body}"
        );
        assert_eq!(
            element(&body, "state").as_deref(),
            Some(IPAM_STATE_DELETE_IN_PROGRESS),
            "case {case:?}: expected the repeat to answer the transient state, got {body}"
        );

        // Every further repeat is answered the same way for as long as the record is there, and
        // as the resource's own not-found refusal once the removal has fallen due. The loop ENDS
        // only because the repeats leave that instant where the first delete put it: a repeat
        // that restarted the clock would keep this answering 200 past the deadline.
        let deadline = Instant::now() + settle_deadline();
        loop {
            let (status, body) =
                invoke(&router, ACTION, &delete_params(&ipam_id, row.repeat_cascade)).await;
            if status == REFUSAL_STATUS {
                assert_eq!(
                    error_code(&body),
                    INVALID_IPAM_ID_NOT_FOUND,
                    "case {case:?}: expected the removed IPAM to answer \
                     {INVALID_IPAM_ID_NOT_FOUND}, got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    format!("The IPAM ({ipam_id}) does not exist."),
                    "case {case:?}: expected EC2's sentence for an id naming no IPAM, got {body}"
                );
                break;
            }
            assert_eq!(
                status, 200,
                "case {case:?}: a repeated delete is either accepted or refused as absent, got \
                 {status} with body {body}"
            );
            assert_eq!(
                element(&body, "state").as_deref(),
                Some(IPAM_STATE_DELETE_IN_PROGRESS),
                "case {case:?}: expected an accepted repeat to answer the transient state, got \
                 {body}"
            );
            assert!(
                Instant::now() < deadline,
                "case {case:?}: expected the removal the first delete recorded to fall due, but \
                 the IPAM {ipam_id} is still being deleted"
            );
            tokio::time::sleep(poll_interval()).await;
        }

        // And the read agrees with the delete: the id names no IPAM of the account any more.
        let (status, body) = invoke(&router, "DescribeIpams", &[param("IpamId.1", &ipam_id)]).await;
        assert_eq!(
            status, REFUSAL_STATUS,
            "case {case:?}: expected the describe of the removed IPAM to be refused, got \
             {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            INVALID_IPAM_ID_NOT_FOUND,
            "case {case:?}: expected the describe to answer {INVALID_IPAM_ID_NOT_FOUND}, got \
             {body}"
        );
    }
}
