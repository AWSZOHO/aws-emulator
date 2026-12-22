// SPDX-License-Identifier: CC0-1.0

//! The HEADER NAMES a published policy lists, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! The rule under test: a policy Amazon Web Services published names the headers it keys or
//! forwards in the NORMALISED form of an HTTP field name — lowercase — so a client that
//! compares a published policy's forwarded-header list byte for byte reads the same spelling
//! the service reports, whichever family the policy belongs to and whichever read answers it.
//! The names themselves are the ones the published catalogue states; what this suite holds
//! them to is their SPELLING, which is why it asserts over every entry of every published
//! catalogue rather than over a chosen few.
//!
//! The rows differ along what the rule generalises over: the policy family (cache policies
//! and origin request policies, the two families whose configuration names headers), the
//! header behaviour that carries a list (`whitelist`, `allViewerAndWhitelistCloudFront`,
//! `allExcept`), the length of the list (one name, a few, every CloudFront header a policy
//! names) and the reader the list is read back through (the listing and the single-policy
//! read). The spelled-out table below covers entries the issue that prompted this suite did
//! not cite.
//!
//! Source of the table: the CloudFront Developer Guide's lists of managed policies ("Using
//! the managed cache policies" and "Using the managed origin request policies"), which state
//! each policy's name and the headers it names; the model carries no list of them
//! (`smithy_query(query="shape",shape="CachePolicyType")` admits only the two type values).
//!
//! The wire harness is the one [`crate::distribution_lifecycle`] builds.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    MANAGED_CACHE_POLICIES, MANAGED_ORIGIN_REQUEST_POLICIES,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{call, emulator, Answer, Node, API_VERSION};

/// A `GET` of `path` under this service's API version, with `query` appended verbatim.
async fn get_listing(router: &MultiServiceRouter, path: &str, query: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/{API_VERSION}/{path}{query}"),
        None,
        None,
    )
    .await
}

/// Every header name an answer carries, wherever it sits in the document: the `Name` entries
/// of every `HeadersConfig` the answer serialises, in document order.
fn header_names(answer: &Answer) -> Vec<String> {
    let mut found = Vec::new();
    collect_header_names(answer.root(), &mut found);
    found
}

/// Walk `node`, pushing the `Name` entries of every `HeadersConfig` beneath it onto `found`.
fn collect_header_names(node: &Node, found: &mut Vec<String>) {
    if node.name() == "HeadersConfig" {
        if let Some(items) = node.at("Headers/Items") {
            found.extend(
                items
                    .children_named("Name")
                    .into_iter()
                    .map(|name| name.text().to_string()),
            );
        }
        return;
    }
    for child in &node.children {
        collect_header_names(child, found);
    }
}

/// One spelled-out row: the published policy's name and the headers it names, in the order
/// the catalogue states them. Source: the Developer Guide's managed policy lists (see the
/// module docs). `Managed-UserAgentRefererHeaders`, `Managed-AllViewerExceptHostHeader`,
/// `Managed-UseOriginCacheControlHeaders` and `Managed-Elemental-MediaPackage` are entries
/// the issue behind this suite did not cite.
const PUBLISHED_HEADER_LISTS: &[(&str, &[&str])] = &[
    ("Managed-UserAgentRefererHeaders", &["referer", "user-agent"]),
    ("Managed-AllViewerExceptHostHeader", &["host"]),
    (
        "Managed-CORS-S3Origin",
        &[
            "origin",
            "access-control-request-headers",
            "access-control-request-method",
        ],
    ),
    ("Managed-CORS-CustomOrigin", &["origin"]),
    ("Managed-Elemental-MediaPackage", &["origin"]),
    (
        "Managed-UseOriginCacheControlHeaders",
        &[
            "origin",
            "access-control-request-headers",
            "access-control-request-method",
        ],
    ),
];

/// Every header name in every published catalogue is the normalised form of an HTTP field
/// name, as the state the listings read reports it.
#[tokio::test]
async fn every_published_policy_names_its_headers_in_the_normalised_form() {
    let cache = MANAGED_CACHE_POLICIES
        .iter()
        .map(|managed| (managed.name, managed.headers));
    let origin_request = MANAGED_ORIGIN_REQUEST_POLICIES
        .iter()
        .map(|managed| (managed.name, managed.headers));

    for (name, headers) in cache.chain(origin_request) {
        for header in headers {
            assert_eq!(
                *header,
                header.to_ascii_lowercase(),
                "case {name}: expected the normalised form of the field name, got {header:?}"
            );
        }
    }
}

/// The two listings that serve a published catalogue report every header name in that same
/// normalised form, over the wire.
#[tokio::test]
async fn a_published_catalogue_listing_reports_normalised_header_names() {
    let router = emulator();

    for (case, path) in [
        ("cache policies", "cache-policy"),
        ("origin request policies", "origin-request-policy"),
    ] {
        let listed = get_listing(&router, path, "?Type=managed").await;
        assert_eq!(
            listed.status, 200,
            "case {case}: expected HTTP 200 from the listing, got {} with {}",
            listed.status, listed.raw
        );
        let names = header_names(&listed);
        assert!(
            !names.is_empty(),
            "case {case}: expected the published catalogue to name headers, got {}",
            listed.raw
        );
        for name in &names {
            assert_eq!(
                name,
                &name.to_ascii_lowercase(),
                "case {case}: expected the normalised form of the field name, got {name:?} in {}",
                listed.raw
            );
        }
    }
}

/// Each spelled-out published policy is served with exactly the headers the published
/// catalogue states for it, in the catalogue's order, through the single-policy read.
#[tokio::test]
async fn a_published_policy_is_served_with_the_headers_the_catalogue_states() {
    let router = emulator();

    for (name, headers) in PUBLISHED_HEADER_LISTS {
        // The entry is located by NAME, so the row states what the catalogue publishes
        // rather than restating an identifier the crate already holds.
        let (path, id) = MANAGED_CACHE_POLICIES
            .iter()
            .find(|managed| managed.name == *name)
            .map(|managed| ("cache-policy", managed.id))
            .or_else(|| {
                MANAGED_ORIGIN_REQUEST_POLICIES
                    .iter()
                    .find(|managed| managed.name == *name)
                    .map(|managed| ("origin-request-policy", managed.id))
            })
            .unwrap_or_else(|| panic!("case {name}: the published catalogue holds no such entry"));

        let read = get_listing(&router, &format!("{path}/{id}"), "").await;
        assert_eq!(
            read.status, 200,
            "case {name}: expected HTTP 200 from the read of {id}, got {} with {}",
            read.status, read.raw
        );
        let served = header_names(&read);
        let published: Vec<String> = headers.iter().map(|header| (*header).to_string()).collect();
        assert_eq!(
            served, published,
            "case {name}: expected the published header list {published:?}, got {served:?} in {}",
            read.raw
        );
    }
}
