// SPDX-License-Identifier: CC0-1.0

//! The FORM of the IPAM pool id a request names — over the wire, with the service that owns
//! the pools mounted beside this one.
//!
//! The rule: an IPAM pool is EC2's resource ("the ID of the IPAM pool",
//! `smithy_query(query="shape",shape="IpamPools")`), so whether a value is a pool id at all is
//! that service's to say — and the two answers it can give are not the same answer to a
//! caller. A value EC2 cannot READ as a pool id names no pool of any account, so it is the
//! request's own parameter to fix: this API refuses it with its own fixed sentence, naming what
//! the member has to carry and quoting nothing of the request. A well-formed id EC2 holds no
//! pool for is an existence failure instead, and keeps the fault that read ran into, which
//! names the id the caller asked for.
//!
//! The rule is the MEMBER's, so every write that records a pool on a load balancer reads it the
//! same way: the create that starts one with a pool and the modification that sets the pool of
//! an existing one. The rows cross those two operations with the ways a value falls outside the
//! id space — no pool prefix at all, the prefix with no digits, digits outside the hexadecimal
//! alphabet, an upper-case suffix, a suffix of neither length EC2 issues, and a value far
//! longer than any id it issues — and with the well-formed id that earns the other refusal.

use smithy_server_runtime::MultiServiceRouter;

use crate::create_load_balancer_security_group_refusals::{seed_network, Network};
use crate::provisioning_loop::{action, call, p, Reply};
use crate::target_group_attributes_and_modification::unescaped;
use crate::target_security_group_health_check::emulator_with_ec2;
use service_com_amazonaws_elasticloadbalancingv2_elasticloadbalancing_v10::state::INVALID_IPAM_POOL_ID_MESSAGE;

/// The awsQuery error code this API answers a value it cannot accept with.
const VALIDATION_ERROR: &str = "ValidationError";

/// A pool id of the long form EC2 issues (the prefix and 17 hexadecimal digits) that this
/// account holds no pool under: inside the id space, so it earns the EXISTENCE refusal rather
/// than the one under test.
const UNHELD_POOL: &str = "ipam-pool-0123456789abcdef0";

/// A value far longer than any id EC2 issues, which is still inside the member's own `@length`
/// maximum of 1000 (`smithy_query(query="shape",shape="IpamPools")`) — so nothing ahead of the
/// handler refuses it and the rule under test is what answers.
fn over_long_pool() -> String {
    format!("ipam-pool-{}", "0".repeat(114))
}

/// Ask for a load balancer placed in `network` that draws its addresses from `pool`.
async fn create_with_pool(
    router: &MultiServiceRouter,
    network: &Network,
    name: &str,
    pool: &str,
) -> Reply {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    // Internal, so the placement needs no internet gateway on the seeded VPC: what is under
    // test is the pool id.
    form.push(p("Scheme", "internal"));
    for (index, subnet) in network.subnets.iter().enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    form.push(p("IpamPools.Ipv4IpamPoolId", pool));
    call(router, &form).await
}

/// Ask for the pool of the load balancer `lb_arn` names to become `pool`.
async fn modify_pool(router: &MultiServiceRouter, lb_arn: &str, pool: &str) -> Reply {
    let mut form = action("ModifyIpPools");
    form.push(p("LoadBalancerArn", lb_arn));
    form.push(p("IpamPools.Ipv4IpamPoolId", pool));
    call(router, &form).await
}

/// A load balancer of the seeded network that names no pool, for the modification rows.
async fn create_load_balancer(
    router: &MultiServiceRouter,
    network: &Network,
    name: &str,
) -> String {
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", name));
    form.push(p("Scheme", "internal"));
    for (index, subnet) in network.subnets.iter().enumerate() {
        form.push(p(&format!("Subnets.member.{}", index + 1), subnet));
    }
    let reply = call(router, &form).await;
    assert_eq!(
        reply.status, 200,
        "case create {name}: expected 200, got {} body {}",
        reply.status, reply.body
    );
    reply
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case create {name}: no ARN in {}", reply.body))
}

#[tokio::test]
async fn a_value_that_is_no_pool_id_is_refused_with_this_apis_own_sentence() {
    let router = emulator_with_ec2();
    let network = seed_network(&router).await;
    let load_balancer = create_load_balancer(&router, &network, "ipam-form-lb").await;

    // (case, the value the request names as a pool id) — each one INSIDE the member's own
    // `@pattern` (`^(ipam-pool-)[a-zA-Z0-9]+$`, so the boundary validator admits it) and
    // outside the id space EC2 reads, in a different way.
    let unreadable: [(&str, String); 4] = [
        (
            "digits outside the hexadecimal alphabet",
            "ipam-pool-zzzzzzzz".to_string(),
        ),
        ("an upper-case suffix", "ipam-pool-0A1B2C3D".to_string()),
        (
            "a suffix of neither length EC2 issues",
            "ipam-pool-000000000".to_string(),
        ),
        (
            "a value far longer than any id EC2 issues",
            over_long_pool(),
        ),
    ];

    for (pool_case, pool) in &unreadable {
        for operation in ["CreateLoadBalancer", "ModifyIpPools"] {
            let case = format!("{operation}: {pool_case}");
            let reply = match operation {
                "CreateLoadBalancer" => {
                    create_with_pool(&router, &network, "ipam-form-refused-lb", pool).await
                }
                _ => modify_pool(&router, &load_balancer, pool).await,
            };
            let stated = reply.text("Message");
            assert_eq!(
                (reply.status, reply.error_code(), stated),
                (
                    400,
                    VALIDATION_ERROR.to_string(),
                    Some(INVALID_IPAM_POOL_ID_MESSAGE.to_string())
                ),
                "case {case:?}: expected 400 {VALIDATION_ERROR} {INVALID_IPAM_POOL_ID_MESSAGE:?}, \
                 got {} body {}",
                reply.status,
                reply.body
            );
        }
    }

    // And the refused writes recorded nothing: the load balancer still draws from no pool,
    // and the create the rows asked for is not there to be read.
    let mut form = action("DescribeLoadBalancers");
    form.push(p("LoadBalancerArns.member.1", &load_balancer));
    let after = call(&router, &form).await;
    assert_eq!(
        (after.status, after.text("Ipv4IpamPoolId")),
        (200, None),
        "case after the refusals: the load balancer must draw from no pool, got {} body {}",
        after.status,
        after.body
    );
    let mut form = action("DescribeLoadBalancers");
    form.push(p("Names.member.1", "ipam-form-refused-lb"));
    let absent = call(&router, &form).await;
    assert_eq!(
        (absent.status, absent.error_code().as_str()),
        (400, "LoadBalancerNotFound"),
        "case after the refusals: nothing may have been created, got {} body {}",
        absent.status,
        absent.body
    );
}

#[tokio::test]
async fn a_value_outside_the_members_own_pattern_is_refused_by_the_boundary_validator() {
    let router = emulator_with_ec2();
    let network = seed_network(&router).await;

    // A value the member's own `@pattern` does not admit never reaches the pool at all: it is
    // refused ahead of the handler, with the constraint clause that quotes the value the
    // request carried — which is what says the sentence above is for the values the model
    // DOES admit.
    for (case, pool) in [
        ("a value with no pool prefix at all", "not-a-pool"),
        ("the prefix with no digits", "ipam-pool-"),
        ("a further dash inside the suffix", "ipam-pool-not-an-id"),
    ] {
        let reply = create_with_pool(&router, &network, "ipam-pattern-lb", pool).await;
        let stated = reply
            .text("Message")
            .map(|text| unescaped(&text))
            .unwrap_or_default();
        assert_eq!(
            (reply.status, reply.error_code().as_str()),
            (400, VALIDATION_ERROR),
            "case {case:?}: expected 400 {VALIDATION_ERROR}, got {} body {}",
            reply.status,
            reply.body
        );
        assert_eq!(
            stated,
            format!(
                "1 validation error detected: Value '{pool}' at 'ipamPools.ipv4IpamPoolId' failed \
                 to satisfy constraint: Member must satisfy regular expression pattern: \
                 ^(ipam-pool-)[a-zA-Z0-9]+$"
            ),
            "case {case:?}: expected the boundary validator's own clause quoting the value, got \
             {stated:?}"
        );
    }
}

#[tokio::test]
async fn a_well_formed_id_the_account_holds_no_pool_for_keeps_the_other_refusal() {
    let router = emulator_with_ec2();
    let network = seed_network(&router).await;

    let reply = create_with_pool(&router, &network, "ipam-absent-lb", UNHELD_POOL).await;
    let stated = reply
        .text("Message")
        .unwrap_or_else(|| panic!("case a well-formed id: no message in {}", reply.body));
    assert_eq!(
        (reply.status, reply.error_code().as_str()),
        (400, VALIDATION_ERROR),
        "case a well-formed id: expected 400 {VALIDATION_ERROR}, got {} body {}",
        reply.status,
        reply.body
    );
    assert_ne!(
        stated, INVALID_IPAM_POOL_ID_MESSAGE,
        "case a well-formed id: an id inside the id space is an existence failure, not a \
         malformed parameter, got {stated:?}"
    );
    assert!(
        stated.contains(UNHELD_POOL),
        "case a well-formed id: the refusal must name the pool the request asked for, got \
         {stated:?}"
    );
}
