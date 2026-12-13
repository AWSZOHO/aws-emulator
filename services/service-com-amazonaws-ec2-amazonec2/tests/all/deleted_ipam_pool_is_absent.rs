// SPDX-License-Identifier: CC0-1.0

//! A DELETED IPAM pool, driven over the wire the service speaks (`ec2Query`: an
//! `application/x-www-form-urlencoded` POST answered with XML, README.md / OPERATIONS.md
//! "Wire protocol").
//!
//! The rule under test: a pool the clock has carried to the terminal `delete-complete` state
//! has been deleted, so its id names no pool of the account any more — every call that acts on
//! the pool it names is refused with the pool's own `InvalidIpamPoolId.NotFound` code and the
//! sentence EC2 words for an id that names nothing, exactly as an id no pool was ever minted
//! for is. The TRANSIENT `delete-in-progress` state is the only one in which a deletion is
//! still under way, and so the only one such a call is refused as a state conflict for.
//!
//! The second half of the same rule is what a teardown polls: a deleted pool is REPORTED while
//! the deletion is being carried out — in one of the two states it passes through and in no
//! other — and the clock then takes the record away, from which point the READ of the pools
//! refuses the id too, rather than answering a deleted pool for ever.
//!
//! The rows span what that generalises over: WHICH call names the pool — the delete itself,
//! the modify, the two calls that provision and deprovision its space, the two that allocate
//! and release out of it, the create that draws a new pool from it, the two that take a VPC's
//! range out of it, and the move of a brought-along address range into it — and whether the id
//! names a pool that was deleted or one that never existed at all.
//!
//! Nothing here waits for a span of time: a move the clock owes falls due whether or not
//! anybody calls, so the suite looks for the pool's STATE in a loop until it holds.

use std::time::Duration;

use ec2::state::{
    ADDRESS_FAMILY_IPV4, ADDRESS_FAMILY_IPV6, INCORRECT_STATE, INVALID_IPAM_POOL_ID_NOT_FOUND,
    IPAM_POOL_STATE_DELETE_COMPLETE, IPAM_POOL_STATE_DELETE_IN_PROGRESS,
};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, error_code, error_message};
use super::wire::{child, child_text, document, param, Param};

/// The Region every call here is signed for, and so the Region the IPAM is created in.
const REGION: &str = "us-east-1";

/// The VPC a row that takes a range out of a pool for a VPC is run against.
const VPC_CIDR: &str = "10.80.0.0/16";

/// A well-formed `IpamPoolId` the account never minted a pool for, spelled from the top of the
/// hexadecimal range so it cannot collide with an id this run handed out.
const UNKNOWN_POOL_ID: &str = "ipam-pool-0ffffffffffffffff";

/// A well-formed `IpamPoolAllocationId`, for the row that releases an allocation: the pool is
/// what the call is refused for, so the allocation only has to BE an allocation id.
const ALLOCATION_ID: &str = "ipam-pool-alloc-0123456789abcdef0";

/// How long a poll waits for a move the clock owes a pool: far above the span the service
/// gives one, so a loaded host still reaches the state, and nothing is asserted about how long
/// it actually took.
const CLOCK_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits between two looks at the pool.
const POLL_INTERVAL: Duration = Duration::from_millis(20);

/// One call of `action` signed for the Region above.
async fn invoke(router: &MultiServiceRouter, action: &str, params: &[Param]) -> (u16, String) {
    call(router, REGION, action, params).await
}

/// One call of `action` that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = invoke(router, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// The network every row is driven against: one IPAM's two default scopes — "an IPAM
/// contains two default scopes" (`IpamScope`) — and one VPC.
struct Fixture {
    router: MultiServiceRouter,
    /// The scope every pool of this suite is created in unless a row names the other one.
    private_scope: String,
    /// The IPAM's other default scope, which the rows that span where a pool lives use.
    public_scope: String,
    /// The VPC the rows that associate a range with one name.
    vpc_id: String,
}

async fn fixture() -> Fixture {
    let (router, _engine) = super::ec2_query::emulator();
    let body = ok("the IPAM the pools belong to", &router, "CreateIpam", &[]).await;
    let parsed = document("the IPAM the pools belong to", &body);
    let ipam = parsed
        .descendants()
        .find(|node| node.is_element() && child(*node, "ipamId").is_some())
        .unwrap_or_else(|| panic!("the created IPAM reports an id: {body}"));
    let private_scope = child_text(ipam, "privateDefaultScopeId")
        .unwrap_or_else(|| panic!("the created IPAM reports its private default scope: {body}"));
    let public_scope = child_text(ipam, "publicDefaultScopeId")
        .unwrap_or_else(|| panic!("the created IPAM reports its public default scope: {body}"));
    let vpc = ok(
        "the VPC a range is taken out of a pool for",
        &router,
        "CreateVpc",
        &[param("CidrBlock", VPC_CIDR)],
    )
    .await;
    let vpc_id = element(&vpc, "vpcId").unwrap_or_else(|| panic!("the created VPC reports an id"));
    Fixture {
        router,
        private_scope,
        public_scope,
        vpc_id,
    }
}

/// One IPv4 pool of the fixture's scope, as the id the service minted for it.
async fn create_pool(case: &str, fixture: &Fixture) -> String {
    let body = ok(
        case,
        &fixture.router,
        "CreateIpamPool",
        &[
            param("IpamScopeId", &fixture.private_scope),
            param("AddressFamily", ADDRESS_FAMILY_IPV4),
        ],
    )
    .await;
    element(&body, "ipamPoolId")
        .unwrap_or_else(|| panic!("case {case:?}: the created pool reports an id: {body}"))
}

/// What `DescribeIpamPools` answers for `pool_id`, status and body — the read that
/// MATERIALISES a move the clock already owed the pool, so looking through it is what carries a
/// pool to its terminal state and, one span later, out of the store.
async fn describe_pool(fixture: &Fixture, pool_id: &str) -> (u16, String) {
    invoke(
        &fixture.router,
        "DescribeIpamPools",
        &[param("IpamPoolId.1", pool_id)],
    )
    .await
}

/// The state that read reports for `pool_id`: `None` when the pool is reported without one and
/// when the read is refused, which is the answer for a pool the clock has already removed.
async fn described_state(case: &str, fixture: &Fixture, pool_id: &str) -> Option<String> {
    let (status, body) = describe_pool(fixture, pool_id).await;
    if status != 200 {
        assert_eq!(
            error_code(&body),
            INVALID_IPAM_POOL_ID_NOT_FOUND,
            "case {case:?}: the only refusal a read of {pool_id} may answer is the pool's own \
             not-found, got body {body}"
        );
        return None;
    }
    element(&body, "state")
}

/// Delete the pool `pool_id` and look until its deletion has FINISHED — the clock has carried it
/// to `delete-complete`, or has gone on to take the record away — or a generous deadline passes.
///
/// The condition is what this waits for rather than a span of time: a host that takes longer
/// than another still reaches the state, and the deadline is only there so a pool that NEVER
/// gets there fails the test instead of hanging.
async fn delete_and_await_completion(case: &str, fixture: &Fixture, pool_id: &str) {
    ok(
        case,
        &fixture.router,
        "DeleteIpamPool",
        &[param("IpamPoolId", pool_id)],
    )
    .await;
    let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
    loop {
        let reported = described_state(case, fixture, pool_id).await;
        if reported.is_none() || reported.as_deref() == Some(IPAM_POOL_STATE_DELETE_COMPLETE) {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the pool {pool_id} to reach \
             {IPAM_POOL_STATE_DELETE_COMPLETE:?}, got {reported:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One call that NAMES an IPAM pool as the subject or the source of a change: what it is
/// called in a failure message, the operation it drives, and the form fields it carries for a
/// given pool id.
type ActingCall<'fixture> = (
    &'static str,
    &'static str,
    Box<dyn Fn(&str) -> Vec<Param> + 'fixture>,
);

/// The calls that NAME an IPAM pool as the subject or the source of a change, each as the form
/// fields it carries for the pool `pool`.
fn acting_calls<'fixture>(fixture: &'fixture Fixture) -> Vec<ActingCall<'fixture>> {
    vec![
        (
            "deleting the pool again",
            "DeleteIpamPool",
            Box::new(|pool: &str| vec![param("IpamPoolId", pool)]),
        ),
        (
            "modifying the pool",
            "ModifyIpamPool",
            Box::new(|pool: &str| {
                vec![
                    param("IpamPoolId", pool),
                    param("Description", "too late to configure"),
                ]
            }),
        ),
        (
            "provisioning a range to the pool",
            "ProvisionIpamPoolCidr",
            Box::new(|pool: &str| {
                vec![param("IpamPoolId", pool), param("Cidr", "10.10.0.0/16")]
            }),
        ),
        (
            "deprovisioning a range from the pool",
            "DeprovisionIpamPoolCidr",
            Box::new(|pool: &str| {
                vec![param("IpamPoolId", pool), param("Cidr", "10.10.0.0/16")]
            }),
        ),
        (
            "allocating a range out of the pool",
            "AllocateIpamPoolCidr",
            Box::new(|pool: &str| {
                vec![param("IpamPoolId", pool), param("NetmaskLength", "24")]
            }),
        ),
        (
            "releasing an allocation of the pool",
            "ReleaseIpamPoolAllocation",
            Box::new(|pool: &str| {
                vec![
                    param("IpamPoolId", pool),
                    param("IpamPoolAllocationId", ALLOCATION_ID),
                    param("Cidr", "10.10.1.0/24"),
                ]
            }),
        ),
        (
            "creating a pool within the pool",
            "CreateIpamPool",
            Box::new(move |pool: &str| {
                vec![
                    param("IpamScopeId", &fixture.private_scope),
                    param("AddressFamily", ADDRESS_FAMILY_IPV4),
                    param("SourceIpamPoolId", pool),
                ]
            }),
        ),
        (
            "creating a VPC out of the pool",
            "CreateVpc",
            Box::new(|pool: &str| {
                vec![
                    param("Ipv4IpamPoolId", pool),
                    param("Ipv4NetmaskLength", "24"),
                ]
            }),
        ),
        (
            "associating a VPC range out of the pool",
            "AssociateVpcCidrBlock",
            Box::new(move |pool: &str| {
                vec![
                    param("VpcId", &fixture.vpc_id),
                    param("Ipv4IpamPoolId", pool),
                    param("Ipv4NetmaskLength", "24"),
                ]
            }),
        ),
        (
            "moving a brought-along range into the pool",
            "MoveByoipCidrToIpam",
            Box::new(|pool: &str| {
                vec![
                    param("IpamPoolId", pool),
                    param("IpamPoolOwner", engine::emulator_account_id()),
                    param("Cidr", "203.0.113.0/24"),
                ]
            }),
        ),
    ]
}

/// THE RULE: a pool whose deletion has finished names no pool, so every call that acts on the
/// pool it names is refused with the pool's own not-found code and sentence — the same refusal
/// an id no pool was ever minted for earns.
#[tokio::test]
async fn every_call_that_acts_on_a_deleted_pool_is_refused_as_absent() {
    let fixture = fixture().await;
    for (case, action, params) in acting_calls(&fixture) {
        // A FRESH pool per row, deleted and carried to its terminal state, so what the row
        // asserts is about this pool alone.
        let pool_id = create_pool(case, &fixture).await;
        delete_and_await_completion(case, &fixture, &pool_id).await;

        // (which id the call names, the id itself)
        for (named, pool) in [
            ("the deleted pool", pool_id.as_str()),
            ("an id no pool was ever minted for", UNKNOWN_POOL_ID),
        ] {
            let case = format!("{case}, naming {named}");
            let (status, body) = invoke(&fixture.router, action, &params(pool)).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                INVALID_IPAM_POOL_ID_NOT_FOUND,
                "case {case:?}: expected {INVALID_IPAM_POOL_ID_NOT_FOUND} from {action}, got \
                 body {body}"
            );
            assert_eq!(
                error_message(&body),
                format!("The ipam-pool ID '{pool}' does not exist"),
                "case {case:?}: expected the sentence naming the id the request sent, got body \
                 {body}"
            );
        }

        // The record itself is READ while the store still holds it: a pool in its terminal
        // state has a state to report, which is what a client polling a deletion reads — and
        // once the clock has taken the record away that read is refused as well, which is the
        // answer the poll is waiting for. Either answer is the rule here, because the clock
        // owes the removal whether or not anybody calls; which one a row sees depends on
        // nothing the row controls.
        let (status, body) = describe_pool(&fixture, &pool_id).await;
        if status == 200 {
            assert_eq!(
                element(&body, "state").as_deref(),
                Some(IPAM_POOL_STATE_DELETE_COMPLETE),
                "case {case:?}: a pool the store still holds reports its terminal state, got \
                 {body}"
            );
        } else {
            assert_eq!(
                error_code(&body),
                INVALID_IPAM_POOL_ID_NOT_FOUND,
                "case {case:?}: a pool the clock has removed is refused as absent, got body \
                 {body}"
            );
        }
    }
}

/// The other half of the rule: while the deletion is still UNDER WAY there IS a pool, in a
/// state that has nothing left to act on — so a call that acts on it is refused for that state
/// rather than as an id that names nothing.
#[tokio::test]
async fn a_pool_whose_deletion_is_under_way_is_refused_for_its_state() {
    let fixture = fixture().await;
    // The calls that resolve the pool and then ask what state it is in; the rows the id gate
    // alone decides are covered by the suite above.
    let state_aware = [
        "DeleteIpamPool",
        "ModifyIpamPool",
        "ProvisionIpamPoolCidr",
        "AllocateIpamPoolCidr",
        "CreateVpc",
    ];
    for (case, action, params) in acting_calls(&fixture) {
        if !state_aware.contains(&action) {
            continue;
        }
        let pool_id = create_pool(case, &fixture).await;
        ok(
            case,
            &fixture.router,
            "DeleteIpamPool",
            &[param("IpamPoolId", &pool_id)],
        )
        .await;
        // Read straight after the delete, which is inside the span the service gives the move:
        // the pool is still in the transient state the delete answered with.
        let reported = described_state(case, &fixture, &pool_id).await;
        assert_eq!(
            reported.as_deref(),
            Some(IPAM_POOL_STATE_DELETE_IN_PROGRESS),
            "case {case:?}: expected the pool still on its way out, got {reported:?}"
        );

        let (status, body) = invoke(&fixture.router, action, &params(&pool_id)).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400 from {action}, got {status} with body {body}"
        );
        assert_eq!(
            error_code(&body),
            INCORRECT_STATE,
            "case {case:?}: expected {INCORRECT_STATE} from {action} while the deletion is \
             under way, got body {body}"
        );
    }
}

/// One pool to delete and read back: a distinct input along what the rule generalises over.
#[derive(Clone, Copy)]
struct ReadRow {
    /// What this row is called in a failure message.
    case: &'static str,
    /// Whether the pool is created in the IPAM's public default scope rather than its private
    /// one.
    public: bool,
    /// The address family the pool holds.
    family: &'static str,
    /// The request members the create carries beyond the scope and the family.
    extra: &'static [(&'static str, &'static str)],
    /// Whether the pool is created WITHIN another pool of the same scope and family, which is
    /// what puts it one level deeper in its tree.
    nested: bool,
}

/// The pools the read is asserted over: where the pool lives, which family it holds, what the
/// create carried, and where in a tree of pools it sits — none of which a deletion depends on.
const READ_ROWS: [ReadRow; 5] = [
    ReadRow {
        case: "a top-level IPv4 pool of the private scope",
        public: false,
        family: ADDRESS_FAMILY_IPV4,
        extra: &[],
        nested: false,
    },
    ReadRow {
        case: "an IPv6 pool of the private scope",
        public: false,
        family: ADDRESS_FAMILY_IPV6,
        extra: &[],
        nested: false,
    },
    ReadRow {
        case: "a described and tagged IPv4 pool",
        public: false,
        family: ADDRESS_FAMILY_IPV4,
        extra: &[
            ("Description", "space being retired"),
            ("TagSpecification.1.ResourceType", "ipam-pool"),
            ("TagSpecification.1.Tag.1.Key", "Name"),
            ("TagSpecification.1.Tag.1.Value", "retired"),
        ],
        nested: false,
    },
    ReadRow {
        case: "an IPv6 pool of the public scope",
        public: true,
        family: ADDRESS_FAMILY_IPV6,
        extra: &[],
        nested: false,
    },
    ReadRow {
        case: "an IPv4 pool nested inside another pool of the private scope",
        public: false,
        family: ADDRESS_FAMILY_IPV4,
        extra: &[],
        nested: true,
    },
];

/// One pool of `row`, as the id the service minted for it.
async fn create_row_pool(case: &str, fixture: &Fixture, row: &ReadRow, scope_id: &str) -> String {
    // The pool this one is created WITHIN, where the row puts it one level deeper: created
    // first, because its id is a member of the create below.
    let source = if row.nested {
        Some(create_plain_pool(case, fixture, row.family, scope_id).await)
    } else {
        None
    };
    let mut params = vec![
        param("IpamScopeId", scope_id),
        param("AddressFamily", row.family),
    ];
    for (name, value) in row.extra {
        params.push(param(name, value));
    }
    if let Some(source) = source.as_deref() {
        params.push(param("SourceIpamPoolId", source));
    }
    let body = ok(case, &fixture.router, "CreateIpamPool", &params).await;
    element(&body, "ipamPoolId")
        .unwrap_or_else(|| panic!("case {case:?}: the created pool reports an id: {body}"))
}

/// One pool of `family` in `scope_id` carrying nothing else, as the id the service minted for
/// it: the source a nested row draws on, and the control pool every row keeps beside the one it
/// deletes.
async fn create_plain_pool(case: &str, fixture: &Fixture, family: &str, scope_id: &str) -> String {
    let body = ok(
        case,
        &fixture.router,
        "CreateIpamPool",
        &[
            param("IpamScopeId", scope_id),
            param("AddressFamily", family),
        ],
    )
    .await;
    element(&body, "ipamPoolId")
        .unwrap_or_else(|| panic!("case {case:?}: the created pool reports an id: {body}"))
}

/// Look at the read of `pool_id` until it is REFUSED, answering the body of that refusal.
///
/// Every answer before it has to report the pool in one of the two states a deletion passes
/// through, so this also pins that the read never reports a pool a delete has started on as
/// anything else. Nothing waits for a span of time: the condition is what the loop looks for,
/// under a deadline far above the span the service gives a move, so a loaded host still gets
/// there and nothing is asserted about how long it took.
async fn poll_until_the_read_refuses(case: &str, fixture: &Fixture, pool_id: &str) -> String {
    let deadline = std::time::Instant::now() + CLOCK_DEADLINE;
    loop {
        let (status, body) = describe_pool(fixture, pool_id).await;
        if status != 200 {
            return body;
        }
        let reported = element(&body, "state");
        assert!(
            matches!(
                reported.as_deref(),
                Some(IPAM_POOL_STATE_DELETE_IN_PROGRESS) | Some(IPAM_POOL_STATE_DELETE_COMPLETE)
            ),
            "case {case:?}: a pool a delete has started on is reported on its way out and in no \
             other state, got {reported:?}"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: expected the read of {pool_id} to be refused once the clock had \
             carried the deletion out, got {body}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// THE RULE for the READ: a pool whose deletion has FINISHED has left the account, so
/// `DescribeIpamPools` — the read a teardown polls until the pool is gone — stops reporting it
/// and refuses the id with the pool's own not-found code and the sentence that read words for
/// an id naming nothing, while every other pool of the account is left where it was.
#[tokio::test]
async fn a_read_of_a_pool_whose_deletion_has_finished_is_refused_as_absent() {
    for row in &READ_ROWS {
        let case = row.case;
        let fixture = fixture().await;
        let scope_id = if row.public {
            fixture.public_scope.clone()
        } else {
            fixture.private_scope.clone()
        };
        let pool_id = create_row_pool(case, &fixture, row, &scope_id).await;
        // The control pool this row keeps beside the one it deletes, in the OTHER scope so it
        // is never a pool within the deleted one: the removal touches the pool it was asked
        // for and nothing else.
        let control_scope = if row.public {
            fixture.private_scope.clone()
        } else {
            fixture.public_scope.clone()
        };
        let control_id = create_plain_pool(case, &fixture, row.family, &control_scope).await;

        ok(
            case,
            &fixture.router,
            "DeleteIpamPool",
            &[param("IpamPoolId", &pool_id)],
        )
        .await;

        let refused = poll_until_the_read_refuses(case, &fixture, &pool_id).await;
        assert_eq!(
            error_code(&refused),
            INVALID_IPAM_POOL_ID_NOT_FOUND,
            "case {case:?}: expected {INVALID_IPAM_POOL_ID_NOT_FOUND} once the pool was gone, \
             got body {refused}"
        );
        // The sentence this read words for an id that names no pool: the resource in prose and
        // the id the REQUEST sent.
        assert_eq!(
            error_message(&refused),
            format!("The IPAM pool ({pool_id}) does not exist."),
            "case {case:?}: expected the sentence naming the id the request sent, got body \
             {refused}"
        );

        // And the report of the whole account no longer carries it, while the control pool is
        // still there to be read.
        let everything = ok(case, &fixture.router, "DescribeIpamPools", &[]).await;
        assert!(
            !everything.contains(pool_id.as_str()),
            "case {case:?}: expected the unfiltered report to have dropped {pool_id}, got \
             {everything}"
        );
        assert!(
            everything.contains(control_id.as_str()),
            "case {case:?}: expected the unfiltered report to still carry the control pool \
             {control_id}, got {everything}"
        );
        let control_state = described_state(case, &fixture, &control_id).await;
        assert!(
            control_state
                .as_deref()
                .is_some_and(|state| state != IPAM_POOL_STATE_DELETE_IN_PROGRESS
                    && state != IPAM_POOL_STATE_DELETE_COMPLETE),
            "case {case:?}: no other pool of the account may be deleted or removed with this \
             one, got {control_state:?}"
        );
    }
}
