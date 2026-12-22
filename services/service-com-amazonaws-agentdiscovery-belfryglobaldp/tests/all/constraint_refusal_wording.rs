// SPDX-License-Identifier: CC0-1.0

//! How this service words a request a MODELLED input constraint refused, before any handler
//! ran.
//!
//! The constraints are the ones the model declares on `SearchPublicRecordsRequest`
//! (`smithy_query(query="closure", operation="SearchPublicRecords")`): `maxResults` is
//! `@range{min:1,max:100}`, `nextToken` is `@length{min:1,max:2048}` and `searchQuery` — the
//! member the wire carries as `query` — is `@length{min:0,max:1024}`. A value outside
//! one of them is answered with a 400 `ValidationException`, and the sentence it carries is
//! part of the contract for that error class: the envelope counts the violations, and each
//! clause names the MEMBER PATH and the CONSTRAINT that member violated — never the value
//! the caller sent.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the emulator serves on
//! its socket.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_agentdiscovery_belfryglobaldp::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::public_record_search::search;

/// `SearchPublicRecordsRequest$maxResults` is `@range{min:1,max:100}`.
const PAGE_SIZE_BOUNDS: (i64, i64) = (1, 100);

/// `SearchPublicRecordsRequest$nextToken` is `@length{min:1,max:2048}`.
const TOKEN_LENGTH_BOUNDS: (i64, i64) = (1, 2048);

/// `SearchPublicRecordsRequest$searchQuery` is `@length{min:0,max:1024}`. A refusal names it
/// by its MEMBER name, which is the path the constraint walk reports.
const QUERY_LENGTH_BOUNDS: (i64, i64) = (0, 1024);

/// The member name a refusal of the free-text query names, which is the modelled member and
/// not the `query` the wire carries it as.
const QUERY_MEMBER: &str = "searchQuery";

/// A router serving this service: whether a request's value is inside a modelled bound never
/// depends on what the index holds.
fn router() -> MultiServiceRouter {
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::new(engine::InMemoryEngine::new())));
    router
}

/// The whole message a request with ONE refused value carries.
fn one_error(clause: String) -> String {
    format!("1 validation error detected: {clause}")
}

/// The clause a value above `member`'s numeric maximum states.
fn above_max_value(member: &str, max: i64) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must have value less than \
         or equal to {max}"
    )
}

/// The clause a value below `member`'s numeric minimum states.
fn below_min_value(member: &str, min: i64) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must have value greater \
         than or equal to {min}"
    )
}

/// The clause a value longer than `member`'s maximum length states.
fn above_max_length(member: &str, max: i64) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must have length less than \
         or equal to {max}"
    )
}

/// The clause a value shorter than `member`'s minimum length states.
fn below_min_length(member: &str, min: i64) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must have length greater \
         than or equal to {min}"
    )
}

/// A value outside a modelled bound is refused with the member path and the constraint, and
/// with no rendering of the value — whichever member, whichever bound and however far
/// outside it the value sits.
#[tokio::test]
async fn a_value_outside_a_modelled_bound_is_refused_by_member_and_constraint() {
    let (min_page, max_page) = PAGE_SIZE_BOUNDS;
    let (min_token, max_token) = TOKEN_LENGTH_BOUNDS;
    let (_, max_query) = QUERY_LENGTH_BOUNDS;
    let cases: Vec<(&str, Value, String)> = vec![
        (
            "maxResults one past the modelled maximum",
            json!({ "maxResults": max_page + 1 }),
            one_error(above_max_value("maxResults", max_page)),
        ),
        (
            "maxResults far past the modelled maximum",
            json!({ "maxResults": max_page * 1000 }),
            one_error(above_max_value("maxResults", max_page)),
        ),
        (
            "maxResults one short of the modelled minimum",
            json!({ "maxResults": min_page - 1 }),
            one_error(below_min_value("maxResults", min_page)),
        ),
        (
            "a negative maxResults",
            json!({ "maxResults": -5 }),
            one_error(below_min_value("maxResults", min_page)),
        ),
        (
            "nextToken one character past the modelled maximum",
            json!({ "nextToken": "t".repeat(usize::try_from(max_token).unwrap() + 1) }),
            one_error(above_max_length("nextToken", max_token)),
        ),
        (
            "an empty nextToken, one character short of the modelled minimum",
            json!({ "nextToken": "" }),
            one_error(below_min_length("nextToken", min_token)),
        ),
        (
            "a query one character past the modelled maximum",
            json!({ "query": "q".repeat(usize::try_from(max_query).unwrap() + 1) }),
            one_error(above_max_length(QUERY_MEMBER, max_query)),
        ),
    ];

    let router = router();
    for (case, body, message) in cases {
        let (status, response) = search(&router, &body).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400, got {status}: {response}"
        );
        assert!(
            response["__type"]
                .as_str()
                .is_some_and(|code| code.contains("ValidationException")),
            "case {case:?}: expected a ValidationException, got {response}"
        );
        assert_eq!(
            response["message"].as_str(),
            Some(message.as_str()),
            "case {case:?}: expected the message {message:?}, got {response}"
        );
    }
}

/// Two refused values in one request are stated as two clauses under the plural envelope,
/// so the count the envelope names is the count of the violations and not a constant.
#[tokio::test]
async fn two_refused_values_are_stated_as_two_clauses() {
    let (_, max_page) = PAGE_SIZE_BOUNDS;
    let (min_token, _) = TOKEN_LENGTH_BOUNDS;
    let router = router();
    let (status, response) = search(
        &router,
        &json!({ "maxResults": max_page + 1, "nextToken": "" }),
    )
    .await;
    assert_eq!(status, 400, "expected 400, got {status}: {response}");
    let stated = response["message"].as_str().unwrap_or_default();
    assert!(
        stated.starts_with("2 validation errors detected: "),
        "expected the plural envelope over two clauses, got {response}"
    );
    for clause in [
        above_max_value("maxResults", max_page),
        below_min_length("nextToken", min_token),
    ] {
        assert!(
            stated.contains(&clause),
            "expected the clause {clause:?}, got {response}"
        );
    }
}

/// A value AT either end of a modelled bound is admitted: the bounds are inclusive, so the
/// refusal wording above is only ever the answer to a value genuinely outside them.
#[tokio::test]
async fn a_value_at_a_modelled_bound_is_admitted() {
    let (min_page, max_page) = PAGE_SIZE_BOUNDS;
    let (min_query, max_query) = QUERY_LENGTH_BOUNDS;
    let cases: Vec<(String, Value)> = vec![
        (
            format!("maxResults={min_page}"),
            json!({ "maxResults": min_page }),
        ),
        (
            format!("maxResults={max_page}"),
            json!({ "maxResults": max_page }),
        ),
        (
            format!("a query of {max_query} characters"),
            json!({ "query": "q".repeat(usize::try_from(max_query).unwrap()) }),
        ),
        (
            format!("a query of {min_query} characters"),
            json!({ "query": "" }),
        ),
    ];

    let router = router();
    for (case, body) in cases {
        let (status, response) = search(&router, &body).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status}: {response}"
        );
        assert!(
            response["records"].is_array(),
            "case {case:?}: a search answers the required records member, got {response}"
        );
    }
}
