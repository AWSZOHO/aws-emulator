// SPDX-License-Identifier: CC0-1.0

//! `ListProductRestEndpointPages` REPORTS THE PAGES OF ONE PORTAL PRODUCT.
//!
//! The rules these cases assert:
//!
//! > A listing reports the product REST endpoint pages of the portal product the URI names,
//! > OLDEST FIRST, each as the modelled `ProductRestEndpointPageSummaryNoBody` — "a summary of
//! > a product REST endpoint page, without providing the page content": the same values
//! > `GetProductRestEndpointPage` reports for that page, minus its content, with the endpoint
//! > and the operation name that NAME the endpoint kept.
//! > The page is bounded server-side and resumed through an opaque `NextToken`, so a walk
//! > reports every page of the product exactly once; a `MaxResults` that is no page size and a
//! > position this reader did not issue are refused rather than interpreted. A listing REPORTS
//! > the pages that resolve under the identifier its path names and never takes that product's
//! > record as a precondition, so a product holding no page, a product id that resolves to
//! > nothing and an owner account whose products this one does not hold all answer the modelled
//! > 200 with an empty `items` and nothing to resume.
//!
//! The rows vary what the rules generalise over: how many pages the product holds, the page
//! size the request asks for (one, several, exactly the collection, more than it), the try-it
//! state and the endpoint each page documents, whose product is addressed, the form of a
//! product id that resolves to nothing, and the forms a
//! `MaxResults` or a `NextToken` the service never issued can arrive in.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, carries_nothing, emulator_with_rest_apis, error_code};
use crate::product_rest_endpoint_page_lifecycle::{held_endpoint, pages_of, product};

/// How many pages the product under test holds: enough that a page size of one, of several and
/// of the whole collection are three different walks, and small enough to stay cheap.
const PAGES: usize = 5;

/// Create `count` pages under one fresh portal product and answer the product's id together
/// with the page ids in the order they were created.
///
/// Every page documents an endpoint of ONE REST API the account really holds (a write naming an
/// endpoint it does not have is refused), each on a path of its own, so the pages are distinct
/// records of one collection. The try-it state alternates, so a summary's `TryItState` is a
/// value read off the record rather than one constant.
async fn product_with_pages(
    emulator: &MultiServiceRouter,
    name: &str,
    count: usize,
) -> (String, Vec<String>) {
    let product_id = product(emulator, name).await;
    let collection = pages_of(&product_id);
    let held = held_endpoint(
        emulator,
        &json!({
            "restApiId": "listing001",
            "stage": "prod",
            "method": "GET",
            "path": "/"
        }),
    )
    .await;

    let mut created = Vec::new();
    for index in 0..count {
        let mut parts = held.parts.clone();
        parts["path"] = json!(format!("/orders/{index}"));
        let try_it_state = if index % 2 == 0 { "DISABLED" } else { "ENABLED" };
        let (status, page) = call(
            emulator,
            "POST",
            &collection,
            Some(json!({
                "restEndpointIdentifier": { "identifierParts": parts },
                "tryItState": try_it_state
            })),
        )
        .await;
        assert_eq!(
            status, 201,
            "page {index}: expected 201 from CreateProductRestEndpointPage, got {status} {page}"
        );
        created.push(as_str(&page, "productRestEndpointPageId"));
    }
    (product_id, created)
}

/// The `items` of a listing, asserted to have been reported at all.
fn items(case: &str, body: &Value) -> Vec<Value> {
    body.get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: expected a listing to report items, got {body}"))
}

/// The `productRestEndpointPageId` of each listed summary, in the order they were reported.
fn listed_ids(case: &str, body: &Value) -> Vec<String> {
    items(case, body)
        .iter()
        .map(|item| {
            item.get("productRestEndpointPageId")
                .and_then(Value::as_str)
                .unwrap_or_else(|| {
                    panic!("case {case:?}: every summary names its page, got {item}")
                })
                .to_string()
        })
        .collect()
}

#[tokio::test]
async fn a_products_pages_are_listed_oldest_first_as_the_page_reader_reports_them() {
    let emulator = emulator_with_rest_apis();
    let (product_id, created) = product_with_pages(&emulator, "Listed pages", PAGES).await;
    let collection = pages_of(&product_id);
    let case = "the whole collection";

    let (status, listed) = call(&emulator, "GET", &collection, None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListProductRestEndpointPages, got {status} {listed}"
    );
    assert_eq!(
        listed_ids(case, &listed),
        created,
        "case {case:?}: expected the pages in the order the account created them, got {listed}"
    );
    assert!(
        carries_nothing(&listed, "nextToken"),
        "case {case:?}: a listing that reported the whole collection has nothing to resume, \
         got {listed}"
    );

    // Each summary is the page the single-page reader reports, without its content: the
    // members it shares carry the same values, and the page's body travels in neither the
    // summary's own member nor a nested display content.
    for (index, item) in items(case, &listed).iter().enumerate() {
        let page_id = &created[index];
        let (status, read) = call(&emulator, "GET", &format!("{collection}/{page_id}"), None).await;
        assert_eq!(
            status, 200,
            "page {page_id}: expected 200 from GetProductRestEndpointPage, got {status} {read}"
        );
        for member in [
            "productRestEndpointPageId",
            "productRestEndpointPageArn",
            "lastModified",
            "restEndpointIdentifier",
            "status",
            "tryItState",
        ] {
            assert_eq!(
                item.get(member),
                read.get(member),
                "page {page_id}: expected the summary's {member} to be the one \
                 GetProductRestEndpointPage reports, got {item} against {read}"
            );
        }
        // The two content members a summary keeps are the ones that NAME the endpoint.
        assert_eq!(
            item.get("endpoint"),
            read.pointer("/displayContent/endpoint"),
            "page {page_id}: expected the summary's endpoint to be the page's, got {item} \
             against {read}"
        );
        assert_eq!(
            item.get("operationName").and_then(Value::as_str),
            read.pointer("/displayContent/operationName")
                .and_then(Value::as_str),
            "page {page_id}: expected the summary's operation name to be the page's, got \
             {item} against {read}"
        );
        for absent in ["displayContent", "body", "rawDisplayContent"] {
            assert!(
                carries_nothing(item, absent),
                "page {page_id}: a summary carries no page content, got {absent} in {item}"
            );
        }
    }
}

#[tokio::test]
async fn a_walk_resumed_by_its_own_token_reports_every_page_once() {
    let emulator = emulator_with_rest_apis();
    let (product_id, created) = product_with_pages(&emulator, "Paged pages", PAGES).await;
    let collection = pages_of(&product_id);

    // The page sizes span one page per call, several per call, exactly the collection and more
    // than it — the last two being the walks that must end without a token.
    for max_results in [1_usize, 2, PAGES, PAGES + 1] {
        let case = format!("maxResults={max_results}");
        let mut seen: Vec<String> = Vec::new();
        let mut next_token: Option<String> = None;
        loop {
            let mut uri = format!("{collection}?maxResults={max_results}");
            if let Some(token) = next_token.as_deref() {
                uri.push_str(&format!("&nextToken={token}"));
            }
            let (status, body) = call(&emulator, "GET", &uri, None).await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected 200 from ListProductRestEndpointPages, got {status} \
                 {body}"
            );
            let page = listed_ids(&case, &body);
            assert!(
                page.len() <= max_results,
                "case {case:?}: expected at most {max_results} summaries, got {}",
                page.len()
            );
            seen.extend(page);
            match body.get("nextToken").and_then(Value::as_str) {
                Some(token) => next_token = Some(token.to_string()),
                None => break,
            }
        }
        assert_eq!(
            seen, created,
            "case {case:?}: expected every page exactly once in creation order, got {seen:?}"
        );
    }
}

#[tokio::test]
async fn a_listing_refuses_a_page_size_or_a_position_it_did_not_issue() {
    let emulator = emulator_with_rest_apis();
    let (product_id, _) = product_with_pages(&emulator, "Refusing pages", 2).await;
    let collection = pages_of(&product_id);

    // Another product's own token: issued by this reader, for a collection the request does
    // not address, so it names no position in it.
    let (other_product_id, _) = product_with_pages(&emulator, "Other pages", 2).await;
    let (status, other) = call(
        &emulator,
        "GET",
        &format!("{}?maxResults=1", pages_of(&other_product_id)),
        None,
    )
    .await;
    assert_eq!(
        status, 200,
        "expected 200 from the other product's listing, got {status} {other}"
    );
    let other_token = other
        .get("nextToken")
        .and_then(Value::as_str)
        .expect("pages remain in the other product, so a token was issued")
        .to_string();

    // The rows span what can arrive in place of a page size this reader reads a number out
    // of, and in place of a position it issued.
    let mut rows: Vec<(&str, String)> = vec![
        ("a page size of zero", "?maxResults=0".to_string()),
        ("a negative page size", "?maxResults=-1".to_string()),
        ("a page size that is no number", "?maxResults=abc".to_string()),
        ("a fractional page size", "?maxResults=1.5".to_string()),
        (
            "a position that is not hex",
            "?nextToken=not-a-token".to_string(),
        ),
        (
            "a position carrying no separator",
            format!("?nextToken={}", hex::encode("no separator")),
        ),
    ];
    rows.push((
        "another collection's own position",
        format!("?nextToken={other_token}"),
    ));

    for (case, query) in rows {
        let (status, body) = call(&emulator, "GET", &format!("{collection}{query}"), None).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected 400 from ListProductRestEndpointPages, got {status} {body}"
        );
        let code = error_code(&body);
        assert!(
            code == "BadRequestException" || code == "ValidationException",
            "case {case:?}: expected the request to be refused as invalid, got {code:?} {body}"
        );
    }
}

#[tokio::test]
async fn a_listing_that_resolves_to_no_member_reports_an_empty_collection() {
    let emulator = emulator_with_rest_apis();

    // A product the account holds, so the rows that address ANOTHER owner of it, or its
    // collection after every page has been deleted, are collections of a product that does
    // resolve.
    let (held_product_id, held_pages) = product_with_pages(&emulator, "Addressed pages", 2).await;
    let emptied_product_id = {
        let (id, pages) = product_with_pages(&emulator, "Emptied pages", 2).await;
        for page_id in pages {
            let (status, body) = call(
                &emulator,
                "DELETE",
                &format!("{}/{page_id}", pages_of(&id)),
                None,
            )
            .await;
            assert_eq!(
                status, 204,
                "expected 204 from DeleteProductRestEndpointPage, got {status} {body}"
            );
        }
        id
    };
    // A product that was deleted: its id was minted by this account and resolves to nothing
    // now, which is the same answer as an id nothing ever minted.
    let deleted_product_id = {
        let id = product(&emulator, "Deleted").await;
        let (status, body) = call(&emulator, "DELETE", &format!("/v2/portalproducts/{id}"), None).await;
        assert_eq!(
            status, 204,
            "expected 204 from DeletePortalProduct, got {status} {body}"
        );
        id
    };
    let pageless_product_id = product(&emulator, "Pageless").await;

    // The rows span what the rule generalises over: whether the product resolves at all, the
    // FORM of an id that resolves to nothing (a short one, a single character, the longest any
    // id member of this model admits — `__stringMin10Max30PatternAZ09`, len 10..30 — and a
    // mixed-case one), whether the collection is empty because the product holds no page or
    // because every page was deleted, whose account is named as the resource owner, and the
    // page size the request asks for.
    let rows: Vec<(String, String)> = vec![
        (
            "a product holding no page".to_string(),
            pages_of(&pageless_product_id),
        ),
        (
            "a product whose pages were all deleted".to_string(),
            format!("{}?maxResults=10", pages_of(&emptied_product_id)),
        ),
        (
            "a product id nothing minted".to_string(),
            format!("{}?maxResults=10", pages_of("nosuchproduct")),
        ),
        (
            "a single-character product id".to_string(),
            pages_of("z"),
        ),
        (
            "the longest product id the model admits".to_string(),
            format!("{}?maxResults=1", pages_of(&"9".repeat(30))),
        ),
        (
            "a mixed-case product id".to_string(),
            pages_of("MixedCase1"),
        ),
        (
            "a product this account deleted".to_string(),
            pages_of(&deleted_product_id),
        ),
        (
            "another account named as the resource owner".to_string(),
            format!(
                "{}?resourceOwnerAccountId=210987654321",
                pages_of(&held_product_id)
            ),
        ),
    ];

    for (case, uri) in rows {
        let (status, body) = call(&emulator, "GET", &uri, None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200 from ListProductRestEndpointPages, got {status} {body}"
        );
        assert!(
            items(&case, &body).is_empty(),
            "case {case:?}: expected no summaries, got {body}"
        );
        assert!(
            carries_nothing(&body, "nextToken"),
            "case {case:?}: expected nothing to resume, got {body}"
        );
    }

    // None of those listings disturbed the collection that does hold pages.
    let case = "the product that holds pages";
    let (status, listed) = call(&emulator, "GET", &pages_of(&held_product_id), None).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListProductRestEndpointPages, got {status} {listed}"
    );
    assert_eq!(
        listed_ids(case, &listed),
        held_pages,
        "case {case:?}: expected the product's own pages, got {listed}"
    );
}
