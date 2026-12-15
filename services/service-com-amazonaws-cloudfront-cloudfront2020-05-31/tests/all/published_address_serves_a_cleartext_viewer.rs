// SPDX-License-Identifier: CC0-1.0

//! The address a distribution PUBLISHES, dialled in the clear — on an emulator that is SERVED
//! at an endpoint of its own, which is the address every client of it reaches it at.
//!
//! RULE: whatever address the create that minted it was reached at, the value a distribution
//! publishes as its `DomainName` is an address this emulator answers that distribution's edge
//! on over BOTH the schemes a viewer may dial — "viewers can use HTTP or HTTPS" is what
//! `ViewerProtocolPolicy` is about — so a viewer that dials it in the clear always reads an HTTP
//! response, and WHICH response is the matched cache behaviour's `ViewerProtocolPolicy`:
//! `allow-all` serves the request as it arrived, `redirect-to-https` answers `301` with the same
//! request's HTTPS URL, `https-only` answers `403`. Nothing about the published value depends on
//! the address the create reached: it names a socket this service opened, carrying no scheme and
//! no URI path, and the same socket answers the `https://` half of that address.
//!
//! This is the half of the rule the sibling suite [`crate::edge_viewer_protocol_policy`] cannot
//! see: that one drives an emulator served at no endpoint at all, where a published address can
//! only be a listener's. An emulator SERVED at an endpoint has a second address to publish — the
//! endpoint itself — and that endpoint terminates TLS and nothing else, so a value published
//! there answers a cleartext viewer with a TLS alert instead of a response. The rows therefore
//! span the address the create was reached at: the very address this emulator is served at,
//! another address of this emulator's own, and this service's published host in its global and
//! its regional spelling, which is the caller that resolves AWS's own hostnames.
//!
//! The ports the rows address are HELD by this process for the whole test
//! ([`crate::announced_location_uri::held_loopback_port`]), so no listener this emulator opens
//! can be given one of them and no create becomes viewer traffic to an earlier distribution.
//!
//! The configuration, the deploy wait, the viewer dial and the verdict are
//! [`crate::edge_viewer_protocol_policy`]'s, so nothing here is a second spelling of them.

use smithy_server_runtime::EndpointUrl;

use crate::announced_location_uri::held_loopback_port;
use crate::distribution_lifecycle::{emulator_with_engine, HOST};
use crate::edge_viewer_protocol_policy::{
    deployed, held_to_the_matched_policy, view, Dialled, Expected, SERVED_PATH,
};

/// WHICH address the create that mints a row's distribution is reached at — the dimension the
/// rows span, named rather than indexed, so a row says which caller made the create.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reached {
    /// The very address this emulator is SERVED at, which is where the defect lived: the value
    /// published used to be that endpoint, which terminates TLS and nothing else.
    TheServedAddress,
    /// Another address of this emulator's own interface, on a port of its own.
    AnotherOwnAddress,
    /// This service's published host, which is the caller that resolves AWS's own hostnames.
    ThePublishedHost,
    /// That host in a regional spelling, the same caller addressing the Region.
    ARegionalSpelling,
}

/// One row: the address the create that mints the distribution is reached at, the policy its
/// default cache behaviour states, the scheme the viewer dials the published address with, the
/// URL it asks for and the answer the policy owes it.
struct Row {
    case: &'static str,
    reached: Reached,
    policy: &'static str,
    dialled: Dialled,
    path_and_query: &'static str,
    expected: Expected,
}

/// The rows: every policy value against the clear scheme, each from a different address the
/// create was reached at, plus the TLS half of the same address so the one published value is
/// held to serving both.
const ROWS: [Row; 6] = [
    Row {
        case: "allow-all, created at the address this emulator is served at, dialled in the clear",
        reached: Reached::TheServedAddress,
        policy: "allow-all",
        dialled: Dialled::Plaintext,
        path_and_query: SERVED_PATH,
        expected: Expected::Served,
    },
    Row {
        case: "allow-all, created at the served address, dialled over TLS",
        reached: Reached::TheServedAddress,
        policy: "allow-all",
        dialled: Dialled::Tls,
        path_and_query: SERVED_PATH,
        expected: Expected::Served,
    },
    Row {
        case: "redirect-to-https, created at this service's published host, dialled in the clear",
        reached: Reached::ThePublishedHost,
        policy: "redirect-to-https",
        dialled: Dialled::Plaintext,
        path_and_query: "/a/b/c.txt?one=1&two=2",
        expected: Expected::Redirected,
    },
    Row {
        case: "https-only, created at another address of this emulator's own, dialled in the clear",
        reached: Reached::AnotherOwnAddress,
        policy: "https-only",
        dialled: Dialled::Plaintext,
        path_and_query: "/index.html",
        expected: Expected::Forbidden,
    },
    Row {
        case: "https-only, created at the same address, dialled over TLS",
        reached: Reached::AnotherOwnAddress,
        policy: "https-only",
        dialled: Dialled::Tls,
        path_and_query: SERVED_PATH,
        expected: Expected::Served,
    },
    Row {
        case: "allow-all, created at a regional spelling of that host, dialled in the clear",
        reached: Reached::ARegionalSpelling,
        policy: "allow-all",
        dialled: Dialled::Plaintext,
        path_and_query: SERVED_PATH,
        expected: Expected::Served,
    },
];

/// On an emulator served at an endpoint of its own, every distribution still publishes an
/// address that answers a viewer dialling it in the clear — with the response the matched cache
/// behaviour's `ViewerProtocolPolicy` states — and the same address answers over TLS.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_published_address_answers_a_cleartext_viewer_on_a_served_emulator() {
    // The port this emulator is SERVED at, and a second port of its own interface, each held by
    // this process for the whole test: no listener this emulator opens can be given either.
    let (_served_socket, served_port) = held_loopback_port();
    let (_other_socket, other_port) = held_loopback_port();
    let served_authority = format!("127.0.0.1:{served_port}");
    let another_own_authority = format!("127.0.0.1:{other_port}");
    // The address each row's create is reached at, named by what it IS rather than by position.
    let addressed = |reached: Reached| match reached {
        Reached::TheServedAddress => served_authority.clone(),
        Reached::AnotherOwnAddress => another_own_authority.clone(),
        Reached::ThePublishedHost => HOST.to_string(),
        Reached::ARegionalSpelling => "cloudfront.us-east-1.amazonaws.com".to_string(),
    };

    let (mut router, engine) = emulator_with_engine();
    router.set_url_base(
        EndpointUrl::parse(&format!("https://{served_authority}"))
            .expect("the suite's served base is a usable endpoint"),
    );

    for (index, row) in ROWS.iter().enumerate() {
        let case = row.case;
        let host = addressed(row.reached);
        let (domain, address) = deployed(
            &router,
            &engine,
            case,
            &format!("served-published-{index}"),
            row.policy,
            None,
            Some(&host),
        )
        .await;
        // The published value is the address this emulator opened for the edge, not the endpoint
        // the create was reached at: a viewer dials the value as given, and only that socket
        // answers both schemes.
        assert_eq!(
            domain, address,
            "case {case}: expected the published DomainName to be the address this emulator \
             serves that distribution's edge on ({address:?}), got {domain:?}"
        );
        assert_ne!(
            domain, served_authority,
            "case {case}: expected an address of the distribution's own, got the endpoint this \
             emulator is served at"
        );
        let answered = view(case, &address, &domain, row.dialled, row.path_and_query).await;
        held_to_the_matched_policy(case, &answered, &domain, row.path_and_query, row.expected);
    }
}
