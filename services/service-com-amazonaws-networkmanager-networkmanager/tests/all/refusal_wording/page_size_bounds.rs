// SPDX-License-Identifier: CC0-1.0

//! The PAGE SIZE each paginated listing of this service pages by, and the body it refuses one
//! it will not page by with, driven over HTTP through the real router (the harness lives in
//! `crate::global_network_lifecycle`).
//!
//! The rules under test, one per table below:
//!
//! * The SSE-connect surface reads the page size off the request line: it pages by a positive
//!   size no greater than 100, refuses one above that with `ValidationException` (HTTP 400)
//!   carrying its own sentence and nothing else, and reads one that names no page at all as NO
//!   page size — the request is answered exactly as one asking for no page size is.
//! * The network-scope surface pages by the whole range its `MaxResults` documentation
//!   publishes (1 to 500) and refuses a value outside it with this service's field-validation
//!   envelope: `Reason` `FieldValidationFailed` and one `Fields` entry naming `MaxResults`,
//!   over the sentence that names the member and that range.
//! * Every other listing keeps the modelled range, so a page size the SSE-connect surface
//!   refuses is served by them, and neither surface's sentence reaches their refusals.
//!
//! Each table's rows differ along what its rule generalises over — which listing of the
//! surface, where the page size sits against each bound (at it, one past it, far past it, and
//! the value that names no page) — and each carries the pages that must still be served.
//! Nothing reaches into `crate::state`: every page is read through an operation.

use serde_json::{json, Value};

use crate::global_network_lifecycle::{error_code, Emulator};

/// The sentence the SSE-connect surface refuses a page size above its cap with: fixed text
/// apart from the parameter, as the query string spells it, and the interval it pages by.
const CAPPED_REFUSAL: &str = "Invalid maxResults; must be between 1 and 100.";

/// The sentence the network-scope surface refuses a page size outside its published range
/// with: fixed text apart from the member, as the API spells it, and that range.
const RANGE_REFUSAL: &str = "The value for MaxResults isn't valid. Specify a value from 1 to 500.";

/// The `Reason` a `ValidationException` carries when ONE input member is at fault, from the
/// modelled enumeration (`smithy_query shape=ValidationExceptionReason`: `UnknownOperation`,
/// `CannotParse`, `FieldValidationFailed`, `Other`).
const REASON_FIELD_VALIDATION_FAILED: &str = "FieldValidationFailed";

/// The member the field-validation refusal names, as the API spells it
/// (`ListNetworkScopesRequest$MaxResults`).
const MAX_RESULTS: &str = "MaxResults";

/// The greatest page the SSE-connect surface pages by, and the smallest page any listing of
/// this service pages by.
const CAP: i32 = 100;
/// See [`CAP`]: the maximum the shared `MaxResults` member declares
/// (`smithy_query query="shape" shape="MaxResults"`), which the network-scope listings page by
/// and their own documentation publishes.
const MODELLED_MAX: i32 = 500;

/// One listing under test: the case name, the request that reaches it and the member its page
/// is carried in.
struct Listing {
    case: &'static str,
    uri: &'static str,
    items: &'static str,
}

/// Every listing whose page size the SSE-connect surface reads off the request line, at the
/// URI the model binds it to (`smithy_query query="digest"`). The SSE provider the Region
/// listing requires is a free string, so any one reaches the catalog.
const CAPPED_LISTINGS: &[Listing] = &[
    Listing {
        case: "ListSseConnects",
        uri: "/sse-connects",
        items: "SseConnects",
    },
    Listing {
        case: "ListSseConnectTransitGatewayAttachments",
        uri: "/sse-connect-tgw-attachments",
        items: "SseConnectTransitGatewayAttachments",
    },
    Listing {
        case: "ListSSERegions",
        uri: "/sse-regions?sseVendor=page-size-bounds",
        items: "Regions",
    },
];

/// Listings of any other surface, which page by the modelled range: unscoped listings, so each
/// is reached without a fixture.
const OTHER_LISTINGS: &[Listing] = &[
    Listing {
        case: "DescribeGlobalNetworks",
        uri: "/global-networks",
        items: "GlobalNetworks",
    },
    Listing {
        case: "ListAttachments",
        uri: "/attachments",
        items: "Attachments",
    },
    Listing {
        case: "ListPeerings",
        uri: "/peerings",
        items: "Peerings",
    },
];

/// `uri` asking for a page of `page_size` results.
fn with_page_size(uri: &str, page_size: i32) -> String {
    let separator = if uri.contains('?') { '&' } else { '?' };
    format!("{uri}{separator}maxResults={page_size}")
}

/// Assert `body` is the refusal `expected`, carrying the modelled error code.
fn assert_refusal(case: &str, status: u16, body: &Value, expected: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected 400 for a page size the listing will not page by, got {status} \
         with {body}"
    );
    assert_eq!(
        error_code(body),
        "ValidationException",
        "case {case:?}: expected ValidationException, got {body}"
    );
    assert_eq!(
        body["Message"].as_str(),
        Some(expected),
        "case {case:?}: expected the message {expected:?}, got {body}"
    );
}

/// Assert `body` is a page of `items`, served rather than refused.
fn assert_page(case: &str, status: u16, body: &Value, items: &str) {
    assert_eq!(
        status, 200,
        "case {case:?}: expected the page to be served, got {status} with {body}"
    );
    assert!(
        body[items].is_array(),
        "case {case:?}: expected a {items} page in {body}"
    );
}

/// `CreateNetworkScope`, answering the id of the scope it minted — what the principals listing
/// has to address to reach its own page.
async fn create_network_scope(emulator: &Emulator, name: &str) -> String {
    let (status, body) = emulator
        .post(
            "/network-scopes",
            json!({
                "Name": name,
                "AccessMode": "ACCOUNTS",
                "NetworkScopeRegions": ["us-west-2"],
            }),
        )
        .await;
    assert_eq!(
        status, 200,
        "case {name:?}: CreateNetworkScope expected 200, got {status} with {body}"
    );
    body["NetworkScope"]["NetworkScopeId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {name:?}: expected a NetworkScopeId in {body}"))
        .to_string()
}

#[tokio::test]
async fn the_capped_surface_refuses_a_page_size_above_its_maximum() {
    let emulator = Emulator::new();

    // The rows span how far above the cap the value sits: one past it, the maximum the model
    // declares, and a value far wider than any page.
    for listing in CAPPED_LISTINGS {
        for page_size in [CAP + 1, MODELLED_MAX, 100_000] {
            let case = format!("{}/maxResults={page_size}", listing.case);
            let (status, body) = emulator.get(&with_page_size(listing.uri, page_size)).await;
            assert_refusal(&case, status, &body, CAPPED_REFUSAL);
            // This surface states the sentence alone: the field-validation envelope is the
            // network-scope surface's, and a client told to branch on it must not see it here.
            assert!(
                body["Reason"].is_null() && body["Fields"].is_null(),
                "case {case}: this surface states the sentence alone, got {body}"
            );
            assert!(
                body[listing.items].is_null(),
                "case {case}: a refused call carries no page, got {body}"
            );
        }
    }
}

#[tokio::test]
async fn the_capped_surface_pages_by_a_size_inside_its_maximum() {
    let emulator = Emulator::new();

    // The rows span the two ends of what that surface pages by.
    for listing in CAPPED_LISTINGS {
        for page_size in [1, CAP] {
            let case = format!("{}/maxResults={page_size}", listing.case);
            let (status, body) = emulator.get(&with_page_size(listing.uri, page_size)).await;
            assert_page(&case, status, &body, listing.items);
        }
    }
}

#[tokio::test]
async fn a_page_size_naming_no_page_is_read_as_none_by_the_capped_surface() {
    let emulator = Emulator::new();

    // The Region listing pages a catalog of several Regions, so "no page size" and "one
    // result per page" answer visibly different pages — which is what makes the comparison
    // below say something.
    let whole_uri = "/sse-regions?sseVendor=page-size-bounds";
    let (status, whole) = emulator.get(whole_uri).await;
    assert_page("no page size asked for", status, &whole, "Regions");
    let (status, one) = emulator.get(&with_page_size(whole_uri, 1)).await;
    assert_page("one result per page", status, &one, "Regions");
    assert_eq!(
        one["Regions"].as_array().map(Vec::len),
        Some(1),
        "case one result per page: a page of one carries one Region, got {one}"
    );
    assert!(
        whole["Regions"].as_array().is_some_and(|regions| regions.len() > 1),
        "case no page size asked for: the catalog must hold more than one Region, got {whole}"
    );

    // The rows span the values that name no page at all: the floor of the modelled range
    // itself and one below it.
    for page_size in [0, -1] {
        let case = format!("ListSSERegions/maxResults={page_size}");
        let (status, body) = emulator.get(&with_page_size(whole_uri, page_size)).await;
        assert_page(&case, status, &body, "Regions");
        assert_eq!(
            body, whole,
            "case {case}: a page size naming no page is no page size, so the whole page is due, \
             got {body}"
        );
    }
}

#[tokio::test]
async fn the_network_scope_surface_refuses_a_page_size_outside_the_published_range() {
    let emulator = Emulator::new();
    let scope = create_network_scope(&emulator, "page size bounds").await;
    let principals = format!("/network-scopes/{scope}/principals");
    let listings = [
        ("ListNetworkScopes", "/network-scopes".to_string()),
        ("ListNetworkScopePrincipals", principals),
    ];

    // The rows span both ends of the published range: the value at each bound's far side, one
    // past each, and a value far outside.
    for (listing, uri) in listings {
        for page_size in [0, -1, MODELLED_MAX + 1, 100_000] {
            let case = format!("{listing}/maxResults={page_size}");
            let (status, body) = emulator.get(&with_page_size(&uri, page_size)).await;
            assert_refusal(&case, status, &body, RANGE_REFUSAL);
            assert_eq!(
                body["Reason"].as_str(),
                Some(REASON_FIELD_VALIDATION_FAILED),
                "case {case}: a member at fault is a field validation, got {body}"
            );
            assert_eq!(
                body["Fields"][0]["Name"].as_str(),
                Some(MAX_RESULTS),
                "case {case}: the refusal must name the member at fault, got {body}"
            );
            assert_eq!(
                body["Fields"][0]["Message"].as_str(),
                Some(RANGE_REFUSAL),
                "case {case}: the entry carries the same sentence, got {body}"
            );
            assert!(
                body["Fields"][1].is_null(),
                "case {case}: one member is at fault, so one Fields entry is due, got {body}"
            );
        }
    }
}

#[tokio::test]
async fn the_network_scope_surface_pages_by_the_published_range() {
    let emulator = Emulator::new();
    let scope = create_network_scope(&emulator, "page size inside the range").await;
    let listings = [
        ("ListNetworkScopes", "/network-scopes".to_string(), "NetworkScopes"),
        (
            "ListNetworkScopePrincipals",
            format!("/network-scopes/{scope}/principals"),
            "NetworkScopePrincipals",
        ),
    ];

    // The rows span the published range end to end, including the page size the SSE-connect
    // surface refuses: this surface pages by it.
    for (listing, uri, items) in listings {
        for page_size in [1, CAP + 1, MODELLED_MAX] {
            let case = format!("{listing}/maxResults={page_size}");
            let (status, body) = emulator.get(&with_page_size(&uri, page_size)).await;
            assert_page(&case, status, &body, items);
        }
    }
}

#[tokio::test]
async fn every_other_listing_keeps_the_modelled_range() {
    let emulator = Emulator::new();

    for listing in OTHER_LISTINGS {
        // A page size the SSE-connect surface refuses is one of these listings' own pages:
        // neither the cap nor its sentence reaches a surface the recordings place it nowhere
        // near.
        for page_size in [1, CAP + 1, MODELLED_MAX] {
            let case = format!("{}/maxResults={page_size}", listing.case);
            let (status, body) = emulator.get(&with_page_size(listing.uri, page_size)).await;
            assert_page(&case, status, &body, listing.items);
        }
        // Outside the modelled range they are still refused — by the walk's own clause, which
        // is neither surface's sentence.
        for page_size in [0, MODELLED_MAX + 1] {
            let case = format!("{}/maxResults={page_size}", listing.case);
            let (status, body) = emulator.get(&with_page_size(listing.uri, page_size)).await;
            assert_eq!(
                status, 400,
                "case {case}: a page size outside the modelled range is refused, got {status} \
                 with {body}"
            );
            let message = body["Message"].as_str().unwrap_or_default();
            assert!(
                message != CAPPED_REFUSAL && message != RANGE_REFUSAL,
                "case {case}: neither surface's sentence belongs to this listing, got {body}"
            );
        }
    }
}
