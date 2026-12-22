// SPDX-License-Identifier: CC0-1.0

//! What a POLICY listing reports as `MaxItems`, end to end over HTTP.
//!
//! Every assertion goes through the router, so each case exercises routing, restXml
//! (de)serialization, the handler, the persisted state and serialization — the same path a
//! client takes.
//!
//! The rule under test: a listing whose `MaxItems` response member states "the maximum number
//! of <items> REQUESTED" — `CachePolicyList$MaxItems`, `OriginRequestPolicyList$MaxItems` and
//! `ResponseHeadersPolicyList$MaxItems`
//! (`smithy_query(query="doc",shape="CachePolicyList",member="MaxItems")`) — reports the page
//! bound it ACTUALLY applied: the `MaxItems` the request named clamped to this service's page
//! bound, or that bound itself when the request named none. The member states the maximum the
//! response was served under, so a client paging on it computes the size the next page will
//! really be served at, and a request asking for more items than one page serves is answered
//! with the bound its page was cut at.
//!
//! It is NOT the rule for a listing whose member the model documents as "the value you
//! provided for the `MaxItems` request parameter" (`DistributionList`, `InvalidationList`):
//! those echo the value asked for, which [`crate::distribution_lifecycle`] and
//! [`crate::invalidation_list`] hold them to.
//!
//! The rows differ along what the rule generalises over: the policy family (all three that
//! report that member), the size asked for relative to the bound (none at all, one, one below
//! it, exactly it, one past it, ten times it, and the largest value the member can hold), and
//! whether the request filters the page to the published catalogue or asks for every policy. The bound itself is read from the crate's own constant rather than written out here; the
//! relation asserted is between the number a request names, the number the answer reports and
//! the number of items the page carries.
//!
//! The wire harness is the one [`crate::distribution_lifecycle`] builds.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::MAX_ITEMS;
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{call, emulator, Answer, API_VERSION};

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

/// One listing under test: the case it is reported under, the path it lives under, and the
/// element one of its items is wrapped in, so the page's own length can be counted beside the
/// number it reports.
struct Listing {
    case: &'static str,
    path: &'static str,
    item: &'static str,
}

/// The three listings whose `MaxItems` states the maximum the response was served under.
fn listings() -> Vec<Listing> {
    vec![
        Listing {
            case: "cache policies",
            path: "cache-policy",
            item: "CachePolicySummary",
        },
        Listing {
            case: "origin request policies",
            path: "origin-request-policy",
            item: "OriginRequestPolicySummary",
        },
        Listing {
            case: "response headers policies",
            path: "response-headers-policy",
            item: "ResponseHeadersPolicySummary",
        },
    ]
}

/// How many items a page of `listing` carries.
fn page_length(listing: &Listing, answer: &Answer) -> usize {
    answer
        .root()
        .child("Items")
        .map(|items| items.children_named(listing.item).len())
        .unwrap_or_default()
}

/// A policy listing reports the page bound it applied: the size asked for, clamped to this
/// service's page bound, and that bound itself when the request asks for no size at all.
#[tokio::test]
async fn a_policy_listing_reports_the_page_bound_it_applied() {
    let router = emulator();

    for listing in listings() {
        let case = listing.case;

        // Both the unfiltered listing and the one filtered to the published catalogue, so the
        // reported bound is read beside a page cut from either population.
        for (filter, rest) in [("", "?"), ("?Type=managed", "&")] {
            let listed = get_listing(&router, listing.path, filter).await;
            assert_eq!(
                listed.status, 200,
                "case {case} (filter {filter:?}, no MaxItems): expected HTTP 200, got {} with {}",
                listed.status, listed.raw
            );
            assert_eq!(
                listed.root().text_at("MaxItems"),
                Some(MAX_ITEMS.to_string().as_str()),
                "case {case} (filter {filter:?}, no MaxItems): expected this service's page \
                 bound {MAX_ITEMS}, got {}",
                listed.raw
            );

            // Sizes below, at and past the bound, including the largest the member can hold.
            for asked in [1, MAX_ITEMS - 1, MAX_ITEMS, MAX_ITEMS + 1, MAX_ITEMS * 10, i32::MAX] {
                let query = format!("{filter}{rest}MaxItems={asked}");
                let page = get_listing(&router, listing.path, &query).await;
                assert_eq!(
                    page.status, 200,
                    "case {case} ({query}): expected HTTP 200, got {} with {}",
                    page.status, page.raw
                );
                let applied = asked.min(MAX_ITEMS);
                assert_eq!(
                    page.root().text_at("MaxItems"),
                    Some(applied.to_string().as_str()),
                    "case {case} ({query}): expected the applied bound {applied}, got {}",
                    page.raw
                );
                // The number reported is the number the page was really cut at, so the page
                // can never carry more items than it.
                let served = page_length(&listing, &page);
                assert!(
                    i32::try_from(served).is_ok_and(|served| served <= applied),
                    "case {case} ({query}): a page served {served} items under the reported \
                     bound {applied}, got {}",
                    page.raw
                );
            }
        }
    }
}
