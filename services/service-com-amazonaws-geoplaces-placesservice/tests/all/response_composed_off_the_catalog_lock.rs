// SPDX-License-Identifier: CC0-1.0

//! The one rule this crate's query-driven handlers share: a response is composed
//! from a COPY of the catalog, never under the catalog guard.
//!
//! Autocomplete, Geocode and Suggest all compose a response whose cost is driven by
//! the LENGTH of the caller's query — the sections each result's own text spells,
//! the catalog terms the typed words account for, the word a partially typed one
//! completes to. All three copy the records they report out of the catalog and
//! release the guard before composing
//! ([`service_com_amazonaws_geoplaces_placesservice::state::copied_out`]), so no
//! caller's query holds the shared catalog against the others.
//!
//! Composing from the copy emits exactly what composing from the catalog emitted,
//! which is what this suite asserts over each of the three operations: every item
//! reports a record the catalog holds, with the text THAT record carries, and marks
//! only sections of its own reported text that the request's own words account for.
//! The rows differ along the cost driver the rule is about — how long the query is
//! and how many words it spells, up to the modeled ceiling of `QueryText`.

use serde_json::{json, Value};
use service_com_amazonaws_geoplaces_placesservice::state::QUERY_TEXT_MAX;

use crate::places_catalog::{char_span, items, sections, text, Emulator, Place, Section};

/// Autocomplete's route (`POST /v2/autocomplete`, this crate's `OPERATIONS.md`).
const AUTOCOMPLETE: &str = "/v2/autocomplete";

/// Geocode's route (`POST /v2/geocode`).
const GEOCODE: &str = "/v2/geocode";

/// Suggest's route (`POST /v2/suggest`).
const SUGGEST: &str = "/v2/suggest";

/// `SuggestResultItemType$Place`, from the model's enum of the same name: the
/// suggestions that report a place of the catalog.
const ITEM_PLACE: &str = "Place";

/// One item of a response, read the way its own operation models it.
#[derive(Debug)]
struct Reported {
    /// The handle the item reports, which names the record it was composed from.
    place_id: String,
    /// The one line the item displays: `Title`.
    title: String,
    /// The sections of that `Title` the query's words accounted for, as
    /// `Highlights$Title` reports them. Geocode models no `Highlights`, so its
    /// items mark none.
    title_sections: Vec<Section>,
}

/// One operation that composes a query-driven response, and how its items are read.
struct OperationRow {
    path: &'static str,
    /// Is the displayed `Title` the record's assembled label rather than its own
    /// name? `AutocompleteResultItem$Title` is "a formatted string for display",
    /// which is the label; `GeocodeResultItem$Title` and `SuggestResultItem$Title`
    /// are the result's display name.
    displays_label: bool,
    /// Does the operation mark the sections of its own text the query accounted
    /// for? `AutocompleteResultItem$Highlights` and `SuggestResultItem$Highlights`
    /// model that list; `GeocodeResultItem` models none.
    marks_highlights: bool,
}

/// The three handlers the rule covers.
const OPERATIONS: [OperationRow; 3] = [
    OperationRow {
        path: AUTOCOMPLETE,
        displays_label: true,
        marks_highlights: true,
    },
    OperationRow {
        path: GEOCODE,
        displays_label: false,
        marks_highlights: false,
    },
    OperationRow {
        path: SUGGEST,
        displays_label: false,
        marks_highlights: true,
    },
];

/// The items of one response that report a place, whichever operation served it.
///
/// A Suggest response also carries `Query` suggestions, which stand for a catalog
/// TERM rather than a place and so report no handle; those are the subject of
/// `suggest_suggestions`.
fn reported(path: &str, body: &Value) -> Vec<Reported> {
    items(body)
        .iter()
        .filter_map(|item| {
            let place = if path == SUGGEST {
                if text(item, "SuggestResultItemType") != ITEM_PLACE {
                    return None;
                }
                item.get("Place")?.clone()
            } else {
                item.clone()
            };
            Some(Reported {
                place_id: text(&place, "PlaceId"),
                title: text(item, "Title"),
                title_sections: sections(
                    item.get("Highlights").and_then(|found| found.get("Title")),
                ),
            })
        })
        .collect()
}

/// The words of a piece of text, lowercased: how a query word and a highlighted
/// section are compared, since matching is word-based and case-insensitive.
fn words(text: &str) -> Vec<String> {
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// The longest `QueryText` a caller may send: `QueryText` is modeled `len 1..200`
/// ([`QUERY_TEXT_MAX`]), so this is the most query-driven composition one request
/// can ask for — the case the rule exists for.
fn longest_query() -> String {
    std::iter::repeat("Space Needle ")
        .flat_map(str::chars)
        .take(QUERY_TEXT_MAX)
        .collect()
}

/// Every item each of the three handlers composes reports a record the catalog
/// holds, with the text that record carries, and marks only sections of its own
/// reported text that the request's own words account for — however long the query
/// is, because the composition reads the copied records and the request's own
/// words and nothing else.
#[tokio::test]
async fn every_query_driven_response_is_composed_from_the_copied_records() {
    let emulator = Emulator::new();
    let catalog = emulator.catalog();
    let longest = longest_query();
    // The rows differ along the cost driver: how much of a word is typed, how many
    // words, and the modeled ceiling of the member that carries them.
    let queries: [(&str, &str); 5] = [
        ("one-partial-word", "Starb"),
        ("one-whole-word", "Eiffel"),
        ("two-words", "Space Needle"),
        ("three-words", "1600 Pennsylvania Ave"),
        ("longest-query-text", longest.as_str()),
    ];

    for row in OPERATIONS {
        let mut reported_any = false;
        let mut marked_any = false;
        for (case, query) in queries {
            let case = format!("{} {case}", row.path);
            let body = emulator
                .post_ok(&case, row.path, &json!({"QueryText": query}))
                .await;
            for item in reported(row.path, &body) {
                reported_any = true;
                let place = catalog
                    .iter()
                    .find(|place: &&Place| place.place_id == item.place_id)
                    .unwrap_or_else(|| {
                        panic!(
                            "case {case}: expected every reported PlaceId to name a \
                             catalog record, got {:?}",
                            item.place_id
                        )
                    });
                let expected = if row.displays_label {
                    &place.label
                } else {
                    &place.title
                };
                assert_eq!(
                    &item.title, expected,
                    "case {case}: expected the Title of {} to be {expected:?}, got {:?}",
                    item.place_id, item.title
                );
                marked_any |= !item.title_sections.is_empty();
                for (start, end, value) in &item.title_sections {
                    assert_eq!(
                        &char_span(&item.title, *start, *end),
                        value,
                        "case {case}: expected the [{start}, {end}) span of {:?} to be \
                         the highlighted {value:?}, got {:?}",
                        item.title,
                        char_span(&item.title, *start, *end)
                    );
                    for word in words(value) {
                        assert!(
                            words(query).iter().any(|typed| word.starts_with(typed)
                                || typed.starts_with(&word)),
                            "case {case}: expected the highlighted {word:?} of {:?} to be \
                             accounted for by a word of {query:?}, got {:?}",
                            item.title,
                            words(query)
                        );
                    }
                }
            }
        }
        assert!(
            reported_any,
            "case {}: expected the queries to report at least one place, got none",
            row.path
        );
        assert_eq!(
            marked_any, row.marks_highlights,
            "case {}: expected highlighted title sections to be reported: {}, got {marked_any}",
            row.path, row.marks_highlights
        );
    }

    // Composing off the guard reads the catalog, it does not change it: the records
    // every later caller is served are the ones the copies were taken from.
    let after = emulator.catalog();
    assert_eq!(
        after.len(),
        catalog.len(),
        "case catalog-unchanged: expected {} records after the queries, got {}",
        catalog.len(),
        after.len()
    );
    for (before, after) in catalog.iter().zip(after.iter()) {
        assert_eq!(
            (&before.place_id, &before.title, &before.label),
            (&after.place_id, &after.title, &after.label),
            "case catalog-unchanged: expected record {:?} to be served unchanged, got {:?}",
            before,
            after
        );
    }
}
