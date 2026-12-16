// SPDX-License-Identifier: CC0-1.0

//! What ranks two `SearchListings` matches the request's own sort key ranks ALIKE.
//!
//! `SearchListings` "sort[s] results by relevance or customer rating"
//! (`smithy_query(query="operation",operation="SearchListings")`) and its `sortBy` names one
//! of two keys, so for every query there is a set of matches the key itself cannot separate: a
//! query carrying no keyword scores every match alike under `RELEVANCE`, and any number of
//! records can report the same `AVERAGE_CUSTOMER_RATING`. One rule decides those:
//!
//! * where the sort key ranks two matches alike, the record the catalog holds MORE customer
//!   reviews of is the better-ranked match, so the head of a page is a record customers have
//!   actually reviewed rather than whichever identifier happens to sort last;
//! * a `listingId` is an identifier and not a ranking signal, so it settles only what that
//!   leaves — which is what keeps the ordering total, and a page boundary stable;
//! * `sortOrder` is the sort direction of the RESULT, so it reverses the whole ordering, both
//!   of those tie-breaks included.
//!
//! The ranking's other halves are pinned elsewhere:
//! [`crate::search_result_page_composition`] asserts that position 0 of page 1 is the
//! top-ranked match of the whole match set and that every page is that ordering's prefix, and
//! [`crate::discovery_ordering_and_refusals`] that `sortOrder` reverses it exactly. What
//! neither covers is WHICH record a tie puts first, which is this suite's subject.
//!
//! Every request goes through the `MultiServiceRouter`, so the protocol, the routing table,
//! input validation and the handlers are exercised end to end.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::catalog_drilldown::{array, average_rating, ok, router, text};

/// A page wide enough to carry the whole seeded catalog, so a row reads one whole ordering
/// rather than a prefix of it. `MaxResults` is `@range(1..100)`.
const WHOLE_SET: u64 = 100;

/// How close two ratings have to be to count as the same sort key, the two being parsed back
/// out of the decimal `averageRating` strings each source reports.
const RATING_TOLERANCE: f64 = 1e-9;

/// One query a ranking rule is driven over.
struct Query {
    /// What the row is, for every assertion of it.
    case: &'static str,
    /// The `searchText` the row sends, and `""` for a row that sends none.
    search_text: &'static str,
    /// The `filters` the row sends, and `Null` for a row that sends none.
    filters: Value,
}

/// The queries whose matches ALL tie under `RELEVANCE`: none of them carries a keyword, so the
/// relevance score cannot separate any two of their matches. The rows differ along what the
/// rule generalises over — the match set the query selects (the whole catalog, a
/// fulfillment-refined slice, a rating-floor-refined slice and a slice refined by two
/// filters).
fn queries_whose_matches_all_tie() -> Vec<Query> {
    vec![
        Query {
            case: "the whole catalog",
            search_text: "",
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
            case: "a rating-floor-refined query",
            search_text: "",
            filters: json!([{
                "filterType": "MIN_AVERAGE_CUSTOMER_RATING",
                "filterValues": ["0.0"],
            }]),
        },
        Query {
            case: "a query refined by two filters",
            search_text: "",
            filters: json!([
                {
                    "filterType": "FULFILLMENT_OPTION_TYPE",
                    "filterValues": ["SAAS", "AMI"],
                },
                {
                    "filterType": "MAX_AVERAGE_CUSTOMER_RATING",
                    "filterValues": ["5.0"],
                },
            ]),
        },
    ]
}

/// The queries the rating-tie rule is driven over: the keyword-less ones above plus queries
/// that DO carry keywords, so the rule is asserted over match sets a keyword selected as well
/// as over whole slices of the catalog.
fn queries_including_keyword_ones() -> Vec<Query> {
    let mut queries = queries_whose_matches_all_tie();
    queries.extend([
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
            case: "a keyword query refined by a rating floor",
            search_text: "cloud",
            filters: json!([{
                "filterType": "MIN_AVERAGE_CUSTOMER_RATING",
                "filterValues": ["1.0"],
            }]),
        },
    ]);
    queries
}

/// One `SearchListings` ordering: the summaries `query` answers under `sort_by`/`sort_order`,
/// read as one page wide enough to carry the whole match set.
async fn ordering(
    router: &MultiServiceRouter,
    query: &Query,
    sort_by: &str,
    sort_order: &str,
) -> Vec<Value> {
    let mut input = json!({
        "maxResults": WHOLE_SET,
        "sortBy": sort_by,
        "sortOrder": sort_order,
    });
    if !query.search_text.is_empty() {
        input["searchText"] = json!(query.search_text);
    }
    if !query.filters.is_null() {
        input["filters"] = query.filters.clone();
    }
    let answered = ok(router, "searchListings", &input).await;
    assert!(
        answered.get("nextToken").is_none(),
        "case {}: a page of {WHOLE_SET} must carry the whole match set, got a continuation \
         token in {answered}",
        query.case
    );
    array(&answered, "listingSummaries")
}

/// How many customer reviews the catalog holds of the record a summary describes: what each of
/// its review sources reports in `totalReviews`, summed
/// (`smithy_query(query="shape",shape="ReviewSourceSummary")`).
fn total_reviews(summary: &Value) -> i64 {
    summary
        .get("reviewSummary")
        .map(|review| array(review, "reviewSourceSummaries"))
        .unwrap_or_default()
        .iter()
        .filter_map(|source| source.get("totalReviews").and_then(Value::as_i64))
        .sum()
}

/// RULE: for a query whose matches all tie on `RELEVANCE` — one carrying no keyword — the
/// whole ordering runs over how many customer reviews the catalog holds of each match, the
/// `listingId` settles only what that leaves, and `sortOrder` reverses both.
///
/// Rows: every query of [`queries_whose_matches_all_tie`] crossed with both modelled
/// `sortOrder` values, so each match set is read in both directions.
#[tokio::test]
async fn a_relevance_tie_ranks_by_how_many_customers_reviewed_the_record() {
    let router = router();
    let mut rows_with_differing_standing = 0_usize;
    let mut heads_the_identifier_would_not_have_put_there = 0_usize;

    for query in queries_whose_matches_all_tie() {
        for sort_order in ["DESCENDING", "ASCENDING"] {
            let case = format!("{} sortOrder={sort_order}", query.case);
            let page = ordering(&router, &query, "RELEVANCE", sort_order).await;
            assert!(
                page.len() > 1,
                "case {case}: the query must match more than one seeded listing, got {} matches",
                page.len()
            );

            let standings: Vec<(String, i64)> = page
                .iter()
                .map(|summary| (text(summary, "listingId"), total_reviews(summary)))
                .collect();
            if standings.windows(2).any(|pair| pair[0].1 != pair[1].1) {
                rows_with_differing_standing += 1;
            }

            for pair in standings.windows(2) {
                let (earlier_id, earlier) = &pair[0];
                let (later_id, later) = &pair[1];
                let ordered = if sort_order == "ASCENDING" {
                    earlier <= later
                } else {
                    earlier >= later
                };
                assert!(
                    ordered,
                    "case {case}: a relevance tie must rank the record more customers reviewed \
                     first, got {earlier_id} with {earlier} reviews before {later_id} with \
                     {later}, over the whole ordering {standings:?}"
                );
                if earlier == later {
                    let by_identifier = if sort_order == "ASCENDING" {
                        earlier_id < later_id
                    } else {
                        earlier_id > later_id
                    };
                    assert!(
                        by_identifier,
                        "case {case}: two records of equal standing must be settled by their \
                         identifiers, got {earlier_id} before {later_id} in {standings:?}"
                    );
                }
            }

            // The head of the ordering holds the extreme standing of the whole match set — and
            // where the record whose identifier would have led the page stands elsewhere, the
            // head is one the identifier alone would never have put there.
            let head = standings.first().expect("the ordering carries a head").clone();
            let extremum = standings
                .iter()
                .map(|(_, standing)| *standing)
                .fold(head.1, |held, standing| {
                    if sort_order == "ASCENDING" {
                        standing.min(held)
                    } else {
                        standing.max(held)
                    }
                });
            assert_eq!(
                head.1, extremum,
                "case {case}: the head must hold the extreme standing of the match set, got \
                 {head:?} against {standings:?}"
            );
            let by_identifier_alone = standings
                .iter()
                .max_by(|left, right| {
                    if sort_order == "ASCENDING" {
                        right.0.cmp(&left.0)
                    } else {
                        left.0.cmp(&right.0)
                    }
                })
                .expect("the ordering carries a head");
            if by_identifier_alone.1 != head.1 {
                heads_the_identifier_would_not_have_put_there += 1;
            }
        }
    }

    assert!(
        rows_with_differing_standing > 0,
        "case the query table: the rows must have met match sets whose records differ in how \
         many reviews the catalog holds of them, or the ordering above is an assertion about \
         nothing, got {rows_with_differing_standing} such rows"
    );
    assert!(
        heads_the_identifier_would_not_have_put_there > 0,
        "case the query table: some row must head its page with a record the identifier \
         ordering alone would not have put there, got \
         {heads_the_identifier_would_not_have_put_there}"
    );
}

/// RULE: the same tie-break under the other modelled sort key — two matches reporting the same
/// `AVERAGE_CUSTOMER_RATING` are ranked by how many customer reviews the catalog holds of
/// them, and their identifiers settle only what that leaves.
///
/// Rows: every query of [`queries_including_keyword_ones`] crossed with both `sortOrder`
/// values, so the rule is asserted over keyword-selected match sets as well as over whole
/// slices of the catalog — ties on a rating occur in every one of them, a record no source
/// holds reviews of rating 0.
#[tokio::test]
async fn a_rating_tie_ranks_by_how_many_customers_reviewed_the_record() {
    let router = router();
    let mut tie_pairs = 0_usize;
    let mut tie_pairs_of_differing_standing = 0_usize;

    for query in queries_including_keyword_ones() {
        for sort_order in ["DESCENDING", "ASCENDING"] {
            let case = format!("{} sortOrder={sort_order}", query.case);
            let page = ordering(&router, &query, "AVERAGE_CUSTOMER_RATING", sort_order).await;
            assert!(
                !page.is_empty(),
                "case {case}: the query must match listings of the seeded catalog"
            );

            let ranked: Vec<(String, f64, i64)> = page
                .iter()
                .map(|summary| {
                    (
                        text(summary, "listingId"),
                        average_rating(summary),
                        total_reviews(summary),
                    )
                })
                .collect();
            for pair in ranked.windows(2) {
                let (earlier_id, earlier_rating, earlier) = &pair[0];
                let (later_id, later_rating, later) = &pair[1];
                if (earlier_rating - later_rating).abs() >= RATING_TOLERANCE {
                    continue;
                }
                tie_pairs += 1;
                if earlier != later {
                    tie_pairs_of_differing_standing += 1;
                }
                let ordered = if sort_order == "ASCENDING" {
                    earlier <= later
                } else {
                    earlier >= later
                };
                assert!(
                    ordered,
                    "case {case}: two records of rating {earlier_rating} must be ranked by how \
                     many customers reviewed them, got {earlier_id} with {earlier} reviews \
                     before {later_id} with {later}, over {ranked:?}"
                );
                if earlier == later {
                    let by_identifier = if sort_order == "ASCENDING" {
                        earlier_id < later_id
                    } else {
                        earlier_id > later_id
                    };
                    assert!(
                        by_identifier,
                        "case {case}: two records of equal rating and equal standing must be \
                         settled by their identifiers, got {earlier_id} before {later_id} in \
                         {ranked:?}"
                    );
                }
            }
        }
    }

    assert!(
        tie_pairs > 0 && tie_pairs_of_differing_standing > 0,
        "case the query table: the rows must have met records tying on the rating, some of them \
         of differing standing, or the rule above is asserted about nothing, got {tie_pairs} \
         tying pairs of which {tie_pairs_of_differing_standing} differ in standing"
    );
}

/// RULE: the tie-broken ordering is the catalog's, not one computed afresh per call — a
/// repeated identical request answers the same records in the same order, and the two
/// directions are exact reverses of each other down to both tie-breaks.
///
/// Rows: every query of [`queries_including_keyword_ones`] crossed with both modelled `sortBy`
/// values.
#[tokio::test]
async fn the_tie_broken_ordering_is_stable_and_reverses_exactly() {
    let router = router();
    for query in queries_including_keyword_ones() {
        for sort_by in ["RELEVANCE", "AVERAGE_CUSTOMER_RATING"] {
            let case = format!("{} sortBy={sort_by}", query.case);
            let descending: Vec<String> = ordering(&router, &query, sort_by, "DESCENDING")
                .await
                .iter()
                .map(|summary| text(summary, "listingId"))
                .collect();
            let again: Vec<String> = ordering(&router, &query, sort_by, "DESCENDING")
                .await
                .iter()
                .map(|summary| text(summary, "listingId"))
                .collect();
            assert_eq!(
                descending, again,
                "case {case}: a repeated identical request must answer one ordering, got \
                 {descending:?} and {again:?}"
            );

            let mut reversed: Vec<String> = ordering(&router, &query, sort_by, "ASCENDING")
                .await
                .iter()
                .map(|summary| text(summary, "listingId"))
                .collect();
            reversed.reverse();
            assert_eq!(
                descending, reversed,
                "case {case}: the two directions must be exact reverses of each other, \
                 tie-breaks included, got {descending:?} against {reversed:?}"
            );
        }
    }
}
