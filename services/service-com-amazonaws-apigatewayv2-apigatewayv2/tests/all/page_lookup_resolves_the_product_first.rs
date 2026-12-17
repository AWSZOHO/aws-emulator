// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ORDER in which an operation addressed at a page UNDER a
//! portal product resolves the two identifiers of its path.
//!
//! The rule: a page is addressed under its product
//! (`/v2/portalproducts/{PortalProductId}/<pages>/{PageId}`), so the identifiers resolve in
//! that ORDER and the refusal reports the FIRST one that named nothing — a `PortalProductId`
//! the account holds no product under is reported as the unresolved PRODUCT, in the
//! account-qualified sentence every operation addressed under a product refuses an unknown
//! one with, and the page's own sentence is answered only for a page unknown under a product
//! that EXISTS. So a caller always learns which of the two identifiers it has to fix.
//!
//! The rows span what the rule generalises over: the KIND of page (a product page and a
//! product REST endpoint page, the two kinds addressed under a product), the operation
//! addressed at one (its reader and its writer, which share both sentences), and the FORM of
//! the identifier that resolves to nothing (a short one, a single character, the longest the
//! model's id members admit, a mixed-case one outside the minted alphabet). The recorded
//! call that filed the issue — an `UpdateProductPage` naming a product id nothing minted —
//! is one row.
//!
//! What this suite does NOT repeat: the full table of per-kind sentences
//! (`not_found_sentence_per_addressing_operation`) and the ways ONE page id resolves to
//! nothing (`product_page_not_found_sentence`).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::api_lifecycle::{as_str, call, emulator_with_rest_apis, error_code, rest_endpoint};

/// The portal products collection (`/v2/portalproducts`).
const PRODUCTS: &str = "/v2/portalproducts";

/// AWS's sentence for a `PortalProductId` the account holds no product under: a product is
/// addressed within an ACCOUNT, so the account the lookup was made in is named beside the id
/// the request supplied. Written out here rather than taken from the service, so the cases
/// assert the rule.
fn product_not_found(portal_product_id: &str) -> String {
    format!(
        "Product not found in account {} with id {portal_product_id}",
        engine::emulator_account_id()
    )
}

/// Identifiers nothing minted, spanning the forms a client can put in the URI: an
/// eleven-character lowercase-alphanumeric one, a single character, the longest any id
/// member of this model admits (`__stringMin10Max30PatternAZ09`, len 10..30), and a
/// mixed-case one outside the minted alphabet (`^[a-z0-9]+$`).
fn unminted_ids() -> Vec<String> {
    vec![
        "nosuchthing".to_string(),
        "q".to_string(),
        "7".repeat(30),
        "MixedCase2".to_string(),
    ]
}

/// One kind of page addressed under a product: its collection segment, the sentence its own
/// kind is refused with, the member its id is reported under, and the patch body its writer
/// takes.
struct PageKind {
    kind: &'static str,
    collection: &'static str,
    not_found: &'static str,
    id_member: &'static str,
    patch: Value,
}

/// The two kinds of page a portal product holds.
fn page_kinds() -> Vec<PageKind> {
    vec![
        PageKind {
            kind: "ProductPage",
            collection: "productpages",
            not_found: "ProductPage not found",
            id_member: "productPageId",
            patch: json!({ "displayContent": { "title": "Patched", "body": "A body." } }),
        },
        PageKind {
            kind: "ProductRestEndpointPage",
            collection: "productrestendpointpages",
            not_found: "ProductRestEndpointPage not found",
            id_member: "productRestEndpointPageId",
            patch: json!({ "tryItState": "ENABLED" }),
        },
    ]
}

/// Send one request that must be accepted with `status`, and answer its body.
async fn accepted(
    emulator: &MultiServiceRouter,
    case: &str,
    method: &str,
    uri: &str,
    body: Option<Value>,
    status: u16,
) -> Value {
    let (answered, parsed) = call(emulator, method, uri, body).await;
    assert_eq!(
        answered, status,
        "case {case:?}: expected {status} from {method} {uri}, got {answered} {parsed}"
    );
    parsed
}

/// Assert one address is refused 404 with `expected`, through the reader and the writer of
/// the kind alike.
async fn assert_refused(
    emulator: &MultiServiceRouter,
    case: &str,
    uri: &str,
    patch: &Value,
    expected: &str,
) {
    for (operation, method, body) in [
        ("the reader", "GET", None),
        ("the writer", "PATCH", Some(patch.clone())),
    ] {
        let (status, answered) = call(emulator, method, uri, body).await;
        assert_eq!(
            status, 404,
            "case {case:?} ({operation}): expected 404 from {method} {uri}, got {status} \
             {answered}"
        );
        assert_eq!(
            error_code(&answered),
            "NotFoundException",
            "case {case:?} ({operation}): expected NotFoundException, got {answered}"
        );
        let message = as_str(&answered, "message");
        assert_eq!(
            message, expected,
            "case {case:?} ({operation}): expected {expected:?}, got {message:?}"
        );
    }
}

#[tokio::test]
async fn a_page_addressed_under_an_unresolvable_product_reports_the_product() {
    let emulator = emulator_with_rest_apis();

    let product = accepted(
        &emulator,
        "the product",
        "POST",
        PRODUCTS,
        Some(json!({ "displayName": "lookup-order" })),
        201,
    )
    .await;
    let product_id = as_str(&product, "portalProductId");

    // One REST endpoint this account HOLDS, which the REST endpoint page documents.
    let rest_api = rest_endpoint(&emulator, "lookup-order-rest", "prod").await;

    for kind in page_kinds() {
        let collection = format!("{PRODUCTS}/{product_id}/{}", kind.collection);
        let request = if kind.collection == "productpages" {
            json!({ "displayContent": { "title": "Getting started", "body": "A body." } })
        } else {
            json!({
                "restEndpointIdentifier": {
                    "identifierParts": {
                        "restApiId": rest_api,
                        "stage": "prod",
                        "method": "GET",
                        "path": "/orders"
                    }
                }
            })
        };
        let created = accepted(
            &emulator,
            kind.kind,
            "POST",
            &collection,
            Some(request),
            201,
        )
        .await;
        let page_id = as_str(&created, kind.id_member);

        for unminted in unminted_ids() {
            // The PRODUCT resolves to nothing while the page id is one this account DID
            // mint, so what the refusal reports is the identifier in front of it.
            assert_refused(
                &emulator,
                &format!("{} of product {unminted:?}", kind.kind),
                &format!("{PRODUCTS}/{unminted}/{}/{page_id}", kind.collection),
                &kind.patch,
                &product_not_found(&unminted),
            )
            .await;

            // The product resolves and the PAGE does not: the kind's own sentence.
            assert_refused(
                &emulator,
                &format!("{} {unminted:?} of a known product", kind.kind),
                &format!("{collection}/{unminted}"),
                &kind.patch,
                kind.not_found,
            )
            .await;
        }

        // None of those refusals wrote anything: the page that does exist still reads back.
        let read = accepted(
            &emulator,
            kind.kind,
            "GET",
            &format!("{collection}/{page_id}"),
            None,
            200,
        )
        .await;
        assert_eq!(
            as_str(&read, kind.id_member),
            page_id,
            "case {:?}: expected the live page to read back after the refusals, got {read}",
            kind.kind
        );
    }
}
