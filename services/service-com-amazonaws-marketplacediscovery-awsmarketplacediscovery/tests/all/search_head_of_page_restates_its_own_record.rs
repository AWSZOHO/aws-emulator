// SPDX-License-Identifier: CC0-1.0

//! Which RECORD each position of a `SearchListings` page carries.
//!
//! `listingSummaries` is the `@paginated` items member of a `@readonly` read
//! (`smithy_query(query="operation",operation="SearchListings")`), and a `ListingSummary`
//! shares most of its members with `GetListingOutput`
//! (`smithy_query(query="shape",shape="ListingSummary,GetListingOutput")`), so one rule holds
//! over every position of every page: the summary at a position restates the record that
//! position's own `listingId` resolves to — each shared member carries that listing's stored
//! value, its `associatedEntities` name that listing's products, and its `useCaseSummary`
//! names the use cases that listing states. No position of a page, the TOP-RANKED one
//! included, may restate another record of the catalog.
//!
//! That is this suite's whole subject. The ranking itself is pinned elsewhere:
//! [`crate::search_result_page_composition`] asserts that position 0 of page 1 is the
//! top-ranked match of the whole match set and that a page is that ordering's prefix,
//! [`crate::keyword_search_and_paging`] that a walk visits every match exactly once, and
//! [`crate::search_page_composition_follows_the_record`] that neither the ranking nor an
//! announced address follows the authority the request arrived on. What none of them covers is
//! the record half: that the record a position carries is the one its own id resolves to,
//! member for member — which is what a client that drills from the top result into
//! `GetListing` depends on.
//!
//! Every request goes through the `MultiServiceRouter`, so the protocol, the routing table,
//! input validation and the handlers are exercised end to end.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::catalog_drilldown::{array, ok, router, text, whole_catalog};
// The bound `UseCaseSummary$useCases` places on a summarised use-case list, declared once
// for the whole test target in the suite whose subject it is.
use crate::stated_use_cases::SUMMARY_LIMIT;

/// The page size the pages below are read at: small, so each row reads the head of the
/// ordering and then the head of the page a continuation token leads to.
const PAGE: u64 = 3;

/// The members a `ListingSummary` and a `GetListingOutput` BOTH carry, which a summary must
/// therefore restate from the record its `listingId` names.
///
/// Source: `smithy_query(query="shape",shape="ListingSummary,GetListingOutput")` — the
/// intersection of the two structures' members, minus `listingId` itself (the id the summary is
/// looked up by), minus `associatedEntities`, whose two list shapes differ (a summary names the
/// products, the detail view names products and offers), and minus `reviewSummary`, which is
/// `@required` on the summary and OPTIONAL on the detail view; both are asserted separately
/// below.
const SHARED_MEMBERS: &[&str] = &[
    "listingName",
    "publisher",
    "catalog",
    "shortDescription",
    "logoThumbnailUrl",
    "categories",
    "badges",
    "fulfillmentOptionSummaries",
    "pricingModels",
    "pricingUnits",
    "sellerEngagements",
];

/// The members a `ListingSummary` declares `@required`, which a summary therefore carries
/// whatever record it is projected from
/// (`smithy_query(query="shape",shape="ListingSummary")`).
const REQUIRED_ON_A_SUMMARY: &[&str] = &[
    "listingId",
    "listingName",
    "publisher",
    "fulfillmentOptionSummaries",
    "catalog",
    "shortDescription",
    "logoThumbnailUrl",
    "categories",
    "badges",
    "reviewSummary",
    "pricingModels",
    "pricingUnits",
    "associatedEntities",
];

/// One query the rule is driven over.
struct Query {
    /// What the row is, for every assertion of it.
    case: &'static str,
    /// The `searchText` the row sends, and `""` for a row that sends none.
    search_text: &'static str,
    /// The `filters` the row sends, and `Null` for a row that sends none.
    filters: Value,
}

/// The queries the rule is asserted over: the rows differ along what it generalises over — the
/// match set the query selects (the whole catalog, a keyword query, a two-word query, a
/// fulfillment-refined one, a keyword query refined by a rating floor), and so WHICH records
/// reach a page and which of them lands at the top-ranked position.
fn queries() -> Vec<Query> {
    vec![
        Query {
            case: "the whole catalog",
            search_text: "",
            filters: Value::Null,
        },
        Query {
            case: "a keyword query",
            search_text: "data",
            filters: Value::Null,
        },
        Query {
            case: "a two-word keyword query",
            search_text: "platform monitoring",
            filters: Value::Null,
        },
        Query {
            case: "a fulfillment-refined query",
            search_text: "",
            filters: json!([{
                "filterType": "FULFILLMENT_OPTION_TYPE",
                "filterValues": ["SAAS"],
            }]),
        },
        Query {
            case: "a keyword query refined by a rating floor",
            search_text: "cloud",
            filters: json!([{
                "filterType": "MIN_AVERAGE_CUSTOMER_RATING",
                "filterValues": ["3.0"],
            }]),
        },
    ]
}

/// One `SearchListings` page of `query`, under `sort_by`/`sort_order`, resumed from `token`
/// where one was handed out.
async fn page(
    router: &MultiServiceRouter,
    query: &Query,
    sort_by: &str,
    sort_order: &str,
    token: Option<&str>,
) -> Value {
    let mut input = json!({
        "maxResults": PAGE,
        "sortBy": sort_by,
        "sortOrder": sort_order,
    });
    if !query.search_text.is_empty() {
        input["searchText"] = json!(query.search_text);
    }
    if !query.filters.is_null() {
        input["filters"] = query.filters.clone();
    }
    if let Some(token) = token {
        input["nextToken"] = json!(token);
    }
    ok(router, "searchListings", &input).await
}

/// The continuation token a page handed out, which is how the next page of the same query is
/// asked for.
fn continuation(answered: &Value) -> Option<String> {
    answered
        .get("nextToken")
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// The review sources a summary or a detail view states about one listing, as
/// `(sourceId, averageRating, totalReviews, announces a page)`.
fn review_sources(record: &Value) -> Vec<(String, String, i64, bool)> {
    record
        .get("reviewSummary")
        .map(|summary| array(summary, "reviewSourceSummaries"))
        .unwrap_or_default()
        .iter()
        .map(|source| {
            (
                text(source, "sourceId"),
                text(source, "averageRating"),
                source
                    .get("totalReviews")
                    .and_then(Value::as_i64)
                    .unwrap_or_default(),
                source.get("sourceUrl").is_some(),
            )
        })
        .collect()
}

/// RULE: a summary restates the record its own `listingId` names — every member it shares with
/// the detail view carries that listing's value, the review sources it reports are the ones
/// that record holds, its `associatedEntities` name that listing's products in the listing's
/// own order, and its `useCaseSummary` names the use cases that listing states.
///
/// `case` names the row and the position the summary came from, so a failure names both.
///
/// Answers what this record had to restate, as `(review sources, use cases)`, so a caller can
/// require its rows to have met records that state some of each — a list compared against an
/// empty list is an assertion about nothing.
async fn assert_restates_its_own_record(
    router: &MultiServiceRouter,
    case: &str,
    summary: &Value,
) -> (usize, usize) {
    let listing_id = text(summary, "listingId");
    assert!(
        !listing_id.is_empty(),
        "case {case}: listingId is required on a summary, got {summary}"
    );
    for member in REQUIRED_ON_A_SUMMARY {
        assert!(
            summary.get(member).is_some(),
            "case {case} {listing_id} {member}: the model declares the member required on a \
             listing summary, got {summary}"
        );
    }

    let detail = ok(
        router,
        "getListing",
        &json!({ "listingId": listing_id.clone() }),
    )
    .await;
    assert_eq!(
        text(&detail, "listingId"),
        listing_id,
        "case {case}: the detail view must answer the listing the summary named, got {detail}"
    );

    for member in SHARED_MEMBERS {
        let summarised = summary.get(member);
        let stated = detail.get(member);
        assert_eq!(
            summarised, stated,
            "case {case} {listing_id} {member}: the summary must restate this listing's own \
             record, expected {stated:?}, got {summarised:?}"
        );
    }

    // `reviewSummary` is `@required` on a summary and optional on the detail view, so what the
    // summary restates is the sources the record holds — and no source at all for a record the
    // detail view reports no review summary for.
    let summarised_sources = review_sources(summary);
    let stated_sources = review_sources(&detail);
    assert_eq!(
        summarised_sources, stated_sources,
        "case {case} {listing_id} reviewSummary: the summary must report the review sources this \
         record holds, expected {stated_sources:?}, got {summarised_sources:?}"
    );

    let summarised_products: Vec<String> = array(summary, "associatedEntities")
        .iter()
        .filter_map(|entity| entity.get("product").map(|product| text(product, "productId")))
        .collect();
    let stated_products: Vec<String> = array(&detail, "associatedEntities")
        .iter()
        .filter_map(|entity| entity.get("product").map(|product| text(product, "productId")))
        .collect();
    assert!(
        !stated_products.is_empty(),
        "case {case} {listing_id}: a listing associates at least one product, got {detail}"
    );
    assert_eq!(
        summarised_products, stated_products,
        "case {case} {listing_id} associatedEntities: the summary must name this listing's own \
         products, expected {stated_products:?}, got {summarised_products:?}"
    );

    let summarised_use_cases: Vec<(String, String)> = summary
        .get("useCaseSummary")
        .map(|summarised| array(summarised, "useCases"))
        .unwrap_or_default()
        .iter()
        .filter_map(|entry| entry.get("useCase").cloned())
        .map(|use_case| (text(&use_case, "value"), text(&use_case, "displayName")))
        .collect();
    let stated_use_cases: Vec<(String, String)> = array(&detail, "useCases")
        .iter()
        .filter_map(|entry| entry.get("useCase").cloned())
        .map(|use_case| (text(&use_case, "value"), text(&use_case, "displayName")))
        .collect();
    // `UseCaseSummary$useCases` is `@length(max 3)` where the detail view's list is
    // `@length(..100)`, so a summary names the use cases the record stated first, bounded to
    // [`SUMMARY_LIMIT`].
    let named: Vec<(String, String)> = stated_use_cases
        .iter()
        .take(SUMMARY_LIMIT)
        .cloned()
        .collect();
    assert_eq!(
        summarised_use_cases, named,
        "case {case} {listing_id} useCaseSummary: the summary must name the use cases this \
         listing states, expected {named:?}, got {summarised_use_cases:?}"
    );

    (stated_sources.len(), stated_use_cases.len())
}

/// RULE: every position of a page — position 0, the top-ranked match of the query, included —
/// restates the record its own `listingId` resolves to, on the first page and on the page a
/// continuation token leads to.
///
/// Rows: every query of [`queries`] crossed with both modelled `sortBy` values and both
/// `sortOrder` values, so the record at the top-ranked position differs from row to row, and
/// every position of two pages per row is read.
#[tokio::test]
async fn every_position_of_a_page_restates_its_own_record() {
    let router = router();
    let mut positions_read = 0_usize;
    let mut heads_beyond_the_first_page = 0_usize;
    let mut with_review_sources = 0_usize;
    let mut with_use_cases = 0_usize;

    for query in queries() {
        for sort_by in ["RELEVANCE", "AVERAGE_CUSTOMER_RATING"] {
            for sort_order in ["DESCENDING", "ASCENDING"] {
                let case = format!("{} sortBy={sort_by} sortOrder={sort_order}", query.case);
                let first = page(&router, &query, sort_by, sort_order, None).await;
                let summaries = array(&first, "listingSummaries");
                assert!(
                    !summaries.is_empty(),
                    "case {case}: the query must answer summaries of the seeded catalog, got \
                     {first}"
                );
                for (position, summary) in summaries.iter().enumerate() {
                    positions_read += 1;
                    let (sources, use_cases) = assert_restates_its_own_record(
                        &router,
                        &format!("{case} page 1 position {position}"),
                        summary,
                    )
                    .await;
                    with_review_sources += usize::from(sources > 0);
                    with_use_cases += usize::from(use_cases > 0);
                }

                let Some(token) = continuation(&first) else {
                    continue;
                };
                let next = page(&router, &query, sort_by, sort_order, Some(&token)).await;
                for (position, summary) in array(&next, "listingSummaries").iter().enumerate() {
                    positions_read += 1;
                    if position == 0 {
                        heads_beyond_the_first_page += 1;
                    }
                    let (sources, use_cases) = assert_restates_its_own_record(
                        &router,
                        &format!("{case} page 2 position {position}"),
                        summary,
                    )
                    .await;
                    with_review_sources += usize::from(sources > 0);
                    with_use_cases += usize::from(use_cases > 0);
                }
            }
        }
    }

    assert!(
        positions_read > 1 && heads_beyond_the_first_page > 0,
        "case the query table: the rows must have read several positions and the head of a page \
         reached through a continuation token, got {positions_read} positions and \
         {heads_beyond_the_first_page} such heads"
    );
    assert!(
        with_review_sources > 0 && with_use_cases > 0,
        "case the query table: the rows must have read records that state review sources and \
         records that state use cases, so neither comparison is one of two empty lists, got \
         {with_review_sources} and {with_use_cases} of {positions_read} positions"
    );
}

/// The same rule over EVERY listing the catalog answers: whichever position of whichever page a
/// record is answered at, its summary restates that record's own stored values.
///
/// Rows: every listing of the seeded catalog, read as the summaries of one page — which spans
/// what the rule generalises over, the records of every tier the catalog seeds (records with and
/// without reviews, with and without badges, classified at one category and at several, sold
/// through one fulfillment route and through two).
#[tokio::test]
async fn every_record_the_catalog_answers_restates_its_own_record() {
    let router = router();
    let catalog = whole_catalog(&router).await;
    assert!(
        catalog.len() > 1,
        "case setup: the seeded catalog must hold more than one listing, got {}",
        catalog.len()
    );
    let mut with_review_sources = 0_usize;
    let mut with_use_cases = 0_usize;
    for (position, summary) in catalog.iter().enumerate() {
        let (sources, use_cases) = assert_restates_its_own_record(
            &router,
            &format!("the whole catalog at {position}"),
            summary,
        )
        .await;
        with_review_sources += usize::from(sources > 0);
        with_use_cases += usize::from(use_cases > 0);
    }
    assert!(
        with_review_sources > 0 && with_use_cases > 0,
        "case the whole catalog: it must hold records that state review sources and records that \
         state use cases, so neither comparison is one of two empty lists, got \
         {with_review_sources} and {with_use_cases} of {} records",
        catalog.len()
    );
}
