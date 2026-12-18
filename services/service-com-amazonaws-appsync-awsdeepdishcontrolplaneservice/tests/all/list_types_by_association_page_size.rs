// SPDX-License-Identifier: CC0-1.0

//! The page size `ListTypesByAssociation` is asked for, end to end over HTTP, when the
//! value is past the range its shape declares.
//!
//! The rule asserted here is stated over a CLASS of requests rather than over the one that
//! exposed the defect: the type listing reached through a source-API association screens
//! NEITHER of its query members, so a `maxResults` past the `@range` 0..25 that `MaxResults`
//! declares (`smithy_query(query="shape", shape="MaxResults")`) is not refused — the page is
//! served with the types the association's SOURCE API holds, which for a size past that
//! collection is all of them, and the cursor still closes the walk. The model is stricter
//! than the recorded service for this operation's query members; what bounds the page is the
//! collection and the size together.
//!
//! The other half of the rule: every OTHER listing of this service does screen its page
//! size, so the refusal is not switched off service-wide. `ListTypes` — the same types,
//! addressed through the API itself — `ListDataSources` and `ListGraphqlApis` still answer a
//! size past the ceiling with the service's `BadRequestException` and the sentence it states
//! that limit's range in.
//!
//! The rows span what the rule generalises over: the SIZE asked for — unspecified, one, the
//! published ceiling, one past it and far past it — and, for the refusing listings, each
//! published bound and one past each.
//!
//! Every assertion goes through the router the production emulator mounts. The harness
//! (`router`, `call`, `create_api`, `create_type` and the association pair) is the sibling
//! suites' own, reused rather than copied.

use serde_json::Value;
use service_com_amazonaws_appsync_awsdeepdishcontrolplaneservice::state;
use smithy_server_runtime::MultiServiceRouter;

use super::graphql_api_lifecycle::router;
use super::graphql_types::{call, create_api, create_type, Answer};
use super::source_api_association::create_pair;
use super::type_listing::associate;

/// `MaxResults`'s published bounds. Source: `smithy_query(query="shape",
/// shape="MaxResults")` — `@range` min 0, max 25, default 0 ("unspecified").
const MAX_RESULTS_MIN: i64 = 0;
const MAX_RESULTS_MAX: i64 = 25;

/// The sentence this service states a page size outside those bounds in, on the listings
/// that state one. Written out here rather than read off the service's own constant, so a
/// change of wording is caught rather than followed.
const PAGE_SIZE_SENTENCE: &str =
    "maxResults must be greater than 0 and less than or equal to 25.";

/// The status and error shape such a refusal carries.
const BAD_REQUEST: (u16, &str) = (400, "BadRequestException");

/// The types the source API of this suite holds, in the order they are created: enough of
/// them that a page size of one cuts the listing and a size past the ceiling cannot.
const HELD: &[&str] = &[
    "type Gadget { id: ID! }",
    "type Query { getGadget: Gadget }",
    "enum Shelf { NEW OLD }",
];

/// The names [`HELD`] declares, in the same order.
const HELD_NAMES: &[&str] = &["Gadget", "Query", "Shelf"];

/// Walk a `ListTypesByAssociation` listing from the first page with `max_results` per page
/// and return every type name reported, in the order the pages reported them.
async fn walk(
    router: &MultiServiceRouter,
    merged_api_identifier: &str,
    association_id: &str,
    max_results: Option<i64>,
    case: &str,
) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut next_token: Option<String> = None;
    // One page per type held, plus the page that closes the walk: a cursor needing more
    // than that is not resuming.
    for page in 0..=HELD.len() + 1 {
        let mut query = format!("format={}", state::SDL_FORMAT);
        if let Some(size) = max_results {
            query.push_str(&format!("&maxResults={size}"));
        }
        if let Some(token) = next_token.as_deref() {
            query.push_str(&format!("&nextToken={token}"));
        }
        let answer = call(
            router,
            "GET",
            &format!(
                "/v1/mergedApis/{merged_api_identifier}/sourceApiAssociations/\
                 {association_id}/types?{query}"
            ),
            None,
        )
        .await;
        assert_eq!(
            answer.status, 200,
            "case {case} page {page}: expected the page served, got {answer:?}"
        );
        let reported: Vec<Value> = answer.body["types"].as_array().cloned().unwrap_or_default();
        names.extend(
            reported
                .iter()
                .map(|type_| type_["name"].as_str().unwrap_or_default().to_string()),
        );
        match answer.body["nextToken"].as_str() {
            Some(token) => next_token = Some(token.to_string()),
            None => return names,
        }
    }
    panic!("case {case}: the cursor never closed the walk after {names:?}")
}

/// RULE: a page size past the declared ceiling is served, and the listing answers the
/// source API's types whatever the size asked for.
#[tokio::test]
async fn a_page_size_past_the_declared_ceiling_is_served() {
    let router = router();
    let (source, merged) = create_pair(&router, "types-by-association-page-size").await;
    let association_id = associate(&router, &source.id, &merged.id).await;
    for definition in HELD {
        let created = create_type(&router, &source.id, definition, state::SDL_FORMAT).await;
        assert_eq!(
            created.status, 200,
            "case seed {definition:?}: expected CreateType 200, got {created:?}"
        );
    }

    for (class, size) in [
        ("unspecified", None),
        ("the floor the range declares", Some(MAX_RESULTS_MIN)),
        ("one item per page", Some(1)),
        ("the published ceiling", Some(MAX_RESULTS_MAX)),
        ("one past the published ceiling", Some(MAX_RESULTS_MAX + 1)),
        ("far past the published ceiling", Some(1_000)),
    ] {
        let case = format!("maxResults {size:?} ({class})");
        let names = walk(&router, &merged.id, &association_id, size, &case).await;
        assert_eq!(
            names, HELD_NAMES,
            "case {case}: expected the source API's types in order, got {names:?}"
        );
    }
}

/// RULE's other half: the listings that DO screen their page size still refuse one past the
/// ceiling, in the sentence the service states that limit's range in.
#[tokio::test]
async fn the_listings_that_screen_their_page_size_still_refuse_one_past_the_ceiling() {
    let router = router();
    let api_id = create_api(&router, "page-size-screened-listings").await;
    let created = create_type(&router, &api_id, HELD[0], state::SDL_FORMAT).await;
    assert_eq!(
        created.status, 200,
        "case seed a type: expected CreateType 200, got {created:?}"
    );

    for (operation, base) in [
        ("ListTypes", format!("/v1/apis/{api_id}/types?format=SDL&")),
        ("ListDataSources", format!("/v1/apis/{api_id}/datasources?")),
        ("ListGraphqlApis", "/v1/apis?".to_string()),
    ] {
        // Each published bound is accepted and one past each is refused.
        for value in [
            MAX_RESULTS_MIN,
            MAX_RESULTS_MAX,
            MAX_RESULTS_MIN - 1,
            MAX_RESULTS_MAX + 1,
        ] {
            let case = format!("{operation} with maxResults {value}");
            let answer: Answer = call(
                &router,
                "GET",
                &format!("{base}maxResults={value}"),
                None,
            )
            .await;
            if (MAX_RESULTS_MIN..=MAX_RESULTS_MAX).contains(&value) {
                assert_eq!(
                    answer.status, 200,
                    "case {case}: expected a published bound to be served, got {answer:?}"
                );
                continue;
            }
            assert_eq!(
                (
                    answer.status,
                    answer.error_type.as_str(),
                    answer.body["message"].as_str().unwrap_or_default()
                ),
                (BAD_REQUEST.0, BAD_REQUEST.1, PAGE_SIZE_SENTENCE),
                "case {case}: expected {} {} {PAGE_SIZE_SENTENCE:?}, got {answer:?}",
                BAD_REQUEST.0,
                BAD_REQUEST.1
            );
        }
    }
}
