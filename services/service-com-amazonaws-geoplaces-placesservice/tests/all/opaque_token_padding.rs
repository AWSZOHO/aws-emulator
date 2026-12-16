// SPDX-License-Identifier: CC0-1.0

//! A token this service hands out stands for exactly the string it handed out, so
//! a PADDED spelling of one names nothing.
//!
//! Every handle and cursor this service mints is opaque — a place handle
//! (`PlaceId`), the id of a query suggestion (`QueryId`) and a page cursor
//! (`NextToken`) — and the minter emits one spelling of each: no response of this
//! service ever carried a token with whitespace around it. So a token is this
//! service's only when the caller sends it character-for-character, and a padded
//! spelling is read as the token it is, not as the token it surrounds: the
//! operation refuses it as a handle or an id it never issued
//! (`'PlaceId' must be a valid ID.`, `'QueryId' must be a valid ID.`) or a cursor
//! it cannot resume from (`'NextToken' must be a valid token.`), rather than
//! trimming it back to one it did issue.
//!
//! Each test is a TABLE whose rows differ along what the rule generalises over —
//! which token class the string belongs to and which operation reads it, which
//! token of that class (which place, which query, which search), and WHERE the
//! padding sits and which whitespace it is made of — with the minted spelling
//! itself as the row that is answered, so the refusals are not a blanket one. The
//! emulator is driven as real HTTP through the same router the front door serves,
//! reusing the harness in [`crate::places_catalog`].

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_geoplaces_placesservice::ComAmazonawsGeoplacesPlacesserviceState as Catalog;

use crate::places_catalog::{
    assert_member_refusal, place_ids, text, with_world_search_area, Emulator, WORLD_BOX,
};
use crate::search_text_resumed_query::minted_query;

/// The routes this suite drives (this crate's `OPERATIONS.md`).
const PLACE: &str = "/v2/place";
/// See [`PLACE`].
const SEARCH_TEXT: &str = "/v2/search-text";
/// See [`PLACE`].
const SEARCH_NEARBY: &str = "/v2/search-nearby";

/// The refusal an id this service never issued carries, for `member`
/// ([`crate::places_catalog`] and [`crate::opaque_token_spelling`] read the same
/// sentences).
fn invalid_id(member: &str) -> String {
    format!("'{member}' must be a valid ID.")
}

/// The refusal a cursor this service cannot resume from carries.
const INVALID_TOKEN: &str = "'NextToken' must be a valid token.";

/// What [`path_segment`] percent-encodes: everything but the unreserved
/// characters (RFC 3986 section 2.3), which a URI carries as themselves.
const PATH_SEGMENT_ENCODE_SET: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// The paddings of a minted token the minter can never emit: the very same token
/// with whitespace around it.
///
/// The rows differ along where the padding sits (before, after, both sides) and
/// which whitespace it is made of (space, tab, newline, a mix), because what the
/// rule turns on is that the string is not the one handed out — not which
/// character it was widened with.
fn paddings(token: &str) -> Vec<(&'static str, String)> {
    let padded = vec![
        ("leading-space", format!(" {token}")),
        ("trailing-space", format!("{token} ")),
        ("surrounding-spaces", format!(" {token} ")),
        ("leading-tab", format!("\t{token}")),
        ("trailing-newline", format!("{token}\n")),
        ("surrounding-mixed-whitespace", format!("\n {token}\t")),
    ];
    for (case, spelling) in &padded {
        assert_ne!(
            spelling, token,
            "case {case}: expected a spelling the minter never emits, got the minted \
             token itself"
        );
        assert_eq!(
            spelling.trim(),
            token,
            "case {case}: expected the padding to leave the minted token {token:?} \
             intact, got {spelling:?}"
        );
    }
    padded
}

/// `value` written as ONE path segment: every byte outside the unreserved set
/// (RFC 3986 section 2.3, the characters a URI carries as themselves)
/// percent-encoded, which is how a client sends a `PlaceId` in
/// `GET /v2/place/{PlaceId}`.
fn path_segment(value: &str) -> String {
    percent_encoding::utf8_percent_encode(value, PATH_SEGMENT_ENCODE_SET).to_string()
}

/// One handle the catalog hands out, with the place it names: the minted token
/// rows of the `PlaceId` table.
#[derive(Debug)]
struct Handle {
    case: String,
    place_id: String,
    title: String,
}

/// The handles under test: one per kind of record the catalog holds (by
/// `PlaceType`) plus every handle a political view attributes a place under —
/// read out of the catalog itself, so data that starts or stops carrying a kind
/// changes the table rather than escaping it.
fn handles() -> Vec<Handle> {
    let catalog = Catalog::default();
    let mut seen_types: BTreeSet<String> = BTreeSet::new();
    let mut rows: Vec<Handle> = Vec::new();
    for place in &catalog.places {
        if seen_types.insert(place.place_type.clone()) {
            rows.push(Handle {
                case: format!("{}-{}", place.place_type, place.title),
                place_id: place.place_id.clone(),
                title: place.title.clone(),
            });
        }
        for (view, attribution) in &place.political_attributions {
            rows.push(Handle {
                case: format!("{}-under-{view}", place.title),
                place_id: attribution.place_id.clone(),
                title: place.title.clone(),
            });
        }
    }
    assert!(
        rows.len() > 1,
        "expected the catalog to hand out handles of more than one kind, got {}",
        rows.len()
    );
    rows
}

/// Only the `PlaceId` a response handed out names its place: the same handle with
/// whitespace around it is refused as a handle this service never issued, rather
/// than trimmed back to the one it did issue.
#[tokio::test]
async fn a_padded_place_id_names_no_place() {
    let emulator = Emulator::new();

    for handle in handles() {
        let case = &handle.case;
        // The minted spelling, percent-encoded the same way every row is, so what a
        // refusal below turns on is the padding and not the encoding.
        let answered = emulator
            .get_ok(
                &format!("{case}/minted-spelling"),
                &format!("{PLACE}/{}", path_segment(&handle.place_id)),
            )
            .await;
        assert_eq!(
            text(&answered, "PlaceId"),
            handle.place_id,
            "case {case}/minted-spelling: expected the handle to name the place \
             {:?}, got {answered}",
            handle.title
        );

        for (padding, padded) in paddings(&handle.place_id) {
            let call = emulator
                .get(&format!("{PLACE}/{}", path_segment(&padded)))
                .await;
            assert_member_refusal(
                &format!("{case}/{padding}"),
                &call,
                "PlaceId",
                &invalid_id("PlaceId"),
            );
        }
    }
}

/// Only the `QueryId` a Suggest response handed out names its query: the same id
/// with whitespace around it is refused as an id this service never minted.
#[tokio::test]
async fn a_padded_query_id_names_no_query() {
    let emulator = Emulator::new();

    // The rows differ along the query the id was minted for.
    for case in ["coffee shop", "coffee"] {
        let (query_id, term) = minted_query(&emulator, case).await;

        let answered = emulator
            .post_ok(
                &format!("{case}/minted-spelling"),
                SEARCH_TEXT,
                &json!({"QueryId": query_id.clone()}),
            )
            .await;
        assert!(
            !place_ids(&answered).is_empty(),
            "case {case}/minted-spelling: expected the id to name the query {term:?}, \
             got {answered}"
        );

        for (padding, padded) in paddings(&query_id) {
            let request = with_world_search_area(SEARCH_TEXT, json!({"QueryId": padded}));
            let call = emulator.post(SEARCH_TEXT, &request).await;
            assert_member_refusal(
                &format!("{case}/{padding}"),
                &call,
                "QueryId",
                &invalid_id("QueryId"),
            );
        }
    }
}

/// Only the `NextToken` a response handed out resumes its page: the same cursor
/// with whitespace around it is refused as a cursor this service did not issue, on
/// either paginated search.
#[tokio::test]
async fn a_padded_next_token_resumes_no_page() {
    let emulator = Emulator::new();
    let anchor = emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == "Seattle" && place.place_type == "Locality")
        .expect("the catalog seeds the locality of Seattle")
        .position;

    // The rows differ along the operation the cursor came from and the query it
    // stands for.
    let searches: Vec<(&str, &str, Value)> = vec![
        (
            "search-nearby",
            SEARCH_NEARBY,
            json!({"QueryPosition": anchor, "QueryRadius": 20_000, "MaxResults": 1}),
        ),
        (
            "search-text",
            SEARCH_TEXT,
            json!({
                "QueryText": "Seattle",
                "Filter": {"BoundingBox": WORLD_BOX},
                "MaxResults": 1,
            }),
        ),
    ];

    for (case, path, body) in searches {
        let first = emulator.post_ok(case, path, &body).await;
        let token = text(&first, "NextToken");
        assert!(
            !token.is_empty(),
            "case {case}: expected a capped page to hand out a NextToken, got {first}"
        );

        let mut resumed = body.clone();
        resumed["NextToken"] = json!(token.clone());
        let answered = emulator
            .post_ok(&format!("{case}/minted-spelling"), path, &resumed)
            .await;
        assert!(
            !place_ids(&answered).is_empty() && place_ids(&answered) != place_ids(&first),
            "case {case}/minted-spelling: expected the cursor to resume at the page \
             after {:?}, got {:?}",
            place_ids(&first),
            place_ids(&answered)
        );

        for (padding, padded) in paddings(&token) {
            let mut request = body.clone();
            request["NextToken"] = json!(padded);
            let call = emulator
                .post(path, &with_world_search_area(path, request))
                .await;
            assert_member_refusal(
                &format!("{case}/{padding}"),
                &call,
                "NextToken",
                INVALID_TOKEN,
            );
        }
    }
}
