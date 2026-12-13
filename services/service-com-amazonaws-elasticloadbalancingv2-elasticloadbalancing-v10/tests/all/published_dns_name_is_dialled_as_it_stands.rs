// SPDX-License-Identifier: CC0-1.0

//! The value a load balancer publishes as its `DNSName`, DIALLED EXACTLY AS IT STANDS by a
//! client that resolves nothing of this emulator's own.
//!
//! The rule under test: **`LoadBalancer$DNSName` is "the public DNS name of the load balancer",
//! the ONE address a client is handed, and what a client DOES with it is open a connection to
//! it and send its request there. So its host is the NAME Elastic Load Balancing's own form
//! gives that load balancer, written over the zone this emulator may announce a name of its own
//! in — the zone RFC 6761 reserves for the loopback interface the core binds its listeners on,
//! which a resolver answers with that interface — and its port is the port of the socket this
//! emulator opened for THAT load balancer, so the connection is accepted and the request is
//! answered out of that load balancer's own stored configuration and no other's.**
//!
//! Why it is pinned here. The sibling suites take only the PORT out of the published value and
//! dial loopback themselves (`published_address_by_family_and_scheme`,
//! `alb_desync_mitigation_and_forwarded_for::raw_exchange`), so a published value whose HOST
//! named nothing of the load balancer still passes them. This suite holds the HOST to the rule
//! before it dials: it has to be the name this load balancer is given, in the zone a resolver
//! answers with the interface the core bound — never an address literal, which names no load
//! balancer at all — and the connection is then made on the port that authority names, with the
//! published value stated as the request's `Host`.
//!
//! The rows span what the rule generalises over: both schemes `LoadBalancerSchemeEnum` names
//! (which decide which clients may reach a load balancer in a real network and change nothing
//! about what a published value has to BE), the `Port` the listener declares — which the
//! published value does not carry, so a row may declare any — names of different shapes, and
//! the number of subnets the load balancer is placed across. Every row stands its load balancer
//! up beside the others' and asserts the address answers with ITS OWN body, so a value that
//! named this emulator rather than the load balancer would answer another row's and fail.
//!
//! No row asserts a literal port or a literal host: the core assigns the port and names the
//! interface it binds. What is under test is that the value is dialable as it stands, that what
//! answers is the load balancer it was published for, and that a later `DescribeLoadBalancers`
//! reports the very value the create answered.
//!
//! The wire harness (`emulator`, `action`, `call`, `p`) is `provisioning_loop`'s, the move to
//! `active` the clock owes a load balancer is placed by `alb_data_plane::settle` rather than
//! slept for, the reading of a name the loopback interface answers is the tree's own
//! (`service_common::data_plane_addressing::names_the_loopback_interface`, which
//! `load_balancer_dns_name_form::is_reachable_authority` applies to a published value) and the
//! rest of the readings of a published address come from `load_balancer_dns_name_form`; nothing
//! here restates them.

use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::alb_data_plane::settle;
use crate::load_balancer_dns_name_form::{is_reachable_authority, published_host, published_port};
use crate::provisioning_loop::{action, call, emulator, p};

/// How long one exchange waits. Generous on purpose: everything waited for happens in this
/// process, and the deadline is here so a failure is a failure rather than a hang — nothing in
/// a row depends on how fast this host runs.
const EXCHANGE_BUDGET: Duration = Duration::from_secs(60);

/// The status every row's listener answers with, which is its own `fixed-response` action's.
const OK: u16 = 200;

/// One row: the case, the load balancer's `Name`, the `Scheme` it carries, the `Port` its
/// listener declares and how many subnets it is placed across.
struct Row {
    case: &'static str,
    name: &'static str,
    scheme: &'static str,
    listener_port: &'static str,
    subnets: usize,
}

const ROWS: &[Row] = &[
    Row {
        case: "an internet-facing load balancer whose listener declares port 80",
        name: "dialled-public",
        scheme: "internet-facing",
        listener_port: "80",
        subnets: 2,
    },
    Row {
        case: "an internal load balancer whose listener declares port 8080",
        name: "dialled-private",
        scheme: "internal",
        listener_port: "8080",
        subnets: 2,
    },
    Row {
        case: "an internal load balancer with digits in its name across three subnets",
        name: "dialled-7-edge-03",
        scheme: "internal",
        listener_port: "443",
        subnets: 3,
    },
];

impl Row {
    /// The body this row's own listener answers with: a row dialling one published address must
    /// be answered by the load balancer that published it and by no other.
    fn body(&self) -> String {
        format!("answered-by-{}", self.name)
    }
}

/// Create the load balancer `row` describes with a listener whose default action answers that
/// row's own body, place the move to `active` the clock owes it, and answer the ARN it was
/// minted with beside the value it published.
async fn deploy(
    router: &smithy_server_runtime::MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    row: &Row,
) -> (String, String) {
    let case = row.case;
    let mut form = action("CreateLoadBalancer");
    form.push(p("Name", row.name));
    form.push(p("Type", "application"));
    form.push(p("Scheme", row.scheme));
    for index in 1..=row.subnets {
        form.push(p(
            &format!("Subnets.member.{index}"),
            &format!("subnet-{index}{index}{index}{index}{index}{index}{index}{index}"),
        ));
    }
    let created = call(router, &form).await;
    assert_eq!(
        created.status, OK,
        "case {case:?}: expected the create to be served, got {} body {}",
        created.status, created.body
    );
    let arn = created
        .text("LoadBalancerArn")
        .unwrap_or_else(|| panic!("case {case:?}: no LoadBalancerArn in {}", created.body));
    let published = created
        .text("DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", created.body));

    let mut form = action("CreateListener");
    form.push(p("LoadBalancerArn", &arn));
    form.push(p("Protocol", "HTTP"));
    form.push(p("Port", row.listener_port));
    form.push(p("DefaultActions.member.1.Type", "fixed-response"));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.StatusCode",
        "200",
    ));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.MessageBody",
        &row.body(),
    ));
    form.push(p(
        "DefaultActions.member.1.FixedResponseConfig.ContentType",
        "text/plain",
    ));
    let listener = call(router, &form).await;
    assert_eq!(
        listener.status, OK,
        "case {case:?}: expected CreateListener to be served, got {} body {}",
        listener.status, listener.body
    );

    // The move to `active` the clock owes the load balancer, placed rather than slept for.
    settle(
        engine,
        &arn,
        std::time::SystemTime::now() - Duration::from_secs(1),
    );
    (arn, published)
}

/// The PORT of `published`, once that authority has been held to being one a client of this
/// emulator can open a connection to AS IT STANDS: the crate's one reading of that question
/// ([`is_reachable_authority`] — a port within the range a TCP port is numbered in, on a host
/// the loopback interface this emulator's listeners are bound on answers, which admits a
/// loopback literal, the reserved `localhost` and every name RFC 6761 reserves under it).
fn dialable_port(case: &str, published: &str) -> u16 {
    assert!(
        is_reachable_authority(published),
        "case {case:?}: expected an authority answered by the interface this emulator binds its \
         listeners on, got {published:?}"
    );
    published_port(published)
}

/// Exchange one request with `published` over a connection to that authority AS IT STANDS — the
/// port it names, on the interface its own host names, which [`dialable_port`] has held to being
/// the loopback interface this emulator is reached at — and answer the status and the whole
/// answer off the connection.
///
/// The request states `published` as its `Host`, exactly as a client that read `DNSName` writes
/// it, so what answers is reached by the published value and not by anything this test knew
/// besides it.
async fn dialled_as_it_stands(case: &str, published: &str) -> (u16, String) {
    let request = format!("GET / HTTP/1.1\r\nHost: {published}\r\nConnection: close\r\n\r\n");
    let port = dialable_port(case, published);
    let mut stream = tokio::time::timeout(
        EXCHANGE_BUDGET,
        tokio::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, port)),
    )
    .await
    .unwrap_or_else(|_| panic!("case {case:?}: {published} did not accept a connection"))
    .unwrap_or_else(|error| {
        panic!("case {case:?}: {published} could not be dialled as it stands: {error}")
    });
    stream
        .write_all(request.as_bytes())
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the request was not sent: {error}"));
    let mut answer = Vec::new();
    tokio::time::timeout(EXCHANGE_BUDGET, stream.read_to_end(&mut answer))
        .await
        .unwrap_or_else(|_| panic!("case {case:?}: {published} did not answer in time"))
        .unwrap_or_else(|error| panic!("case {case:?}: the answer was not read: {error}"));
    let raw = String::from_utf8_lossy(&answer).to_string();
    let status = raw
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or_else(|| panic!("case {case:?}: no status line in {raw:?}"));
    (status, raw)
}

/// What `DescribeLoadBalancers` reports as the `DNSName` of `arn`.
async fn read_published(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    arn: &str,
) -> String {
    let mut form = action("DescribeLoadBalancers");
    form.push(p("LoadBalancerArns.member.1", arn));
    let read = call(router, &form).await;
    assert_eq!(
        read.status, OK,
        "case {case:?}: expected 200 from the read, got {} body {}",
        read.status, read.body
    );
    read.text("DNSName")
        .unwrap_or_else(|| panic!("case {case:?}: no DNSName in {}", read.body))
}

// ---------------------------------------------------------------------------
// RULE: the published value is an authority a client outside this process dials as it stands,
// and what answers there is the load balancer that published it.
// ---------------------------------------------------------------------------

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_published_value_is_dialled_as_it_stands_and_answers_its_own_load_balancer() {
    let (router, engine) = emulator();

    // Every row is stood up before anything is dialled, so each address is dialled with the
    // other rows' load balancers live beside it.
    let mut estate: Vec<(&Row, String, String)> = Vec::new();
    for row in ROWS {
        let (arn, published) = deploy(&router, &engine, row).await;
        estate.push((row, arn, published));
    }

    for (row, arn, published) in &estate {
        let case = row.case;
        // An address of this machine, on the port of this load balancer's own socket.
        assert!(
            is_reachable_authority(published),
            "case {case:?}: expected an address a client can dial, got {published:?}"
        );
        // And an authority whose HOST is the name this load balancer is given, which is what a
        // client writes into a `Host` header, an alias target or a certificate: an address
        // literal there would name no load balancer at all.
        let (host, _port) = crate::load_balancer_dns_name_form::published_host_and_port(published);
        assert_eq!(
            host,
            published_host(&engine, published),
            "case {case:?}: expected the host of {published:?} to be the name this load balancer \
             is given"
        );

        // The value is STORED, not recomposed: a later read reports what the create answered.
        let reported = read_published(&router, case, arn).await;
        assert_eq!(
            &reported, published,
            "case {case:?}: a read must report the value the create published, got {reported:?}"
        );

        // Dialled exactly as published, the address answers with THIS load balancer's own body.
        let (status, raw) = dialled_as_it_stands(case, published).await;
        assert_eq!(
            status, OK,
            "case {case:?}: expected HTTP {OK} from {published}, got {status} in {raw:?}"
        );
        assert!(
            raw.contains(&row.body()),
            "case {case:?}: expected the body {:?} of the load balancer that published \
             {published}, got {raw:?}",
            row.body()
        );
        for other in ROWS {
            if other.name == row.name {
                continue;
            }
            assert!(
                !raw.contains(&other.body()),
                "case {case:?}: {published} must answer its own load balancer, it answered \
                 {:?} with {:?} in it",
                raw,
                other.body()
            );
        }
    }

    // No two load balancers publish the same value: one address shared by all of them would
    // leave nothing in a request addressed there to say which load balancer its client was
    // handed it for.
    let mut seen: Vec<&str> = Vec::new();
    for (row, _arn, published) in &estate {
        assert!(
            !seen.contains(&published.as_str()),
            "case {:?}: every load balancer publishes an address of its own, {published:?} \
             repeated",
            row.case
        );
        seen.push(published);
    }
}
