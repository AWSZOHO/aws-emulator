// SPDX-License-Identifier: CC0-1.0

//! Every index this service reports into text the CALLER supplied is a character
//! offset inside that text exactly as the request carried it: slicing the value the
//! request sent with the reported `[StartIndex, EndIndex)` span yields the value
//! reported beside it.
//!
//! Three members report such a span — `ParsedQueryComponent` for a free-form
//! `QueryText`, the same component for a `QueryComponents` member, and
//! `QueryRefinement` for a Suggest query — so each test below is a TABLE whose rows
//! differ along what the rule generalises over: how many separators sit before the
//! words, which separators they are (space, tab, newline, punctuation, a multi-byte
//! one, so a char offset is told apart from a byte offset), where in the text the
//! reported span sits, and which component it is reported under.

use serde_json::{json, Value};

use crate::places_catalog::{char_span, items, text, Emulator};
use crate::suggest_suggestions::refinements;

const GEOCODE: &str = "/v2/geocode";
const SUGGEST: &str = "/v2/suggest";

/// `ParsedQueryComponent$QueryComponent` for a span taken out of the free-form
/// query text, as `QueryComponent`'s enum spells it.
const QUERY_COMPONENT_FREE_TEXT: &str = "Query";

/// The `ParsedQuery.Address` components of a result item.
fn parsed_address(item: &Value) -> Value {
    item.get("ParsedQuery")
        .and_then(|parsed| parsed.get("Address"))
        .cloned()
        .unwrap_or(Value::Null)
}

/// The first `(StartIndex, EndIndex, Value, QueryComponent)` a response parsed
/// under `component`, over every result item the response carries.
fn parsed_span(body: &Value, component: &str) -> Option<(i64, i64, String, String)> {
    items(body)
        .into_iter()
        .filter_map(|item| {
            parsed_address(&item)
                .get(component)
                .and_then(Value::as_array)
                .and_then(|spans| spans.first().cloned())
        })
        .map(|span| {
            (
                span.get("StartIndex").and_then(Value::as_i64).unwrap_or(-1),
                span.get("EndIndex").and_then(Value::as_i64).unwrap_or(-1),
                text(&span, "Value"),
                text(&span, "QueryComponent"),
            )
        })
        .next()
}

/// The `ParsedQuery.Title` span of the first result item, if it carries one.
fn parsed_title(body: &Value) -> Option<(i64, i64, String)> {
    items(body)
        .into_iter()
        .filter_map(|item| {
            item.get("ParsedQuery")
                .and_then(|parsed| parsed.get("Title"))
                .and_then(Value::as_array)
                .and_then(|spans| spans.first().cloned())
        })
        .map(|span| {
            (
                span.get("StartIndex").and_then(Value::as_i64).unwrap_or(-1),
                span.get("EndIndex").and_then(Value::as_i64).unwrap_or(-1),
                text(&span, "Value"),
            )
        })
        .next()
}

/// A span a free-form geocode query is parsed at is measured in the `QueryText` the
/// request carried, separators included, so the caller can slice its own query with
/// it and get the reported `Value` back.
///
/// The rows differ along the separators that precede the words (none, one space,
/// two, a tab and a newline, punctuation, a multi-byte dash), where the reported
/// span sits in the query (its only word, the first of two, the last of two), and
/// which address component it is reported under.
#[tokio::test]
async fn geocode_parses_a_free_form_query_at_the_span_the_query_text_holds() {
    let emulator = Emulator::new();
    // (case, query, component, start, end, value)
    let rows = [
        ("no-separator", "Seattle", "Locality", 0, 7, "Seattle"),
        ("one-leading-space", " Seattle", "Locality", 1, 8, "Seattle"),
        ("two-leading-spaces", "  Seattle", "Locality", 2, 9, "Seattle"),
        ("leading-tab-and-newline", "\t\nSeattle", "Locality", 2, 9, "Seattle"),
        ("leading-punctuation", ", Seattle", "Locality", 2, 9, "Seattle"),
        // An em dash is one char and three bytes: a byte offset would report 4.
        ("multi-byte-separator", "— Seattle", "Locality", 2, 9, "Seattle"),
        ("trailing-spaces", "Seattle  ", "Locality", 0, 7, "Seattle"),
        (
            "surrounding-spaces",
            "   Seattle   ",
            "Locality",
            3,
            10,
            "Seattle",
        ),
        (
            "second-word-after-leading-spaces",
            "  98109 Seattle",
            "Locality",
            8,
            15,
            "Seattle",
        ),
        (
            "first-word-after-leading-spaces",
            "  98109 Seattle",
            "PostalCode",
            2,
            7,
            "98109",
        ),
        ("region-code", " Seattle WA", "Region", 9, 11, "WA"),
    ];

    for (case, query, component, start, end, value) in rows {
        let body = emulator
            .post_ok(case, GEOCODE, &json!({"QueryText": query, "MaxResults": 100}))
            .await;
        let found = parsed_span(&body, component).unwrap_or_else(|| {
            panic!("case {case}: expected a result parsing {component} out of {query:?}")
        });
        assert_eq!(
            found,
            (
                start,
                end,
                value.to_string(),
                QUERY_COMPONENT_FREE_TEXT.to_string()
            ),
            "case {case}: expected {component} of {query:?} parsed at {start}..{end} as \
             {value:?}, got {found:?}"
        );
        let sliced = char_span(query, found.0, found.1);
        assert_eq!(
            sliced, found.2,
            "case {case}: expected [{}, {}) of the query {query:?} to be the reported value \
             {:?}, got {sliced:?}",
            found.0, found.1, found.2
        );
    }
}

/// The same rule for the span a query's PLACE NAME is parsed at: `ParsedQuery.Title`
/// points into the `QueryText` the request carried.
///
/// The rows differ along the separators before the name and its length in words.
#[tokio::test]
async fn geocode_parses_a_place_name_at_the_span_the_query_text_holds() {
    let emulator = Emulator::new();
    // (case, query, start, end, value)
    let rows = [
        ("no-separator", "Pike Place Market", 0, 17, "Pike Place Market"),
        (
            "one-leading-space",
            " Pike Place Market",
            1,
            18,
            "Pike Place Market",
        ),
        ("two-leading-spaces", "  space needle", 2, 14, "space needle"),
        ("leading-newline", "\nSpace Needle", 1, 13, "Space Needle"),
    ];

    for (case, query, start, end, value) in rows {
        let body = emulator
            .post_ok(case, GEOCODE, &json!({"QueryText": query, "MaxResults": 100}))
            .await;
        let found = parsed_title(&body)
            .unwrap_or_else(|| panic!("case {case}: expected a result parsing {query:?} as a title"));
        assert_eq!(
            found,
            (start, end, value.to_string()),
            "case {case}: expected the title of {query:?} parsed at {start}..{end} as {value:?}, \
             got {found:?}"
        );
        let sliced = char_span(query, found.0, found.1);
        assert_eq!(
            sliced, found.2,
            "case {case}: expected [{}, {}) of the query {query:?} to be the reported value \
             {:?}, got {sliced:?}",
            found.0, found.1, found.2
        );
    }
}

/// A span a STRUCTURED query is parsed at is measured in the value the request
/// carried for that `QueryComponents` member, the same way a free-form span is
/// measured in `QueryText`.
///
/// The rows differ along the member supplied, the separators around its words, and
/// how many words it spells.
#[tokio::test]
async fn geocode_parses_a_supplied_component_at_the_span_its_own_value_holds() {
    let emulator = Emulator::new();
    // (case, member, supplied, start, end, value)
    let rows = [
        ("no-separator", "Locality", "Seattle", 0, 7, "Seattle"),
        ("one-leading-space", "Locality", " Seattle", 1, 8, "Seattle"),
        (
            "surrounding-spaces",
            "Locality",
            "  Seattle ",
            2,
            9,
            "Seattle",
        ),
        ("leading-tab", "Region", "\tWashington", 1, 11, "Washington"),
        ("leading-space-country", "Country", " USA", 1, 4, "USA"),
        (
            "two-words",
            "Locality",
            "  New York  ",
            2,
            10,
            "New York",
        ),
    ];

    for (case, member, supplied, start, end, value) in rows {
        let body = emulator
            .post_ok(
                case,
                GEOCODE,
                &json!({"QueryComponents": {member: supplied}, "MaxResults": 100}),
            )
            .await;
        let found = parsed_span(&body, member).unwrap_or_else(|| {
            panic!("case {case}: expected a result parsing the supplied {member} {supplied:?}")
        });
        assert_eq!(
            found,
            (start, end, value.to_string(), member.to_string()),
            "case {case}: expected the supplied {member} {supplied:?} parsed at {start}..{end} \
             as {value:?}, got {found:?}"
        );
        let sliced = char_span(supplied, found.0, found.1);
        assert_eq!(
            sliced, found.2,
            "case {case}: expected [{}, {}) of the supplied {member} {supplied:?} to be the \
             reported value {:?}, got {sliced:?}",
            found.0, found.1, found.2
        );
    }
}

/// One expected refinement: `(OriginalTerm, RefinedTerm, StartIndex, EndIndex)`.
type ExpectedRefinement = (&'static str, &'static str, i64, i64);

/// A row of the refinement table: a query and the refinements it yields.
type RefinementRow = (&'static str, &'static str, &'static [ExpectedRefinement]);

/// A `QueryRefinement` reports the span of the ORIGINAL term it replaces, measured
/// in the `QueryText` the Suggest request carried.
///
/// The rows differ along the separators before the words, which word of the query is
/// partially typed, and how many refinements the query yields.
#[tokio::test]
async fn suggest_refines_at_the_span_the_query_text_holds() {
    let emulator = Emulator::new();
    // (case, query, expected refinements)
    let rows: [RefinementRow; 5] = [
        ("no-separator", "Space Nee", &[("Nee", "Needle", 6, 9)]),
        ("one-leading-space", " Space Nee", &[("Nee", "Needle", 7, 10)]),
        (
            "two-leading-spaces",
            "  Spac Nee",
            &[("Spac", "Space", 2, 6), ("Nee", "Needle", 7, 10)],
        ),
        ("leading-tab", "\tStarb", &[("Starb", "STARBUCKS", 1, 6)]),
        (
            "surrounding-spaces",
            "  Space Nee  ",
            &[("Nee", "Needle", 8, 11)],
        ),
    ];

    for (case, query, expected) in rows {
        let body = emulator
            .post_ok(case, SUGGEST, &json!({"QueryText": query}))
            .await;
        let found = refinements(&body);
        let wanted: Vec<(String, String, i64, i64)> = expected
            .iter()
            .map(|(original, refined, start, end)| {
                ((*original).to_string(), (*refined).to_string(), *start, *end)
            })
            .collect();
        assert_eq!(
            found, wanted,
            "case {case}: expected the refinements {wanted:?} of {query:?}, got {found:?}"
        );
        for (original, _refined, start, end) in &found {
            let sliced = char_span(query, *start, *end);
            assert_eq!(
                sliced, *original,
                "case {case}: expected [{start}, {end}) of the query {query:?} to be the \
                 reported original term {original:?}, got {sliced:?}"
            );
        }
    }
}
