// SPDX-License-Identifier: CC0-1.0

//! The address a Classic load balancer PUBLISHES as its `DNSName`, end to end over the wire.
//!
//! RULE: the value an operation publishes for a client to send a resource's own traffic to is
//! a DNS NAME of that resource, and it names ONE resource. For a Classic load balancer it is
//! `CreateAccessPointOutput$DNSName` — "the DNS name of the load balancer", reported again on
//! every `LoadBalancerDescription` and, where it has an alias target, as
//! `CanonicalHostedZoneName` — so the value is a bare host naming that load balancer: the fixed
//! `internal-` prefix of the `internal` scheme, the load balancer's own name, a generated id,
//! the region and a zone this emulator may announce in. No port travels in it, because a host
//! name carries none; the `host:port` a client opens a connection to is the socket this
//! emulator opened for that load balancer, kept beside the name.
//!
//! So each case here reads the published value and then USES it the way a client does: it
//! carries it as the `Host` of an unsigned request through the emulator's own front door, and
//! opens a TCP connection to that load balancer's own socket carrying the same `Host`, and the
//! answer must be that load balancer's own — the status a Classic load balancer answers when it
//! has no registered instance to send a request to, which an address nothing serves cannot
//! answer at all.
//!
//! The rows span what the rule generalises over: how the scheme was named (absent, the
//! explicit `internet-facing`, the explicit `internal`), the region (including one no
//! published table covers), the number of listeners, their protocols and their ports, and the
//! load balancer's own name (short, hyphenated, mixed case, the longest a create accepts, and
//! one that itself begins with the `internal-` text). One test is the lifetime half: the name
//! belongs to ONE load balancer and stops answering when that load balancer is deleted, while
//! every other one's keeps answering.
//!
//! The full data-plane behaviour behind the address — which registered instance a request is
//! sent to, and what that instance's own server answers — is `classic_data_plane.rs`.

use std::collections::BTreeSet;
use std::net::{Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

use smithy_server_runtime::MultiServiceRouter;

use super::wire::{
    assert_published_dns_name, call, dialled_authority, emulator_with_engine, kid_text, members,
    param, parse,
};

/// The status a load balancer with no registered instance it may send the request to answers,
/// from the Classic Load Balancer's own `HTTP 503: Service unavailable` — what every case here
/// reads as "this load balancer itself answered".
const NO_INSTANCE: u16 = 503;

/// How long a case waits for a condition the emulator owes — a closed socket refusing a
/// connection — before failing. Generous: it bounds nothing the case measures, and the case
/// looks again for the condition rather than sleeping a fixed time.
const SETTLE_DEADLINE: Duration = Duration::from_secs(30);

/// How long a case waits between two looks at that condition.
const SETTLE_POLL: Duration = Duration::from_millis(50);

/// One listener of a case's create request: its protocol, the port the load balancer listens
/// on and the port it forwards traffic to on a registered instance.
#[derive(Debug, Clone, Copy)]
struct ListenerRow {
    protocol: &'static str,
    load_balancer_port: i32,
    instance_port: i32,
}

/// One row of the table below: what it exercises, and the create that exercises it.
#[derive(Debug, Clone, Copy)]
struct PublishedRow {
    what: &'static str,
    region: &'static str,
    name: &'static str,
    /// `None` exercises the documented default (`internet-facing`).
    scheme: Option<&'static str>,
    zones: &'static [&'static str],
    listeners: &'static [ListenerRow],
}

/// The rows every test here drives, spanning what the rule generalises over (see the module
/// docs). `LoadBalancerName` "must have a maximum of 32 characters", and the last row's name is
/// exactly that long, which the issue's own case did not cover.
const ROWS: &[PublishedRow] = &[
    PublishedRow {
        what: "the default scheme with one HTTP listener",
        region: "us-east-1",
        name: "web",
        scheme: None,
        zones: &["us-east-1a"],
        listeners: &[ListenerRow {
            protocol: "HTTP",
            load_balancer_port: 80,
            instance_port: 8080,
        }],
    },
    PublishedRow {
        what: "an explicitly internet-facing load balancer with two listeners",
        region: "eu-west-1",
        name: "public-elb",
        scheme: Some("internet-facing"),
        zones: &["eu-west-1a", "eu-west-1b"],
        listeners: &[
            ListenerRow {
                protocol: "HTTP",
                load_balancer_port: 80,
                instance_port: 80,
            },
            ListenerRow {
                protocol: "TCP",
                load_balancer_port: 9000,
                instance_port: 9001,
            },
        ],
    },
    PublishedRow {
        what: "an internal load balancer whose only listener is a TCP one",
        region: "ap-southeast-2",
        name: "private-elb",
        scheme: Some("internal"),
        zones: &["ap-southeast-2a"],
        listeners: &[ListenerRow {
            protocol: "TCP",
            load_balancer_port: 25,
            instance_port: 2525,
        }],
    },
    PublishedRow {
        what: "the longest name a create accepts, in a region no published table covers",
        region: "us-gov-west-1",
        name: "a-load-balancer-name-of-32-chars",
        scheme: Some("internal"),
        zones: &["us-gov-west-1a", "us-gov-west-1b"],
        listeners: &[ListenerRow {
            protocol: "HTTP",
            load_balancer_port: 8080,
            instance_port: 8080,
        }],
    },
];

/// The create of one row, answering the address it published.
async fn create(router: &MultiServiceRouter, row: &PublishedRow) -> String {
    let mut params = vec![param("LoadBalancerName", row.name)];
    for (index, listener) in row.listeners.iter().enumerate() {
        let member = format!("Listeners.member.{}", index + 1);
        params.push(param(&format!("{member}.Protocol"), listener.protocol));
        params.push(param(
            &format!("{member}.LoadBalancerPort"),
            &listener.load_balancer_port.to_string(),
        ));
        params.push(param(
            &format!("{member}.InstancePort"),
            &listener.instance_port.to_string(),
        ));
    }
    for (index, zone) in row.zones.iter().enumerate() {
        params.push(param(&format!("AvailabilityZones.member.{}", index + 1), zone));
    }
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

/// What one `DescribeLoadBalancers` reports for `name`: the address it publishes and the alias
/// target beside it.
async fn described(
    router: &MultiServiceRouter,
    region: &str,
    name: &str,
    params: &[(String, String)],
) -> (Option<String>, Option<String>) {
    let read = call(router, region, "DescribeLoadBalancers", params).await;
    assert_eq!(
        read.status, 200,
        "case {name:?}: DescribeLoadBalancers must answer 200, got {}",
        read.body
    );
    let doc = parse(&read.body);
    let description = members(read.result(&doc), "LoadBalancerDescriptions")
        .into_iter()
        .find(|description| kid_text(description, "LoadBalancerName").as_deref() == Some(name))
        .unwrap_or_else(|| {
            panic!(
                "case {name:?}: no description for the load balancer, got {}",
                read.body
            )
        });
    (
        kid_text(description, "DNSName"),
        kid_text(description, "CanonicalHostedZoneName"),
    )
}

/// Send one unsigned HTTP request through the emulator's own front door, carrying `host` as
/// the request's `Host` — which is what a client inside this process does with an address it
/// read off the control plane — and answer the status.
async fn through_the_front_door(router: &MultiServiceRouter, host: &str) -> u16 {
    let request = http::Request::builder()
        .method("GET")
        .uri(format!("http://{host}/"))
        .header("host", host)
        .body(bytes::Bytes::new())
        .expect("the data-plane request is well formed");
    router.dispatch(request).await.status().as_u16()
}

/// Open a TCP connection to `authority` — the socket this emulator opened for one load
/// balancer — speak one HTTP/1.1 request on it carrying `host` (the name that load balancer
/// published) and answer the status it was answered with, or `None` when nothing accepted the
/// connection.
///
/// This is what a client that resolved the published name does: it carries the name it was
/// handed as the request's `Host` and connects to where that name leads. The socket is dialled
/// on the loopback interface the core binds its listeners on — asserted here, so the dial can
/// never leave this machine.
async fn dialled_status(authority: &str, host: &str, path: &str) -> Option<u16> {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let address = authority
        .parse::<SocketAddr>()
        .unwrap_or_else(|error| panic!("case dial {authority:?}: not an address: {error}"));
    assert!(
        address.ip().is_loopback(),
        "case dial {authority:?}: a load balancer's own socket must name the loopback \
         interface this emulator binds its listeners on, got {address:?}"
    );
    let dialled = tokio::net::TcpStream::connect((Ipv4Addr::LOCALHOST, address.port()));
    let mut stream = dialled.await.ok()?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.ok()?;
    let mut answered = Vec::new();
    stream.read_to_end(&mut answered).await.ok()?;
    let text = String::from_utf8_lossy(&answered).into_owned();
    text.lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
}

/// RULE: every load balancer publishes, as its `DNSName`, a DNS host name minted for it — the
/// same value a describe reports and, for a load balancer that has an alias target,
/// `CanonicalHostedZoneName` carries — and a client that addresses that name, on this
/// emulator's own endpoint or over a connection to the socket kept beside it, is answered by
/// that very load balancer.
#[tokio::test]
async fn every_load_balancer_publishes_a_dns_name_of_its_own() {
    let (router, engine) = emulator_with_engine();
    let mut published: Vec<String> = Vec::new();
    for row in ROWS {
        let case = row.what;
        let dns = create(&router, row).await;
        assert_published_dns_name(case, row.region, row.name, row.scheme, &dns);

        // A client that resolved the published name reaches this load balancer: nothing is
        // registered, so what it answers is its own "no instance to send this to".
        let dialled = dialled_status(
            &dialled_authority(&engine, row.region, row.name),
            &dns,
            "/",
        )
        .await;
        assert_eq!(
            dialled,
            Some(NO_INSTANCE),
            "case {case:?}: a connection carrying the published name {dns:?} must be answered \
             by the load balancer, got {dialled:?}"
        );
        // And so is a request that carries it as its `Host` through this emulator's own front
        // door, which is the address an in-process client already reaches.
        let front_door = through_the_front_door(&router, &dns).await;
        assert_eq!(
            front_door, NO_INSTANCE,
            "case {case:?}: the published address must be served at the emulator's own \
             endpoint too, got {front_door}"
        );

        // Both reads report the value the create published, and the alias target is the same
        // address — reported only for a load balancer that HAS one, which an `internal` load
        // balancer does not.
        let reads: [(&str, Vec<(String, String)>); 2] = [
            ("named", vec![param("LoadBalancerNames.member.1", row.name)]),
            ("over the region", Vec::new()),
        ];
        for (read, params) in &reads {
            let (reported, alias) = described(&router, row.region, row.name, params).await;
            assert_eq!(
                reported.as_deref(),
                Some(dns.as_str()),
                "case {case:?} ({read}): a describe must report the address the create \
                 published, got {reported:?}"
            );
            let expected_alias = (row.scheme != Some("internal")).then(|| dns.clone());
            assert_eq!(
                alias, expected_alias,
                "case {case:?} ({read}): expected CanonicalHostedZoneName \
                 {expected_alias:?}, got {alias:?}"
            );
        }
        published.push(dns);
    }

    // The name names ONE load balancer, so no two of them share it.
    let distinct: BTreeSet<&String> = published.iter().collect();
    assert_eq!(
        distinct.len(),
        ROWS.len(),
        "each load balancer must publish a name of its own, got {published:?}"
    );
}

/// RULE, the lifetime half: a published name belongs to the load balancer it was minted
/// for — "the DNS name associated with a deleted load balancer is no longer usable" — so the
/// delete stops it answering and leaves every other load balancer's name answering.
#[tokio::test]
async fn a_deleted_load_balancers_published_name_stops_answering() {
    let (router, engine) = emulator_with_engine();
    let region = ROWS[0].region;
    // Two load balancers of ONE region, each published under a name of its own: one is
    // deleted and the other must be untouched by it.
    let going = PublishedRow {
        what: "the load balancer that is deleted",
        region,
        name: "going-elb",
        ..ROWS[0]
    };
    let staying = PublishedRow {
        what: "the load balancer that stays",
        region,
        name: "staying-elb",
        ..ROWS[0]
    };
    let going_address = create(&router, &going).await;
    let staying_address = create(&router, &staying).await;
    assert_ne!(
        going_address, staying_address,
        "case two load balancers of one region: each must publish a name of its own"
    );
    // The sockets kept beside those names, read before the delete closes one of them.
    let going_socket = dialled_authority(&engine, region, going.name);
    let staying_socket = dialled_authority(&engine, region, staying.name);

    let deleted = call(
        &router,
        region,
        "DeleteLoadBalancer",
        &[param("LoadBalancerName", going.name)],
    )
    .await;
    assert_eq!(
        deleted.status, 200,
        "case {:?}: DeleteLoadBalancer must answer 200, got {}",
        going.what, deleted.body
    );

    // The delete closes the socket that name led to: looked for in a loop until nothing answers
    // there, rather than slept for, because closing a socket is the emulator's own work and not
    // a wait this case measures.
    let deadline = Instant::now() + SETTLE_DEADLINE;
    let mut answered = dialled_status(&going_socket, &going_address, "/").await;
    while answered.is_some() && Instant::now() < deadline {
        tokio::time::sleep(SETTLE_POLL).await;
        answered = dialled_status(&going_socket, &going_address, "/").await;
    }
    assert_eq!(
        answered, None,
        "case {:?}: a deleted load balancer's name {going_address:?} must answer nothing, \
         got {answered:?}",
        going.what
    );
    let through = through_the_front_door(&router, &going_address).await;
    assert_ne!(
        through, NO_INSTANCE,
        "case {:?}: no load balancer may answer for a deleted one's name",
        going.what
    );

    // And the load balancer that stays is reached under its own name exactly as before.
    let still = dialled_status(&staying_socket, &staying_address, "/").await;
    assert_eq!(
        still,
        Some(NO_INSTANCE),
        "case {:?}: another load balancer's delete must leave this name answering, got \
         {still:?}",
        staying.what
    );
    let (reported, _alias) = described(
        &router,
        region,
        staying.name,
        &[param("LoadBalancerNames.member.1", staying.name)],
    )
    .await;
    assert_eq!(
        reported.as_deref(),
        Some(staying_address.as_str()),
        "case {:?}: a describe must still report its published name, got {reported:?}",
        staying.what
    );
}

/// One row of the DNS-name table below: the load balancer a case creates, and what the name it
/// publishes must begin with.
#[derive(Debug, Clone, Copy)]
struct NameRow {
    /// What this row exercises, as every assertion below names it.
    what: &'static str,
    region: &'static str,
    /// `LoadBalancerName`, which the published name carries as one DNS label.
    name: &'static str,
    /// `Scheme`, or `None` for a create that names none (the documented `internet-facing`).
    scheme: Option<&'static str>,
}

/// The rows of the DNS-name table: what the rule generalises over is the SCHEME (absent, the
/// explicit `internet-facing`, the explicit `internal`), the FORM of `LoadBalancerName` (short,
/// hyphenated, mixed case, the 32 characters `AccessPointName` allows at most, and one that
/// itself begins with the `internal-` text, so the prefix is shown to come from the scheme
/// rather than from the name), and the REGION (ones a published table covers and one it does
/// not).
const NAME_ROWS: &[NameRow] = &[
    NameRow {
        what: "an internal load balancer with a short name",
        region: "us-west-2",
        name: "clb",
        scheme: Some("internal"),
    },
    NameRow {
        what: "an internal load balancer with a hyphenated name",
        region: "us-west-2",
        name: "sim2real-behav-clb",
        scheme: Some("internal"),
    },
    NameRow {
        what: "an internal load balancer with the longest name a create accepts",
        region: "us-gov-west-1",
        name: "a-load-balancer-name-of-32-chars",
        scheme: Some("internal"),
    },
    NameRow {
        what: "an internal load balancer named in mixed case",
        region: "eu-west-1",
        name: "Mixed-Case-CLB",
        scheme: Some("internal"),
    },
    NameRow {
        what: "an internal load balancer whose own name begins with the internal- text",
        region: "ap-southeast-2",
        name: "internal-named-elb",
        scheme: Some("internal"),
    },
    NameRow {
        what: "an internet-facing load balancer whose own name begins with the internal- text",
        region: "ap-southeast-2",
        name: "internal-named-public-elb",
        scheme: Some("internet-facing"),
    },
    NameRow {
        what: "an explicitly internet-facing load balancer",
        region: "eu-central-1",
        name: "public-clb",
        scheme: Some("internet-facing"),
    },
    NameRow {
        what: "a load balancer whose create names no scheme",
        region: "eu-central-1",
        name: "defaulted-clb",
        scheme: None,
    },
];

/// The create of one DNS-name row: one HTTP listener and one Availability Zone of the row's
/// own region, answering the name it published.
async fn create_named(router: &MultiServiceRouter, row: &NameRow) -> String {
    let zone = format!("{}a", row.region);
    let mut params = vec![
        param("LoadBalancerName", row.name),
        param("Listeners.member.1.Protocol", "HTTP"),
        param("Listeners.member.1.LoadBalancerPort", "80"),
        param("Listeners.member.1.InstancePort", "80"),
        param("AvailabilityZones.member.1", &zone),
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

/// RULE: `DNSName` is "the DNS name of the load balancer" — a bare DNS HOST NAME minted for
/// THAT load balancer, carrying the fixed `internal-` prefix when and only when `Scheme` is
/// `internal`, then the load balancer's own name as one DNS label; it carries no port, no
/// scheme and no path, because a host name carries none, every reader reports the same value,
/// and no two load balancers publish one name.
///
/// The name is the only handle a Classic client is given, so a client has to be able to tell
/// from it WHICH load balancer it was handed and whether that load balancer is internal; the
/// id, the region label and the zone of the name are this environment's and are asserted only
/// as the shape of a host name ([`assert_published_dns_name`]).
#[tokio::test]
async fn the_published_dns_name_is_a_host_name_naming_its_own_load_balancer() {
    let (router, _engine) = emulator_with_engine();
    let mut published: Vec<String> = Vec::new();
    for row in NAME_ROWS {
        let case = row.what;
        let created = create_named(&router, row).await;

        // The shape of a host name: no scheme, no path, no port, one case, and a zone AWS
        // does not serve.
        assert_published_dns_name(case, row.region, row.name, row.scheme, &created);
        // Every label of it is a DNS label: non-empty, within the 63 octets RFC 1035 allows
        // one, and written with the letters, digits and hyphens a label is written with.
        for label in created.split('.') {
            assert!(
                !label.is_empty()
                    && label.len() <= 63
                    && label
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-'),
                "case {case:?}: every label of the published name is a DNS label, got \
                 {label:?} in {created:?}"
            );
        }

        // What a client reads off it: the scheme, and which load balancer it belongs to.
        let internal = row.scheme == Some("internal");
        let expected_start = match internal {
            true => format!("internal-{}", row.name.to_ascii_lowercase()),
            false => row.name.to_ascii_lowercase(),
        };
        assert!(
            created.to_ascii_lowercase().starts_with(&expected_start),
            "case {case:?}: the published name must begin {expected_start:?}, got {created:?}"
        );
        if !internal {
            assert!(
                !created
                    .to_ascii_lowercase()
                    .starts_with(&format!("internal-{expected_start}")),
                "case {case:?}: only an internal load balancer's name carries the internal- \
                 prefix, got {created:?}"
            );
        }

        // Every reader reports that same name, and the load balancer ANSWERS to it: nothing is
        // registered, so what answers is its own "no instance to send this to" — a name nothing
        // served would not answer at all.
        let (reported, alias) = described(
            &router,
            row.region,
            row.name,
            &[param("LoadBalancerNames.member.1", row.name)],
        )
        .await;
        assert_eq!(
            reported.as_deref(),
            Some(created.as_str()),
            "case {case:?}: a describe must report the name the create published, got \
             {reported:?}"
        );
        let expected_alias = (!internal).then(|| created.clone());
        assert_eq!(
            alias, expected_alias,
            "case {case:?}: expected CanonicalHostedZoneName {expected_alias:?}, got {alias:?}"
        );
        let answered = through_the_front_door(&router, &created).await;
        assert_eq!(
            answered, NO_INSTANCE,
            "case {case:?}: the published name {created:?} must be served by the load \
             balancer, got {answered}"
        );
        published.push(created);
    }

    // The name names ONE load balancer, so no two of them share it.
    let distinct: BTreeSet<&String> = published.iter().collect();
    assert_eq!(
        distinct.len(),
        NAME_ROWS.len(),
        "each load balancer must publish a name of its own, got {published:?}"
    );
}

/// RULE, the per-region half: one `LoadBalancerName` names a different load balancer in each
/// region, so each of them publishes a name of its own — the region the load balancer was
/// created in is part of the published name, and so is an id of its own.
#[tokio::test]
async fn one_name_in_two_regions_publishes_two_dns_names() {
    let (router, _engine) = emulator_with_engine();
    let shared = "shared-name-clb";
    let mut published: Vec<(&str, String)> = Vec::new();
    for region in ["us-east-1", "eu-west-1"] {
        let created = create_named(
            &router,
            &NameRow {
                what: "one name in two regions",
                region,
                name: shared,
                scheme: Some("internal"),
            },
        )
        .await;
        assert_published_dns_name(region, region, shared, Some("internal"), &created);
        published.push((region, created));
    }
    assert_ne!(
        published[0].1, published[1].1,
        "case one name in two regions: each load balancer must publish a name of its own, got \
         {published:?}"
    );
    for (region, name) in &published {
        assert!(
            name.contains(&format!(".{region}.elb.")),
            "case {region:?}: the published name carries the region the load balancer was \
             created in, got {name:?}"
        );
    }
}

/// RULE, the STORE half: the region and the name of a load balancer select a record WITHIN one
/// store — this service's own on the engine the control plane wrote to — and never globally. So
/// a published name is answered only by the emulator whose own create minted it, and the socket
/// opened beside it hands what it accepts back to that same emulator: two emulators of one
/// process holding the same name in the same region answer out of their own records alone, and
/// one holding no such record answers for that name not at all.
#[tokio::test]
async fn a_published_name_is_answered_only_out_of_the_store_that_minted_it() {
    let row = NameRow {
        what: "one name held by two emulators",
        region: "us-east-1",
        name: "shared-store-clb",
        scheme: Some("internal"),
    };
    // Two emulators, each with a store of its own, exactly as two processes have.
    let (router_here, engine_here) = emulator_with_engine();
    let (router_elsewhere, engine_elsewhere) = emulator_with_engine();
    let here = create_named(&router_here, &row).await;
    let elsewhere = create_named(&router_elsewhere, &row).await;
    assert_eq!(
        here, elsewhere,
        "case {:?}: one account's load balancer of one name in one region publishes one name",
        row.what
    );

    // Each emulator answers for that name out of its OWN record: the sockets opened beside the
    // name are two, and a connection to either is served by the load balancer its own create
    // stored — nothing is registered with either, so each answers its own "no instance to send
    // this to".
    let socket_here = dialled_authority(&engine_here, row.region, row.name);
    let socket_elsewhere = dialled_authority(&engine_elsewhere, row.region, row.name);
    assert_ne!(
        socket_here, socket_elsewhere,
        "case {:?}: each emulator opens a socket of its own for its own record",
        row.what
    );
    for (which, socket) in [("here", &socket_here), ("elsewhere", &socket_elsewhere)] {
        let dialled = dialled_status(socket, &here, "/").await;
        assert_eq!(
            dialled,
            Some(NO_INSTANCE),
            "case {:?} ({which}): the socket must be served by the load balancer its own \
             create stored, got {dialled:?}",
            row.what
        );
    }

    // And a name only ONE of them minted is answered by that one alone: the other holds no
    // record under that region and name, so its front door serves the name not at all.
    let only_here = create_named(
        &router_here,
        &NameRow {
            what: "a load balancer only one emulator holds",
            name: "only-here-clb",
            ..row
        },
    )
    .await;
    let served_here = through_the_front_door(&router_here, &only_here).await;
    assert_eq!(
        served_here, NO_INSTANCE,
        "case \"a load balancer only one emulator holds\": its own emulator must serve its \
         name, got {served_here}"
    );
    let served_elsewhere = through_the_front_door(&router_elsewhere, &only_here).await;
    assert_ne!(
        served_elsewhere, NO_INSTANCE,
        "case \"a load balancer only one emulator holds\": an emulator holding no such record \
         must not answer for its name"
    );
}
