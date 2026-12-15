// SPDX-License-Identifier: CC0-1.0

//! Which scheme the edge tells an origin the viewer dialled, on BOTH halves of the one address a
//! distribution published.
//!
//! RULE: a cache behaviour that admits either scheme is served at the one address the
//! distribution publishes — "viewers can use HTTP or HTTPS" is what `ViewerProtocolPolicy` is
//! about — and the `CloudFront-Forwarded-Proto` the edge states on the origin request is the
//! scheme of the connection the viewer actually opened, so a value a viewer states for that
//! header is replaced by the real one rather than forwarded, on either half; nothing else the
//! edge resolves about the viewer's connection depends on the scheme, so the country it reports
//! for one viewer is the same on both halves.
//!
//! The defect this pins was the `http://` half of that address: the listener answered a cleartext
//! viewer with a TLS alert record instead of an HTTP response, so a plain-HTTP viewer got a
//! transport failure, `CloudFront-Forwarded-Proto: http` could never be produced, and the rule
//! that a viewer-stated value for it is overwritten with the real scheme was unreachable over
//! plain HTTP.
//!
//! The rows differ along what the rule generalises over: the scheme the viewer really dialled,
//! whether it states that header at all, the spelling of the name it states (lower case as an
//! origin request carries it, and the mixed case a browser sends), and the value it states (the
//! other scheme, that scheme in another case, and a value that is no viewer scheme at all).
//!
//! The topology, the function URL origin that REPORTS the request it was handed, the two dialling
//! clients and the invocation counts are [`crate::edge_lambda_url_origin`]'s, reused rather than
//! copied — so what reached the origin is read off the origin's own answer, and that it was
//! reached at all off Lambda's own `Invocations` series. The sibling suite
//! [`crate::edge_spoofed_viewer_headers`] drives the whole `CloudFront-*` family on the clear
//! half; this one drives the one member that names the connection's scheme across both halves.

use serde_json::Value;

use crate::edge_lambda_url_origin::{
    dial_over_tls_stating, Answered, Edge, Topology, MISS, OPEN_PATH, ORIGIN_MARKER,
};

/// The two schemes a viewer may dial the one published address over, as the edge states them to
/// an origin in `CloudFront-Forwarded-Proto`.
const PLAINTEXT: &str = "http";
const SECURE: &str = "https";

/// Which half of the one published address a row's viewer dials.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dialled {
    /// The cleartext half: a socket client that speaks HTTP/1.1 as it stands.
    Plaintext,
    /// The encrypted half: a stock TLS client handed the published name.
    Tls,
}

impl Dialled {
    /// The scheme the origin must be told for a viewer that dialled this half.
    fn owed_scheme(self) -> &'static str {
        match self {
            Self::Plaintext => PLAINTEXT,
            Self::Tls => SECURE,
        }
    }
}

/// One row: the half the viewer dialled and what it states for the forwarded scheme beside its
/// own headers.
struct Row {
    case: &'static str,
    dialled: Dialled,
    /// The headers the viewer states of its own accord.
    stated: &'static [(&'static str, &'static str)],
}

/// The rows: both halves of the one address, each with a viewer that states nothing and viewers
/// that state the header the edge resolves for itself.
const ROWS: &[Row] = &[
    Row {
        case: "a cleartext viewer that states nothing",
        dialled: Dialled::Plaintext,
        stated: &[],
    },
    Row {
        case: "a cleartext viewer stating the other scheme, as an origin request spells the name",
        dialled: Dialled::Plaintext,
        stated: &[("cloudfront-forwarded-proto", "https")],
    },
    Row {
        case: "a cleartext viewer stating the other scheme in the spelling a browser sends",
        dialled: Dialled::Plaintext,
        stated: &[("CloudFront-Forwarded-Proto", "HTTPS")],
    },
    Row {
        case: "a cleartext viewer stating a value that is no viewer scheme",
        dialled: Dialled::Plaintext,
        stated: &[("CloudFront-Forwarded-Proto", "gopher")],
    },
    Row {
        case: "a TLS viewer that states nothing",
        dialled: Dialled::Tls,
        stated: &[],
    },
    Row {
        case: "a TLS viewer stating the other scheme",
        dialled: Dialled::Tls,
        stated: &[("cloudfront-forwarded-proto", "http")],
    },
    Row {
        case: "a TLS viewer stating a value that is no viewer scheme",
        dialled: Dialled::Tls,
        stated: &[("CloudFront-Forwarded-Proto", "gopher")],
    },
];

/// The answer one row's viewer reads at the published address: its status and its body, whichever
/// half it dialled — so the rule is asked of both halves through one reading.
///
/// A cleartext row is held to the edge having produced the answer FROM the origin for this
/// request on the way past, which the encrypted client cannot be asked (it reports the status and
/// the body rather than the whole exchange).
async fn answered_at_the_published_address(edge: &Edge, row: &Row) -> (u16, String) {
    let case = row.case;
    match row.dialled {
        Dialled::Plaintext => {
            let answered = Answered::of_stating(case, edge, "GET", OPEN_PATH, row.stated).await;
            assert!(
                answered.reports_cache(MISS),
                "case {case:?}: expected an answer the origin produced for this request \
                 ({MISS:?}), got {:?}",
                answered.raw
            );
            (answered.status, answered.body)
        }
        Dialled::Tls => {
            let domain = &edge.domain;
            dial_over_tls_stating(
                case,
                edge.dialled(case),
                format!("https://{domain}{OPEN_PATH}"),
                None,
                row.stated,
            )
            .await
        }
    }
}

/// RULE: the one address a distribution publishes serves both the cleartext and the encrypted
/// scheme a viewer may dial, and the `CloudFront-Forwarded-Proto` the edge states to the origin
/// is the scheme of the connection the viewer really opened — never a value the viewer stated for
/// it — while the country the edge resolves for that viewer is the same whichever half it
/// dialled.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_forwarded_proto_is_the_scheme_the_viewer_dialled_on_both_halves() {
    let topology = Topology::new();
    let setup = "a function URL origin reporting the request the edge made";
    let function = "cf-edge-forwarded-proto";
    let origin = topology.public_function_url_host(setup, function).await;
    let edge = topology
        .deployed_distribution(setup, "edge-forwarded-proto", &origin, "")
        .await;

    // The country the edge resolves for this one viewer: read off the first row and held to being
    // the same for every other row, whichever half it dialled.
    let mut resolved_country = String::new();

    for row in ROWS {
        let case = row.case;
        let before = topology.invocations(case, function).await;
        let (status, body) = answered_at_the_published_address(&edge, row).await;
        let after = topology.invocations(case, function).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the origin's answer through the edge, got {status} with \
             {body:?}"
        );
        assert!(
            body.contains(ORIGIN_MARKER),
            "case {case:?}: expected the origin's own bytes, got {body:?}"
        );
        assert!(
            after > before,
            "case {case:?}: the fetch must reach the origin, but the function's invocations \
             stayed at {before} (now {after})"
        );
        let report: Value = serde_json::from_str(&body).unwrap_or_else(|error| {
            panic!("case {case:?}: the origin's answer is no document ({error}): {body:?}")
        });

        // The scheme the origin is told is the connection's own, whatever the viewer stated for
        // the header that reports it.
        let proto = report["proto"].as_str().unwrap_or_default();
        assert_eq!(
            proto,
            row.dialled.owed_scheme(),
            "case {case:?}: expected the origin to be told the scheme the viewer dialled ({:?}), \
             got {proto:?} ({report})",
            row.dialled.owed_scheme()
        );

        // The country is the edge's own resolution of this viewer, and the scheme it dialled is
        // no part of it: a two-letter uppercase code, the same on both halves.
        let country = report["country"].as_str().unwrap_or_default().to_string();
        assert!(
            country.len() == 2 && country.chars().all(|letter| letter.is_ascii_uppercase()),
            "case {case:?}: expected a two-letter uppercase country code at the origin, got \
             {country:?} ({report})"
        );
        if resolved_country.is_empty() {
            resolved_country.clone_from(&country);
        }
        assert_eq!(
            country, resolved_country,
            "case {case:?}: expected the country the edge resolves for this viewer \
             ({resolved_country:?}) whichever half it dialled, got {country:?}"
        );
    }
}
