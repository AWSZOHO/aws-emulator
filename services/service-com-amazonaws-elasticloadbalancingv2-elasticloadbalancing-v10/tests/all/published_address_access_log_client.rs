// SPDX-License-Identifier: CC0-1.0

//! The `client:port` an access-log record carries for a request a client sent to the address
//! the load balancer PUBLISHED.
//!
//! The rule under test: **a load balancer has ONE address for a request it answers — the
//! address the connection that request arrived over was opened from — and every account it
//! gives of that request names that one address: the `source-ip` condition it evaluates, the
//! entry an `append` of `X-Forwarded-For` adds, and the `client:port` field of its own
//! access-log record. A connection whose own end stated where it was opened from is recorded
//! at that address and that port; a connection the core accepted on the load balancer's socket
//! is recorded at the interface this emulator's listeners are reached at — the only interface
//! such a connection can come from — with the port nothing here observed, never as a request
//! the load balancer knows no client for.**
//!
//! Grounded in the model and in the published record format: `LoadBalancer$DNSName` is "the
//! public DNS name of the load balancer", the one address a client is handed and then dials,
//! so a request sent there is one the load balancer received from somewhere;
//! `SourceIpConditionConfig$Values` is "the source IP addresses, in CIDR format … This
//! condition is not satisfied by the addresses in the X-Forwarded-For header", so the address
//! an account of the request names is the CONNECTION's; and `LoadBalancerAttribute$Key` names
//! the access-log destination (`access_logs.s3.enabled`, `access_logs.s3.bucket`,
//! `access_logs.s3.prefix`), whose entries carry `client:port` as their fourth field.
//!
//! Why these rows and not the sibling suite's. `alb_in_process_client_address` opens every
//! connection INSIDE this process, where the client itself states the address it comes from.
//! The rows here send the request the way the published value is meant to be used — a client
//! OUTSIDE this process dialling that value as it stands, over a socket the core accepts and
//! hands its handler nothing about the peer of — and they put a client that DOES state an
//! address beside it, on two addresses and two ports, so the field cannot be a constant and
//! cannot be the claim a client wrote in a header of its own.
//!
//! Nothing is staged: the load balancer, its listener and its logging destination are written
//! through the control plane's own operations, the request is sent over a connection opened to
//! the published address, and every record is read back out of the bucket through Amazon S3's
//! own API, decompressed as a reader decompresses it. The harness (the emulator over one shared
//! engine, the log bucket and its grant, the control-plane calls, the in-process client and the
//! record reading) is the sibling suite's; nothing here restates it.

use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use crate::alb_https_listener_tls::{dial, make_active};
use crate::alb_in_process_client_address::{
    create_listener, create_load_balancer, emulator, enable_access_logs, fields, log_bucket,
    record_of, request_from, CLIENT_FIELD, FELL_THROUGH, MATCHED_PATH, UNOBSERVED_CLIENT,
};

/// How long one exchange on a connection to this process waits. Generous on purpose: every hop
/// is in this process, so no verdict here depends on how fast the host runs.
const EXCHANGE_BUDGET: Duration = Duration::from_secs(60);

/// One row: how the request reached the load balancer, what the client claimed about itself,
/// and what the record's `client:port` field must then carry.
struct Row {
    case: &'static str,
    /// The address an in-process client STATES when it opens the connection, and `None` for a
    /// row whose request arrives over a socket the core accepted — where no end states one.
    opened_from: Option<&'static str>,
    /// What the client claims about itself in an `X-Forwarded-For` of its own.
    forwarded: &'static [&'static str],
    /// The field the record must carry: the stated address for a client that states one, and
    /// the interface the sockets are reached at with no port observed for one that does not.
    client_field: &'static str,
}

/// The rows span what the rule generalises over: whether the connection was accepted by the
/// core on the published address or opened inside this emulator, whether the client claimed an
/// address of its own, and — for the clients that state one — two addresses in different
/// private ranges on two different ports.
const ROWS: &[Row] = &[
    Row {
        case: "a client outside this process dialling the published address",
        opened_from: None,
        forwarded: &[],
        client_field: UNOBSERVED_CLIENT,
    },
    Row {
        case: "such a client claiming another address in an X-Forwarded-For of its own",
        opened_from: None,
        forwarded: &["10.0.3.17"],
        client_field: UNOBSERVED_CLIENT,
    },
    Row {
        case: "a client inside this emulator stating where it opened the connection from",
        opened_from: Some("10.0.3.17:51234"),
        forwarded: &[],
        client_field: "10.0.3.17:51234",
    },
    Row {
        case: "another such client, on another address and another port",
        opened_from: Some("172.16.9.4:33333"),
        forwarded: &["192.0.2.7"],
        client_field: "172.16.9.4:33333",
    },
];

/// Send one `GET` for [`MATCHED_PATH`] over a connection a client OUTSIDE this process opens to
/// `published` — the address the control plane published, dialled as it stands — and answer
/// what the load balancer served.
///
/// Such a connection states nothing about where it comes from: the core accepts it on the load
/// balancer's own socket and hands its handler a byte stream.
async fn over_a_socket(case: &str, published: &str, forwarded: &[&str]) -> String {
    let mut conn = dial(published).await;
    let mut request = format!("GET {MATCHED_PATH} HTTP/1.1\r\nHost: {published}\r\n");
    for claimed in forwarded {
        request.push_str(&format!("X-Forwarded-For: {claimed}\r\n"));
    }
    request.push_str("Connection: close\r\n\r\n");
    conn.write_all(request.as_bytes())
        .await
        .unwrap_or_else(|error| panic!("case {case:?}: the request was not sent: {error}"));
    let mut answer = Vec::new();
    tokio::time::timeout(EXCHANGE_BUDGET, conn.read_to_end(&mut answer))
        .await
        .unwrap_or_else(|_| panic!("case {case:?}: the load balancer did not answer in time"))
        .unwrap_or_else(|error| panic!("case {case:?}: the answer was not read: {error}"));
    String::from_utf8_lossy(&answer).to_string()
}

/// Whether `field` is an address and a port written as the record's `client:port` is: a host
/// the load balancer received the request from, and the port it was opened from beside it.
fn names_an_address_and_a_port(field: &str) -> bool {
    let Some((host, port)) = field.rsplit_once(':') else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.parse::<IpAddr>().is_ok() && port.parse::<u16>().is_ok()
}

/// RULE: see the module docs — the record of every request a load balancer answers names the
/// address that load balancer received it from, with a port beside it, whoever opened the
/// connection and whatever the client claimed about itself.
#[tokio::test]
async fn the_record_names_the_address_the_load_balancer_received_the_request_from() {
    let (router, engine) = emulator();
    log_bucket(&router).await;
    let (lb_arn, published) = create_load_balancer(&router, "published-client-lb").await;
    create_listener(&router, &lb_arn).await;
    let prefix = "published";
    enable_access_logs(&router, &lb_arn, prefix).await;
    make_active(&engine, &lb_arn);

    let mut seen: Vec<String> = Vec::new();
    for row in ROWS {
        let case = row.case;
        let answered = match row.opened_from {
            None => over_a_socket(case, &published, row.forwarded).await,
            Some(stated) => {
                let from: SocketAddr = stated
                    .parse()
                    .unwrap_or_else(|error| panic!("case {case:?}: {stated} is no address: {error}"));
                request_from(case, &engine, &published, Some(from), row.forwarded).await
            }
        };
        assert!(
            answered.starts_with("HTTP/1.1 200") && answered.contains(FELL_THROUGH),
            "case {case:?}: expected the listener's own answer on the published address, got \
             {answered:?}"
        );

        let line = record_of(&router, prefix, case, &mut seen).await;
        let record = fields(&line);
        let client = record.get(CLIENT_FIELD).cloned().unwrap_or_else(|| {
            panic!("case {case:?}: the record carries no client field: {line}")
        });
        assert!(
            names_an_address_and_a_port(&client),
            "case {case:?}: expected an address and a port in the client field, got {client} in \
             {line}"
        );
        assert_eq!(
            client, row.client_field,
            "case {case:?}: expected the client field {}, got {client} in {line}",
            row.client_field
        );
        for claimed in row.forwarded {
            assert!(
                !client.starts_with(claimed),
                "case {case:?}: expected nothing the client claimed ({claimed}) in the client \
                 field, got {client} in {line}"
            );
        }
    }
}
