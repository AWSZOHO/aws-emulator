// SPDX-License-Identifier: CC0-1.0

//! The PORT every URL member of a delivered Amazon SNS document carries, when the call that
//! produced the document CLAIMS to have arrived somewhere else.
//!
//! The RULE asserted here: a URL this service announces for a later client to FETCH or FOLLOW —
//! the `SigningCertURL` a subscriber "retrieve[s] … and extract[s] the public key from" and the
//! `UnsubscribeURL` it may follow, "a URL that you can use to unsubscribe the endpoint from this
//! topic" (Amazon SNS Developer Guide, "Verifying the signatures of Amazon SNS messages" and
//! "Parsing message formats") — names the `host:port` THIS PROCESS IS SERVED AT, and never an
//! address read off the request. A request states any authority it likes, in its `Host` or in
//! what a forwarding front end says its client dialled, and this emulator answers on one socket:
//! its own. A member carrying a port taken from such a claim names an origin that refuses the
//! reader's connection before any HTTP status exists, and the reader is somebody else — the
//! consumer that polls the queue the document was delivered into — which stated no address at
//! all.
//!
//! The rows differ along what the rule generalises over: WHERE the claim stands (the `Host`, the
//! forwarded host, the forwarded host with the port in its own field), the PORT it claims
//! (one below the served port, one above it, none at all, and the served port itself), the FORM
//! of the host it claims (a loopback literal, the loopback name, an IPv6 literal, one of AWS's
//! own endpoint hosts, a routable host this process does not listen on) and the FORM of the base
//! this process is served at. Every row announces that base's own authority, and it ANSWERS what
//! both members lead to: a credential-less fetch of the certificate address returns the PEM, and
//! following the sibling link performs the unsubscribe it writes.
//!
//! `announced_address_a_client_is_reached_on.rs` drives the same rule along the arrival
//! statement, and `signing_certificate_address.rs` along the Regions, signature versions and
//! document kinds; the rows here are the PORT dimension, which is what a member has to carry
//! for the reader's connection to reach this emulator at all.
//!
//! Nothing here waits a span out: every step is a call this suite makes itself.

use crate::announced_address_a_client_is_reached_on::sns_reached_at;
use crate::signing_certificate_address::{
    built, delivered, element, fetched_anonymously, given_queue, https_authority, Emulator,
};

/// The subscription protocol under test: a queue, whose consumer is a client of this emulator
/// that polls for the document and DIALS what it reads there.
const SQS_PROTOCOL: &str = "sqs";

/// Where a row's claim about the address the call arrived at stands.
#[derive(Debug, Clone, Copy)]
enum Claim {
    /// In the `Host` the call carries, which is what a client dialling this process writes.
    Host(&'static str),
    /// In what a front end that re-addressed the call says its client dialled.
    Forwarded(&'static str),
    /// The same, with the port in its own field, which such a front end writes when the host
    /// entry carries none.
    ForwardedHostAndPort(&'static str, &'static str),
}

/// The `Host` a call carries while a front end states the client's own address elsewhere: the
/// upstream such a front end re-addresses its traffic to, which is this process's own socket.
const RE_ADDRESSED_TO: &str = "127.0.0.1:9297";

impl Claim {
    /// The claim as the three values one call states it in: the `Host`, the forwarded host and
    /// the forwarded port.
    fn stated(self) -> (&'static str, Option<&'static str>, Option<&'static str>) {
        match self {
            Self::Host(host) => (host, None, None),
            Self::Forwarded(stated) => (RE_ADDRESSED_TO, Some(stated), None),
            Self::ForwardedHostAndPort(host, port) => (RE_ADDRESSED_TO, Some(host), Some(port)),
        }
    }
}

/// One row: the base this process is served at, the address the publishing call claims it
/// arrived at, and the authority every URL member of the delivered envelope must then name —
/// which is that base's own authority, in every row.
struct Row {
    case: &'static str,
    /// The base URL the data port is published at.
    served_at: &'static str,
    /// The Region the topic lives in, which is the Region the message belongs to.
    region: &'static str,
    /// What the call claims about where it arrived.
    claim: Claim,
    /// The authority — `host[:port]` — every URL member of the delivered envelope names.
    announced: &'static str,
}

/// Every port written here is below the range the operating system assigns a listener this
/// emulator opens on loopback (Linux's `ip_local_port_range`, 32768 upwards): a service
/// answering at an authority claims every request addressed there, so a row stating an address
/// the OS could hand one of this process's own sockets would have its calls claimed by that
/// service too and answered `AmbiguousService`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a Host claiming a lower port on the loopback interface",
            served_at: "https://127.0.0.1:9436",
            region: "us-east-1",
            claim: Claim::Host("127.0.0.1:9297"),
            announced: "127.0.0.1:9436",
        },
        Row {
            case: "a Host claiming a higher port on the loopback interface",
            served_at: "https://127.0.0.1:9297",
            region: "us-west-2",
            claim: Claim::Host("127.0.0.1:9463"),
            announced: "127.0.0.1:9297",
        },
        Row {
            case: "a Host claiming the loopback name with no port at all",
            served_at: "https://127.0.0.1:9297",
            region: "eu-central-1",
            claim: Claim::Host("localhost"),
            announced: "127.0.0.1:9297",
        },
        Row {
            case: "a Host claiming exactly the socket this process is served on",
            served_at: "https://127.0.0.1:9297",
            region: "us-east-1",
            claim: Claim::Host("127.0.0.1:9297"),
            announced: "127.0.0.1:9297",
        },
        Row {
            case: "a Host claiming an IPv6 loopback literal on a port of its own",
            served_at: "https://localhost:9382",
            region: "us-west-2",
            claim: Claim::Host("[::1]:9463"),
            announced: "localhost:9382",
        },
        Row {
            case: "a Host claiming one of AWS's own endpoint hosts",
            served_at: "https://[::1]:9436",
            region: "us-east-1",
            claim: Claim::Host("sns.us-east-1.amazonaws.com"),
            announced: "[::1]:9436",
        },
        // A documentation address (RFC 5737): routable, and no interface this process listens
        // on.
        Row {
            case: "a Host claiming a routable host this process does not listen on",
            served_at: "https://127.0.0.1:9297",
            region: "eu-central-1",
            claim: Claim::Host("198.51.100.7:443"),
            announced: "127.0.0.1:9297",
        },
        Row {
            case: "a front end stating its client dialled another port of this interface",
            served_at: "https://127.0.0.1:9436",
            region: "us-west-2",
            claim: Claim::Forwarded("127.0.0.1:9463"),
            announced: "127.0.0.1:9436",
        },
        Row {
            case: "a front end stating the dialled host and port in their own fields",
            served_at: "https://127.0.0.1:9297",
            region: "us-east-1",
            claim: Claim::ForwardedHostAndPort("localhost", "9463"),
            announced: "127.0.0.1:9297",
        },
    ]
}

/// One awsQuery call against SNS that must succeed, carrying this row's claim about the address
/// it arrived at.
///
/// The request itself is built by the ONE statement of an arriving SNS call this harness has
/// (`announced_address_a_client_is_reached_on::sns_reached_at`), so the two suites that drive
/// this rule cannot drift on how a call states where it arrived; what this row adds is only
/// WHICH of the three fields carry the claim ([`Claim::stated`]).
async fn sns_claiming(
    emulator: &Emulator,
    claim: Claim,
    region: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let (host, forwarded, forwarded_port) = claim.stated();
    sns_reached_at(
        emulator,
        host,
        forwarded,
        forwarded_port,
        region,
        action,
        params,
    )
    .await
}

/// RULE: both URL members of the notification envelope delivered into a subscribed queue name
/// the socket THIS PROCESS IS SERVED AT, whatever address the publishing call claimed to have
/// arrived at, and that socket answers both documents they lead to.
#[tokio::test]
async fn both_url_members_name_the_socket_this_process_is_served_at() {
    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let region = row.region;
        let emulator = built(false, Some(row.served_at));
        let named = format!("served-socket-{index}");
        let topic = element(
            &sns_claiming(
                &emulator,
                row.claim,
                region,
                "CreateTopic",
                &[("Name", &named)],
            )
            .await,
            "TopicArn",
        );
        let (queue_url, queue_arn) = given_queue(&emulator, region, &named).await;
        let subscription = element(
            &sns_claiming(
                &emulator,
                row.claim,
                region,
                "Subscribe",
                &[
                    ("TopicArn", &topic),
                    ("Protocol", SQS_PROTOCOL),
                    ("Endpoint", &queue_arn),
                    ("ReturnSubscriptionArn", "true"),
                ],
            )
            .await,
            "SubscriptionArn",
        );
        sns_claiming(
            &emulator,
            row.claim,
            region,
            "Publish",
            &[("TopicArn", &topic), ("Message", "a body for one reader")],
        )
        .await;

        let envelope = delivered(&emulator, region, &queue_url, case).await;
        let certificate_url = envelope["SigningCertURL"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no SigningCertURL in {envelope}"))
            .to_string();
        let unsubscribe_url = envelope["UnsubscribeURL"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: no UnsubscribeURL in {envelope}"))
            .to_string();
        for (member, url) in [
            ("SigningCertURL", &certificate_url),
            ("UnsubscribeURL", &unsubscribe_url),
        ] {
            let authority = https_authority(case, member, url);
            assert_eq!(
                authority, row.announced,
                "case {case:?}: {member} must name the socket this process is served at \
                 ({announced:?}), not an address the call claimed, got {url:?}",
                announced = row.announced
            );
        }

        // The announced authority ANSWERS the certificate the envelope's signature verifies
        // against: the fetch the documented verification makes, with no credential of its own.
        let (status, certificate) = fetched_anonymously(&emulator, &certificate_url).await;
        assert_eq!(
            (status, certificate.starts_with("-----BEGIN CERTIFICATE-----")),
            (200, true),
            "case {case:?}: an anonymous fetch of {certificate_url:?} must answer the PEM \
             certificate, got {status} / {certificate}"
        );

        // And the sibling link is answered there too, which is what makes the announcement one
        // address its reader can really follow: visiting it ends this subscription.
        assert!(
            unsubscribe_url
                .ends_with(&format!("?Action=Unsubscribe&SubscriptionArn={subscription}")),
            "case {case:?}: the unsubscribe link must write the call that ends this \
             subscription, got {unsubscribe_url:?}"
        );
        let (status, ended) = fetched_anonymously(&emulator, &unsubscribe_url).await;
        assert_eq!(
            (status, ended.contains("UnsubscribeResponse")),
            (200, true),
            "case {case:?}: following {unsubscribe_url:?} must perform the unsubscribe it \
             writes, got {status} / {ended}"
        );
    }
}
