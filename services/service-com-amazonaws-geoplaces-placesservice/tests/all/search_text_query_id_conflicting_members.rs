// SPDX-License-Identifier: CC0-1.0

//! The member a SearchText request may not set BESIDE a `QueryId`, and the members
//! it may.
//!
//! The model states ONE exclusivity about an id: "exactly one of the following
//! fields must be set: `QueryText` or `QueryId`" (`SearchTextRequest$QueryId`). So
//! the other way of NAMING the query is the one member an id does not admit beside
//! it, and the refusal names that member and the id it accompanies. Every other
//! member of `SearchTextRequest` keeps the meaning its own documentation gives it
//! whichever member named the query — the page size
//! (`SearchTextRequest$MaxResults`, "an optional limit for the number of results
//! returned in a single call", which declares no exclusivity at all) and the search
//! area among them — because an id "retains context from the original Suggest
//! request" (`SuggestQueryResult$QueryId`) and nothing about the response the
//! RESUMING call asks for.
//!
//! The first table below spans that class: every non-empty combination of the
//! members a request can set beside an id, so the rows differ along WHICH of them
//! accompany it and along how MANY do (one, two, three, four, all five). The second
//! is the page size the model's own `range 1..100` admits, each published bound and
//! one past each of them. What an id retains, and what a resuming request names
//! instead, is [`crate::suggest_query_id_retained_context`].
//!
//! The emulator is driven as real HTTP through the same router the front door
//! serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::catalog_coverage_and_position_resolution::{
    any_circle, assert_refusal, REASON_FIELD_VALIDATION_FAILED,
};
use crate::places_catalog::{
    assert_member_refusal, assert_success, items, place_ids, text, Emulator, WORLD_BOX,
};
use crate::search_text_query_id_other_members::merged;
use crate::search_text_resumed_query::{minted_query, EXACTLY_ONE_AREA};

/// SearchText's route (`POST /v2/search-text`, this crate's `OPERATIONS.md`).
const SEARCH_TEXT: &str = "/v2/search-text";

/// The query whose Suggest-minted id every row hands back: a category term the
/// seeded catalog holds several places for, so a refused request is refused on the
/// members it set and not for want of matches.
const QUERY: &str = "coffee shop";

/// An id this service never issued, for the rows that are wrong on that count too.
const UNISSUED_ID: &str = "NOTANIDTHISSERVICEEVERISSUED";

/// The refusal an id this service never issued carries.
const INVALID_ID: &str = "'QueryId' must be a valid ID.";

/// The reason a cursor or an id this service cannot read is refused with.
const REASON_CANNOT_PARSE: &str = "CannotParse";

/// The page size the rows below set beside the id where they set one: a limit
/// inside the modelled `range 1..100` of `SearchTextRequest$MaxResults`, and
/// smaller than the number of places the query matches, so what it does to the
/// answer is observable.
const PAGE_SIZE: i64 = 2;

/// The sentence this service words a two-member exclusivity with: the pair the
/// request broke, the id first because it is the member the rule is stated about.
pub(crate) fn only_one_of(member: &str) -> String {
    format!("Only one of the following fields may be set: 'QueryId', '{member}'.")
}

/// What a member the request sets beside the id is: the OTHER way of naming the
/// query, one of the alternative ways of saying where to search, or a member that
/// is neither.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `QueryText`: the member the model's exclusivity is stated about.
    OtherWayOfNamingTheQuery,
    /// A member of the area group (`SearchTextRequest$BiasPosition`: "exactly one
    /// of the following fields must be set: `BiasPosition`, `Filter.BoundingBox`,
    /// or `Filter.Circle`"), whose rule is about the group, not about the id.
    Area,
    /// Any other member: it says nothing the id says, and nothing another member
    /// says either.
    OfItsOwn,
}

/// The members a request can set beside a `QueryId`, in the order
/// `SearchTextRequest` declares them (`smithy_query` query="shape",
/// shape="SearchTextRequest" lists `QueryText`, `QueryId`, `MaxResults`,
/// `BiasPosition`, `Filter`, …), each paired with a value its own modelled
/// constraint accepts — `MaxResults` inside `range 1..100`, a `Position` of two
/// WGS 84 coordinates, a `BoundingBox` of four — so no row's outcome comes from
/// the value instead of from the member.
fn companions(term: &str) -> Vec<(&'static str, Value, Kind)> {
    vec![
        (
            "QueryText",
            json!({"QueryText": term}),
            Kind::OtherWayOfNamingTheQuery,
        ),
        (
            "MaxResults",
            json!({"MaxResults": PAGE_SIZE}),
            Kind::OfItsOwn,
        ),
        (
            "BiasPosition",
            json!({"BiasPosition": [-122.3493, 47.6205]}),
            Kind::Area,
        ),
        (
            "Filter.BoundingBox",
            json!({"Filter": {"BoundingBox": WORLD_BOX}}),
            Kind::Area,
        ),
        (
            "Filter.Circle",
            json!({"Filter": {"Circle": any_circle()}}),
            Kind::Area,
        ),
    ]
}

/// A refusal expected of one row: its top-level message and its `FieldList`.
type Refusal = (String, Vec<(String, String)>);

/// The refusal a chosen set of companions earns, or `None` when the request is
/// one this service answers.
///
/// A request that names its query BOTH ways is refused on that exclusivity,
/// whatever else it carries. Otherwise the only rule a companion can break is the
/// area group's own: more than one way of saying WHERE is refused naming the ones
/// the request set. Nothing else a request can set beside an id is refused.
fn expected(chosen: &[&(&'static str, Value, Kind)]) -> Option<Refusal> {
    let of_kind = |kind: Kind| -> Vec<&'static str> {
        chosen
            .iter()
            .filter(|(_, _, member)| *member == kind)
            .map(|(name, _, _)| *name)
            .collect()
    };
    if let [named] = of_kind(Kind::OtherWayOfNamingTheQuery).as_slice() {
        return Some((
            only_one_of(named),
            vec![((*named).to_string(), only_one_of(named))],
        ));
    }
    let areas = of_kind(Kind::Area);
    (areas.len() > 1).then(|| {
        (
            EXACTLY_ONE_AREA.to_string(),
            areas
                .iter()
                .map(|member| ((*member).to_string(), EXACTLY_ONE_AREA.to_string()))
                .collect(),
        )
    })
}

/// The other way of NAMING the query is the only member an id does not admit beside
/// it: a request that sets it is refused on that pair, and a request that sets any
/// of the others is ANSWERED — held, where the member belongs to the area group, to
/// that group's own rule rather than to the id.
///
/// The rows are every non-empty combination of [`companions`], so no row's outcome
/// can come from matching one request's shape.
#[tokio::test]
async fn the_other_way_of_naming_the_query_is_the_only_member_an_id_does_not_admit() {
    let emulator = Emulator::new();
    let (query_id, term) = minted_query(&emulator, QUERY).await;
    let members = companions(&term);

    // The same id with none of them: the request every refusal below asks the
    // caller to fall back to, which this service answers with more places than
    // [`PAGE_SIZE`], so a row that sets the page size has something to cut.
    let answered = emulator
        .post_ok("no-companion", SEARCH_TEXT, &json!({"QueryId": query_id}))
        .await;
    assert!(
        place_ids(&answered).len() > PAGE_SIZE as usize,
        "case no-companion: expected the id alone to resume the query {term:?} with more than \
         {PAGE_SIZE} places, got {answered}"
    );

    // Every non-empty subset of the members, as a bit pattern over [`companions`].
    for pattern in 1..(1u32 << members.len()) {
        let chosen: Vec<&(&str, Value, Kind)> = members
            .iter()
            .enumerate()
            .filter(|(index, _)| pattern & (1 << index) != 0)
            .map(|(_, member)| member)
            .collect();
        let case = chosen
            .iter()
            .map(|(name, _, _)| *name)
            .collect::<Vec<_>>()
            .join("+");

        let mut body = json!({"QueryId": query_id});
        for (_, member, _) in &chosen {
            body = merged(&body, member);
        }
        let call = emulator.post(SEARCH_TEXT, &body).await;
        match expected(&chosen) {
            Some((message, fields)) => {
                assert_refusal(
                    &case,
                    &call,
                    REASON_FIELD_VALIDATION_FAILED,
                    &message,
                    &fields,
                );
            }
            None => {
                assert_success(&case, &call);
                // A page size the request named beside the id sizes the page it
                // asked for, exactly as it does beside a query text.
                if chosen.iter().any(|(name, _, _)| *name == "MaxResults") {
                    let served = items(&call.json()).len();
                    assert_eq!(
                        served, PAGE_SIZE as usize,
                        "case {case}: expected the page the request asked for ({PAGE_SIZE} \
                         places), got {served}"
                    );
                }
            }
        }

        // The same members beside an id this service never issued: a request that
        // also names its query the other way is told both counts, the id last; one
        // that does not is refused on the id it cannot be resumed from.
        let mut unissued = json!({"QueryId": UNISSUED_ID});
        for (_, member, _) in &chosen {
            unissued = merged(&unissued, member);
        }
        let call = emulator.post(SEARCH_TEXT, &unissued).await;
        let case = format!("{case}/unissued-id");
        match expected(&chosen) {
            Some((message, fields)) if message == only_one_of("QueryText") => {
                let mut with_id = fields;
                with_id.push(("QueryId".to_string(), INVALID_ID.to_string()));
                assert_refusal(
                    &case,
                    &call,
                    REASON_FIELD_VALIDATION_FAILED,
                    &message,
                    &with_id,
                );
            }
            _ => {
                assert_member_refusal(&case, &call, "QueryId", INVALID_ID);
                assert_eq!(
                    text(&call.json(), "reason"),
                    REASON_CANNOT_PARSE,
                    "case {case}: expected reason {REASON_CANNOT_PARSE:?}, got {:?}",
                    text(&call.json(), "reason")
                );
            }
        }
    }

    // An id this service never issued, with none of the members: refused on the id
    // alone, so the entries above are the members the request set and nothing else.
    let call = emulator
        .post(SEARCH_TEXT, &json!({"QueryId": UNISSUED_ID}))
        .await;
    assert_member_refusal("unissued-id-alone", &call, "QueryId", INVALID_ID);
    assert_eq!(
        text(&call.json(), "reason"),
        REASON_CANNOT_PARSE,
        "case unissued-id-alone: expected reason {REASON_CANNOT_PARSE:?}, got {:?}",
        text(&call.json(), "reason")
    );
}

/// A row of the page-size table: the `MaxResults` a request sets beside the id, and
/// the rule it is held to.
struct PageSizeRow {
    case: &'static str,
    max_results: i64,
    /// The bound the value breaks, where it breaks one: the `FieldList` names
    /// `MaxResults` and states this. A row inside the modelled range breaks none
    /// and is served a page of that size.
    broken_bound: Option<&'static str>,
}

/// A `MaxResults` beside a `QueryId` sizes the page of the resumed query, and is
/// held to its OWN modelled bounds and to nothing else: "an optional limit for the
/// number of results returned in a single call. Default value: 20"
/// (`SearchTextRequest$MaxResults`, `range 1..100`), which declares no exclusivity
/// with the id. A request that names no limit is served that documented default.
///
/// The rows are each published bound of `SearchTextRequest$MaxResults`, a size
/// between them, and one value past each bound — read against the places the same
/// resumed query answers with at its ceiling, so no expectation is a count typed out
/// by hand.
#[tokio::test]
async fn a_page_size_beside_a_query_id_sizes_the_page_of_the_resumed_query() {
    let emulator = Emulator::new();
    let (query_id, term) = minted_query(&emulator, QUERY).await;
    let resumed = |max_results: Option<i64>| {
        let mut body = json!({"QueryId": query_id});
        if let Some(max_results) = max_results {
            body = merged(&body, &json!({"MaxResults": max_results}));
        }
        body
    };

    // What the resumed query has to serve, read from the operation itself at the
    // ceiling of its own range: every expectation below is bounded by this.
    let available = items(
        &emulator
            .post_ok("at-the-ceiling", SEARCH_TEXT, &resumed(Some(100)))
            .await,
    )
    .len();
    assert!(
        available >= 3,
        "case at-the-ceiling: the resumed query {term:?} must match at least three places for \
         a page size to be observable, got {available}"
    );

    let rows = [
        PageSizeRow {
            case: "below-the-floor",
            max_results: 0,
            broken_bound: Some("'MaxResults' must not be less than 1"),
        },
        PageSizeRow {
            case: "at-the-floor",
            max_results: 1,
            broken_bound: None,
        },
        PageSizeRow {
            case: "between-the-bounds",
            max_results: 2,
            broken_bound: None,
        },
        PageSizeRow {
            // "Default value: 20" (`SearchTextRequest$MaxResults`).
            case: "at-the-documented-default",
            max_results: 20,
            broken_bound: None,
        },
        PageSizeRow {
            case: "at-the-ceiling",
            max_results: 100,
            broken_bound: None,
        },
        PageSizeRow {
            case: "above-the-ceiling",
            max_results: 101,
            broken_bound: Some("'MaxResults' must not be greater than 100"),
        },
    ];

    for row in rows {
        let call = emulator.post(SEARCH_TEXT, &resumed(Some(row.max_results))).await;
        match row.broken_bound {
            Some(rule) => assert_member_refusal(row.case, &call, "MaxResults", rule),
            None => {
                assert_success(row.case, &call);
                let served = items(&call.json()).len();
                let wanted = (row.max_results as usize).min(available);
                assert_eq!(
                    served, wanted,
                    "case {}: expected {wanted} of the {available} places the resumed query \
                     matches for MaxResults {}, got {served}",
                    row.case, row.max_results
                );
            }
        }
    }

    // No limit at all: the documented default, which is what bounds the page when
    // the request names no size — and the id carries no size to supply. The rows
    // above that ask for one and two places carry the evidence that a size the
    // request names is READ; this row bounds the default against the matches the
    // same query has.
    let default_page = emulator
        .post_ok("no-page-size", SEARCH_TEXT, &resumed(None))
        .await;
    assert_eq!(
        items(&default_page).len(),
        available.min(20),
        "case no-page-size: expected the documented default of 20 over {available} matches, \
         got {default_page}"
    );
}
