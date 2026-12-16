// SPDX-License-Identifier: CC0-1.0

//! What a client does with the value a Classic load balancer publishes as its `DNSName`: it
//! DIALS IT AS IT STANDS.
//!
//! RULE: the one address an operation hands a client for a resource's own data plane is an
//! address THIS EMULATOR answers at for that resource — the `host:port` of the core listener
//! opened for it — so a client that takes the published value, opens a connection to exactly
//! that value and sends an unsigned request on it is answered by that resource's own plane. For
//! a Classic load balancer the value is `CreateAccessPointOutput$DNSName`, "the DNS name of the
//! load balancer", reported again on every `LoadBalancerDescription` and, for a load balancer
//! that has an alias target, as `CanonicalHostedZoneName`; it is the ONLY address a Classic
//! client is ever given, so a value naming a host this process is not reached at — a name in a
//! zone AWS serves, or one in the zone a resolver inside this emulator answers with the
//! interface the core binds — leaves every data-plane behaviour of the service unobservable.
//!
//! This suite asserts the rule the way a client experiences it, with NOTHING parsed out of the
//! published value and no port appended to it: the address is used verbatim as the authority of
//! the connection and as the request's `Host`.
//!
//! The rows span what the rule generalises over: the `Scheme` (absent, `internet-facing`,
//! `internal` — the client of an internal load balancer is inside this emulator and reaches it
//! at an address of this emulator too), the region (including one no published endpoint table
//! covers), the load balancer's own name (short, hyphenated, mixed case and the longest a
//! create accepts), and the listener the connection reaches (an HTTP listener on the default
//! port, one on another port, and a TCP listener) — none of which changes the KIND of value
//! published.
//!
//! What a request that reaches a load balancer is then answered WITH — the registered
//! `InService` backend's own status and bytes — is `published_address_serves_the_backend.rs`;
//! here nothing is registered, so every row is answered by the load balancer itself.

use std::net::SocketAddr;

use smithy_server_runtime::MultiServiceRouter;

use super::wire::{
    assert_published_address, call, dial_http, dialled_authority, emulator_with_ec2_served_at,
    kid_text, members, param, parse,
};

/// The status a load balancer with no registered instance it may send the request to answers,
/// from the Classic Load Balancer's own `HTTP 503: Service unavailable` — what every row below
/// reads as "this load balancer itself answered".
const NO_INSTANCE: u16 = 503;

/// The address this emulator's own API is served at for the rows below, which is the position a
/// running emulator is in: the published address has to be one the client reaching this endpoint
/// can get to, and it is the load balancer's own socket rather than this one.
const ENDPOINT: &str = "https://127.0.0.1:9297";

/// One row: a load balancer to create, and the listener a client's connection reaches.
struct Row {
    /// What this row exercises, as every assertion below names it.
    what: &'static str,
    region: &'static str,
    /// `LoadBalancerName`.
    name: &'static str,
    /// `Scheme`, or `None` for a create that names none (the documented `internet-facing`).
    scheme: Option<&'static str>,
    /// The listener's `Protocol` and `LoadBalancerPort`.
    protocol: &'static str,
    load_balancer_port: i32,
}

/// The rows (see the module docs for what they span).
const ROWS: &[Row] = &[
    Row {
        what: "the default scheme with an HTTP listener on port 80",
        region: "us-west-2",
        name: "clb",
        scheme: None,
        protocol: "HTTP",
        load_balancer_port: 80,
    },
    Row {
        what: "an internet-facing load balancer with a hyphenated name",
        region: "us-west-2",
        name: "sim2real-behav-clb",
        scheme: Some("internet-facing"),
        protocol: "HTTP",
        load_balancer_port: 80,
    },
    Row {
        what: "an internal load balancer whose client is inside this emulator",
        region: "eu-west-1",
        name: "Mixed-Case-CLB",
        scheme: Some("internal"),
        protocol: "HTTP",
        load_balancer_port: 8080,
    },
    Row {
        what: "a TCP listener in a region no published endpoint table covers",
        region: "us-gov-west-1",
        name: "a-load-balancer-name-of-32-chars",
        scheme: Some("internet-facing"),
        protocol: "TCP",
        load_balancer_port: 9000,
    },
];

/// Create one row's load balancer and answer the value it published as its `DNSName`.
async fn create(router: &MultiServiceRouter, row: &Row) -> String {
    let mut params = vec![
        param("LoadBalancerName", row.name),
        param("Listeners.member.1.Protocol", row.protocol),
        param(
            "Listeners.member.1.LoadBalancerPort",
            &row.load_balancer_port.to_string(),
        ),
        param("Listeners.member.1.InstancePort", "80"),
        param(
            "AvailabilityZones.member.1",
            &format!("{}a", row.region),
        ),
    ];
    if let Some(scheme) = row.scheme {
        params.push(param("Scheme", scheme));
    }
    let created = call(router, row.region, "CreateLoadBalancer", &params).await;
    assert_eq!(
        created.status, 200,
        "case {:?}: CreateLoadBalancer must answer 200, got {}",
        row.what, created.body
    );
    let doc = parse(&created.body);
    kid_text(created.result(&doc), "DNSName").unwrap_or_else(|| {
        panic!(
            "case {:?}: the create must answer a DNSName, got {}",
            row.what, created.body
        )
    })
}

/// What `DescribeLoadBalancers` reports for one load balancer: its `DNSName` and the alias
/// target beside it, which is the same value for a load balancer that has one.
async fn described(
    router: &MultiServiceRouter,
    row: &Row,
) -> (Option<String>, Option<String>) {
    let read = call(
        router,
        row.region,
        "DescribeLoadBalancers",
        &[param("LoadBalancerNames.member.1", row.name)],
    )
    .await;
    assert_eq!(
        read.status, 200,
        "case {:?}: DescribeLoadBalancers must answer 200, got {}",
        row.what, read.body
    );
    let doc = parse(&read.body);
    let description = *members(read.result(&doc), "LoadBalancerDescriptions")
        .first()
        .unwrap_or_else(|| {
            panic!(
                "case {:?}: one description per named load balancer, got {}",
                row.what, read.body
            )
        });
    (
        kid_text(description, "DNSName"),
        kid_text(description, "CanonicalHostedZoneName"),
    )
}

/// RULE: the published `DNSName` is dialled AS IT STANDS — the client opens a connection to
/// exactly that value, carries it as the request's `Host` and signs nothing — and the load
/// balancer that published it answers.
#[tokio::test]
async fn the_published_dns_name_is_dialled_as_it_stands() {
    let (router, engine) = emulator_with_ec2_served_at(ENDPOINT);
    for row in ROWS {
        let case = row.what;
        let published = create(&router, row).await;

        // An address of this emulator, with a port of its own, and the one this load balancer's
        // socket was opened at.
        assert_published_address(case, &published);
        let address = published.parse::<SocketAddr>().unwrap_or_else(|error| {
            panic!(
                "case {case:?}: the published value must be an address a client can connect to: \
                 {error} in {published:?}"
            )
        });
        assert!(
            address.ip().is_loopback(),
            "case {case:?}: the published address must name an interface this emulator binds, \
             got {published:?}"
        );
        assert_eq!(
            published,
            dialled_authority(&engine, row.region, row.name),
            "case {case:?}: the published address must be the socket opened for this load \
             balancer"
        );

        // Dialled verbatim: nothing is parsed out of the value and no port is appended to it.
        let dialled = dial_http(&published, &published, "/", None).await;
        assert_eq!(
            dialled.status, NO_INSTANCE,
            "case {case:?}: a connection to the published address {published:?} must be answered \
             by the load balancer, got {}",
            dialled.status
        );

        // The value is also the WHOLE authority of the URL a client builds from it: no scheme,
        // no path and no second address travel in it, so `http://<DNSName>/` addresses this
        // emulator and nothing else.
        let url = format!("http://{published}/");
        let parsed = url
            .parse::<http::Uri>()
            .unwrap_or_else(|error| panic!("case {case:?}: {url:?} must parse: {error}"));
        assert_eq!(
            parsed.authority().map(http::uri::Authority::as_str),
            Some(published.as_str()),
            "case {case:?}: the published value must be the whole authority of {url:?}"
        );
        assert_eq!(
            parsed.path(),
            "/",
            "case {case:?}: the published value must carry no path of its own, got {url:?}"
        );

        // And a client that did not keep the create's answer reads the same value back, under
        // both members that report it.
        let (reported, alias) = described(&router, row).await;
        assert_eq!(
            reported.as_deref(),
            Some(published.as_str()),
            "case {case:?}: a describe must report the address the create published, got \
             {reported:?}"
        );
        let expected_alias = (row.scheme != Some("internal")).then(|| published.clone());
        assert_eq!(
            alias, expected_alias,
            "case {case:?}: expected CanonicalHostedZoneName {expected_alias:?}, got {alias:?}"
        );
    }
}
