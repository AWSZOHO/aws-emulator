// SPDX-License-Identifier: CC0-1.0

//! WHICH places a query named by a Suggest-minted `QueryId` answers with: the ones
//! the KIND of term the id was minted for searches for.
//!
//! "The query type. Category queries will search for places which have an entry
//! matching the given category, for example \"doctor office\". BusinessChain
//! queries will search for instances of a given business"
//! (`SuggestQueryResult$QueryType`). So a resumed query is a query of its declared
//! KIND: it selects the places that CARRY the term — the category it names, or the
//! business it names — and not the records whose indexed text happens to spell the
//! term's words, which is what a free-form `QueryText` selects.
//!
//! Each test is a TABLE whose rows differ along what the rule generalises over —
//! the kind of term (the two `QueryType` declares, and the spellings it does not),
//! the term itself, whether the catalog holds that kind of entry for it, and
//! whether the term's words also occur in the text of a record that does not carry
//! it — rather than along one request.
//! The expected places are read out of the catalog the emulator serves, so no row
//! asserts the answer one implementation happens to give. The emulator is driven as
//! real HTTP through the same router the front door serves, reusing the harness in
//! [`crate::places_catalog`].

use std::collections::BTreeSet;

use serde_json::{json, Value};
use service_com_amazonaws_geoplaces_placesservice::state::{encode_query_id, QueryContext};
use service_com_amazonaws_geoplaces_placesservice::ComAmazonawsGeoplacesPlacesserviceState as Catalog;

use crate::places_catalog::{
    assert_member_refusal, assert_success, items, place_ids, text, Emulator,
};
// The titles a response returned, which is what an assertion names the places it
// is about by.
use crate::result_item_composition::titles;
use crate::search_text_query_id_other_members::{merged, world_area};

/// SearchText's route (`POST /v2/search-text`, this crate's `OPERATIONS.md`).
const SEARCH_TEXT: &str = "/v2/search-text";

/// Suggest's route, which mints the `QueryId` a resumed query is named by.
const SUGGEST: &str = "/v2/suggest";

/// `QueryType` values, from the model's enum of the same name
/// (smithy_query query="shape" shape="QueryType").
const TYPE_CATEGORY: &str = "Category";
/// See [`TYPE_CATEGORY`].
const TYPE_BUSINESS_CHAIN: &str = "BusinessChain";

/// A row of the resumed-query table: the kind of term the id names, the term, and
/// where the id came from.
struct KindRow {
    case: &'static str,
    /// The `QueryType` the id was minted for.
    kind: &'static str,
    /// The term the id stands for, as the catalog spells it.
    term: &'static str,
    /// The `QueryText` whose Suggest answer mints this id, or `None` for a term no
    /// Suggest answer suggests because the catalog holds no entry of that kind for
    /// it — an id of the same layout, standing for a query with no instances.
    mint: Option<&'static str>,
}

/// Both kinds of term, each over terms the catalog holds entries for and terms it
/// holds none of — including the two terms that name an entry of the OTHER kind, so
/// no row's answer can come from the term alone.
fn kind_rows() -> [KindRow; 7] {
    [
        KindRow {
            case: "category-coffee-shop",
            kind: TYPE_CATEGORY,
            term: "Coffee Shop",
            mint: Some("coffee shop"),
        },
        KindRow {
            case: "category-market",
            kind: TYPE_CATEGORY,
            term: "Market",
            mint: Some("market"),
        },
        KindRow {
            case: "category-museum",
            kind: TYPE_CATEGORY,
            term: "Museum",
            mint: Some("museum"),
        },
        KindRow {
            case: "business-chain-starbucks",
            kind: TYPE_BUSINESS_CHAIN,
            term: "Starbucks",
            mint: Some("Starb"),
        },
        KindRow {
            case: "business-chain-blue-bottle",
            kind: TYPE_BUSINESS_CHAIN,
            term: "Blue Bottle Coffee",
            mint: Some("blue bottle"),
        },
        KindRow {
            // A term the catalog holds as a BUSINESS, asked as a CATEGORY: no place
            // has an entry matching a category of that name.
            case: "category-naming-a-business",
            kind: TYPE_CATEGORY,
            term: "Starbucks",
            mint: None,
        },
        KindRow {
            // A term the catalog holds as a CATEGORY, asked as a BUSINESS: there are
            // no instances of a business of that name.
            case: "business-chain-naming-a-category",
            kind: TYPE_BUSINESS_CHAIN,
            term: "Coffee Shop",
            mint: None,
        },
    ]
}

/// The `QueryId` of one row: the one Suggest minted for its term, where a Suggest
/// answer carries it, and otherwise an id of the same layout minted in process.
async fn query_id_of(emulator: &Emulator, row: &KindRow) -> String {
    let Some(mint) = row.mint else {
        return encode_query_id(row.kind, row.term, &QueryContext::default());
    };
    let suggested = emulator
        .post_ok(row.case, SUGGEST, &json!({"QueryText": mint}))
        .await;
    items(&suggested)
        .iter()
        .find_map(|item| {
            let query = item.get("Query")?;
            (text(query, "QueryType") == row.kind && text(item, "Title") == row.term)
                .then(|| text(query, "QueryId"))
        })
        .unwrap_or_else(|| {
            panic!(
                "case {}: expected Suggest to mint a {} id for {:?}, got {suggested}",
                row.case, row.kind, row.term
            )
        })
}

/// The handles of the places one answer holds, sorted: the SET of places a query
/// answers with, for a rule about WHICH places answer it. A `PlaceId` identifies
/// one place however its text is rendered, which a `Title` does not — a result is
/// titled in the language the query named it in.
fn sorted_handles(body: &Value) -> Vec<String> {
    let mut handles = place_ids(body);
    handles.sort();
    handles
}

/// The handles of the catalog's places that CARRY `term` under `kind`, sorted: the
/// places a query of that kind searches for, read out of the catalog the emulator
/// serves rather than out of any answer it gave.
fn carrying(emulator: &Emulator, kind: &str, term: &str) -> Vec<String> {
    let state = emulator.engine().state::<Catalog>();
    let catalog = state.lock();
    let mut handles: Vec<String> = catalog
        .places
        .iter()
        .filter(|place| match kind {
            TYPE_CATEGORY => place.categories.iter().any(|category| {
                category.id.eq_ignore_ascii_case(term) || category.name.eq_ignore_ascii_case(term)
            }),
            _ => place
                .business_chains
                .iter()
                .any(|chain| chain.eq_ignore_ascii_case(term)),
        })
        .map(|place| place.place_id.clone())
        .collect();
    handles.sort();
    handles
}

/// Does one reported result carry `term` under the member `kind` names — a
/// `Category` (by `Id` or `Name`) or a `BusinessChain` (by `Name`)?
fn carries(item: &Value, kind: &str, term: &str) -> bool {
    let entries = |member: &str| -> Vec<Value> {
        item.get(member)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    match kind {
        TYPE_CATEGORY => entries("Categories").iter().any(|category| {
            text(category, "Id").eq_ignore_ascii_case(term)
                || text(category, "Name").eq_ignore_ascii_case(term)
        }),
        _ => entries("BusinessChains")
            .iter()
            .any(|chain| text(chain, "Name").eq_ignore_ascii_case(term)),
    }
}

/// A resumed query answers with the places its KIND of term searches for: every
/// place of the catalog that carries the term under that kind, and no other — which
/// is nothing at all for a term the catalog holds no entry of that kind for.
#[tokio::test]
async fn a_resumed_query_answers_with_the_places_its_kind_of_term_searches_for() {
    let emulator = Emulator::new();

    for row in kind_rows() {
        let query_id = query_id_of(&emulator, &row).await;
        let answered = emulator
            .post_ok(row.case, SEARCH_TEXT, &json!({"QueryId": query_id}))
            .await;

        let expected = carrying(&emulator, row.kind, row.term);
        let answered_handles = sorted_handles(&answered);
        assert_eq!(
            answered_handles,
            expected,
            "case {}: expected the {} query {:?} to answer with the {} places that carry it, \
             got {:?}",
            row.case,
            row.kind,
            row.term,
            expected.len(),
            titles(&answered)
        );

        for item in items(&answered) {
            assert!(
                carries(&item, row.kind, row.term),
                "case {}: expected every place the {} query {:?} answers with to report it, \
                 got {item}",
                row.case,
                row.kind,
                row.term
            );
        }
    }
}

/// A row of the kind-against-text table: the query a resumed id names, beside the
/// free-form search of the same term.
struct AgainstTextRow {
    case: &'static str,
    kind: &'static str,
    term: &'static str,
    mint: Option<&'static str>,
}

/// A resumed query is NOT the free-text search of the term it carries: the words of
/// a term also occur in the text of records that carry no such entry (a name, an
/// alternate name, an address component, a food type, a business chain), and those
/// records answer the free-form query while the query of the declared kind leaves
/// them out.
///
/// The rows differ along the kind asked and along WHY the two differ: a term whose
/// words sit in an unrelated record's address, and each kind asked for a term the
/// catalog holds only as an entry of the other kind.
#[tokio::test]
async fn a_resumed_query_is_not_the_free_text_search_of_the_term_it_carries() {
    let emulator = Emulator::new();
    let rows = [
        AgainstTextRow {
            // A term whose words sit in an unrelated record's ADDRESS: the district
            // "South of Market" belongs to a place that is no market.
            case: "category-market",
            kind: TYPE_CATEGORY,
            term: "Market",
            mint: Some("market"),
        },
        AgainstTextRow {
            // A term the catalog holds as a business, asked as a category: the
            // chain's stores spell it in their names and under `BusinessChains`.
            case: "category-naming-a-business",
            kind: TYPE_CATEGORY,
            term: "Starbucks",
            mint: None,
        },
        AgainstTextRow {
            // A term the catalog holds as a category, asked as a business: every
            // place of that category spells it under `Categories`.
            case: "business-chain-naming-a-category",
            kind: TYPE_BUSINESS_CHAIN,
            term: "Coffee Shop",
            mint: None,
        },
    ];

    for row in rows {
        let kind_row = KindRow {
            case: row.case,
            kind: row.kind,
            term: row.term,
            mint: row.mint,
        };
        let query_id = query_id_of(&emulator, &kind_row).await;
        let by_id = emulator
            .post_ok(row.case, SEARCH_TEXT, &json!({"QueryId": query_id}))
            .await;

        // The same term as a free-form query, over a search area that excludes
        // nothing — the one such a request has to name.
        let by_text = emulator
            .post(
                SEARCH_TEXT,
                &merged(&json!({"QueryText": row.term}), &world_area()),
            )
            .await;
        assert_success(row.case, &by_text);
        let by_text = by_text.json();

        let answered: BTreeSet<String> = sorted_handles(&by_id).into_iter().collect();
        let matched: BTreeSet<String> = sorted_handles(&by_text).into_iter().collect();
        assert!(
            answered.is_subset(&matched),
            "case {}: expected every place carrying {:?} to be a text match of it too, \
             got {:?} against {:?}",
            row.case,
            row.term,
            titles(&by_id),
            titles(&by_text)
        );
        assert!(
            matched.len() > answered.len(),
            "case {}: expected the free-form search of {:?} to answer with places the {} query \
             leaves out, got {:?} for both",
            row.case,
            row.term,
            row.kind,
            titles(&by_text)
        );
        // Each place the text search adds is a place that carries no such entry: it
        // answers the WORDS of the term, which is not the query the id names.
        for item in items(&by_text) {
            if answered.contains(&text(&item, "PlaceId")) {
                continue;
            }
            assert!(
                !carries(&item, row.kind, row.term),
                "case {}: expected the {} query {:?} to answer with every place that carries \
                 it, but {:?} carries it and was left out",
                row.case,
                row.kind,
                row.term,
                text(&item, "Title")
            );
        }
    }
}

/// The refusal a `QueryId` this service never issued carries, as this service
/// words it (`crate::opaque_token_spelling` holds the same rule for a re-spelled
/// id).
const INVALID_ID: &str = "'QueryId' must be a valid ID.";

/// An id naming a kind of term the model's `QueryType` enum does not declare is an
/// id this service never minted, so it names no query: it is refused like any other
/// unissued id rather than resolved and answered.
///
/// The rows differ along HOW the kind departs from the enum — a kind spelled in
/// another case, a kind that is the member's name rather than one of its values, a
/// word that names nothing, and no kind at all — while the term and the retained
/// context are ones a mint really produces, so only the kind decides each outcome.
#[tokio::test]
async fn an_id_naming_a_kind_of_term_the_model_does_not_declare_names_no_query() {
    let emulator = Emulator::new();

    for (case, kind) in [
        ("lower-case-category", "category"),
        ("upper-case-business-chain", "BUSINESSCHAIN"),
        ("plural-category", "Categories"),
        ("the-member-name", "QueryType"),
        ("no-such-kind", "Landmark"),
        ("empty-kind", ""),
    ] {
        let query_id = encode_query_id(kind, "Coffee Shop", &QueryContext::default());
        let call = emulator
            .post(SEARCH_TEXT, &json!({"QueryId": query_id}))
            .await;
        assert_member_refusal(case, &call, "QueryId", INVALID_ID);
    }

    // The kinds the enum DOES declare, minted into ids of the same layout with the
    // same term: each one names a query and is answered, so the refusals above are
    // the kind's doing and not the layout's.
    for kind in [TYPE_CATEGORY, TYPE_BUSINESS_CHAIN] {
        let query_id = encode_query_id(kind, "Coffee Shop", &QueryContext::default());
        let call = emulator
            .post(SEARCH_TEXT, &json!({"QueryId": query_id}))
            .await;
        assert_success(kind, &call);
    }
}

/// The KIND decides which places a term searches for, so the SAME term asked as a
/// category and as a business chain answers with different places: the catalog holds
/// each of these terms as an entry of one kind only, so the query of that kind
/// answers with places and the query of the other answers with none.
///
/// The rows are the two kinds, each as the kind the term IS and the kind it is not.
#[tokio::test]
async fn the_same_term_answers_differently_under_each_kind_an_id_can_name() {
    let emulator = Emulator::new();

    for (case, term, held_by) in [
        ("a-category-term", "Coffee Shop", TYPE_CATEGORY),
        ("a-business-chain-term", "Starbucks", TYPE_BUSINESS_CHAIN),
    ] {
        let other = if held_by == TYPE_CATEGORY {
            TYPE_BUSINESS_CHAIN
        } else {
            TYPE_CATEGORY
        };
        let as_held = emulator
            .post_ok(
                case,
                SEARCH_TEXT,
                &json!({"QueryId": encode_query_id(held_by, term, &QueryContext::default())}),
            )
            .await;
        let as_other = emulator
            .post_ok(
                case,
                SEARCH_TEXT,
                &json!({"QueryId": encode_query_id(other, term, &QueryContext::default())}),
            )
            .await;
        let held_handles = sorted_handles(&as_held);
        let other_handles = sorted_handles(&as_other);
        assert_eq!(
            held_handles,
            carrying(&emulator, held_by, term),
            "case {case}: expected the {held_by} query {term:?} to answer with the places that \
             carry it, got {:?}",
            titles(&as_held)
        );
        assert!(
            other_handles.is_empty(),
            "case {case}: expected no place to answer the {other} query {term:?}, got {:?}",
            titles(&as_other)
        );
    }
}
