// SPDX-License-Identifier: CC0-1.0

//! The ONE rule behind every self-referential address a style document hands
//! back: a reference a client is expected to dial later names the endpoint THIS
//! PROCESS is served on, and nothing a request stated.
//!
//! A published document is cached, forwarded and re-read, so the authority in
//! it has to be the one this emulator's own listener answers on. An authority a
//! request carries — its `Host`, its absolute-form URI, a front end's
//! `x-forwarded-*` fields — is the caller's own statement about where it
//! dialled: a client behind a proxy, a replayed request, or a caller that
//! simply wrote a port of its own all state addresses this process does not
//! answer on, and a document rooted at one of those sends a renderer nowhere.
//!
//! The cases below therefore vary every authority signal a request can carry,
//! across every published style, and assert that the announced root never
//! moves: it is the authority of the base this process reports for itself, over
//! the scheme its listeners present.

use std::collections::BTreeSet;

use service_com_amazonaws_geomaps_mapsservice::state::{ColorSchemeKind, MapStyleKind};

use crate::map_assets::{
    assert_ok, authorization_for, style_references, Emulator, HOST, SERVED_AT, SIGNING_REGION,
};

/// One caller's addressing of this emulator: a case name, the request URI, the
/// `Host` it sent and the `x-forwarded-*` fields a front end put on it.
type Addressing = (
    &'static str,
    &'static str,
    &'static str,
    &'static [(&'static str, &'static str)],
);

/// Every way a caller can state an authority to this emulator, including the
/// shapes that are NOT addresses of this process: AWS's own endpoint hosts
/// (which resolve nothing here), another service's hostname, loopback
/// addresses with ports of the caller's own choosing (two different ones, which
/// is what makes "the authority is unstable within a run" visible), an IPv6
/// literal, and a front end stating a host, a port and a plaintext scheme.
const ADDRESSINGS: [Addressing; 7] = [
    ("an AWS endpoint host", "/v2/styles/{style}/descriptor?color-scheme={scheme}", HOST, &[]),
    (
        "an absolute-form URI naming an AWS endpoint host",
        "https://geo-maps.us-east-1.amazonaws.com/v2/styles/{style}/descriptor?color-scheme={scheme}",
        HOST,
        &[],
    ),
    (
        "a hostname naming another service",
        "/v2/styles/{style}/descriptor?color-scheme={scheme}",
        "places.geo.us-east-1.amazonaws.com",
        &[],
    ),
    (
        "a loopback address and a port the caller chose",
        "/v2/styles/{style}/descriptor?color-scheme={scheme}",
        "127.0.0.1:44807",
        &[],
    ),
    (
        "a loopback address and a different port in the same run",
        "https://127.0.0.1:45709/v2/styles/{style}/descriptor?color-scheme={scheme}",
        "127.0.0.1:45709",
        &[],
    ),
    (
        "an IPv6 loopback literal",
        "/v2/styles/{style}/descriptor?color-scheme={scheme}",
        "[::1]:8443",
        &[],
    ),
    (
        "a front end stating a host, a port and a plaintext scheme",
        "/v2/styles/{style}/descriptor?color-scheme={scheme}",
        HOST,
        &[
            ("x-forwarded-host", "192.168.1.9"),
            ("x-forwarded-port", "8443"),
            ("x-forwarded-proto", "http"),
        ],
    ),
];

/// Every reference in the descriptor — each source's tile template, the sprite
/// stem and the glyph template — is rooted at the address this process is
/// served at, for every published style and every authority a caller can state.
#[tokio::test]
async fn every_announced_reference_names_the_endpoint_this_process_is_served_at() {
    let emulator = Emulator::new();
    let mut announced: BTreeSet<String> = BTreeSet::new();

    for (addressing, uri_template, host, forwarded) in ADDRESSINGS {
        for style in MapStyleKind::ALL {
            for scheme in ColorSchemeKind::ALL {
                let uri = uri_template
                    .replace("{style}", style.as_wire())
                    .replace("{scheme}", scheme.as_wire());
                let case = format!(
                    "{addressing} ({host}) asking for {}/{}",
                    style.as_wire(),
                    scheme.as_wire()
                );
                let mut builder = http::Request::builder()
                    .method(http::Method::GET)
                    .uri(&uri)
                    .header(http::header::HOST, host)
                    .header(
                        http::header::AUTHORIZATION,
                        authorization_for(SIGNING_REGION),
                    );
                for (field, value) in forwarded {
                    builder = builder.header(*field, *value);
                }
                let response = emulator
                    .router
                    .dispatch(
                        builder
                            .body(bytes::Bytes::new())
                            .expect("a well-formed test request"),
                    )
                    .await;
                assert_ok(&case, &response);
                let document: serde_json::Value =
                    serde_json::from_slice(response.body().as_ref()).unwrap_or_else(|error| {
                        panic!("case {case:?}: a descriptor must be JSON, got {error}")
                    });

                let references = style_references(&document);
                assert!(
                    references.len() >= 3,
                    "case {case:?}: expected the tile, sprite and glyph references, got {references:?}"
                );
                for reference in &references {
                    let root = root_of(&case, reference);
                    assert_eq!(
                        root, SERVED_AT,
                        "case {case:?}: expected every reference rooted at {SERVED_AT}, got {reference}"
                    );
                    announced.insert(root);
                }
            }
        }
    }

    // One run announces ONE authority: nothing a caller stated reached any
    // document, so a client that follows a reference reaches this emulator.
    assert_eq!(
        announced,
        BTreeSet::from([SERVED_AT.to_string()]),
        "every announced root must be the served address, got {announced:?}"
    );
}

/// The `scheme://authority` a reference is rooted at, which is the part of it
/// that decides where a client dials.
fn root_of(case: &str, reference: &str) -> String {
    let uri: http::Uri = reference
        .parse()
        .unwrap_or_else(|error| panic!("case {case:?}: {reference} must be a URL, got {error}"));
    let scheme = uri.scheme_str().unwrap_or_default();
    let authority = uri
        .authority()
        .map(http::uri::Authority::as_str)
        .unwrap_or_default();
    format!("{scheme}://{authority}")
}
