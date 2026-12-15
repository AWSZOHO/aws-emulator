// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the rules a route key's resource PATH is held to, over both of
//! a route's writers and read back through the api's own readers.
//!
//! Three rules, each asserted over a table rather than over one request:
//!
//! * **Every part of the path is a path part.** A part is either a literal segment or a path
//!   variable, as the expression the service publishes in its own refusal states
//!   (`ROUTE_KEY_PATH_PART_PATTERN`), so a part that is neither — an empty variable, an
//!   empty part, a brace that does not wrap the whole part — makes the request "not valid,
//!   for example, the input is incomplete or incorrect": `BadRequestException` (400,
//!   `smithy_query(query="operation", operation="CreateRoute")`), with nothing persisted.
//! * **A variable NAME is declared at one position only.** A path that bound one name at two
//!   positions would have to carry two values under it, so such a key is refused with the
//!   same 400, naming the repeated variable.
//! * **Everything the expression admits is accepted**, including a variable name carrying
//!   `.`, `:`, `-` or `_`: the key is created (201) and reported back as written, by
//!   `GetRoute` and in the `GetRoutes` listing, so a refused sibling leaves the api holding
//!   exactly the keys it took.
//!
//! Each refusal's sentence is also spelled out as a literal, asserted on the response a
//! client reads, so its wording is pinned to what the service sends.
//!
//! The rows span what the rules generalise over: the character class and the shape of a part
//! (a dotted, colonned, dashed, underscored and plain variable name, a greedy variable, a
//! literal carrying the same punctuation, an empty variable, an empty part, an unbalanced
//! brace, a non-ASCII letter), where a repeated name sits in the path, and which writer the
//! key reaches the store through. The recorded cases that filed the issue — `GET
//! /shelves/{id}/books/{id}`, `GET /shelves/{}` and `GET /shelves/{shelf.id}` — are ONE row
//! each.

use serde_json::{json, Value};
use service_com_amazonaws_apigatewayv2_apigatewayv2::state::{
    invalid_route_key_path_parts_message, reused_route_key_variable_message,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, call_reading_headers, emulator, error_code};

/// Create one HTTP api and answer its `ApiId`.
async fn create_api(emulator: &MultiServiceRouter, case: &str, name: &str) -> String {
    let (status, created) = call(
        emulator,
        "POST",
        "/v2/apis",
        Some(json!({ "name": name, "protocolType": "HTTP" })),
    )
    .await;
    assert_eq!(
        status, 201,
        "case {case:?}: expected 201 from CreateApi, got {status} {created}"
    );
    as_str(&created, "apiId")
}

/// Send one `CreateRoute` and answer `(status, headers, body)`.
async fn create_route(
    emulator: &MultiServiceRouter,
    api_id: &str,
    route_key: &str,
) -> (u16, http::HeaderMap, Value) {
    call_reading_headers(
        emulator,
        "POST",
        &format!("/v2/apis/{api_id}/routes"),
        Some(json!({ "routeKey": route_key })),
    )
    .await
}

/// The route keys the api holds, in the order `GetRoutes` lists them.
async fn route_keys(emulator: &MultiServiceRouter, api_id: &str) -> Vec<String> {
    let (status, listed) = call(emulator, "GET", &format!("/v2/apis/{api_id}/routes"), None).await;
    assert_eq!(
        status, 200,
        "expected 200 from GetRoutes, got {status} {listed}"
    );
    listed["items"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|route| as_str(route, "routeKey"))
        .collect()
}

/// What the service answers a `CreateRoute` carrying the row's route key.
enum Expected {
    /// `201`, with the key stored and reported back exactly as written.
    Created,
    /// `400 BadRequestException`, with this sentence and nothing stored.
    InvalidPathParts,
    /// `400 BadRequestException` naming the variable the path declares twice.
    ReusedVariable(&'static str),
}

impl Expected {
    /// The sentence a refused row carries, or `None` for a row that is created.
    fn message(&self) -> Option<String> {
        match self {
            Self::Created => None,
            Self::InvalidPathParts => Some(invalid_route_key_path_parts_message()),
            Self::ReusedVariable(name) => Some(reused_route_key_variable_message(name)),
        }
    }
}

/// One row of the path-part table: the key a request asks for and what it is answered.
struct PathRow {
    case: &'static str,
    route_key: &'static str,
    expected: Expected,
}

/// The table. Each row is weighed on an api of its own, so what a row is answered depends on
/// the key alone and not on what an earlier row left behind.
fn path_rows() -> Vec<PathRow> {
    vec![
        PathRow {
            case: "a dotted variable name, which the published expression admits",
            route_key: "GET /shelves/{shelf.id}",
            expected: Expected::Created,
        },
        PathRow {
            case: "dotted variable names at two positions",
            route_key: "GET /shelves/{shelf.id}/books/{book.id}",
            expected: Expected::Created,
        },
        PathRow {
            case: "a colonned variable name",
            route_key: "GET /shelves/{shelf:id}",
            expected: Expected::Created,
        },
        PathRow {
            case: "a dashed and an underscored variable name",
            route_key: "GET /shelves/{shelf-id}/books/{book_id}",
            expected: Expected::Created,
        },
        PathRow {
            case: "literals carrying the punctuation the expression lists",
            route_key: "GET /a.b/c-d/e_f/g:h",
            expected: Expected::Created,
        },
        PathRow {
            case: "a greedy variable whose name is dotted",
            route_key: "ANY /shelves/{shelf.rest+}",
            expected: Expected::Created,
        },
        PathRow {
            case: "the root path, which names no part at all",
            route_key: "POST /",
            expected: Expected::Created,
        },
        PathRow {
            case: "an empty variable, which is neither a literal nor a variable",
            route_key: "GET /shelves/{}",
            expected: Expected::InvalidPathParts,
        },
        PathRow {
            case: "an empty part between two separators",
            route_key: "GET /shelves//books",
            expected: Expected::InvalidPathParts,
        },
        PathRow {
            case: "a trailing separator, which opens an empty part",
            route_key: "GET /shelves/",
            expected: Expected::InvalidPathParts,
        },
        PathRow {
            case: "an unclosed brace",
            route_key: "GET /shelves/{id",
            expected: Expected::InvalidPathParts,
        },
        PathRow {
            case: "a brace that does not wrap the whole part",
            route_key: "GET /shelves/{id}s",
            expected: Expected::InvalidPathParts,
        },
        PathRow {
            case: "a non-ASCII letter in a variable name",
            route_key: "GET /shelves/{caf\u{e9}}",
            expected: Expected::InvalidPathParts,
        },
        PathRow {
            case: "a character neither alternative of the expression lists",
            route_key: "GET /shelves/a%b",
            expected: Expected::InvalidPathParts,
        },
        PathRow {
            case: "one variable name at two positions",
            route_key: "GET /shelves/{id}/books/{id}",
            expected: Expected::ReusedVariable("id"),
        },
        PathRow {
            case: "one variable name at two adjacent positions",
            route_key: "GET /{id}/{id}",
            expected: Expected::ReusedVariable("id"),
        },
        PathRow {
            case: "a repeat two positions apart, with another variable between",
            route_key: "GET /a/{x}/b/{y}/c/{x}",
            expected: Expected::ReusedVariable("x"),
        },
        PathRow {
            case: "a dotted name repeated",
            route_key: "GET /shelves/{shelf.id}/books/{shelf.id}",
            expected: Expected::ReusedVariable("shelf.id"),
        },
        PathRow {
            case: "the greedy marker is not part of the name, so this repeats one",
            route_key: "GET /shelves/{id}/books/{id+}",
            expected: Expected::ReusedVariable("id"),
        },
        PathRow {
            case: "a repeated LITERAL binds nothing, so it is no repeat",
            route_key: "GET /shelves/shelves/{id}",
            expected: Expected::Created,
        },
    ]
}

#[tokio::test]
async fn a_route_keys_path_parts_are_weighed_against_the_published_expression() {
    let emulator = emulator();

    for (index, row) in path_rows().into_iter().enumerate() {
        let api_id = create_api(&emulator, row.case, &format!("path-parts-{index}")).await;
        let (status, headers, body) = create_route(&emulator, &api_id, row.route_key).await;
        let error_type = headers
            .get("x-amzn-errortype")
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string();

        match row.expected.message() {
            None => {
                assert_eq!(
                    status, 201,
                    "case {:?}: expected 201 for {:?}, got {status} {body}",
                    row.case, row.route_key
                );
                // The response is read out of the store, so the key it reports is the key a
                // later reader reports: assert both.
                assert_eq!(
                    as_str(&body, "routeKey"),
                    row.route_key,
                    "case {:?}: expected the key reported as written, got {body}",
                    row.case
                );
                let route_id = as_str(&body, "routeId");
                let (status, fetched) = call(
                    &emulator,
                    "GET",
                    &format!("/v2/apis/{api_id}/routes/{route_id}"),
                    None,
                )
                .await;
                assert_eq!(
                    status, 200,
                    "case {:?}: expected 200 from GetRoute, got {status} {fetched}",
                    row.case
                );
                assert_eq!(
                    as_str(&fetched, "routeKey"),
                    row.route_key,
                    "case {:?}: expected GetRoute to report the key as written, got {fetched}",
                    row.case
                );
                assert_eq!(
                    route_keys(&emulator, &api_id).await,
                    vec![row.route_key.to_string()],
                    "case {:?}: expected the api to list exactly the created key",
                    row.case
                );
            }
            Some(message) => {
                assert_eq!(
                    status, 400,
                    "case {:?}: expected 400 for {:?}, got {status} {body}",
                    row.case, row.route_key
                );
                assert_eq!(
                    error_code(&body),
                    "BadRequestException",
                    "case {:?}: expected BadRequestException, got {body}",
                    row.case
                );
                assert_eq!(
                    error_type, "BadRequestException",
                    "case {:?}: expected the error type header to name the error, got \
                     {error_type:?}",
                    row.case
                );
                assert_eq!(
                    as_str(&body, "message"),
                    message,
                    "case {:?}: wrong refusal sentence, got {body}",
                    row.case
                );
                assert!(
                    route_keys(&emulator, &api_id).await.is_empty(),
                    "case {:?}: a refused CreateRoute must store no route, got {:?}",
                    row.case,
                    route_keys(&emulator, &api_id).await
                );
            }
        }
    }
}

#[tokio::test]
async fn a_patch_onto_a_key_outside_the_expression_is_refused_and_changes_nothing() {
    let emulator = emulator();

    // The same rules hold for the OTHER writer of a route key: `UpdateRoute`. One route to
    // patch, and one refused key of each class.
    let api_id = create_api(&emulator, "the patched api", "path-parts-patch").await;
    let (status, _, created) = create_route(&emulator, &api_id, "GET /shelves/{shelf.id}").await;
    assert_eq!(
        status, 201,
        "expected 201 creating the route to patch, got {status} {created}"
    );
    let route_id = as_str(&created, "routeId");

    let rows = [
        (
            "an empty variable",
            "GET /shelves/{}",
            invalid_route_key_path_parts_message(),
        ),
        (
            "one variable name at two positions",
            "GET /shelves/{id}/books/{id}",
            reused_route_key_variable_message("id"),
        ),
    ];
    for (case, route_key, message) in rows {
        let (status, body) = call(
            &emulator,
            "PATCH",
            &format!("/v2/apis/{api_id}/routes/{route_id}"),
            Some(json!({ "routeKey": route_key })),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 from UpdateRoute, got {status} {body}"
        );
        assert_eq!(
            error_code(&body),
            "BadRequestException",
            "case {case:?}: expected BadRequestException, got {body}"
        );
        assert_eq!(
            as_str(&body, "message"),
            message,
            "case {case:?}: wrong refusal sentence, got {body}"
        );
        let (status, fetched) = call(
            &emulator,
            "GET",
            &format!("/v2/apis/{api_id}/routes/{route_id}"),
            None,
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from GetRoute, got {status} {fetched}"
        );
        assert_eq!(
            fetched, created,
            "case {case:?}: a refused UpdateRoute must leave the record as it was"
        );
    }
}

#[tokio::test]
async fn the_refusals_are_worded_on_the_wire_as_the_service_words_them() {
    let emulator = emulator();

    // The sentences SPELLED OUT, asserted on the response a client reads rather than through
    // the builders the handler calls: the fixed text of each, with the one variable part of
    // the reused-variable sentence being the name this request wrote.
    let api_id = create_api(&emulator, "the api under test", "path-parts-wording").await;
    let rows = [
        (
            "GET /shelves/{}",
            "One or more path parts appear to be invalid. Parts are validated against this \
             regular expression: ^(\\{[\\w.:-]+\\+?\\}|[a-zA-Z0-9.:_-]+)$",
        ),
        (
            "GET /shelves/{id}/books/{id}",
            "Route key's path should not reuse the same variable {id}",
        ),
        (
            "GET /a/{shelf.id}/b/{shelf.id}",
            "Route key's path should not reuse the same variable {shelf.id}",
        ),
    ];
    for (route_key, sentence) in rows {
        let (status, _, body) = create_route(&emulator, &api_id, route_key).await;
        assert_eq!(
            status, 400,
            "case {route_key:?}: expected 400, got {status} {body}"
        );
        assert_eq!(
            as_str(&body, "message"),
            sentence,
            "case {route_key:?}: expected {sentence:?}, got {body}"
        );
    }
}

#[tokio::test]
async fn an_api_holds_exactly_the_keys_its_path_rules_admitted() {
    let emulator = emulator();

    // The rules weighed in sequence on ONE api, which is what a client building an api does:
    // the two keys outside them are refused and store nothing, so the keys the api lists are
    // the keys it took — a refused key leaves no route behind, and an admitted one is never
    // blocked by a route a refused key would have left, nor by a key of another length.
    let api_id = create_api(&emulator, "the api under test", "path-parts-sequence").await;
    let rows: [(&str, u16); 4] = [
        ("GET /shelves/{id}/books/{id}", 400),
        ("GET /shelves/{}", 400),
        ("GET /shelves/{shelf.id}", 201),
        ("GET /shelves/{shelfId}/books/{bookId}", 201),
    ];
    for (route_key, expected_status) in rows {
        let (status, _, body) = create_route(&emulator, &api_id, route_key).await;
        assert_eq!(
            status, expected_status,
            "case {route_key:?}: expected {expected_status}, got {status} {body}"
        );
    }

    // The listing is ordered by the ids the service minted, which this rule says nothing
    // about, so the assertion is on the SET of keys the api holds.
    let mut listed = route_keys(&emulator, &api_id).await;
    listed.sort();
    assert_eq!(
        listed,
        vec![
            "GET /shelves/{shelf.id}".to_string(),
            "GET /shelves/{shelfId}/books/{bookId}".to_string(),
        ],
        "expected the api to list exactly the two admitted keys, got {listed:?}"
    );
}
