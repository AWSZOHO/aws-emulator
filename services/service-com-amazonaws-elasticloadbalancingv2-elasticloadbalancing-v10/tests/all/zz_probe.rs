// SPDX-License-Identifier: CC0-1.0

//! The CONCURRENCY probe of this service's control plane: two writers racing for one
//! resource, where the resource is a load balancer's port.
//!
//! RULE: a load balancer holds at most one listener per port, so of two `CreateListener`
//! calls in flight at once for the same load balancer and port exactly ONE mints a listener
//! and the store is left holding one listener on the port. WHICH answer the other call gets
//! is the operation's documented idempotence — "if you attempt to create multiple listeners
//! with the same settings, each call succeeds" — so a call asking for the listener the race
//! minted is served with that listener, and one asking for a different listener on the taken
//! port is refused with `DuplicateListenerException` ("A listener with the specified port
//! already exists").
//!
//! It is its own suite because what it drives is two calls at once rather than a table of
//! requests: the rest of what the create refuses is tabled in
//! `all/control_plane_request_legality.rs`, whose harness this reuses so the two cannot drift
//! on how the load balancer and the target group under test are made.

use crate::control_plane_request_legality::{load_balancer, target_group, DUPLICATE_LISTENER};
use crate::provisioning_loop::{action, call, emulator, first_text, members, p};

/// How many listeners the load balancer `lb` holds on `port`.
async fn listeners_on_port(
    router: &smithy_server_runtime::MultiServiceRouter,
    lb: &str,
    port: &str,
) -> usize {
    let mut form = action("DescribeListeners");
    form.push(p("LoadBalancerArn", lb));
    let listeners = call(router, &form).await;
    members(&listeners.body, "Listeners")
        .iter()
        .filter(|listener| first_text(listener, "Port").as_deref() == Some(port))
        .count()
}

#[tokio::test]
async fn of_two_creates_racing_on_one_port_exactly_one_listener_is_minted() {
    let (router, _engine) = emulator();
    let group = target_group(&router, "race-tg").await;
    let lb = load_balancer(&router, "race-lb").await;

    // Two creates asking for the SAME listener. Both are in flight at once, over the one
    // router: what decides the outcome is the port-uniqueness test and the insert happening
    // under one hold of the store.
    let same = |port: &str| {
        let mut form = action("CreateListener");
        form.push(p("LoadBalancerArn", &lb));
        form.push(p("Protocol", "HTTP"));
        form.push(p("Port", port));
        form.push(p("DefaultActions.member.1.Type", "forward"));
        form.push(p("DefaultActions.member.1.TargetGroupArn", &group));
        form
    };
    let (one, two) = (same("80"), same("80"));
    let (first, second) = tokio::join!(call(&router, &one), call(&router, &two));

    let answers: Vec<(u16, Option<String>)> = [&first, &second]
        .iter()
        .map(|reply| (reply.status, first_text(&reply.body, "ListenerArn")))
        .collect();
    assert_eq!(
        answers.iter().filter(|(status, _)| *status == 200).count(),
        2,
        "case two concurrent creates asking for the same listener: each call must succeed, \
         got {answers:?}"
    );
    assert_eq!(
        answers[0], answers[1],
        "case two concurrent creates asking for the same listener: both must be answered \
         with the one listener that was minted, got {answers:?}"
    );
    assert_eq!(
        listeners_on_port(&router, &lb, "80").await,
        1,
        "case two concurrent creates asking for the same listener: exactly one listener \
         must be stored on the port"
    );

    // And two creates racing on one FREE port for DIFFERENT listeners: one of them mints
    // the listener and the other finds the port taken by a listener it did not ask for.
    let mut other = same("8080");
    other.push(p("DefaultActions.member.1.Type", "fixed-response"));
    other.push(p("DefaultActions.member.1.FixedResponseConfig.StatusCode", "503"));
    other.retain(|(name, _)| name != "DefaultActions.member.1.TargetGroupArn");
    let forward_on_free_port = same("8080");
    let (first, second) = tokio::join!(
        call(&router, &forward_on_free_port),
        call(&router, &other)
    );

    let outcomes: Vec<(u16, String)> = [&first, &second]
        .iter()
        .map(|reply| (reply.status, reply.error_code()))
        .collect();
    assert_eq!(
        outcomes.iter().filter(|(status, _)| *status == 200).count(),
        1,
        "case two concurrent creates asking for different listeners: expected exactly one \
         winner, got {outcomes:?}"
    );
    let loser = outcomes
        .iter()
        .find(|(status, _)| *status != 200)
        .expect("one of the two creates was refused");
    assert_eq!(
        (loser.0, loser.1.as_str()),
        (400, DUPLICATE_LISTENER),
        "case two concurrent creates asking for different listeners: expected the loser to \
         be refused with {DUPLICATE_LISTENER}, got {loser:?}"
    );
    assert_eq!(
        listeners_on_port(&router, &lb, "8080").await,
        1,
        "case two concurrent creates asking for different listeners: exactly one listener \
         must be stored on the port"
    );
}
