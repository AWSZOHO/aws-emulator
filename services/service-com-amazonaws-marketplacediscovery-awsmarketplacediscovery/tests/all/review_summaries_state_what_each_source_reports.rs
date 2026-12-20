// SPDX-License-Identifier: CC0-1.0

//! What a listing's review summary states, over the WHOLE catalog and through both reads that
//! report one.
//!
//! `ReviewSummary$reviewSourceSummaries` is "Review summaries from different sources, such as
//! AWS Marketplace, G2, and PeerSpot", `@required` and `@length(max 10)`, and each entry's
//! `sourceId`, `sourceName`, `averageRating` and `totalReviews` are `@required` while
//! `sourceUrl` is OPTIONAL (`smithy_query(query="shape",
//! shape="ReviewSummary,ReviewSourceSummary")`). The rule under test:
//!
//! * an entry states what THAT source reports about the listing — the `sourceId`/`sourceName`
//!   pair the model declares for it, the rating it averages over the reviews IT holds, and how
//!   many it holds;
//! * `sourceUrl` is "The URL where you can read the reviews at their source", the page the
//!   SOURCE keeps for that listing on the site that holds the reviews, and this catalog holds
//!   no such page at any of those sites — the records are this emulator's own, no review source
//!   publishes a reviews page for one of them, and this process is not the site any of those
//!   sources answers on — so the optional member is ABSENT on every entry, however many reviews
//!   it reports, and nothing is served at an address of the shape one would have had;
//! * the summary is the RECORD's, so the read that reports ONE listing states the entries the
//!   search row did.
//!
//! The walk crosses every page of the catalog, so the rows span what the rule generalises over:
//! the source an entry names (the marketplace's own and each third-party source the model
//! declares), how many reviews it reports (many, few, none at all), and how many sources one
//! listing's reviews are aggregated from.
//!
//! [`crate::listing_media_addresses`] pins the same rule over the endpoint bases this emulator
//! can be reached at, beside the `logoThumbnailUrl` this service DOES serve.
//!
//! Every request goes through the `MultiServiceRouter`, so the protocol, the routing table and
//! the handlers are exercised end to end, and each address is dialled the way a browser holding
//! one does: anonymously, over the path alone.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_marketplacediscovery_awsmarketplacediscovery::state::{
    review_source_name, REVIEW_SOURCE, REVIEW_SOURCES,
};

use crate::catalog_drilldown::{array, ok, text};
use crate::listing_media_addresses::{fetch, router_served_at};

/// The base this emulator is served at for the walks below, which is the address the pages it
/// serves are announced on for a request that reached it there.
const SERVED_BASE: &str = "https://127.0.0.1:9297";

/// The page size the catalog is walked at: smaller than the match set, so the walk crosses page
/// boundaries, and large enough that the whole catalog takes a bounded number of calls.
const PAGE_SIZE: u64 = 25;

/// How many pages a walk may take before it is treated as non-terminating; the catalog holds
/// far fewer listings than this.
const MAX_PAGES: usize = 1_000;

/// How many listings of each kind the per-record reads below are taken over: enough that several
/// records of each kind are read back, bounded so the suite's call count stays small.
const SAMPLED_PER_KIND: usize = 4;

/// One entry of a listing's review summary, as a response states it.
///
/// Shared with [`crate::search_page_composition_follows_the_record`], which reads the same
/// entries off the pages a refining and paging client is answered, so the two suites cannot
/// disagree about what a summary states.
#[derive(Debug, Clone)]
pub(crate) struct Entry {
    /// `sourceId`: which source reports this entry.
    pub(crate) source_id: String,
    /// `sourceName`: the name the model states for that source.
    pub(crate) source_name: String,
    /// `totalReviews`: how many reviews of the listing the source holds.
    pub(crate) total_reviews: i64,
    /// `sourceUrl`, which no entry carries.
    pub(crate) source_url: Option<String>,
}

/// The review-summary entries of `body`, which is a listing summary or a `GetListing` answer.
pub(crate) fn entries(body: &Value) -> Vec<Entry> {
    let Some(summary) = body.get("reviewSummary") else {
        return Vec::new();
    };
    array(summary, "reviewSourceSummaries")
        .iter()
        .map(|source| Entry {
            source_id: text(source, "sourceId"),
            source_name: text(source, "sourceName"),
            total_reviews: source
                .get("totalReviews")
                .and_then(Value::as_i64)
                .unwrap_or_default(),
            source_url: source
                .get("sourceUrl")
                .and_then(Value::as_str)
                .map(ToString::to_string),
        })
        .collect()
}

/// Every listing summary the catalog reports, in the order the walk met them, read over as many
/// pages as `SearchListings` serves at [`PAGE_SIZE`].
async fn whole_catalog(router: &MultiServiceRouter) -> Vec<Value> {
    let mut seen: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0_usize;
    loop {
        let mut input = json!({ "maxResults": PAGE_SIZE });
        if let Some(token) = &token {
            input["nextToken"] = json!(token);
        }
        let body = ok(router, "searchListings", &input).await;
        pages += 1;
        assert!(
            pages <= MAX_PAGES,
            "case the catalog walk: a walk must terminate, got {pages} pages"
        );
        seen.extend(array(&body, "listingSummaries"));
        token = body
            .get("nextToken")
            .and_then(Value::as_str)
            .map(ToString::to_string);
        if token.is_none() {
            break;
        }
    }
    assert!(
        pages > 1 && !seen.is_empty(),
        "case the catalog walk: the seeded catalog must report more listings than one page of \
         {PAGE_SIZE} carries, got {} listings over {pages} pages",
        seen.len()
    );
    seen
}

/// RULE, over one entry: it names a source the model declares by both of the names the model
/// states for it, reports a non-negative count of the reviews that source holds, and announces
/// no address at all.
pub(crate) fn assert_entry_follows_the_rule(case: &str, listing_id: &str, entry: &Entry) {
    let case = format!("{case} {listing_id} {}", entry.source_id);
    assert_eq!(
        review_source_name(&entry.source_id),
        Some(entry.source_name.as_str()),
        "case {case}: an entry names its source by the name the model states for it, got {:?} \
         for {:?}",
        entry.source_name,
        entry.source_id
    );
    assert!(
        entry.total_reviews >= 0,
        "case {case}: totalReviews is a non-negative count, got {}",
        entry.total_reviews
    );
    assert_eq!(
        entry.source_url, None,
        "case {case}: a source reporting {} reviews keeps no reviews page of this catalog's \
         records at its own site, so it announces no address, got {:?}",
        entry.total_reviews, entry.source_url
    );
}

/// The address a reviews list of `listing_id` at `source_id` would have had, for the plane this
/// service no longer publishes anything under: a fetch of it must be answered by nothing.
fn a_reviews_list_address(base: &str, listing_id: &str, source_id: &str) -> String {
    format!(
        "{base}/_aws/marketplace-discovery-listing-reviews/reviews-list/{listing_id}/{source_id}/\
         00000000"
    )
}

/// RULE: over the catalog ENTIRE, every review-summary entry states what its source reports and
/// announces no address, and both kinds of record are answered — the catalog holds listings its
/// review source holds reviews of and listings nobody has reviewed yet, so a client meets a
/// summary reporting reviews and one reporting none.
///
/// Rows: every listing of every page of a walk over the whole catalog, crossed with every entry
/// of its summary.
#[tokio::test]
async fn every_listing_of_the_catalog_states_its_sources_and_announces_no_address() {
    let router = router_served_at(SERVED_BASE);
    let summaries = whole_catalog(&router).await;

    let (mut reporting, mut silent) = (0_usize, 0_usize);
    let mut sources_met: Vec<String> = Vec::new();
    for summary in &summaries {
        let listing_id = text(summary, "listingId");
        let entries = entries(summary);
        assert!(
            !entries.is_empty(),
            "case the catalog walk {listing_id}: a review summary states what each source \
             reporting about the listing holds, got none"
        );
        assert!(
            entries.len() <= 10,
            "case the catalog walk {listing_id}: reviewSourceSummaries holds at most 10 entries, \
             got {}",
            entries.len()
        );
        for entry in &entries {
            assert_entry_follows_the_rule("the catalog walk", &listing_id, entry);
            if !sources_met.contains(&entry.source_id) {
                sources_met.push(entry.source_id.clone());
            }
            if entry.total_reviews > 0 {
                reporting += 1;
            } else {
                silent += 1;
            }
        }
    }

    assert!(
        reporting > 0 && silent > 0,
        "case the catalog: the catalog must answer a source reporting reviews of a listing and \
         one reporting none, got {reporting} reporting and {silent} silent over {} listings",
        summaries.len()
    );
    for (source_id, _source_name) in REVIEW_SOURCES {
        assert!(
            sources_met.iter().any(|met| met == source_id),
            "case the catalog: every source the model declares must be reachable through the \
             API, got {sources_met:?} without {source_id}"
        );
    }
}

/// RULE: the review summary is the RECORD's, so the read that reports ONE listing states the
/// entries the search row did — and neither announces an address, nor is one served at the
/// address a reviews list of that listing would have had.
///
/// Rows: the first [`SAMPLED_PER_KIND`] listings of each kind the catalog walk met — reviewed by
/// the marketplace's own source, and not reviewed at all — read back through `GetListing`.
#[tokio::test]
async fn get_listing_states_the_entries_the_search_row_did() {
    let router = router_served_at(SERVED_BASE);
    let summaries = whole_catalog(&router).await;
    let (source_id, _source_name) = REVIEW_SOURCE;

    let mut sampled: Vec<(&'static str, &Value)> = Vec::new();
    for kind in ["reviewed", "unreviewed"] {
        let wanted_reviews = kind == "reviewed";
        sampled.extend(
            summaries
                .iter()
                .filter(|summary| {
                    entries(summary).iter().any(|entry| {
                        entry.source_id == source_id && (entry.total_reviews > 0) == wanted_reviews
                    })
                })
                .take(SAMPLED_PER_KIND)
                .map(|summary| (kind, summary)),
        );
    }
    assert!(
        sampled.len() > SAMPLED_PER_KIND,
        "case the sample: the catalog must report listings of both kinds — reviewed by the \
         marketplace's own source and not reviewed at all — got {} sampled of {} listings",
        sampled.len(),
        summaries.len()
    );

    for (kind, summary) in sampled {
        let listing_id = text(summary, "listingId");
        let listing = ok(
            &router,
            "getListing",
            &json!({ "listingId": listing_id.clone() }),
        )
        .await;
        let case = format!("GetListing {kind}");
        let (read, searched) = (entries(&listing), entries(summary));
        assert_eq!(
            read.len(),
            searched.len(),
            "case {case} {listing_id}: the two reads report one review record, got {read:?} and \
             {searched:?}"
        );
        for (read, searched) in read.iter().zip(searched.iter()) {
            assert_eq!(
                (&read.source_id, read.total_reviews, &read.source_url),
                (
                    &searched.source_id,
                    searched.total_reviews,
                    &searched.source_url
                ),
                "case {case} {listing_id}: the two reads state one entry per source, got {read:?} \
                 and {searched:?}"
            );
            assert_entry_follows_the_rule(&case, &listing_id, read);

            // And nothing answers at the address such a page would have had, so no client can
            // reach one by assembling the address the member does not carry.
            let would_be = a_reviews_list_address(SERVED_BASE, &listing_id, &read.source_id);
            let answered = fetch(&router, "GET", &would_be).await;
            assert_ne!(
                answered.status, 200,
                "case {case} {listing_id} {}: nothing is served at {would_be:?}, got {} ({:?})",
                read.source_id,
                answered.status,
                answered.as_text()
            );
            assert!(
                !answered.as_text().contains(&listing_id),
                "case {case} {listing_id}: an answer for {would_be:?} must restate no record, got \
                 {:?}",
                answered.as_text()
            );
        }
    }
}
