// SPDX-License-Identifier: CC0-1.0

//! The sentence the LAYER listings refuse a `Marker` they did not issue with.
//!
//! The rule, one level above the recorded cases (a `ListLayers` and a `ListLayerVersions`
//! continued from a value neither ever handed back):
//!
//! > A paginated listing continues only from a `Marker` it ISSUED, and a value it never
//! > issued is refused 400 `InvalidParameterValueException` with the sentence THAT listing
//! > words for it. The layer listings — `ListLayers` and `ListLayerVersions` — word it
//! > `Invalid pagination key.`, whatever is wrong with the value, while the listings of a
//! > function's own resources word their own sentence: which sentence a listing states is a
//! > property of the listing and not of the value.
//!
//! The rows differ along what the rule generalises over: WHICH listing was continued, HOW the
//! value fails to be a marker that listing issued (a position of the order rather than the
//! token naming one, text in no token alphabet, the empty value, a value in the right
//! alphabet that was never minted), and — as the control — a marker the listing DID issue,
//! which continues the walk instead of being refused.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::function_lifecycle::{json_call, router_on, zip_file, Answer};
use crate::refusal_clause_order_and_grammar::{given_function, text};

/// The status every refusal here carries, and the error shape it names
/// (`smithy_query(query="operation", operation="ListLayerVersions")`: `httpError` 400).
const REFUSAL_STATUS: u16 = 400;
const INVALID_PARAMETER: &str = "InvalidParameterValueException";

/// The sentence the LAYER listings word an unissued marker with.
const PAGINATION_KEY: &str = "Invalid pagination key.";

/// The sentence the listings of a FUNCTION's own resources word it with, which is the control
/// showing the wording belongs to the listing.
const MARKER_VALUE: &str = "Invalid marker value from user.";

/// The layer every versions row addresses.
const LAYER: &str = "pagination-key-layer";

/// The function the control row addresses.
const FUNCTION: &str = "pagination-key-function";

/// The `message` of a refusal.
fn message(answer: &Answer) -> String {
    answer
        .string("message")
        .or_else(|| answer.string("Message"))
        .unwrap_or_else(|| text(answer))
}

/// Publish one version of `LAYER`, so the listing has an order to continue in.
async fn given_layer_version(router: &MultiServiceRouter) {
    let published = json_call(
        router,
        "POST",
        &format!("/2018-10-31/layers/{LAYER}/versions"),
        &json!({ "Content": { "ZipFile": zip_file(b"layer") } }),
    )
    .await;
    assert_eq!(
        published.status,
        201,
        "setup: the layer version must be published, got {} {}",
        published.status,
        text(&published)
    );
}

/// One listing under test: its name, the URI it is bound to, the sentence it words an
/// unissued marker with, and the values that are no marker IT issued — each listing's order
/// has its own alphabet, so the ways a value can fail to name a place in it are the listing's
/// own.
struct Listing {
    name: &'static str,
    uri: String,
    worded: &'static str,
    unissued: Vec<(&'static str, &'static str)>,
}

/// RULE: both layer listings refuse a marker they did not issue with the pagination-key
/// sentence, while a listing of a function's own resources words its own.
#[tokio::test]
async fn the_layer_listings_refuse_an_unissued_marker_with_the_pagination_key_sentence() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router: MultiServiceRouter = router_on(&engine);
    given_function(&engine, &router, FUNCTION).await;
    given_layer_version(&router).await;

    let listings = [
        Listing {
            name: "ListLayerVersions",
            uri: format!("/2018-10-31/layers/{LAYER}/versions"),
            worded: PAGINATION_KEY,
            unissued: vec![
                ("a layer name rather than a version number", "layer-1"),
                ("text in no token alphabet", "not a marker"),
                ("the empty value", ""),
                ("a version number with a fraction", "1.5"),
            ],
        },
        Listing {
            name: "ListLayers",
            uri: "/2018-10-31/layers".to_string(),
            worded: PAGINATION_KEY,
            unissued: vec![
                ("a position of the order rather than a token", "layer-1"),
                ("text in no token alphabet", "not a marker"),
                ("the empty value", ""),
                ("the right alphabet, never minted", "deadbeefdeadbeef"),
            ],
        },
        Listing {
            name: "ListAliases",
            uri: format!("/2015-03-31/functions/{FUNCTION}/aliases"),
            worded: MARKER_VALUE,
            unissued: vec![
                ("text in no alias-name alphabet", "not a marker"),
                ("the empty value", ""),
                ("a value carrying a dot", "alias.one"),
            ],
        },
    ];
    for listing in listings {
        let (name, uri, expected) = (listing.name, listing.uri, listing.worded);
        for (form, marker) in listing.unissued {
            let case = format!("{name} continued from {form}");
            let answer = json_call(
                &router,
                "GET",
                &format!("{uri}?Marker={}", marker.replace(' ', "%20")),
                &Value::Null,
            )
            .await;
            assert_eq!(
                answer.status,
                REFUSAL_STATUS,
                "case {case:?}: expected {REFUSAL_STATUS}, got {} {}",
                answer.status,
                text(&answer)
            );
            assert!(
                answer.error_code().contains(INVALID_PARAMETER),
                "case {case:?}: expected {INVALID_PARAMETER}, got {:?}",
                answer.error_code()
            );
            let reported = message(&answer);
            assert_eq!(
                reported, expected,
                "case {case:?}: expected {expected:?}, got {reported:?}"
            );
        }
    }

    // The CONTROL: the position each layer listing DOES issue continues the walk, so the
    // refusals above are about the value and not about markers as such.
    for (listing, uri, marker) in [
        (
            "ListLayerVersions",
            format!("/2018-10-31/layers/{LAYER}/versions"),
            "1".to_string(),
        ),
        (
            "ListAliases",
            format!("/2015-03-31/functions/{FUNCTION}/aliases"),
            String::new(),
        ),
    ] {
        let case = format!("{listing} continued from a position it issues");
        let query = match marker.is_empty() {
            true => uri.clone(),
            false => format!("{uri}?Marker={marker}"),
        };
        let answer = json_call(&router, "GET", &query, &Value::Null).await;
        assert_eq!(
            answer.status,
            200,
            "case {case:?}: expected the listing to be served, got {} {}",
            answer.status,
            text(&answer)
        );
    }
}
