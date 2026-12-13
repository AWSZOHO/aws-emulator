// SPDX-License-Identifier: CC0-1.0

//! WHICH address the URL members of a delivered Amazon SNS document name when the socket this
//! process is served on is NOT the address its clients dial.
//!
//! The RULE asserted here: every URL member of ONE document SNS delivers to a CLIENT OF THIS
//! EMULATOR — the `SigningCertURL` a subscriber "retrieve[s] … and extract[s] the public key
//! from" and the `UnsubscribeURL` it may follow (Amazon SNS Developer Guide, "Verifying the
//! signatures of Amazon SNS messages" and "Parsing message formats") — names ONE authority,
//! and that authority is one THIS PROCESS ANSWERS ON:
//!
//! * the address this process is SERVED at, whichever address the call that produced the
//!   document stated it had arrived at. A request states any `host[:port]` it likes, and a
//!   front end between the clients and this process re-addresses it to whatever it dials,
//!   while what this emulator answers on is its own listener — and the reader of a delivered
//!   document is somebody else, who stated no address at all. A `host:port` taken off a
//!   request is one this process may well not serve, and a member naming it refuses the
//!   reader's connection before any HTTP status exists;
//! * else the emulator's own endpoint the call ARRIVED ON — the address a front end that
//!   re-addressed the request states the client dialled, else the `Host` the request carries —
//!   where that address names an interface this process's listeners are BOUND on, which is the
//!   reading for a process served on no port at all: there every reader of a document is inside
//!   the process, where a request is resolved by the address it names rather than dialled;
//! * else this service's own endpoint host for the message's Region, for such a process reached
//!   at a host it does not listen on.
//!
//! Both members name that ONE authority, and it ANSWERS what they lead to: a credential-less
//! fetch of the certificate address returns the PEM, and following the sibling link performs
//! the unsubscribe it writes. `signing_certificate_address.rs` spans the Regions, signature
//! versions and document kinds of the same rule; the rows here differ along WHERE the client
//! states it was reached against where this process is served, and along WHICH statement of
//! that address the request carries.
//!
//! Nothing here waits a span out: every step is a call this suite makes itself.

use crate::signing_certificate_address::{
    authorization, built, delivered, element, fetched_anonymously, given_queue, https_authority,
    Emulator,
};
use crate::topics_subscriptions_publish::percent_encode;

/// The subscription protocol under test: a queue, whose consumer is a client of this emulator
/// that polls for the document and DIALS what it reads there.
const SQS_PROTOCOL: &str = "sqs";

/// The headers a forwarding front end states the address its client dialled in: the host, which
/// is the only statement of that address that survives a re-addressed hop, and the port on its
/// own when the host entry carries none.
const FORWARDED_HOST: &str = "x-forwarded-host";
const FORWARDED_PORT: &str = "x-forwarded-port";

/// One awsQuery call against SNS that must succeed, addressed to `host` and carrying
/// `forwarded` as the address a front end says the client dialled, with `forwarded_port` where
/// that front end states the dialled port in its own field, when a row names them.
///
/// `pub(crate)`: the ONE statement of an SNS call ARRIVING somewhere over this harness, so the
/// suites that drive the announced-address rule along different dimensions cannot drift on how
/// a call states where it arrived (`announced_authority_is_the_served_socket.rs`).
pub(crate) async fn sns_reached_at(
    emulator: &Emulator,
    host: &str,
    forwarded: Option<&str>,
    forwarded_port: Option<&str>,
    region: &str,
    action: &str,
    params: &[(&str, &str)],
) -> String {
    let mut body = format!("Action={action}&Version=2010-03-31");
    for (name, value) in params {
        body.push('&');
        body.push_str(name);
        body.push('=');
        body.push_str(&percent_encode(value));
    }
    let mut request = http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", host)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("authorization", authorization(region, "sns"));
    if let Some(stated) = forwarded {
        request = request.header(FORWARDED_HOST, stated);
    }
    if let Some(stated) = forwarded_port {
        request = request.header(FORWARDED_PORT, stated);
    }
    let request = request
        .body(bytes::Bytes::from(body))
        .expect("the test request is well formed");
    let response = emulator.router.dispatch(request).await;
    let status = response.status().as_u16();
    let text = String::from_utf8_lossy(response.body()).to_string();
    assert_eq!(
        status, 200,
        "{action} reached at {host:?} (forwarded {forwarded:?}, port {forwarded_port:?}): \
         expected HTTP 200, got {status} / {text}"
    );
    text
}

/// One row: where this process is served, how the call states the address its client reached
/// this emulator at, and the authority every URL member of the delivered envelope must then
/// name.
struct Row {
    case: &'static str,
    /// The base URL the data port is published at, or `None` for a process served on no port.
    served_at: Option<&'static str>,
    /// The `Host` the call carries.
    host: &'static str,
    /// The address a front end states the client dialled, for a call that came through one.
    forwarded: Option<&'static str>,
    /// The Region the topic lives in, which is the Region the message belongs to.
    region: &'static str,
    /// The authority — `host[:port]` — every URL member of the delivered envelope names.
    announced: &'static str,
}

/// The rows differ along the statement of the client's address the call carries (a front end's,
/// then the `Host` of a client dialling this process directly), along the FORM of that address
/// (a loopback literal with a port, the loopback name with one, an IPv6 literal), and along
/// whether such a statement is there at all: a caller that addressed one of AWS's own hosts,
/// and one that stated a host this process does not listen on, name no address of this process
/// at all. A SERVED process announces its own socket to every one of them, because that is the
/// address it answers on; a process served on no port announces the address the call states it
/// arrived at, and this service's own endpoint host for the message's Region to a caller that
/// states none.
///
/// Every served row publishes a base OTHER than the address its client claims to have been
/// reached on, which is what a front end re-addressing traffic to this process makes of every
/// call, so each row says which of the two addresses the announcement follows.
///
/// Every port written here is below the range the operating system assigns a listener this
/// emulator opens on loopback (Linux's `ip_local_port_range`, 32768 upwards): a service
/// answering at an authority claims every request addressed there, so a row stating an address
/// the OS could hand one of this process's own sockets would have its calls claimed by that
/// service too and answered `AmbiguousService`.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a front end re-addressing the call here, stating the client's own address",
            served_at: Some("https://127.0.0.1:9297"),
            host: "127.0.0.1:9297",
            forwarded: Some("127.0.0.1:9463"),
            region: "us-west-2",
            announced: "127.0.0.1:9297",
        },
        Row {
            case: "a client dialling this process on an address other than the published base",
            served_at: Some("https://127.0.0.1:9297"),
            host: "127.0.0.1:9463",
            forwarded: None,
            region: "us-east-1",
            announced: "127.0.0.1:9297",
        },
        Row {
            case: "the loopback name on a port of its own",
            served_at: Some("https://localhost:9436"),
            host: "localhost:9382",
            forwarded: None,
            region: "eu-central-1",
            announced: "localhost:9436",
        },
        Row {
            case: "an IPv6 loopback literal",
            served_at: Some("https://[::1]:9297"),
            host: "[::1]:9382",
            forwarded: None,
            region: "us-west-2",
            announced: "[::1]:9297",
        },
        Row {
            case: "a caller that resolves AWS's own names, announced the served address",
            served_at: Some("https://127.0.0.1:9297"),
            host: "sns.us-west-2.amazonaws.com",
            forwarded: None,
            region: "us-west-2",
            announced: "127.0.0.1:9297",
        },
        // A documentation address (RFC 5737), which is routable and is NOT an interface this
        // process listens on: a call may state any host it likes, and the document it produces
        // is read by somebody else, so the announcement stays on this process's own address.
        Row {
            case: "a call stating a routable host this process does not listen on",
            served_at: Some("https://127.0.0.1:9297"),
            host: "198.51.100.7:443",
            forwarded: None,
            region: "us-east-1",
            announced: "127.0.0.1:9297",
        },
        // The same, stated by a front end rather than by the client itself, which is the other
        // place the address a call arrived on is read from.
        Row {
            case: "a front end stating a host this process does not listen on",
            served_at: Some("https://127.0.0.1:9297"),
            host: "127.0.0.1:9297",
            forwarded: Some("198.51.100.7"),
            region: "eu-central-1",
            announced: "127.0.0.1:9297",
        },
        Row {
            case: "the same caller on a process served on no port at all",
            served_at: None,
            host: "sns.eu-central-1.amazonaws.com",
            forwarded: None,
            region: "eu-central-1",
            announced: "sns.eu-central-1.amazonaws.com",
        },
    ]
}

/// RULE: both URL members of the notification envelope delivered into a subscribed queue name
/// the ONE authority this process answers on — the address it is SERVED at, else (served on no
/// port) the address the publishing call states it arrived at where that names an interface
/// this process listens on, else this service's own endpoint host for the message's Region —
/// and that authority answers both documents they lead to.
#[tokio::test]
async fn both_url_members_name_the_address_a_client_reaches_this_emulator_at() {
    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let region = row.region;
        let emulator = built(false, row.served_at);
        let named = format!("reached-authority-{index}");
        let topic = element(
            &sns_reached_at(
                &emulator,
                row.host,
                row.forwarded,
                None,
                region,
                "CreateTopic",
                &[("Name", &named)],
            )
            .await,
            "TopicArn",
        );
        let (queue_url, queue_arn) = given_queue(&emulator, region, &named).await;
        let subscription = element(
            &sns_reached_at(
                &emulator,
                row.host,
                row.forwarded,
                None,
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
        sns_reached_at(
            &emulator,
            row.host,
            row.forwarded,
            None,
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
                "case {case:?}: {member} must name the address this process answers on \
                 ({announced:?}) and no other, got {url:?}",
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
        // address a recipient can really follow: visiting it ends this subscription.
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
