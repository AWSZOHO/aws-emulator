// SPDX-License-Identifier: CC0-1.0

//! What a client that is handed `LoadBalancer$DNSName` and dials it reaches, for EVERY
//! TLS-terminating listener protocol — the Application family's `HTTPS` and the Network
//! family's `TLS`.
//!
//! The rule under test: **the value a load balancer publishes as its `DNSName` is an address
//! this emulator is reached at AS IT STANDS — a host a client outside this process opens a
//! connection to with no name of this emulator's own to resolve first — and a TLS handshake
//! made there to a listener that terminates TLS is completed with the key material
//! Certificate Manager holds for that listener's `Certificates[].CertificateArn`, so the leaf
//! the client is presented is byte for byte the one that was imported, whatever FAMILY the
//! load balancer belongs to and whichever of the two TLS-terminating protocols its listener
//! declares.**
//!
//! Grounded in the model: `LoadBalancer$DNSName` is "the public DNS name of the load
//! balancer" — the one address a client is handed, and what a client does with it is open a
//! connection to it — and `CreateListenerInput$Certificates` is "[HTTPS and TLS listeners]
//! The default certificate for the listener. You must provide exactly one certificate", which
//! is the pair of listener protocols `ProtocolEnum` lets a certificate be named on at all.
//!
//! Why it is pinned here, beside the suites that already dial a published address.
//! [`crate::alb_https_listener_tls`] reads which certificate of ONE HTTPS listener's list a
//! client's own name selects, and [`crate::alb_negotiated_application_protocol`] reads which
//! application protocol a TLS listener of a Network Load Balancer negotiates — neither reads
//! WHICH LEAF a TLS listener of the Network family presents, which is the half of the rule the
//! other family's rows cannot speak for: a Network Load Balancer publishes its address in a
//! form of its own and its listener protocol is a different value, so the two families are two
//! inputs of the one rule. The rows therefore span the family and the listener protocol
//! together, each against a client that asks for the certificate's own name and a client that
//! asks for no name at all, which is what a client dialling an ADDRESS sends.
//!
//! Nothing is staged in a store: every certificate is minted by `rcgen` (something other than
//! the code under test), brought in through Certificate Manager's OWN `ImportCertificate`, and
//! named on the listener through this service's own `CreateListener`; the client is a real
//! `rustls` client dialling the published address in this process, and the leaf it is
//! presented is compared with the imported DER byte for byte, so an answer not computed from
//! the imported material cannot pass. Each row's certificate covers a name of its own, so a
//! listener presenting another row's material fails. The harness — the two-service router,
//! the mint, the import, the creates, the dial and the handshake — is the crate's own, and the
//! clock-owed move to `active` is placed in the store rather than slept for.
//!
//! The rows of each family are driven by a test of their own, so a regression of one family is
//! reported without the other's rows hiding it.

use crate::alb_https_listener_tls::{
    create_listener, create_load_balancer, described_address, emulator, handshake, import,
    is_reachable_authority, make_active, mint, tls_exchange, SERVED_BODY,
};
use crate::alb_negotiated_application_protocol::{
    create_network_load_balancer, create_tcp_target_group, create_tls_listener,
};
use crate::load_balancer_dns_name_form::published_host;

/// The port a TLS-terminating listener of either family declares in these rows. Nothing turns
/// on the value: the address a client dials carries the port of the socket this emulator
/// opened for the load balancer, never the port a listener declares.
const LISTENER_PORT: &str = "443";

/// Which family the load balancer belongs to, which decides both the create that makes it and
/// the TLS-terminating protocol its listener declares (`HTTPS` for the Application family,
/// `TLS` for the Network family).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Family {
    Application,
    Network,
}

/// One row: the case, the load balancer's `Name`, its family, the name the row's certificate
/// covers, and the name the client's `ClientHello` asks for — `None` for a client that asks
/// for no name at all.
struct Row {
    case: &'static str,
    load_balancer: &'static str,
    family: Family,
    covered: &'static str,
    asked_for: Option<&'static str>,
}

const ROWS: &[Row] = &[
    Row {
        case: "an HTTPS listener, a client asking for the certificate's own name",
        load_balancer: "acm-leaf-https-named",
        family: Family::Application,
        covered: "named.https.example.com",
        asked_for: Some("named.https.example.com"),
    },
    Row {
        case: "an HTTPS listener, a client asking for no name at all",
        load_balancer: "acm-leaf-https-address",
        family: Family::Application,
        covered: "address.https.example.net",
        asked_for: None,
    },
    Row {
        case: "a TLS listener, a client asking for the certificate's own name",
        load_balancer: "acm-leaf-tls-named",
        family: Family::Network,
        covered: "named.tls.example.org",
        asked_for: Some("named.tls.example.org"),
    },
    Row {
        case: "a TLS listener, a client asking for no name at all",
        load_balancer: "acm-leaf-tls-address",
        family: Family::Network,
        covered: "address.tls.example.io",
        asked_for: None,
    },
];

/// RULE: a load balancer of either family publishes an address this emulator is reached at as
/// it stands, and the listener that terminates TLS there presents the very leaf Certificate
/// Manager holds for the certificate that listener names.
///
/// Driven per row by the two tests below, so a regression of one family is reported on its
/// own.
async fn the_published_address_presents_the_imported_leaf(row: &Row) {
    let case = row.case;
    let (router, engine) = emulator();

    // The certificate the listener will name: minted outside the code under test and
    // brought in through Certificate Manager's own import.
    let leaf = mint(&[row.covered]);
    let certificate = import(&router, case, &leaf).await;

    let (lb_arn, published) = match row.family {
        Family::Application => {
            let (lb_arn, published) = create_load_balancer(&router, row.load_balancer).await;
            create_listener(
                &router,
                &lb_arn,
                "HTTPS",
                LISTENER_PORT,
                Some(&certificate),
                None,
            )
            .await;
            (lb_arn, published)
        }
        Family::Network => {
            let (lb_arn, published) =
                create_network_load_balancer(&router, row.load_balancer).await;
            let group = create_tcp_target_group(&router, &format!("{}-tg", row.load_balancer)).await;
            create_tls_listener(&router, &lb_arn, &group, &certificate, None).await;
            (lb_arn, published)
        }
    };
    make_active(&engine, &lb_arn);

    // The published value is an address a client OUTSIDE this process opens a connection
    // to as it stands: the crate's one reading of that question. The NAME Elastic Load
    // Balancing's own form gives the load balancer is kept beside it and is a value of its
    // own, never the host a client dials.
    assert!(
        is_reachable_authority(&published),
        "case {case:?}: expected an address a client dials as it stands, got {published:?}"
    );
    let name = published_host(&engine, &published);
    assert_ne!(
        name, published,
        "case {case:?}: the name this load balancer is given and the address this emulator \
         serves it at are two values"
    );

    // The handshake on that address, made by a real TLS client: what it is presented is
    // the imported material and nothing else.
    let presented_leaf = match row.family {
        // An Application Load Balancer's HTTPS listener answers the request too, out of
        // its own default action, so the row reads the answer beside the leaf.
        Family::Application => {
            let presented = tls_exchange(case, &published, row.asked_for).await;
            assert!(
                presented.answer.starts_with("HTTP/1.1 200")
                    && presented.answer.contains(SERVED_BODY),
                "case {case:?}: expected the listener's own answer carrying {SERVED_BODY:?}, \
                 got {:?}",
                presented.answer
            );
            presented.leaf
        }
        // A Network Load Balancer's TLS listener hands what it accepts to its target
        // group, so the row reads the handshake alone.
        Family::Network => {
            let (_stream, leaf) = handshake(case, &published, row.asked_for).await;
            leaf
        }
    };
    assert_eq!(
        presented_leaf,
        leaf.der,
        "case {case:?}: expected the leaf imported into Certificate Manager ({} bytes), got \
         {} bytes",
        leaf.der.len(),
        presented_leaf.len()
    );

    // And the address is the load balancer's own stored value: a later read reports the
    // very value the create published and the handshake was made to.
    let reported = described_address(&router, case, &lb_arn).await;
    assert_eq!(
        reported, published,
        "case {case:?}: a read must report the address the create published, got {reported:?}"
    );
}

/// RULE, the Application family: an HTTPS listener on the published address presents the leaf
/// imported into Certificate Manager, to a client that asks for the name it covers and to one
/// that asks for no name at all.
#[tokio::test]
async fn an_https_listener_presents_the_imported_leaf_on_the_published_address() {
    for row in ROWS.iter().filter(|row| row.family == Family::Application) {
        the_published_address_presents_the_imported_leaf(row).await;
    }
}

/// RULE, the Network family: a TLS listener on the published address presents the same leaf,
/// under the published form and the listener protocol that family carries.
#[tokio::test]
async fn a_tls_listener_presents_the_imported_leaf_on_the_published_address() {
    for row in ROWS.iter().filter(|row| row.family == Family::Network) {
        the_published_address_presents_the_imported_leaf(row).await;
    }
}
